use std::cmp::Reverse;
use std::collections::BTreeSet;

use bento_extract::{
    AmountRole, Confidence, Entity, EntityValue, Explanation, Location, Prepared, Provenance,
    verify_entities,
};
use bento_lexicon::{Concept, Lang};
use bento_text::{is_word_char, skeleton};

use crate::ID;
use crate::data::Data;
use crate::number::{self, Convention, Parsed, Reading, Refusal, Settled};
use crate::part::{Part, PartKind};

/// Most entities one run returns.
pub(crate) const MAX_ENTITIES: usize = 4;
/// Most number runs examined per message.
pub(crate) const MAX_CANDIDATES: usize = 256;
/// Most characters of one number run, separators included.
pub(crate) const MAX_RUN_CHARS: usize = 32;
/// How far before an amount a role phrase may end, in folded characters.
pub(crate) const ROLE_BEFORE: usize = 32;
/// How far after an amount a role phrase may start.
pub(crate) const ROLE_AFTER: usize = 24;
/// Score of an amount with a role.
pub(crate) const SCORE_ROLE: u16 = 750;
/// Score of an amount without a role.
pub(crate) const SCORE_PLAIN: u16 = 400;
const NEGATIVE_GAP: usize = 4;
const MAX_STEPS: usize = 2_048;

/// Role concepts in the order that wins a tie at equal distance.
const ROLES: [Concept; 3] = [
    Concept::AmountRefund,
    Concept::AmountDue,
    Concept::AmountTotal,
];
/// Concepts that make the number right after them a reference or a phone number.
const NEGATIVE: [Concept; 6] = [
    Concept::OrderRef,
    Concept::InvoiceRef,
    Concept::BookingRef,
    Concept::TicketRef,
    Concept::Tracking,
    Concept::Phone,
];
const MINUS: [char; 3] = ['-', '\u{2212}', '\u{2013}'];
/// Characters that join a number to the digits before or after them.
const JOINERS: [char; 8] = ['.', ',', ':', '/', '-', '\u{2212}', '\u{2013}', '\''];
/// Characters that make the number after them something else: a phone, a reference, a query.
const FORBIDDEN_BEFORE: [char; 9] = ['+', '#', '№', '@', '_', '=', '&', '/', '\\'];

/// The steps of one run, recorded only when explaining. Never holds message content.
pub(crate) struct Log {
    on: bool,
    steps: Vec<Explanation>,
    truncated: bool,
}

impl Log {
    pub(crate) fn off() -> Self {
        Self {
            on: false,
            steps: Vec::new(),
            truncated: false,
        }
    }

    pub(crate) fn on() -> Self {
        Self {
            on: true,
            ..Self::off()
        }
    }

    fn push(&mut self, step: impl FnOnce() -> Explanation) {
        if !self.on {
            return;
        }
        if self.steps.len() >= MAX_STEPS {
            self.truncated = true;
            return;
        }
        self.steps.push(step());
    }

    pub(crate) fn into_steps(mut self) -> Vec<Explanation> {
        if self.truncated {
            self.steps.push(Explanation::rule("log_truncated"));
        }
        self.steps
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MarkerKind {
    Symbol,
    Iso,
    Word,
}

impl MarkerKind {
    fn name(self) -> &'static str {
        match self {
            Self::Symbol => "symbol",
            Self::Iso => "iso_code",
            Self::Word => "currency_word",
        }
    }
}

/// A currency sign, code or word next to a number.
#[derive(Debug, Clone, Copy)]
struct Marker<'a> {
    start: usize,
    end: usize,
    gap: usize,
    /// `None` when the symbol names no currency in the message's language.
    currency: Option<usize>,
    kind: MarkerKind,
    keyword: &'a str,
}

#[derive(Debug, Clone, Copy)]
struct Run {
    start: usize,
    end: usize,
}

#[derive(Debug)]
struct Candidate<'a> {
    kind: PartKind,
    run: Run,
    text: Vec<char>,
    prefix: Option<Marker<'a>>,
    suffix: Option<Marker<'a>>,
    sign: Option<usize>,
    /// A dash right before the digits that is no sign: a range or joined text.
    joined: bool,
}

impl Candidate<'_> {
    fn span(&self) -> (usize, usize) {
        let mut a = self.run.start;
        if let Some(p) = self.prefix {
            a = a.min(p.start);
        }
        if let Some(s) = self.sign {
            a = a.min(s);
        }
        let b = self
            .suffix
            .map_or(self.run.end, |s| s.end.max(self.run.end));
        (a, b)
    }
}

/// An amount that passed every rule but the role.
#[derive(Debug)]
struct Found<'a> {
    kind: PartKind,
    span: (usize, usize),
    location: Location,
    currency: usize,
    parsed: Parsed,
    markers: Vec<MarkerKind>,
    negative: bool,
    convention: Option<&'static str>,
    keyword: &'a str,
}

fn step(rule: &str, at: Option<Location>, text: &[char]) -> Explanation {
    let shape: String = text.iter().collect();
    Explanation {
        at,
        skeleton: Some(skeleton(&shape)),
        ..Explanation::rule(rule)
    }
}

/// The language with strictly more lexicon hits than any other, if one has.
pub(crate) fn language_guess(p: &Prepared<'_>) -> Option<Lang> {
    let mut best: Option<(Lang, u32)> = None;
    let mut tie = false;
    for (&lang, &n) in p.language_counts() {
        match best {
            Some((_, m)) if n == m => tie = true,
            Some((_, m)) if n < m => {}
            _ => {
                best = Some((lang, n));
                tie = false;
            }
        }
    }
    if tie { None } else { best.map(|(l, _)| l) }
}

/// The separators a language writes amounts with; Spanish is written both ways and has none.
pub(crate) fn convention_of(lang: Lang) -> Option<Convention> {
    match lang {
        Lang::En | Lang::Zh | Lang::Ja | Lang::Ko => Some(Convention::COMMA_GROUP),
        Lang::De | Lang::It | Lang::Pt | Lang::Nl | Lang::Tr => Some(Convention::DOT_GROUP),
        Lang::Ru | Lang::Fr | Lang::Pl | Lang::Uk => Some(Convention::SPACE_GROUP),
        Lang::Any | Lang::Es => None,
    }
}

fn is_sep(c: char) -> bool {
    matches!(c, '.' | ',' | ' ' | '\'' | '\u{2019}')
}

/// Maximal runs of ASCII digits joined by single separators, in order.
fn runs(part: &Part<'_>) -> Vec<Run> {
    let mut out = Vec::new();
    let len = part.len();
    let mut i = 0;
    while i < len {
        if !part.norm(i).is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        let mut j = i;
        while j < len {
            let c = part.norm(j);
            if c.is_ascii_digit() || (is_sep(c) && part.norm(j + 1).is_ascii_digit()) {
                j += 1;
            } else {
                break;
            }
        }
        out.push(Run { start, end: j });
        i = j.max(i + 1);
    }
    out
}

fn symbol_ending<'a>(
    part: &Part<'_>,
    data: &'a Data,
    lang: Option<Lang>,
    end: usize,
    gap: usize,
) -> Option<Marker<'a>> {
    for symbol in &data.symbols {
        if symbol.cjk {
            continue;
        }
        let Some(start) = end.checked_sub(symbol.folded.len()) else {
            continue;
        };
        if part.fold_slice(start, end) != symbol.folded.as_slice() {
            continue;
        }
        if is_word_char(part.norm_before(start)) {
            return None;
        }
        return Some(Marker {
            start,
            end,
            gap,
            currency: data.symbol_currency(symbol, lang),
            kind: MarkerKind::Symbol,
            keyword: &symbol.written,
        });
    }
    None
}

/// An ISO code of the table written in capitals at `[start, start + 3)`, whole on its outer side:
/// before it when it precedes the digits, after it when it follows them.
fn iso_at<'a>(
    part: &Part<'_>,
    data: &'a Data,
    start: usize,
    gap: usize,
    before_digits: bool,
) -> Option<Marker<'a>> {
    let end = start + 3;
    if !(start..end).all(|i| part.norm(i).is_ascii_uppercase()) {
        return None;
    }
    let code: String = part.fold_slice(start, end).iter().collect();
    let (key, &currency) = data.iso.get_key_value(&code)?;
    let outer = if before_digits {
        part.norm_before(start)
    } else {
        part.norm(end)
    };
    if is_word_char(outer) {
        return None;
    }
    Some(Marker {
        start,
        end,
        gap,
        currency: Some(currency),
        kind: MarkerKind::Iso,
        keyword: key,
    })
}

/// A currency marker ending at `end`, or at `end - 1` after one space.
fn marker_before<'a>(
    part: &Part<'_>,
    data: &'a Data,
    lang: Option<Lang>,
    end: usize,
) -> Option<Marker<'a>> {
    for gap in [0, 1] {
        if gap == 1 && part.norm_before(end) != ' ' {
            break;
        }
        let Some(at) = end.checked_sub(gap) else {
            break;
        };
        if let Some(m) = symbol_ending(part, data, lang, at, gap) {
            return Some(m);
        }
        if let Some(m) = at
            .checked_sub(3)
            .and_then(|start| iso_at(part, data, start, gap, true))
        {
            return Some(m);
        }
    }
    None
}

/// A currency marker starting at `start`, or at `start + 1` after one space. CJK symbols only
/// right after the digits.
fn marker_after<'a>(
    part: &Part<'a>,
    data: &'a Data,
    lang: Option<Lang>,
    start: usize,
) -> Option<Marker<'a>> {
    for gap in [0, 1] {
        if gap == 1 && part.norm(start) != ' ' {
            break;
        }
        let at = start + gap;
        let mut best: Option<Marker<'a>> = None;
        let mut consider = |m: Marker<'a>| {
            if best.is_none_or(|b| m.end > b.end) {
                best = Some(m);
            }
        };
        for symbol in &data.symbols {
            if symbol.cjk && gap > 0 {
                continue;
            }
            let end = at + symbol.folded.len();
            if part.fold_slice(at, end) != symbol.folded.as_slice() {
                continue;
            }
            if !(symbol.ends_in_word && is_word_char(part.norm(end))) {
                consider(Marker {
                    start: at,
                    end,
                    gap,
                    currency: data.symbol_currency(symbol, lang),
                    kind: MarkerKind::Symbol,
                    keyword: &symbol.written,
                });
            }
            break;
        }
        if let Some(m) = iso_at(part, data, at, gap, false) {
            consider(m);
        }
        for hit in part.hits.overlapping(Concept::Money, at, at + 1) {
            if hit.start as usize != at || hit.lang == Lang::Any {
                continue;
            }
            let phrase = part.prepared.lexicon.phrase(hit.phrase);
            if let Some(&currency) = data.words.get(phrase) {
                consider(Marker {
                    start: at,
                    end: hit.end as usize,
                    gap,
                    currency: Some(currency),
                    kind: MarkerKind::Word,
                    keyword: phrase,
                });
            }
        }
        if best.is_some() {
            return best;
        }
    }
    None
}

fn candidates<'a>(
    part: &Part<'a>,
    data: &'a Data,
    lang: Option<Lang>,
    budget: &mut usize,
    log: &mut Log,
) -> Vec<Candidate<'a>> {
    let mut out: Vec<Candidate<'a>> = Vec::new();
    for run in runs(part) {
        if *budget == 0 {
            log.push(|| Explanation {
                score: i32::try_from(MAX_CANDIDATES).ok(),
                ..Explanation::rule("candidates_capped")
            });
            break;
        }
        *budget -= 1;
        let text: Vec<char> = part
            .folded
            .norm
            .get(run.start..run.end)
            .unwrap_or_default()
            .to_vec();
        if text.len() > MAX_RUN_CHARS {
            log.push(|| Explanation {
                at: part.location(run.start, run.end),
                ..Explanation::rule("too_long")
            });
            continue;
        }
        let mut end = run.start;
        let mut sign = None;
        if MINUS.contains(&part.norm_before(end)) {
            sign = Some(end - 1);
            end -= 1;
        }
        let prefix = marker_before(part, data, lang, end);
        let suffix = marker_after(part, data, lang, run.end);
        let mut candidate = Candidate {
            kind: part.kind,
            run,
            text,
            prefix,
            suffix,
            sign,
            joined: false,
        };
        if let Some(previous) = out.last_mut()
            && let (Some(s), Some(p)) = (previous.suffix, candidate.prefix)
            && (s.start, s.end) == (p.start, p.end)
        {
            if p.gap < s.gap {
                previous.suffix = None;
            } else {
                candidate.prefix = None;
            }
        }
        out.push(candidate);
    }
    for candidate in &mut out {
        if let Some(s) = candidate.sign
            && !candidate.prefix.is_some_and(|p| p.end == s)
            && !opens(part.norm_before(s))
        {
            candidate.joined = true;
        }
        if candidate.sign.is_none()
            && let Some(p) = candidate.prefix
            && MINUS.contains(&part.norm_before(p.start))
            && opens(part.norm_before(p.start - 1))
        {
            candidate.sign = Some(p.start - 1);
        }
    }
    out
}

/// A minus sign may follow this character: the start, a space, an opening bracket or a colon.
fn opens(c: char) -> bool {
    c == '\0' || c.is_whitespace() || matches!(c, '(' | '[' | ':')
}

/// The amount touches a letter or digit of a spaced script, a joining mark before more digits,
/// a percent sign, a dash glued to more text after it (`$12-$15`), or a mark that makes it a
/// phone number, reference or query value.
fn bounded(part: &Part<'_>, a: usize, b: usize) -> bool {
    let before = part.norm_before(a);
    let before2 = a.checked_sub(1).map_or('\0', |i| part.norm_before(i));
    let after = part.norm(b);
    let after2 = part.norm(b + 1);
    !(is_word_char(before)
        || FORBIDDEN_BEFORE.contains(&before)
        || (JOINERS.contains(&before) && before2.is_ascii_digit())
        || is_word_char(after)
        || after == '%'
        || (JOINERS.contains(&after) && after2.is_ascii_digit())
        || (MINUS.contains(&after) && after2 != '\0' && !after2.is_whitespace()))
}

/// A reference or phone phrase ends right before the amount, with only punctuation between.
fn after_negative(part: &Part<'_>, a: usize) -> bool {
    NEGATIVE.iter().any(|&concept| {
        part.hits
            .overlapping(concept, a.saturating_sub(NEGATIVE_GAP + 64), a)
            .any(|h| {
                let e = h.end as usize;
                e <= a
                    && a - e <= NEGATIVE_GAP
                    && !part
                        .fold_slice(e, a)
                        .iter()
                        .any(|&c| c.is_alphanumeric() || c == '\n')
            })
    })
}

struct Pending<'a> {
    found: Found<'a>,
    text: Vec<char>,
    minor_units: u8,
    lakh: bool,
}

fn check<'a>(
    data: &'a Data,
    part: &Part<'a>,
    candidate: Candidate<'a>,
    log: &mut Log,
) -> Option<(Pending<'a>, Result<Parsed, Refusal>)> {
    let (a, b) = candidate.span();
    let at = part.location(candidate.run.start, candidate.run.end);
    let text = &candidate.text;
    let refuse = |log: &mut Log, rule: &str| log.push(|| step(rule, at, text));
    let markers: Vec<Marker<'a>> = candidate
        .prefix
        .iter()
        .chain(&candidate.suffix)
        .copied()
        .collect();
    if markers.is_empty() {
        refuse(log, "no_currency");
        return None;
    }
    if markers.iter().any(|m| m.currency.is_none()) {
        refuse(log, "symbol_language");
        return None;
    }
    let currencies: BTreeSet<usize> = markers.iter().filter_map(|m| m.currency).collect();
    let (Some(&currency), 1) = (currencies.first(), currencies.len()) else {
        refuse(log, "currency_conflict");
        return None;
    };
    if candidate.joined || !bounded(part, a, b) {
        refuse(log, "boundary");
        return None;
    }
    let plain = (candidate.run.start..candidate.run.end)
        .all(|j| !part.norm(j).is_ascii_digit() || part.folded.is_plain(j, j + 1));
    if !plain {
        refuse(log, "confusable");
        return None;
    }
    if let Some(rule) = (a..b).find_map(|i| part.excluded(i)) {
        refuse(log, rule);
        return None;
    }
    if after_negative(part, a) {
        refuse(log, "negative");
        return None;
    }
    let location = part.location(a, b)?;
    let entry = data.currencies.get(currency)?;
    let lakh = entry.code == "INR";
    let parsed = number::parse(text, entry.minor, None, lakh);
    let keyword = markers.first().map_or("", |m| m.keyword);
    Some((
        Pending {
            found: Found {
                kind: candidate.kind,
                span: (a, b),
                location,
                currency,
                parsed: Parsed {
                    minor: 0,
                    reading: Reading::Plain,
                    settled: Settled::Shape,
                },
                markers: markers.iter().map(|m| m.kind).collect(),
                negative: candidate.sign.is_some(),
                convention: None,
                keyword,
            },
            text: candidate.text,
            minor_units: entry.minor,
            lakh,
        },
        parsed,
    ))
}

/// The role phrase nearest to the amount `k` of `spans` (sorted, one part): ending at most
/// [`ROLE_BEFORE`] characters before it with no other amount between (in the block before only
/// when nothing but punctuation lies between, as in a table cell), or starting at most
/// [`ROLE_AFTER`] characters after it in the same block with no other amount between. Before wins
/// a tie, then refund, due and total in that order.
fn role<'a>(
    data: &Data,
    part: &Part<'a>,
    spans: &[(usize, usize)],
    k: usize,
) -> Option<(AmountRole, usize, &'a str)> {
    let &(a, b) = spans.get(k)?;
    let prev_end = k
        .checked_sub(1)
        .and_then(|j| spans.get(j))
        .map_or(0, |s| s.1);
    let next_start = spans.get(k + 1).map_or(usize::MAX, |s| s.0);
    let mut best: Option<((usize, u8, usize), Concept, u32)> = None;
    for (rank, &concept) in ROLES.iter().enumerate() {
        let low = a.saturating_sub(ROLE_BEFORE + part.prepared.lexicon.max_phrase_chars());
        for hit in part
            .hits
            .overlapping(concept, low, b.saturating_add(ROLE_AFTER + 1))
        {
            let (s, e) = (hit.start as usize, hit.end as usize);
            let key = if e <= a {
                let gap = a - e;
                let between = part.fold_slice(e, a);
                let breaks = between.iter().filter(|&&c| c == '\n').count();
                let cell =
                    breaks == 0 || (breaks == 1 && !between.iter().any(|c| c.is_alphanumeric()));
                if gap > ROLE_BEFORE || s < prev_end || !cell {
                    continue;
                }
                (gap, 0, rank)
            } else if s >= b {
                let gap = s - b;
                if gap > ROLE_AFTER || e > next_start || part.fold_slice(b, s).contains(&'\n') {
                    continue;
                }
                (gap, 1, rank)
            } else {
                continue;
            };
            if part.excluded(s).is_some() {
                continue;
            }
            if best.is_none_or(|(current, _, _)| key < current) {
                best = Some((key, concept, hit.phrase));
            }
        }
    }
    let ((distance, _, _), concept, phrase) = best?;
    let phrase = part.prepared.lexicon.phrase(phrase);
    let role = match concept {
        Concept::AmountRefund => AmountRole::Refund,
        Concept::AmountDue => AmountRole::Due,
        _ if data.paid.contains(phrase) => AmountRole::Paid,
        _ if data.charge.contains(phrase) => AmountRole::Charge,
        _ => AmountRole::Total,
    };
    Some((role, distance, phrase))
}

fn role_name(role: AmountRole) -> &'static str {
    match role {
        AmountRole::Total => "role:total",
        AmountRole::Due => "role:due",
        AmountRole::Paid => "role:paid",
        AmountRole::Refund => "role:refund",
        AmountRole::Charge => "role:charge",
        AmountRole::Balance => "role:balance",
        AmountRole::Unknown => "role:unknown",
    }
}

fn reading_name(reading: Reading) -> &'static str {
    match reading {
        Reading::Plain => "plain",
        Reading::Grouped => "grouped",
        Reading::Decimal => "decimal",
        Reading::GroupedDecimal => "grouped_decimal",
    }
}

/// Runs the extractor over a prepared message.
pub(crate) fn run(data: &Data, p: &Prepared<'_>, log: &mut Log) -> Vec<Entity> {
    let lang = language_guess(p);
    let parts = [Part::subject(p), Part::body(p)];
    let mut budget = MAX_CANDIDATES;
    let mut checked: Vec<(Pending<'_>, Result<Parsed, Refusal>)> = Vec::new();
    for part in &parts {
        for candidate in candidates(part, data, lang, &mut budget, log) {
            if let Some(c) = check(data, part, candidate, log) {
                checked.push(c);
            }
        }
    }

    let shown: BTreeSet<char> = checked
        .iter()
        .filter_map(|(pending, parsed)| {
            parsed
                .as_ref()
                .ok()
                .and_then(|p| p.shown_decimal(&pending.text))
        })
        .collect();
    let (hint, source) = match (shown.first(), shown.len()) {
        (Some(&d), 1) => (Convention::of_decimal(d), "convention:message"),
        (None, _) => (lang.and_then(convention_of), "convention:language"),
        _ => (None, "convention:conflict"),
    };

    let mut found: Vec<Found<'_>> = Vec::new();
    for (mut pending, parsed) in checked {
        let parsed = match parsed {
            Err(Refusal::Ambiguous) => {
                number::parse(&pending.text, pending.minor_units, hint, pending.lakh)
            }
            other => other,
        };
        let at = Some(pending.found.location);
        match parsed {
            Ok(parsed) => {
                pending.found.parsed = parsed;
                if parsed.settled == Settled::Convention {
                    pending.found.convention = Some(source);
                }
                log.push(|| Explanation {
                    keyword: Some(pending.found.keyword.to_string()),
                    ..step("amount", at, &pending.text)
                });
                found.push(pending.found);
            }
            Err(refusal) => log.push(|| step(refusal.rule(), at, &pending.text)),
        }
    }

    let mut scored: Vec<(u16, (PartKind, usize), Entity)> = Vec::new();
    for part in &parts {
        let mine: Vec<&Found<'_>> = found.iter().filter(|f| f.kind == part.kind).collect();
        let spans: Vec<(usize, usize)> = mine.iter().map(|f| f.span).collect();
        for (k, f) in mine.iter().enumerate() {
            let role = role(data, part, &spans, k);
            if let Some((_, distance, phrase)) = role {
                log.push(|| Explanation {
                    at: Some(f.location),
                    score: i32::try_from(distance).ok(),
                    keyword: Some(phrase.to_string()),
                    ..Explanation::rule("role")
                });
            }
            let (role, confidence, score) = match role {
                Some((role, _, _)) => (role, Confidence::Likely, SCORE_ROLE),
                None => (AmountRole::Unknown, Confidence::Possible, SCORE_PLAIN),
            };
            let Some(currency) = data.currencies.get(f.currency) else {
                continue;
            };
            let minor = if f.negative {
                -f.parsed.minor
            } else {
                f.parsed.minor
            };
            let mut evidence: Vec<String> = Vec::new();
            for m in &f.markers {
                let name = m.name().to_string();
                if !evidence.contains(&name) {
                    evidence.push(name);
                }
            }
            evidence.push(reading_name(f.parsed.reading).to_string());
            match f.parsed.settled {
                Settled::Shape => {}
                Settled::MinorUnits => evidence.push("minor_units".into()),
                Settled::Convention => evidence.push(f.convention.unwrap_or("convention").into()),
            }
            if f.negative {
                evidence.push("negative_sign".into());
            }
            if role != AmountRole::Unknown {
                evidence.push(role_name(role).into());
            }
            let entity = Entity {
                value: EntityValue::Amount {
                    minor,
                    currency: currency.code.clone(),
                    role,
                },
                confidence,
                score,
                grade: None,
                provenance: match part.kind {
                    PartKind::Subject => Provenance::Subject,
                    PartKind::Body => Provenance::Text,
                },
                location: f.location,
                evidence,
                extractor: ID.to_string(),
            };
            if verify_entities(p.input, std::slice::from_ref(&entity)).is_ok() {
                scored.push((score, (part.kind, f.span.0), entity));
            }
        }
    }
    scored.sort_by_key(|(score, key, _)| (Reverse(*score), *key));
    let mut seen: BTreeSet<(i64, String)> = BTreeSet::new();
    let mut out = Vec::new();
    for (score, _, entity) in scored {
        let EntityValue::Amount {
            minor, currency, ..
        } = &entity.value
        else {
            continue;
        };
        let location = entity.location;
        if !seen.insert((*minor, currency.clone())) {
            log.push(|| Explanation {
                at: Some(location),
                ..Explanation::rule("duplicate")
            });
            continue;
        }
        if out.len() >= MAX_ENTITIES {
            log.push(|| Explanation {
                at: Some(location),
                ..Explanation::rule("entities_capped")
            });
            continue;
        }
        log.push(|| Explanation {
            at: Some(location),
            score: Some(i32::from(score)),
            ..Explanation::rule("chosen")
        });
        out.push(entity);
    }
    out
}
