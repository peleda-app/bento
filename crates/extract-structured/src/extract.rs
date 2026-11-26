use std::collections::BTreeSet;

use bento_extract::{
    AmountRole, BookingScheme, Confidence, DateRole, Destination, Entity, EntityValue, Explanation,
    LinkAction, LocalDateTime, Location, MAX_EXTRACTOR_ENTITIES, Prepared, Provenance,
    verify_entities,
};
use bento_input::{
    MAX_IDENTIFIER_CHARS, MessageInput, Money, ReservationKind, StructuredAction, StructuredHint,
    StructuredItem,
};
use bento_text::{fold_str, skeleton};
use unicode_normalization::UnicodeNormalization;

use crate::ID;
use crate::data::Data;

const MAX_STEPS: usize = 1_024;
/// Shortest tracking number taken from structured data.
pub(crate) const MIN_TRACKING_CHARS: usize = 4;
/// The time zone every structured date is reported in.
pub(crate) const ZONE: &str = "UTC";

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

fn at_hint(rule: &str, index: u32) -> Explanation {
    Explanation {
        at: Some(Location::Structured { index }),
        ..Explanation::rule(rule)
    }
}

/// A structured identifier as written, trimmed: 1 to 64 characters holding a letter or digit,
/// no digit of another script (only ASCII and full-width digits), no compatibility character
/// (mathematical, circled or superscript forms) beyond full-width forms and no-break spaces.
pub(crate) fn identifier(raw: &str) -> Option<String> {
    let value = raw.trim();
    let count = value.chars().count();
    if count == 0 || count > MAX_IDENTIFIER_CHARS || !value.chars().any(char::is_alphanumeric) {
        return None;
    }
    let ok = value.chars().all(|c| {
        if c.is_ascii() || ('\u{ff01}'..='\u{ff5e}').contains(&c) {
            return true;
        }
        if matches!(c, '\u{a0}' | '\u{202f}' | '\u{3000}') {
            return true;
        }
        if c.is_numeric() {
            return false;
        }
        let mut nfkc = std::iter::once(c).nfkc();
        nfkc.next() == Some(c) && nfkc.next().is_none()
    });
    ok.then(|| value.to_string())
}

/// Each character in uppercase when that is one character that folds back to the same form;
/// otherwise as written. The result folds to the same text as the input.
pub(crate) fn upper(value: &str) -> String {
    value
        .chars()
        .map(|c| {
            let mut up = c.to_uppercase();
            match (up.next(), up.next()) {
                (Some(u), None) if fold_str(&u.to_string()) == fold_str(&c.to_string()) => u,
                _ => c,
            }
        })
        .collect()
}

/// A tracking number in compact uppercase form: separators (spaces, no-break spaces, hyphens)
/// removed, full-width forms read as ASCII; `None` unless what is left is 4 to 64 ASCII letters
/// and digits.
pub(crate) fn tracking_number(raw: &str) -> Option<String> {
    let mut out = String::new();
    for c in raw.chars() {
        if matches!(
            c,
            ' ' | '\u{a0}' | '\u{202f}' | '-' | '\u{2010}' | '\u{2011}'
        ) {
            continue;
        }
        let c = if ('\u{ff01}'..='\u{ff5e}').contains(&c) {
            char::from_u32(u32::from(c) - 0xfee0)?
        } else {
            c
        };
        if !c.is_ascii_alphanumeric() {
            return None;
        }
        out.push(c.to_ascii_uppercase());
    }
    (MIN_TRACKING_CHARS..=MAX_IDENTIFIER_CHARS)
        .contains(&out.len())
        .then_some(out)
}

/// Unix seconds as a date and time in UTC, by integer civil-from-days arithmetic; the time is
/// left out when it is exactly midnight (a bare date). `None` outside years 1000 to 9999.
pub(crate) fn utc(secs: i64) -> Option<LocalDateTime> {
    let days = secs.div_euclid(86_400);
    let second_of_day = secs.rem_euclid(86_400);
    let z = days.checked_add(719_468)?;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = era
        .checked_mul(400)?
        .checked_add(yoe)?
        .checked_add(i64::from(month <= 2))?;
    if !(1000..=9999).contains(&year) {
        return None;
    }
    let time = (second_of_day != 0).then(|| {
        (
            u8::try_from(second_of_day / 3_600).unwrap_or(0),
            u8::try_from(second_of_day % 3_600 / 60).unwrap_or(0),
        )
    });
    Some(LocalDateTime {
        year: u16::try_from(year).ok()?,
        month: u8::try_from(month).ok()?,
        day: u8::try_from(day).ok()?,
        time,
    })
}

/// The booking scheme of a reservation kind.
pub(crate) fn scheme(kind: ReservationKind) -> BookingScheme {
    match kind {
        ReservationKind::Flight => BookingScheme::Pnr,
        ReservationKind::Lodging => BookingScheme::Hotel,
        ReservationKind::Train => BookingScheme::Rail,
        ReservationKind::RentalCar => BookingScheme::Car,
        ReservationKind::Event => BookingScheme::Event,
        ReservationKind::Bus | ReservationKind::Food | ReservationKind::Taxi => {
            BookingScheme::Generic
        }
    }
}

/// The role of a reservation's start.
pub(crate) fn start_role(kind: ReservationKind) -> DateRole {
    match kind {
        ReservationKind::Flight
        | ReservationKind::Train
        | ReservationKind::Bus
        | ReservationKind::Taxi => DateRole::Departure,
        ReservationKind::Lodging => DateRole::CheckIn,
        ReservationKind::Event | ReservationKind::Food => DateRole::Event,
        ReservationKind::RentalCar => DateRole::Unknown,
    }
}

/// What a `ViewAction` opens, from the message's own non-action items: an order or invoice
/// gives `ViewOrder`, a reservation `ManageBooking`, a parcel `Track`. `None` when the items
/// imply none or several.
fn view_action(input: &MessageInput) -> Option<LinkAction> {
    let implied: BTreeSet<LinkAction> = input
        .structured
        .iter()
        .filter(|h| !h.below_forward)
        .filter_map(|h| match h.item {
            StructuredItem::Order { .. } | StructuredItem::Invoice { .. } => {
                Some(LinkAction::ViewOrder)
            }
            StructuredItem::Reservation { .. } => Some(LinkAction::ManageBooking),
            StructuredItem::Parcel { .. } => Some(LinkAction::Track),
            StructuredItem::Action { .. } | StructuredItem::Pass { .. } => None,
        })
        .collect();
    let mut it = implied.into_iter();
    match (it.next(), it.next()) {
        (Some(action), None) => Some(action),
        _ => None,
    }
}

fn under(host: &str, domain: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|rest| rest.ends_with('.'))
}

/// The confidence, score and evidence every entity of a hint starts with.
struct Standing {
    aligned: bool,
    certain: u16,
    likely: u16,
}

impl Standing {
    fn entity(&self, value: EntityValue, location: Location, extra: &[&str]) -> Entity {
        let certain = self.aligned && extra.is_empty();
        let mut evidence = vec!["structured".to_string()];
        evidence.push(if self.aligned {
            "aligned".to_string()
        } else {
            "unaligned_structured".to_string()
        });
        evidence.extend(extra.iter().map(|e| (*e).to_string()));
        Entity {
            value,
            confidence: if certain {
                Confidence::Certain
            } else {
                Confidence::Likely
            },
            score: if certain { self.certain } else { self.likely },
            grade: None,
            provenance: Provenance::Structured,
            location,
            evidence,
            extractor: ID.to_string(),
        }
    }
}

fn amount(
    money: Option<&Money>,
    role: AmountRole,
    index: u32,
    standing: &Standing,
    log: &mut Log,
    out: &mut Vec<Entity>,
) {
    let Some(money) = money else {
        return;
    };
    if money.minor < 0 {
        log.push(|| at_hint("amount_negative", index));
        return;
    }
    out.push(standing.entity(
        EntityValue::Amount {
            minor: money.minor,
            currency: money.currency.clone(),
            role,
        },
        Location::Structured { index },
        &[],
    ));
}

fn date(
    secs: Option<i64>,
    role: DateRole,
    index: u32,
    standing: &Standing,
    log: &mut Log,
    out: &mut Vec<Entity>,
) {
    let Some(secs) = secs else {
        return;
    };
    let Some(value) = utc(secs) else {
        log.push(|| at_hint("date_range", index));
        return;
    };
    out.push(standing.entity(
        EntityValue::DateTime {
            value,
            zone: Some(ZONE.to_string()),
            role,
        },
        Location::Structured { index },
        &[],
    ));
}

fn reference(
    raw: Option<&str>,
    index: u32,
    standing: &Standing,
    log: &mut Log,
    out: &mut Vec<Entity>,
    make: impl FnOnce(String) -> EntityValue,
) {
    let Some(raw) = raw else {
        return;
    };
    match identifier(raw) {
        Some(value) => out.push(standing.entity(make(value), Location::Structured { index }, &[])),
        None => log.push(|| Explanation {
            skeleton: Some(skeleton(raw)),
            ..at_hint("identifier_refused", index)
        }),
    }
}

fn link_action(
    input: &MessageInput,
    kind: StructuredAction,
    link: u32,
    index: u32,
    standing: &Standing,
    log: &mut Log,
    out: &mut Vec<Entity>,
) {
    let action = match kind {
        StructuredAction::Confirm => LinkAction::Confirm,
        StructuredAction::Track => LinkAction::Track,
        StructuredAction::CheckIn => LinkAction::CheckIn,
        StructuredAction::Save => LinkAction::WalletSave,
        StructuredAction::View => match view_action(input) {
            Some(action) => action,
            None => {
                log.push(|| at_hint("view_unmapped", index));
                return;
            }
        },
        StructuredAction::Rsvp => {
            log.push(|| at_hint("rsvp_unmapped", index));
            return;
        }
    };
    let Some(target) = input.links.get(link as usize) else {
        log.push(|| at_hint("link_unusable", index));
        return;
    };
    let (Some(href), Some(host)) = (target.href.as_deref(), target.host.as_deref()) else {
        log.push(|| at_hint("link_unusable", index));
        return;
    };
    if target.below_forward {
        log.push(|| at_hint("link_forwarded", index));
        return;
    }
    if action.is_security() && target.text_is_alt {
        log.push(|| at_hint("link_image_only", index));
        return;
    }
    if action.is_security() && !target.text.chars().any(char::is_alphanumeric) {
        log.push(|| at_hint("link_unlabelled", index));
        return;
    }
    let mut extra = Vec::new();
    let https = href
        .get(..8)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"));
    if action.is_security() && !https {
        extra.push("insecure_scheme");
    }
    if target.in_footer {
        extra.push("footer_link");
    }
    if !target.warnings.is_clear() {
        extra.push("link_warning");
    }
    if let Some(domain) = input.auth.trust.aligned_domain()
        && !under(host, domain)
    {
        extra.push("foreign_destination");
    }
    out.push(standing.entity(
        EntityValue::Link {
            action,
            link,
            destination: Destination {
                host: target.host.clone(),
                unwrapped_host: None,
                opaque_tracker: false,
                text_host: None,
                warnings: target.warnings,
            },
        },
        Location::Link { link },
        &extra,
    ));
}

fn hint_entities(
    data: &Data,
    input: &MessageInput,
    hint: &StructuredHint,
    index: u32,
    standing: &Standing,
    log: &mut Log,
) -> Vec<Entity> {
    let mut out = Vec::new();
    match &hint.item {
        StructuredItem::Order { number, total, .. } => {
            log.push(|| at_hint("order", index));
            reference(
                number.as_deref(),
                index,
                standing,
                log,
                &mut out,
                |number| EntityValue::OrderRef { number },
            );
            amount(
                total.as_ref(),
                AmountRole::Total,
                index,
                standing,
                log,
                &mut out,
            );
        }
        StructuredItem::Invoice {
            number, total, due, ..
        } => {
            log.push(|| at_hint("invoice", index));
            reference(
                number.as_deref(),
                index,
                standing,
                log,
                &mut out,
                |number| EntityValue::InvoiceRef { number },
            );
            amount(
                total.as_ref(),
                AmountRole::Due,
                index,
                standing,
                log,
                &mut out,
            );
            date(*due, DateRole::Due, index, standing, log, &mut out);
        }
        StructuredItem::Parcel {
            carrier,
            tracking_number,
        } => {
            log.push(|| at_hint("parcel", index));
            let Some(raw) = tracking_number.as_deref() else {
                return out;
            };
            match tracking_number_checked(raw) {
                Some(number) => out.push(standing.entity(
                    EntityValue::Tracking {
                        carrier: data.carrier(carrier.as_deref()),
                        number,
                        track_url: None,
                    },
                    Location::Structured { index },
                    &[],
                )),
                None => log.push(|| Explanation {
                    skeleton: Some(skeleton(raw)),
                    ..at_hint("identifier_refused", index)
                }),
            }
        }
        StructuredItem::Reservation {
            kind,
            reference: booking,
            start,
            ..
        } => {
            log.push(|| at_hint("reservation", index));
            let scheme = scheme(*kind);
            reference(
                booking.as_deref(),
                index,
                standing,
                log,
                &mut out,
                |value| EntityValue::BookingRef {
                    reference: upper(&value),
                    scheme,
                },
            );
            date(*start, start_role(*kind), index, standing, log, &mut out);
        }
        StructuredItem::Action { kind, link } => {
            log.push(|| at_hint("action", index));
            link_action(input, *kind, *link, index, standing, log, &mut out);
        }
        StructuredItem::Pass { .. } => log.push(|| at_hint("pass_ignored", index)),
    }
    out
}

fn tracking_number_checked(raw: &str) -> Option<String> {
    identifier(raw).and_then(|value| tracking_number(&value))
}

fn chosen_step(entity: &Entity) -> Explanation {
    Explanation {
        at: Some(entity.location),
        score: Some(i32::from(entity.score)),
        skeleton: entity.value.identifier().map(skeleton),
        ..Explanation::rule("chosen")
    }
}

pub(crate) fn run(data: &Data, p: &Prepared<'_>, log: &mut Log) -> Vec<Entity> {
    let input = p.input;
    let aligned = input.auth.trust.aligned_domain().is_some();
    let mut entities: Vec<Entity> = Vec::new();
    for (i, hint) in input.structured.iter().enumerate() {
        let Ok(index) = u32::try_from(i) else {
            break;
        };
        if hint.below_forward {
            log.push(|| at_hint("forwarded", index));
            continue;
        }
        let standing = Standing {
            aligned,
            certain: data.scores.certain,
            likely: data.scores.likely,
        };
        for entity in hint_entities(data, input, hint, index, &standing, log) {
            if entities.iter().any(|e| e.value == entity.value) {
                log.push(|| at_hint("duplicate", index));
                continue;
            }
            if verify_entities(input, std::slice::from_ref(&entity)).is_err() {
                log.push(|| at_hint("unverifiable", index));
                continue;
            }
            if entities.len() >= MAX_EXTRACTOR_ENTITIES {
                log.push(|| Explanation {
                    score: i32::try_from(MAX_EXTRACTOR_ENTITIES).ok(),
                    ..Explanation::rule("entities_capped")
                });
                return entities;
            }
            log.push(|| chosen_step(&entity));
            entities.push(entity);
        }
    }
    entities
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_matches_known_instants() {
        let d = |y, m, day, time| LocalDateTime {
            year: y,
            month: m,
            day,
            time,
        };
        assert_eq!(utc(0), Some(d(1970, 1, 1, None)));
        assert_eq!(utc(86_400 * 365 * 30), Some(d(1999, 12, 25, None)));
        assert_eq!(utc(1_805_437_800), Some(d(2027, 3, 19, Some((6, 30)))));
        assert_eq!(utc(1_709_164_800), Some(d(2024, 2, 29, None)));
        assert_eq!(utc(1_709_251_199), Some(d(2024, 2, 29, Some((23, 59)))));
        assert_eq!(utc(951_782_400), Some(d(2000, 2, 29, None)));
        assert_eq!(utc(4_102_444_800), Some(d(2100, 1, 1, None)));
        assert_eq!(utc(4_107_542_399), Some(d(2100, 2, 28, Some((23, 59)))));
        assert_eq!(utc(4_107_542_400), Some(d(2100, 3, 1, None)));
        assert_eq!(utc(-1), Some(d(1969, 12, 31, Some((23, 59)))));
        assert_eq!(utc(-86_400 * 365), Some(d(1969, 1, 1, None)));
        assert_eq!(utc(253_402_300_799), Some(d(9999, 12, 31, Some((23, 59)))));
        assert_eq!(utc(253_402_300_800), None);
        assert_eq!(utc(-30_610_224_001), None);
        assert_eq!(utc(-30_610_224_000), Some(d(1000, 1, 1, None)));
        assert_eq!(utc(i64::MAX), None);
        assert_eq!(utc(i64::MIN), None);
    }

    #[test]
    fn utc_agrees_with_day_counting() {
        let mut days: i64 = 0;
        for year in 1970..2101u16 {
            let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
            let lengths = [
                31,
                if leap { 29 } else { 28 },
                31,
                30,
                31,
                30,
                31,
                31,
                30,
                31,
                30,
                31,
            ];
            for (m, len) in lengths.into_iter().enumerate() {
                for day in 1..=len {
                    let got = utc(days * 86_400 + 3_660).unwrap();
                    assert_eq!(
                        (got.year, got.month, got.day, got.time),
                        (year, m as u8 + 1, day, Some((1, 1)))
                    );
                    days += 1;
                }
            }
        }
    }

    #[test]
    fn identifiers_refuse_lookalikes_and_keep_scripts() {
        assert_eq!(identifier("  A-1042 ").as_deref(), Some("A-1042"));
        assert_eq!(identifier("ЗАК-1042").as_deref(), Some("ЗАК-1042"));
        assert_eq!(identifier("１０４２").as_deref(), Some("１０４２"));
        assert_eq!(identifier("10\u{a0}42").as_deref(), Some("10\u{a0}42"));
        assert_eq!(identifier("𝟏𝟎𝟒𝟐"), None);
        assert_eq!(identifier("١٠٤٢"), None);
        assert_eq!(identifier("10４2").as_deref(), Some("10４2"));
        assert_eq!(identifier("①②"), None);
        assert_eq!(identifier("№1042"), None);
        assert_eq!(identifier("---"), None);
        assert_eq!(identifier(""), None);
        assert_eq!(identifier(&"7".repeat(65)), None);
        assert!(identifier(&"7".repeat(64)).is_some());
    }

    #[test]
    fn tracking_numbers_are_compact_uppercase() {
        assert_eq!(
            tracking_number("1z 999-aa1 0123").as_deref(),
            Some("1Z999AA10123")
        );
        assert_eq!(tracking_number("ＲＡ１２３").as_deref(), Some("RA123"));
        assert_eq!(tracking_number("RA1"), None);
        assert_eq!(tracking_number("RA/123456"), None);
        assert_eq!(tracking_number("ЖА123456"), None);
        assert_eq!(tracking_number(&"9".repeat(65)), None);
    }

    #[test]
    fn upper_keeps_the_folded_form() {
        assert_eq!(upper("qx7t2b"), "QX7T2B");
        assert_eq!(upper("бронь-7"), "БРОНЬ-7");
        assert_eq!(upper("straße"), "STRAßE");
        for s in ["ıi", "ǅ", "ﬁx", "ŉ"] {
            assert_eq!(fold_str(&upper(s)), fold_str(s), "{s}");
        }
    }

    #[test]
    fn schemes_and_roles_cover_every_kind() {
        use ReservationKind::*;
        let all = [Flight, Lodging, Train, Bus, RentalCar, Event, Food, Taxi];
        let schemes: Vec<_> = all.iter().map(|k| scheme(*k)).collect();
        assert_eq!(
            schemes,
            [
                BookingScheme::Pnr,
                BookingScheme::Hotel,
                BookingScheme::Rail,
                BookingScheme::Generic,
                BookingScheme::Car,
                BookingScheme::Event,
                BookingScheme::Generic,
                BookingScheme::Generic,
            ]
        );
        assert_eq!(start_role(Lodging), DateRole::CheckIn);
        assert_eq!(start_role(Flight), DateRole::Departure);
        assert_eq!(start_role(RentalCar), DateRole::Unknown);
    }

    #[test]
    fn under_needs_a_label_boundary() {
        assert!(under("example.com", "example.com"));
        assert!(under("mail.example.com", "example.com"));
        assert!(!under("badexample.com", "example.com"));
        assert!(!under("example.com.evil.example", "example.com"));
    }
}
