use bento_extract::{DateRole, EntityValue, Location};
use bento_input::{
    BlockRole, CalendarMethod, EventStatus, HeaderSignal, MessageInput, ReservationFact,
    ReservationKind, ReservationStatus, SpamBucket, StructuredItem, Trust, When, verify,
};
use bento_lexicon::Lexicon;
use bento_run::{Analysis, Outcome, verify_analysis_with_brands};
use bento_taxonomy::Taxonomy;

use crate::data::{Data, contains, starts_with, words};
use crate::text::{Label, Labelled, labelled_lines, parse_zone, range_end, zone_token};
use crate::time::{between, from_when, is_iana_shaped, latest_start, local};
use crate::{
    Change, ClockTime, Confidence, Context, EventKind, EventProposal, EventTime, MAX_ALL_DAY_DAYS,
    MAX_LINES, MAX_MESSAGE_ID_BYTES, MAX_PLACE_CHARS, MAX_PROPOSALS, MAX_STAY_NIGHTS,
    MAX_TIMED_SECS, MAX_TITLE_CHARS, Planner, Source, Warning, Withheld, Zone,
};

struct Gate<'a> {
    aligned: &'a str,
    bulk: bool,
    class: &'a str,
}

fn gate<'a>(
    planner: &Planner,
    context: &Context,
    input: &'a MessageInput,
    analysis: &'a Analysis,
) -> Result<Gate<'a>, Withheld> {
    let id_ok = !context.message.is_empty()
        && context.message.len() <= MAX_MESSAGE_ID_BYTES
        && context.message.bytes().all(|b| (0x21..=0x7e).contains(&b));
    if !id_ok {
        return Err(Withheld::Context);
    }
    verify(input).map_err(|_| Withheld::Input)?;
    if matches!(analysis.outcome, Outcome::Refused { .. }) {
        return Err(Withheld::Analysis);
    }
    let taxonomy = Taxonomy::embedded().map_err(|_| Withheld::Analysis)?;
    let lexicon = Lexicon::embedded().map_err(|_| Withheld::Analysis)?;
    verify_analysis_with_brands(input, analysis, taxonomy, lexicon, &planner.brands)
        .map_err(|_| Withheld::Analysis)?;
    let Trust::Aligned { domain } = &input.auth.trust else {
        return Err(Withheld::Untrusted);
    };
    if input
        .sender
        .registrable_domain
        .as_deref()
        .is_some_and(|r| r != domain)
        || input.sender.address.is_none()
    {
        return Err(Withheld::Untrusted);
    }
    if input.auth.spam == SpamBucket::Suspicious {
        return Err(Withheld::Spam);
    }
    if planner.brands.check(input).impersonation {
        return Err(Withheld::Impersonation);
    }
    let class = analysis.primary.class.as_str();
    let family = analysis.primary.class.family();
    let bulk = matches!(family, "marketing" | "social" | "community")
        || input.header.contains(HeaderSignal::ListId)
        || input.header.contains(HeaderSignal::PrecedenceBulk);
    Ok(Gate {
        aligned: domain,
        bulk,
        class,
    })
}

pub(crate) fn run(
    planner: &Planner,
    context: &Context,
    input: &MessageInput,
    analysis: &Analysis,
) -> Result<Vec<EventProposal>, Withheld> {
    let gate = gate(planner, context, input, analysis)?;
    let mut out: Vec<Draft> = Vec::new();
    if let Some(d) = invitation(planner, &gate, input) {
        out.push(d);
    }
    out.extend(reservations(&gate, input));
    let structured = input.invitation.is_some()
        || !input.reservations.is_empty()
        || input
            .structured
            .iter()
            .any(|h| matches!(h.item, StructuredItem::Reservation { .. }));
    if out.is_empty() && !structured {
        out.extend(text(&planner.data, &gate, input, analysis));
    }
    let confirmation = analysis.entities.iter().find_map(|e| match &e.value {
        EntityValue::BookingRef { reference, .. } => Some(reference.clone()),
        _ => None,
    });
    let mut proposals: Vec<EventProposal> = out
        .into_iter()
        .map(|d| d.finish(context, &confirmation))
        .collect();
    proposals.sort_by(|a, b| {
        a.source
            .cmp(&b.source)
            .then_with(|| sort_key(&a.start).cmp(&sort_key(&b.start)))
    });
    let mut seen: Vec<(EventKind, (i64, u8))> = Vec::new();
    proposals.retain(|p| {
        let k = (p.kind, sort_key(&p.start));
        if seen.contains(&k) {
            false
        } else {
            seen.push(k);
            true
        }
    });
    proposals.truncate(MAX_PROPOSALS);
    Ok(proposals)
}

fn sort_key(t: &EventTime) -> (i64, u8) {
    (
        t.utc.unwrap_or_else(|| crate::time::naive(t.date, t.time)),
        t.time.map_or(0, |_| 1),
    )
}

struct Draft {
    kind: EventKind,
    change: Change,
    title: String,
    start: EventTime,
    end: Option<EventTime>,
    place: Option<String>,
    destination: Option<String>,
    confirmation: Option<String>,
    provider: Option<String>,
    uid: Option<String>,
    sequence: Option<u32>,
    organizer: Option<String>,
    source: Source,
    base: Confidence,
    evidence: Vec<&'static str>,
    warnings: Vec<Warning>,
}

const LOWERING: [Warning; 7] = [
    Warning::OrganizerNotSender,
    Warning::Forwarded,
    Warning::Bulk,
    Warning::ZoneAbbreviation,
    Warning::EndBeforeStart,
    Warning::LongDuration,
    Warning::InPast,
];

impl Draft {
    fn new(kind: EventKind, source: Source, start: EventTime, base: Confidence) -> Self {
        Self {
            kind,
            change: Change::Add,
            title: String::new(),
            start,
            end: None,
            place: None,
            destination: None,
            confirmation: None,
            provider: None,
            uid: None,
            sequence: None,
            organizer: None,
            source,
            base,
            evidence: Vec::new(),
            warnings: Vec::new(),
        }
    }

    fn warn(&mut self, w: Warning) {
        if !self.warnings.contains(&w) {
            self.warnings.push(w);
        }
    }

    fn zone_warnings(&mut self) {
        let zones: Vec<Zone> = std::iter::once(self.start.zone.clone())
            .chain(self.end.as_ref().map(|e| e.zone.clone()))
            .collect();
        for z in zones {
            match z {
                Zone::Floating => self.warn(Warning::FloatingTime),
                Zone::Abbreviation { .. } => self.warn(Warning::ZoneAbbreviation),
                Zone::Named { id } if !is_iana_shaped(&id) => self.warn(Warning::ZoneNotIana),
                _ => {}
            }
        }
    }

    fn set_end(&mut self, end: Option<EventTime>) {
        let Some(end) = end else {
            return;
        };
        let all_day = self.start.time.is_none() && end.time.is_none();
        match between(&self.start, &end) {
            None => {
                self.warn(Warning::MixedZones);
                self.end = Some(end);
            }
            Some(d) if d < 0 || (d == 0 && !all_day) => self.warn(Warning::EndBeforeStart),
            Some(d) => {
                let long = if self.kind == EventKind::Lodging {
                    d / 86_400 > MAX_STAY_NIGHTS
                } else if all_day {
                    d / 86_400 > MAX_ALL_DAY_DAYS
                } else {
                    d > MAX_TIMED_SECS
                };
                if long {
                    self.warn(Warning::LongDuration);
                }
                self.end = Some(end);
            }
        }
    }

    fn finish(mut self, context: &Context, confirmation: &Option<String>) -> EventProposal {
        self.zone_warnings();
        if let Some(received) = context.received
            && latest_start(&self.start).saturating_add(86_400) < received
        {
            self.warn(Warning::InPast);
        }
        if self.confirmation.is_none() && self.source != Source::Invitation {
            self.confirmation.clone_from(confirmation);
            if self.confirmation.is_some() {
                self.evidence.push("booking_ref");
            }
        }
        self.warnings.sort();
        let confidence = if self.warnings.iter().any(|w| LOWERING.contains(w)) {
            Confidence::Possible
        } else if !self.warnings.is_empty() || self.source == Source::Text {
            self.base.min(Confidence::Likely)
        } else {
            self.base
        };
        let key = key(&self);
        let mut evidence: Vec<String> = Vec::new();
        for e in self.evidence {
            if !evidence.iter().any(|x| x == e) {
                evidence.push(e.to_string());
            }
        }
        EventProposal {
            kind: self.kind,
            change: self.change,
            title: cap(&self.title, MAX_TITLE_CHARS),
            start: self.start,
            end: self.end,
            place: self.place.map(|p| cap(&p, MAX_PLACE_CHARS)),
            destination: self.destination.map(|p| cap(&p, MAX_PLACE_CHARS)),
            confirmation: self.confirmation,
            provider: self.provider,
            uid: self.uid,
            sequence: self.sequence,
            organizer: self.organizer,
            source: self.source,
            message: context.message.clone(),
            confidence,
            evidence,
            warnings: self.warnings,
            key,
        }
    }
}

fn key(d: &Draft) -> String {
    let mut h = blake3::Hasher::new();
    match &d.uid {
        Some(uid) => {
            h.update(b"uid\n");
            h.update(uid.as_bytes());
        }
        None => {
            h.update(format!("{:?}\n", d.kind).as_bytes());
            h.update(d.confirmation.as_deref().unwrap_or_default().as_bytes());
            h.update(b"\n");
            let (s, t) = sort_key(&d.start);
            h.update(format!("{s}:{t}").as_bytes());
        }
    }
    h.finalize()
        .to_hex()
        .as_str()
        .get(..16)
        .unwrap_or_default()
        .to_string()
}

fn cap(s: &str, max: usize) -> String {
    let t: String = s.trim().chars().take(max).collect();
    t.trim_end().to_string()
}

fn title_or_subject(data: &Data, title: Option<&str>, subject: &str) -> String {
    if let Some(t) = title.map(str::trim).filter(|t| !t.is_empty()) {
        return t.to_string();
    }
    let t = strip_prefixes(data, subject);
    if t.is_empty() {
        subject.trim().to_string()
    } else {
        t
    }
}

fn strip_prefixes(data: &Data, subject: &str) -> String {
    let mut rest = subject.trim();
    for _ in 0..8 {
        let Some((head, tail)) = rest.split_once([':', '：']) else {
            break;
        };
        let w = words(head);
        if w.is_empty()
            || !data
                .prefixes
                .iter()
                .any(|p| p.len() == w.len() && starts_with(&w, 0, p))
        {
            break;
        }
        rest = tail.trim_start();
    }
    rest.trim().to_string()
}

fn under(host: &str, domain: &str) -> bool {
    host == domain || host.strip_suffix(domain).is_some_and(|h| h.ends_with('.'))
}

fn invitation(planner: &Planner, gate: &Gate, input: &MessageInput) -> Option<Draft> {
    let inv = input.invitation.as_ref()?;
    let cancel = match inv.method {
        CalendarMethod::Request | CalendarMethod::Publish | CalendarMethod::Add => {
            inv.status == Some(EventStatus::Cancelled)
        }
        CalendarMethod::Cancel => true,
        _ => return None,
    };
    let start = from_when(inv.start?, inv.time_zone.as_deref());
    let mut d = Draft::new(
        EventKind::Meeting,
        Source::Invitation,
        start,
        Confidence::Certain,
    );
    d.evidence.push("invitation");
    if let Some(o) = &inv.organizer {
        let host = o
            .address
            .rsplit_once('@')
            .map(|(_, h)| h.to_ascii_lowercase())
            .unwrap_or_default();
        if planner.brands.lookalike(&host) {
            return None;
        }
        if under(&host, gate.aligned) {
            d.evidence.push("organizer_aligned");
        } else {
            d.warn(Warning::OrganizerNotSender);
        }
        d.organizer = Some(o.address.clone());
    } else {
        d.base = Confidence::Likely;
    }
    let end_zone = inv.end_time_zone.as_deref().or(inv.time_zone.as_deref());
    d.set_end(inv.end.map(|e| from_when(e, end_zone)));
    d.change = if cancel {
        Change::Cancel
    } else if inv.sequence.is_some_and(|s| s > 0) {
        Change::Update
    } else {
        Change::Add
    };
    if inv.status == Some(EventStatus::Tentative) {
        d.warn(Warning::Tentative);
    }
    if inv.below_forward {
        d.warn(Warning::Forwarded);
    }
    if gate.bulk {
        d.warn(Warning::Bulk);
    }
    d.title = title_or_subject(&planner.data, inv.summary.as_deref(), &input.subject);
    d.place.clone_from(&inv.location);
    d.uid.clone_from(&inv.uid);
    d.sequence = inv.sequence;
    Some(d)
}

fn kind_of(k: ReservationKind) -> EventKind {
    match k {
        ReservationKind::Flight => EventKind::Flight,
        ReservationKind::Lodging => EventKind::Lodging,
        ReservationKind::Train => EventKind::Train,
        ReservationKind::Bus => EventKind::Bus,
        ReservationKind::RentalCar => EventKind::RentalCar,
        ReservationKind::Event => EventKind::Event,
        ReservationKind::Food => EventKind::Restaurant,
        ReservationKind::Taxi => EventKind::Taxi,
    }
}

fn reservation(gate: &Gate, input: &MessageInput, r: &ReservationFact) -> Option<Draft> {
    let start = from_when(r.start?, r.time_zone.as_deref());
    let mut d = Draft::new(
        kind_of(r.kind),
        Source::Reservation,
        start,
        Confidence::Certain,
    );
    d.evidence.push("reservation");
    let end_zone = r.end_time_zone.as_deref().or(r.time_zone.as_deref());
    d.set_end(r.end.map(|e| from_when(e, end_zone)));
    match r.status {
        Some(ReservationStatus::Cancelled) => d.change = Change::Cancel,
        Some(ReservationStatus::Pending | ReservationStatus::Hold) => d.warn(Warning::Tentative),
        _ => {}
    }
    if r.below_forward {
        d.warn(Warning::Forwarded);
    }
    if gate.bulk {
        d.warn(Warning::Bulk);
    }
    d.title = r
        .name
        .clone()
        .or_else(|| r.provider.clone())
        .unwrap_or_else(|| input.subject.trim().to_string());
    if d.title.is_empty() {
        return None;
    }
    if matches!(
        d.kind,
        EventKind::Flight | EventKind::Train | EventKind::Bus | EventKind::Taxi
    ) {
        d.place.clone_from(&r.from);
        d.destination.clone_from(&r.to);
    } else {
        d.place = r.from.clone().or_else(|| r.to.clone());
    }
    d.confirmation.clone_from(&r.reference);
    d.provider.clone_from(&r.provider);
    Some(d)
}

fn reservations(gate: &Gate, input: &MessageInput) -> Vec<Draft> {
    if !input.reservations.is_empty() {
        return input
            .reservations
            .iter()
            .filter_map(|r| reservation(gate, input, r))
            .collect();
    }
    input
        .structured
        .iter()
        .filter_map(|h| match &h.item {
            StructuredItem::Reservation {
                kind,
                reference,
                provider,
                start: Some(start),
            } => {
                let fact = ReservationFact {
                    kind: *kind,
                    status: None,
                    reference: reference.clone(),
                    name: None,
                    provider: provider.clone(),
                    start: Some(When::Instant(*start)),
                    end: None,
                    time_zone: None,
                    end_time_zone: None,
                    from: None,
                    to: None,
                    below_forward: h.below_forward,
                };
                reservation(gate, input, &fact).map(|mut d| {
                    d.evidence.push("structured");
                    d
                })
            }
            _ => None,
        })
        .collect()
}

fn text_kind(class: &str) -> Option<EventKind> {
    Some(match class {
        "travel.flight" => EventKind::Flight,
        "travel.lodging" => EventKind::Lodging,
        "travel.rail" => EventKind::Train,
        "travel.bus" => EventKind::Bus,
        "travel.car" => EventKind::RentalCar,
        "travel.ride" => EventKind::Taxi,
        "events.ticket" | "events.reservation" => EventKind::Event,
        "events.invitation" | "person.direct" | "person.group" => EventKind::Meeting,
        "health.appointment" => EventKind::Appointment,
        "unknown" => EventKind::Meeting,
        _ => return None,
    })
}

struct Dated {
    block: Option<u32>,
    start: usize,
    end: usize,
    date: bento_input::CalendarDate,
    time: Option<ClockTime>,
    zone: Option<String>,
}

fn eligible(input: &MessageInput, block: u32) -> bool {
    input
        .blocks
        .get(block as usize)
        .is_some_and(|b| !b.in_footer && !b.below_forward && b.role != BlockRole::Quote)
}

fn text(data: &Data, gate: &Gate, input: &MessageInput, analysis: &Analysis) -> Vec<Draft> {
    let Some(kind) = text_kind(gate.class) else {
        return Vec::new();
    };
    let person = gate.class.starts_with("person.");
    let mut budget = MAX_LINES;
    let mut labelled: Vec<(u32, Labelled)> = Vec::new();
    for (i, b) in input.blocks.iter().enumerate() {
        let Ok(i) = u32::try_from(i) else {
            break;
        };
        if !eligible(input, i) {
            continue;
        }
        labelled.extend(
            labelled_lines(data, &b.text, &mut budget)
                .into_iter()
                .map(|l| (i, l)),
        );
        if budget == 0 {
            break;
        }
    }
    let dates: Vec<Dated> = analysis
        .entities
        .iter()
        .filter_map(|e| {
            let EntityValue::DateTime { value, zone, role } = &e.value else {
                return None;
            };
            if matches!(role, DateRole::Expiry | DateRole::Due | DateRole::Delivery) {
                return None;
            }
            let date = bento_input::CalendarDate {
                year: value.year,
                month: value.month,
                day: value.day,
            };
            if !date.is_valid() {
                return None;
            }
            let time = value.time.map(|(hour, minute)| ClockTime { hour, minute });
            let (block, start, end) = match e.location {
                Location::Block { block, start, end } if eligible(input, block) => {
                    (Some(block), start as usize, end as usize)
                }
                Location::Subject { start, end } => (None, start as usize, end as usize),
                _ => return None,
            };
            Some(Dated {
                block,
                start,
                end,
                date,
                time,
                zone: zone.clone(),
            })
        })
        .collect();
    let when = labelled.iter().find(|(_, l)| l.label == Label::When);
    let unknown = gate.class == "unknown";
    if unknown && (when.is_none() || !labelled.iter().any(|(_, l)| l.label != Label::When)) {
        return Vec::new();
    }
    let mut evidence: Vec<&'static str> = vec!["text_class"];
    let chosen = if let Some((block, line)) = when {
        evidence.push("text_label_when");
        dates
            .iter()
            .find(|d| d.block == Some(*block) && d.start >= line.start && d.start < line.end)
    } else if person {
        dates
            .iter()
            .find(|d| {
                d.time.is_some()
                    && d.block.is_some_and(|b| {
                        input.blocks.get(b as usize).is_some_and(|blk| {
                            let w = words(&blk.text);
                            data.invite.iter().any(|p| contains(&w, p))
                        })
                    })
            })
            .inspect(|_| evidence.push("text_cue"))
    } else {
        dates
            .iter()
            .find(|d| d.time.is_some() || kind == EventKind::Lodging)
    };
    let Some(dated) = chosen else {
        return Vec::new();
    };
    if dated.time.is_none() && kind != EventKind::Lodging {
        return Vec::new();
    }
    let mut zone_text = dated.zone.clone();
    let mut end_clock = None;
    if let (Some(b), Some(_)) = (dated.block, dated.time) {
        let rest: String = input
            .blocks
            .get(b as usize)
            .map(|blk| {
                blk.text
                    .chars()
                    .skip(dated.end)
                    .take_while(|c| *c != '\n')
                    .take(64)
                    .collect()
            })
            .unwrap_or_default();
        if zone_text.is_some()
            && rest.starts_with(['+', '-', '\u{2212}', ':'])
            && rest.chars().nth(1).is_some_and(|c| c.is_ascii_digit())
        {
            return Vec::new();
        }
        if let Some((end, z)) = range_end(&rest) {
            end_clock = Some(end);
            evidence.push("range_end");
            if zone_text.is_none() {
                zone_text = z;
            }
        } else if zone_text.is_none() {
            zone_text = zone_token(&rest);
        }
    }
    let zone = match zone_text.as_deref() {
        Some(z) => match parse_zone(z) {
            Some(zone) => zone,
            None => return Vec::new(),
        },
        None => Zone::Floating,
    };
    let start = local(dated.date, dated.time, zone.clone());
    let base = if when.is_some() && !unknown {
        Confidence::Likely
    } else {
        Confidence::Possible
    };
    let mut d = Draft::new(kind, Source::Text, start, base);
    d.evidence = evidence;
    if let Some(end) = end_clock {
        let mut date = dated.date;
        if dated.time.is_some_and(|s| end < s)
            && let Some(next) = bento_input::CalendarDate::from_unix_days(date.unix_days() + 1)
        {
            date = next;
        }
        d.set_end(Some(local(date, Some(end), zone)));
    }
    let title = labelled
        .iter()
        .find(|(_, l)| l.label == Label::Title)
        .map(|(_, l)| l.value.as_str());
    if title.is_some() {
        d.evidence.push("text_label_title");
    }
    d.title = title_or_subject(data, title, &input.subject);
    if d.title.is_empty() {
        return Vec::new();
    }
    if let Some((_, l)) = labelled.iter().find(|(_, l)| l.label == Label::Place) {
        d.evidence.push("text_label_where");
        d.place = Some(l.value.clone());
    }
    if gate.bulk {
        d.warn(Warning::Bulk);
    }
    vec![d]
}
