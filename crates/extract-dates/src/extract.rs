use std::cmp::Reverse;
use std::collections::BTreeSet;

use bento_extract::{
    Confidence, DateRole, Entity, EntityValue, Explanation, LocalDateTime, Location, Prepared,
    Provenance, verify_entities,
};
use bento_lexicon::{Concept, Lang};
use bento_text::skeleton;

use crate::ID;
use crate::calendar;
use crate::data::Data;
use crate::grammar::{self, Order, Raw, Time};
use crate::part::{Part, PartKind};

/// Most entities one run returns.
pub(crate) const MAX_ENTITIES: usize = 4;
/// Most dates examined per message.
pub(crate) const MAX_CANDIDATES: usize = 256;
/// How far before a date a role phrase may end, in folded characters.
pub(crate) const ROLE_BEFORE: usize = 24;
/// Score of a date with a role.
pub(crate) const SCORE_ROLE: u16 = 700;
/// Score of a date without a role.
pub(crate) const SCORE_PLAIN: u16 = 400;
const NEGATIVE_GAP: usize = 4;
const MAX_STEPS: usize = 2_048;

/// Role concepts and the role they give, in the order that wins a tie.
const ROLES: [(Concept, DateRole); 2] = [
    (Concept::Validity, DateRole::Expiry),
    (Concept::AmountDue, DateRole::Due),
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

fn step(part: &Part<'_>, rule: &str, a: usize, b: usize) -> Explanation {
    let shape: String = (a..b).map(|i| part.norm(i)).collect();
    Explanation {
        at: part.location(a, b),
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

/// The language writes numeric dates day first only.
pub(crate) fn day_first_only(lang: Lang) -> bool {
    matches!(
        lang,
        Lang::Ru
            | Lang::De
            | Lang::Fr
            | Lang::Es
            | Lang::It
            | Lang::Pt
            | Lang::Pl
            | Lang::Tr
            | Lang::Nl
            | Lang::Uk
    )
}

/// A reference or phone phrase ends right before the date, with only punctuation between.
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

/// The role phrase nearest before the date: ending at most [`ROLE_BEFORE`] characters before
/// it with no digit between, in the block before only across nothing but punctuation.
fn role<'a>(part: &Part<'a>, start: usize) -> Option<(DateRole, usize, &'a str)> {
    let mut best: Option<((usize, usize), DateRole, u32)> = None;
    let low = start.saturating_sub(ROLE_BEFORE + part.prepared.lexicon.max_phrase_chars());
    for (rank, &(concept, role)) in ROLES.iter().enumerate() {
        for hit in part.hits.overlapping(concept, low, start) {
            let (s, e) = (hit.start as usize, hit.end as usize);
            if e > start || start - e > ROLE_BEFORE || part.excluded(s).is_some() {
                continue;
            }
            let between = part.fold_slice(e, start);
            let breaks = between.iter().filter(|&&c| c == '\n').count();
            let cell = breaks == 0 || (breaks == 1 && !between.iter().any(|c| c.is_alphanumeric()));
            if !cell || between.iter().any(char::is_ascii_digit) {
                continue;
            }
            let key = (start - e, rank);
            if best.is_none_or(|(current, _, _)| key < current) {
                best = Some((key, role, hit.phrase));
            }
        }
    }
    let ((distance, _), role, phrase) = best?;
    Some((role, distance, part.prepared.lexicon.phrase(phrase)))
}

fn role_name(role: DateRole) -> &'static str {
    match role {
        DateRole::Departure => "role:departure",
        DateRole::Arrival => "role:arrival",
        DateRole::CheckIn => "role:check_in",
        DateRole::CheckOut => "role:check_out",
        DateRole::Delivery => "role:delivery",
        DateRole::Due => "role:due",
        DateRole::Expiry => "role:expiry",
        DateRole::Event => "role:event",
        DateRole::Unknown => "role:unknown",
    }
}

/// A date, its time and its zone, for keeping one entity per value.
type SeenKey = (u16, u8, u8, Option<(u8, u8)>, Option<String>);

struct Candidate {
    part: usize,
    raw: Raw,
    weekday: bool,
    order: Option<&'static str>,
}

/// Runs the extractor over a prepared message.
pub(crate) fn run(data: &Data, p: &Prepared<'_>, log: &mut Log) -> Vec<Entity> {
    let lang = language_guess(p);
    let parts = [Part::subject(p), Part::body(p, data)];
    let mut budget = MAX_CANDIDATES;
    let mut candidates: Vec<Candidate> = Vec::new();
    'parts: for (index, part) in parts.iter().enumerate() {
        let mut raws = grammar::numeric(part, |rule, a, b| log.push(|| step(part, rule, a, b)));
        raws.extend(grammar::month_names(part, data, |rule, a, b| {
            log.push(|| step(part, rule, a, b));
        }));
        raws.sort_by_key(|r| (r.start, r.end));
        for raw in raws {
            if budget == 0 {
                log.push(|| Explanation {
                    score: i32::try_from(MAX_CANDIDATES).ok(),
                    ..Explanation::rule("candidates_capped")
                });
                break 'parts;
            }
            budget -= 1;
            let (a, b) = (raw.start, raw.end);
            log.push(|| step(part, raw.form.name(), a, b));
            let plain =
                (a..b).all(|j| !part.norm(j).is_ascii_digit() || part.folded.is_plain(j, j + 1));
            if !plain {
                log.push(|| step(part, "confusable", a, b));
                continue;
            }
            if let Some(rule) = (a..b).find_map(|i| part.excluded(i)) {
                log.push(|| step(part, rule, a, b));
                continue;
            }
            if after_negative(part, a) {
                log.push(|| step(part, "negative", a, b));
                continue;
            }
            candidates.push(Candidate {
                part: index,
                raw,
                weekday: false,
                order: None,
            });
        }
    }

    for c in &mut candidates {
        let Some(part) = parts.get(c.part) else {
            continue;
        };
        let weekdays = grammar::weekdays_next_to(part, data, c.raw.start, c.raw.end);
        if weekdays.is_empty() {
            continue;
        }
        let year = c.raw.year;
        let before = c.raw.readings.len();
        c.raw
            .readings
            .retain(|&(_, m, d)| weekdays.contains(&calendar::weekday(year, m, d)));
        c.weekday = !c.raw.readings.is_empty();
        if c.weekday && before > 1 && c.raw.readings.len() == 1 {
            c.order = Some("order:weekday");
        }
        let (a, b) = (c.raw.start, c.raw.end);
        let rule = if c.weekday {
            "weekday_match"
        } else {
            "weekday_mismatch"
        };
        log.push(|| step(part, rule, a, b));
    }
    candidates.retain(|c| !c.raw.readings.is_empty());

    let shown: BTreeSet<Order> = candidates.iter().filter_map(|c| c.raw.shows).collect();
    let message_order = match (shown.first(), shown.len()) {
        (Some(&o), 1) => Some(o),
        _ => None,
    };
    let language_order = lang.filter(|&l| day_first_only(l)).map(|_| Order::DayFirst);
    for c in &mut candidates {
        if c.raw.form.has_two_orders() && c.order.is_none() && c.raw.shows.is_some() {
            c.order = Some("order:shape");
        }
        if c.raw.readings.len() < 2 {
            continue;
        }
        let pick = match (message_order, language_order) {
            (Some(o), _) => Some((o, "order:message")),
            (None, Some(o)) => Some((o, "order:language")),
            (None, None) => None,
        };
        match pick {
            Some((order, source)) => {
                c.raw.readings.retain(|r| r.0 == order);
                c.order = Some(source);
            }
            None => c.raw.readings.clear(),
        }
        if c.raw.readings.is_empty()
            && let Some(part) = parts.get(c.part)
        {
            let (a, b) = (c.raw.start, c.raw.end);
            log.push(|| step(part, "ambiguous_order", a, b));
        }
    }
    candidates.retain(|c| c.raw.readings.len() == 1);

    let times: Vec<Vec<Time>> = parts.iter().map(grammar::times).collect();
    let mut scored: Vec<(u16, (PartKind, usize), Entity)> = Vec::new();
    for c in &candidates {
        let (Some(part), Some(times)) = (parts.get(c.part), times.get(c.part)) else {
            continue;
        };
        let Some(&(_, month, day)) = c.raw.readings.first() else {
            continue;
        };
        let (mut a, mut b) = (c.raw.start, c.raw.end);
        let mut time = None;
        let mut zone = None;
        if let Some((at, iso)) = grammar::time_start_after(part, data, b) {
            let i = times.partition_point(|t| t.start < at);
            if let Some(t) = times.get(i).filter(|t| t.start == at) {
                time = Some(*t);
                b = t.end;
                if let Some((z, end)) = grammar::zone_after(part, data, t.end, iso) {
                    zone = Some(z);
                    b = end;
                }
            }
        }
        if time.is_none()
            && let Some(t) = grammar::time_before(part, times, a)
        {
            time = Some(t);
            a = t.start;
        }
        if (a..b).any(|i| part.excluded(i).is_some()) {
            continue;
        }
        let Some(location) = part.location(a, b) else {
            continue;
        };
        if time.is_some() {
            log.push(|| Explanation {
                at: Some(location),
                ..Explanation::rule("time")
            });
        }
        if zone.is_some() {
            log.push(|| Explanation {
                at: Some(location),
                ..Explanation::rule("zone")
            });
        }
        let found = role(part, c.raw.start);
        if let Some((_, distance, phrase)) = found {
            log.push(|| Explanation {
                at: Some(location),
                score: i32::try_from(distance).ok(),
                keyword: Some(phrase.to_string()),
                ..Explanation::rule("role")
            });
        }
        let (role, confidence, score) = match found {
            Some((role, _, _)) => (role, Confidence::Likely, SCORE_ROLE),
            None => (DateRole::Unknown, Confidence::Possible, SCORE_PLAIN),
        };
        let mut evidence = vec![c.raw.form.name().to_string()];
        if let Some(order) = c.order {
            evidence.push(order.into());
        }
        if c.weekday {
            evidence.push("weekday_match".into());
        }
        if time.is_some() {
            evidence.push("time".into());
        }
        if zone.is_some() {
            evidence.push("zone".into());
        }
        if role != DateRole::Unknown {
            evidence.push(role_name(role).into());
        }
        let entity = Entity {
            value: EntityValue::DateTime {
                value: LocalDateTime {
                    year: c.raw.year,
                    month,
                    day,
                    time: time.map(|t| (t.hour, t.minute)),
                },
                zone,
                role,
            },
            confidence,
            score,
            grade: None,
            provenance: match part.kind {
                PartKind::Subject => Provenance::Subject,
                PartKind::Body => Provenance::Text,
            },
            location,
            evidence,
            extractor: ID.to_string(),
        };
        if verify_entities(p.input, std::slice::from_ref(&entity)).is_ok() {
            scored.push((score, (part.kind, a), entity));
        }
    }
    scored.sort_by_key(|(score, key, _)| (Reverse(*score), *key));
    let mut seen: BTreeSet<SeenKey> = BTreeSet::new();
    let mut out = Vec::new();
    for (score, _, entity) in scored {
        let EntityValue::DateTime { value, zone, .. } = &entity.value else {
            continue;
        };
        let location: Location = entity.location;
        if !seen.insert((value.year, value.month, value.day, value.time, zone.clone())) {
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
