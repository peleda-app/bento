use std::collections::{BTreeMap, BTreeSet};

use bento_extract::{
    BookingScheme, Confidence, Entity, EntityKind, EntityValue, Explanation, Location, Prepared,
    Provenance, verify_entities,
};
use bento_input::BlockRole;
use bento_lexicon::{Concept, Hits, Lang};
use bento_text::{Folded, skeleton};

use crate::ID;
use crate::data::{Data, pnr_shape};
use crate::scan::{
    Read, at, date_shape, joined, mark_urls, next_digit_group, read, reference_chars,
};

/// Most prefixes examined per message (subject and body together).
pub(crate) const MAX_ANCHORS: usize = 500;
const MAX_OTP_ANCHORS: usize = 500;
const MAX_STEPS: usize = 2_048;
const MAX_URL_CHARS: usize = 8 * 1024;
const TICKET_DIGITS: usize = 13;
const TICKET_PREFIX: usize = 3;
const MONEY_GAP: usize = 2;
const DATE_GAP: usize = 3;
const SHORT_YEAR_CHARS: usize = 4;
const MIN_OTP_ECHO_CHARS: usize = 4;

/// The prefix concepts read, in the order of their entity kinds.
const OWNERS: [Concept; 4] = [
    Concept::OrderRef,
    Concept::BookingRef,
    Concept::TicketRef,
    Concept::InvoiceRef,
];

/// Concepts that, between a prefix and a value, make the value belong to something else.
const BLOCKERS: [(Concept, &str); 16] = [
    (Concept::OrderRef, "nearer_reference"),
    (Concept::BookingRef, "nearer_reference"),
    (Concept::TicketRef, "nearer_reference"),
    (Concept::InvoiceRef, "nearer_reference"),
    (Concept::Tracking, "tracking"),
    (Concept::Phone, "phone"),
    (Concept::OtpKeyword, "otp_keyword"),
    (Concept::Promo, "promo"),
    (Concept::CardTail, "card_tail"),
    (Concept::Money, "amount"),
    (Concept::AmountTotal, "amount"),
    (Concept::AmountDue, "amount"),
    (Concept::AmountRefund, "amount"),
    (Concept::Month, "date"),
    (Concept::Weekday, "date"),
    (Concept::ParcelNegative, "negative"),
];

fn kind_of(concept: Concept) -> EntityKind {
    match concept {
        Concept::BookingRef => EntityKind::BookingRef,
        Concept::TicketRef => EntityKind::TicketNumber,
        Concept::InvoiceRef => EntityKind::InvoiceRef,
        _ => EntityKind::OrderRef,
    }
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    Subject,
    Body,
}

/// The subject or the body, with what the scanner reads of it.
struct Part<'p> {
    place: Place,
    text: &'p Folded,
    hits: &'p Hits,
    urls: Vec<bool>,
    forward: Option<usize>,
}

impl Part<'_> {
    fn location(&self, p: &Prepared<'_>, start: usize, end: usize) -> Option<Location> {
        match self.place {
            Place::Subject => p.subject_location(start, end),
            Place::Body => p.body_location(start, end),
        }
    }

    fn in_url(&self, start: usize, end: usize) -> bool {
        self.urls
            .get(start..end)
            .is_some_and(|m| m.iter().any(|&u| u))
    }

    /// Position `i` is at or after the text forward marker line.
    fn forwarded(&self, i: usize) -> bool {
        self.forward.is_some_and(|f| i >= f)
    }

    /// `end`, or the text forward marker line when it starts between `from` and `end`.
    fn own_until(&self, from: usize, end: usize) -> usize {
        match self.forward {
            Some(f) if f > from => end.min(f),
            _ => end,
        }
    }
}

/// Where forwarded content starts by a text marker, when the content pipeline flagged no block
/// as forwarded: the first lexicon forward marker line of the body.
fn text_forward(p: &Prepared<'_>) -> Option<usize> {
    if p.input.blocks.iter().any(|b| b.below_forward) {
        return None;
    }
    p.lexicon.forward_marker_line(&p.body.fold)
}

/// One prefix hit: where it is, what it reads, and where its block ends.
#[derive(Debug, Clone, Copy)]
struct Anchor {
    concept: Concept,
    start: usize,
    end: usize,
    phrase: u32,
    draft: bool,
    limit: usize,
    block: Option<usize>,
}

/// The block holds the message's own text: not forwarded, not in the footer, not quoted.
fn own_block(p: &Prepared<'_>, block: usize) -> Result<(), &'static str> {
    let Some(b) = p.input.blocks.get(block) else {
        return Err("no_block");
    };
    if b.below_forward {
        Err("forwarded")
    } else if b.in_footer {
        Err("footer")
    } else if b.role == BlockRole::Quote {
        Err("quoted")
    } else {
        Ok(())
    }
}

fn anchor_step(p: &Prepared<'_>, part: &Part<'_>, a: &Anchor, rule: &str) -> Explanation {
    Explanation {
        at: part.location(p, a.start, a.end),
        keyword: Some(p.lexicon.phrase(a.phrase).to_string()),
        ..Explanation::rule(rule)
    }
}

/// The prefix hits of a part in text order, deduplicated by span: a span is a draft-language
/// prefix when none of its hits is in a full language or language-neutral.
fn anchors(p: &Prepared<'_>, part: &Part<'_>, budget: &mut usize, log: &mut Log) -> Vec<Anchor> {
    let mut spans: BTreeMap<(usize, usize, Concept), (u32, bool)> = BTreeMap::new();
    for concept in OWNERS {
        for hit in part.hits.of(concept) {
            let full = hit.lang.is_full() || hit.lang == Lang::Any;
            let entry = spans
                .entry((hit.start as usize, hit.end as usize, concept))
                .or_insert((hit.phrase, false));
            entry.1 |= full;
        }
    }
    let mut out = Vec::new();
    for ((start, end, concept), (phrase, full)) in spans {
        if *budget == 0 {
            log.push(|| Explanation {
                score: i32::try_from(MAX_ANCHORS).ok(),
                ..Explanation::rule("anchors_capped")
            });
            break;
        }
        *budget -= 1;
        let (limit, block) = match part.place {
            Place::Subject => (part.text.len(), None),
            Place::Body => {
                let Some(block) = p.block_at(start).map(|b| b as usize) else {
                    continue;
                };
                let Some((_, block_end)) = p.block_range(block) else {
                    continue;
                };
                (part.own_until(start, block_end), Some(block))
            }
        };
        let anchor = Anchor {
            concept,
            start,
            end,
            phrase,
            draft: !full,
            limit,
            block,
        };
        log.push(|| anchor_step(p, part, &anchor, "anchor"));
        if let Some(Err(rule)) = block.map(|b| own_block(p, b)) {
            log.push(|| anchor_step(p, part, &anchor, rule));
            continue;
        }
        if part.forwarded(start) {
            log.push(|| anchor_step(p, part, &anchor, "forwarded"));
            continue;
        }
        if part.in_url(start, end) {
            log.push(|| anchor_step(p, part, &anchor, "in_url"));
            continue;
        }
        out.push(anchor);
    }
    out
}

/// Where a value was found.
#[derive(Debug, Clone, Copy)]
struct Candidate {
    start: usize,
    end: usize,
    limit: usize,
    next_block: bool,
}

/// The value after an anchor: in its own block or subject, or, when the prefix ends its block,
/// at the start of the next block of the message's own text.
fn locate(
    data: &Data,
    p: &Prepared<'_>,
    part: &Part<'_>,
    a: &Anchor,
) -> Result<Candidate, &'static str> {
    let chars = part.text.norm.as_slice();
    let budget = data.limits.window_tokens;
    match read(chars, a.end, a.limit, budget) {
        Read::Value { start, end } => Ok(Candidate {
            start,
            end,
            limit: a.limit,
            next_block: false,
        }),
        Read::Stop(rule) => Err(rule),
        Read::End { used } => {
            let Some(block) = a.block.filter(|_| used == 0) else {
                return Err("end");
            };
            let next = block + 1;
            let Some((from, limit)) = p.block_range(next) else {
                return Err("end");
            };
            own_block(p, next).map_err(|_| "end")?;
            if part.forwarded(from) {
                return Err("end");
            }
            let limit = part.own_until(from, limit);
            match read(chars, from, limit, budget) {
                Read::Value { start, end } => Ok(Candidate {
                    start,
                    end,
                    limit,
                    next_block: true,
                }),
                Read::Stop(rule) => Err(rule),
                Read::End { .. } => Err("end"),
            }
        }
    }
}

/// The first value-like word within the window after each one-time code keyword of the message's
/// own text, compact and uppercase; a booking value equal to one of them is the code, not a
/// booking reference.
fn otp_tokens(data: &Data, p: &Prepared<'_>, parts: &[Part<'_>]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut budget = MAX_OTP_ANCHORS;
    for part in parts {
        let chars = part.text.norm.as_slice();
        for hit in part.hits.of(Concept::OtpKeyword) {
            if budget == 0 {
                return out;
            }
            budget -= 1;
            let start = hit.start as usize;
            let limit = match part.place {
                Place::Subject => part.text.len(),
                Place::Body => {
                    let Some(block) = p.block_at(start).map(|b| b as usize) else {
                        continue;
                    };
                    if own_block(p, block).is_err() || part.forwarded(start) {
                        continue;
                    }
                    match p.block_range(block) {
                        Some((_, end)) => part.own_until(start, end),
                        None => continue,
                    }
                }
            };
            if let Read::Value { start, end } =
                read(chars, hit.end as usize, limit, data.limits.window_tokens)
            {
                let token = compact(&collect(chars, start, end));
                if token.len() >= MIN_OTP_ECHO_CHARS {
                    out.insert(token);
                }
            }
        }
    }
    out
}

fn collect(chars: &[char], start: usize, end: usize) -> String {
    chars.get(start..end).unwrap_or_default().iter().collect()
}

/// The value without spaces and hyphens, ASCII letters uppercased: the key that makes two
/// writings of one value equal.
fn compact(value: &str) -> String {
    value
        .chars()
        .filter(|c| !matches!(c, ' ' | '-'))
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// A concept from `BLOCKERS` with a hit wholly inside `[from, to)`.
fn blocker(hits: &Hits, from: usize, to: usize) -> Option<&'static str> {
    if from >= to {
        return None;
    }
    BLOCKERS.iter().find_map(|&(concept, rule)| {
        hits.overlapping(concept, from, to)
            .any(|h| h.start as usize >= from && h.end as usize <= to)
            .then_some(rule)
    })
}

/// What a value turned out to be.
struct Accepted {
    value: EntityValue,
    key: String,
    shape: &'static str,
    letters_only: bool,
}

/// The kind-specific rules for an e-ticket number: 13 digits, written whole, as `ddd-dddddddddd`
/// or as `ddd dddddddddd`, with an airline prefix other than `000`.
fn ticket(chars: &[char], c: &mut Candidate) -> Result<Accepted, &'static str> {
    let mut value = collect(chars, c.start, c.end);
    if value.len() == TICKET_PREFIX
        && value.bytes().all(|b| b.is_ascii_digit())
        && let Some((start, end)) = next_digit_group(chars, c.end, c.limit)
        && end - start == TICKET_DIGITS - TICKET_PREFIX
    {
        c.end = end;
        value = collect(chars, c.start, c.end);
    }
    if next_digit_group(chars, c.end, c.limit).is_some() {
        return Err("grouped");
    }
    let digits: String = value.chars().filter(|&ch| ch != ' ' && ch != '-').collect();
    let shape_ok = digits.len() == TICKET_DIGITS
        && digits.bytes().all(|b| b.is_ascii_digit())
        && (value.len() == TICKET_DIGITS
            || (value.len() == TICKET_DIGITS + 1
                && matches!(value.as_bytes().get(TICKET_PREFIX), Some(b' ' | b'-'))));
    if !shape_ok || digits.starts_with("000") {
        return Err("ticket_shape");
    }
    Ok(Accepted {
        key: digits.clone(),
        value: EntityValue::TicketNumber { number: digits },
        shape: "ticket_shape",
        letters_only: false,
    })
}

/// What every rule of one run reads.
struct Ctx<'r, 'p> {
    data: &'r Data,
    p: &'r Prepared<'p>,
    parts: &'r [Part<'r>],
}

/// The rules for order, invoice and booking values.
fn reference(
    ctx: &Ctx<'_, '_>,
    part: &Part<'_>,
    kind: EntityKind,
    c: &Candidate,
    otp: &mut Option<BTreeSet<String>>,
) -> Result<Accepted, &'static str> {
    let data = ctx.data;
    let chars = part.text.norm.as_slice();
    let value = collect(chars, c.start, c.end);
    let digits_only = value.bytes().all(|b| b.is_ascii_digit());
    if digits_only && next_digit_group(chars, c.end, c.limit).is_some() {
        return Err("grouped");
    }
    if !reference_chars(&value) {
        return Err("shape");
    }
    if date_shape(&value) {
        return Err("date");
    }
    if digits_only
        && value.len() <= SHORT_YEAR_CHARS
        && [Concept::Month, Concept::Weekday]
            .iter()
            .any(|&m| part.hits.nearest(m, c.start, c.end, DATE_GAP).is_some())
    {
        return Err("date");
    }
    let has_digit = value.bytes().any(|b| b.is_ascii_digit());
    let length_ok = (data.limits.min_chars..=data.limits.max_chars).contains(&value.len());
    let (shape, scheme) = if kind == EntityKind::BookingRef && pnr_shape(&value) {
        if data.is_stop_word(&value) {
            return Err("stop_word");
        }
        ("pnr_shape", BookingScheme::Pnr)
    } else if !has_digit {
        return Err("shape");
    } else if !length_ok {
        return Err("length");
    } else {
        ("reference_shape", BookingScheme::Generic)
    };
    let key = compact(&value);
    if kind == EntityKind::BookingRef {
        let tokens = otp.get_or_insert_with(|| otp_tokens(data, ctx.p, ctx.parts));
        if tokens.contains(&key) {
            return Err("otp_echo");
        }
    }
    let value = match kind {
        EntityKind::BookingRef => EntityValue::BookingRef {
            reference: value,
            scheme,
        },
        EntityKind::InvoiceRef => EntityValue::InvoiceRef { number: value },
        _ => EntityValue::OrderRef { number: value },
    };
    Ok(Accepted {
        value,
        key,
        shape,
        letters_only: !has_digit,
    })
}

/// A value that passed every rule, with what ranks it.
struct Found {
    kind: EntityKind,
    key: String,
    place: Place,
    start: usize,
    entity: Entity,
}

fn judge(
    ctx: &Ctx<'_, '_>,
    part: &Part<'_>,
    a: &Anchor,
    mut c: Candidate,
    otp: &mut Option<BTreeSet<String>>,
    log: &mut Log,
) -> Option<Found> {
    let (data, p) = (ctx.data, ctx.p);
    let chars = part.text.norm.as_slice();
    let kind = kind_of(a.concept);
    let refuse = |rule: &str, c: &Candidate, log: &mut Log| {
        let shape = skeleton(&collect(chars, c.start, c.end));
        log.push(|| Explanation {
            at: part.location(p, c.start, c.end),
            skeleton: Some(shape),
            ..Explanation::rule(rule)
        });
    };
    let early = if part.in_url(c.start, c.end) {
        Some("in_url")
    } else if c.start.checked_sub(1).is_some_and(|i| at(chars, i) == '+') {
        Some("phone")
    } else if joined(chars, c.start, c.end) {
        Some("boundary")
    } else {
        blocker(part.hits, a.end, c.start).or_else(|| {
            part.hits
                .nearest(Concept::Money, c.start, c.end, MONEY_GAP)
                .map(|_| "amount")
        })
    };
    if let Some(rule) = early {
        refuse(rule, &c, log);
        return None;
    }
    let accepted = if kind == EntityKind::TicketNumber {
        ticket(chars, &mut c)
    } else {
        reference(ctx, part, kind, &c, otp)
    };
    let accepted = match accepted {
        Ok(accepted) => accepted,
        Err(rule) => {
            refuse(rule, &c, log);
            return None;
        }
    };
    if !part.text.is_plain(c.start, c.end) {
        refuse("confusable", &c, log);
        return None;
    }
    let Some(location) = part.location(p, c.start, c.end) else {
        refuse("unlocatable", &c, log);
        return None;
    };
    let (base, place) = match (part.place, c.next_block) {
        (Place::Subject, _) => (data.weights.subject, "subject"),
        (Place::Body, false) => (data.weights.same_block, "same_block"),
        (Place::Body, true) => (data.weights.next_block, "next_block"),
    };
    let mut score = base;
    let mut evidence = vec![a.concept.name().to_string(), place.to_string()];
    evidence.push(accepted.shape.to_string());
    if a.draft {
        score += data.weights.draft_language;
        evidence.push("draft_language".to_string());
    }
    if accepted.letters_only {
        score += data.weights.letters_only;
        evidence.push("letters_only".to_string());
    }
    let score = u16::try_from(score.clamp(0, 999)).unwrap_or(0);
    let entity = Entity {
        value: accepted.value,
        confidence: if i32::from(score) >= data.weights.likely {
            Confidence::Likely
        } else {
            Confidence::Possible
        },
        score,
        grade: None,
        provenance: match part.place {
            Place::Subject => Provenance::Subject,
            Place::Body => Provenance::Text,
        },
        location,
        evidence,
        extractor: ID.to_string(),
    };
    if verify_entities(p.input, std::slice::from_ref(&entity)).is_err() {
        refuse("unverifiable", &c, log);
        return None;
    }
    Some(Found {
        kind,
        key: accepted.key,
        place: part.place,
        start: c.start,
        entity,
    })
}

pub(crate) fn run(data: &Data, p: &Prepared<'_>, log: &mut Log) -> Vec<Entity> {
    let mut parts = vec![
        Part {
            place: Place::Subject,
            text: &p.subject,
            hits: &p.subject_hits,
            urls: Vec::new(),
            forward: None,
        },
        Part {
            place: Place::Body,
            text: &p.body,
            hits: &p.body_hits,
            urls: Vec::new(),
            forward: text_forward(p),
        },
    ];
    let mut budget = MAX_ANCHORS;
    let mut work: Vec<(usize, Anchor)> = Vec::new();
    for (index, part) in parts.iter_mut().enumerate() {
        if OWNERS.iter().any(|&c| part.hits.any(c)) {
            part.urls = mark_urls(&part.text.fold, MAX_URL_CHARS);
        }
        let found = anchors(p, part, &mut budget, log);
        work.extend(found.into_iter().map(|a| (index, a)));
    }

    let ctx = Ctx {
        data,
        p,
        parts: &parts,
    };
    let mut otp: Option<BTreeSet<String>> = None;
    let mut found: Vec<Found> = Vec::new();
    for (index, anchor) in work {
        let Some(part) = parts.get(index) else {
            continue;
        };
        let candidate = match locate(data, p, part, &anchor) {
            Ok(candidate) => candidate,
            Err(rule) => {
                log.push(|| anchor_step(p, part, &anchor, rule));
                continue;
            }
        };
        if let Some(item) = judge(&ctx, part, &anchor, candidate, &mut otp, log) {
            found.push(item);
        }
    }
    choose(data, found, log)
}

/// One entity per kind and value (the best score, then the earliest place), then at most
/// `max_per_kind` per kind, highest score first, in the order of the kinds.
fn choose(data: &Data, mut found: Vec<Found>, log: &mut Log) -> Vec<Entity> {
    found.sort_by(|a, b| {
        a.kind
            .cmp(&b.kind)
            .then(b.entity.score.cmp(&a.entity.score))
            .then(a.place.cmp(&b.place))
            .then(a.start.cmp(&b.start))
    });
    let mut seen: BTreeSet<(EntityKind, String)> = BTreeSet::new();
    let mut per_kind: BTreeMap<EntityKind, usize> = BTreeMap::new();
    let mut entities = Vec::new();
    for item in found {
        let location = item.entity.location;
        if !seen.insert((item.kind, item.key.clone())) {
            log.push(|| Explanation {
                at: Some(location),
                skeleton: Some(skeleton(&item.key)),
                ..Explanation::rule("duplicate")
            });
            continue;
        }
        let count = per_kind.entry(item.kind).or_insert(0);
        if *count >= data.limits.max_per_kind {
            log.push(|| Explanation {
                at: Some(location),
                score: i32::try_from(data.limits.max_per_kind).ok(),
                ..Explanation::rule("kind_capped")
            });
            continue;
        }
        *count += 1;
        log.push(|| Explanation {
            at: Some(location),
            score: Some(i32::from(item.entity.score)),
            skeleton: Some(skeleton(&item.key)),
            ..Explanation::rule("chosen")
        });
        entities.push(item.entity);
    }
    entities
}
