use bento_input::{MAX_IDENTIFIER_CHARS, MAX_URL_BYTES, MessageInput, StructuredItem};
use bento_text::fold_str;

use crate::{Entity, EntityValue, Location};

/// Most entities one extractor may return.
pub const MAX_EXTRACTOR_ENTITIES: usize = 16;
/// Most entities in one message's result.
pub const MAX_MESSAGE_ENTITIES: usize = 32;
/// Most evidence names on one entity.
pub const MAX_EVIDENCE: usize = 16;

/// Why a list of entities was refused. Names the rule only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("entity rejected: {0}")]
pub struct EntityError(pub &'static str);

/// Checks that every entity could have come from `input`.
///
/// Passing means: at most [`MAX_MESSAGE_ENTITIES`] entities; every location points into the
/// input; every identifier (code, number, reference) equals the folded text at its location with
/// spaces and hyphens removed, or the machine-readable or structured field it points at; every
/// link entity points at a link with a target and repeats its host; every unsubscribe target is
/// one of the input's; codes are ASCII letters and digits; scores, names, URLs, currencies and
/// dates are well-formed. Grades are not checked here (the runner recomputes them). Pure, linear,
/// never panics.
pub fn verify_entities(input: &MessageInput, entities: &[Entity]) -> Result<(), EntityError> {
    if entities.len() > MAX_MESSAGE_ENTITIES {
        return Err(EntityError("too_many"));
    }
    for entity in entities {
        if entity.score > 1000 {
            return Err(EntityError("score"));
        }
        if !name_ok(&entity.extractor, 32) {
            return Err(EntityError("extractor"));
        }
        if entity.evidence.len() > MAX_EVIDENCE || !entity.evidence.iter().all(|e| name_ok(e, 48)) {
            return Err(EntityError("evidence"));
        }
        location_ok(input, entity.location)?;
        value_ok(input, entity)?;
        if let Some(id) = entity.value.identifier() {
            identifier_ok(input, entity.location, id)?;
        }
    }
    Ok(())
}

fn name_ok(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b':' | b'.')
        })
}

fn location_ok(input: &MessageInput, location: Location) -> Result<(), EntityError> {
    let ok = match location {
        Location::Subject { start, end } => {
            start < end && end as usize <= input.subject.chars().count()
        }
        Location::Block { block, start, end } => input
            .blocks
            .get(block as usize)
            .is_some_and(|b| start < end && end as usize <= b.text.chars().count()),
        Location::Link { link } => (link as usize) < input.links.len(),
        Location::MachineCode { index } => (index as usize) < input.machine_codes.len(),
        Location::Structured { index } => (index as usize) < input.structured.len(),
        Location::ListHeader => true,
    };
    if ok {
        Ok(())
    } else {
        Err(EntityError("location"))
    }
}

fn compact(s: &str) -> String {
    fold_str(s)
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '\u{2010}' | '\u{2011}'))
        .collect()
}

fn slice(text: &str, start: u32, end: u32) -> String {
    text.chars()
        .skip(start as usize)
        .take((end - start) as usize)
        .collect()
}

fn identifier_ok(input: &MessageInput, location: Location, id: &str) -> Result<(), EntityError> {
    if id.is_empty() || id.chars().count() > MAX_IDENTIFIER_CHARS {
        return Err(EntityError("identifier_length"));
    }
    let want = compact(id);
    let found = match location {
        Location::Subject { start, end } => compact(&slice(&input.subject, start, end)),
        Location::Block { block, start, end } => {
            let text = input
                .blocks
                .get(block as usize)
                .map_or("", |b| b.text.as_str());
            compact(&slice(text, start, end))
        }
        Location::MachineCode { index } => input
            .machine_codes
            .get(index as usize)
            .map(|m| compact(&m.code))
            .unwrap_or_default(),
        Location::Structured { index } => {
            let field = input
                .structured
                .get(index as usize)
                .and_then(|h| match &h.item {
                    StructuredItem::Order { number, .. }
                    | StructuredItem::Invoice { number, .. } => number.clone(),
                    StructuredItem::Parcel {
                        tracking_number, ..
                    } => tracking_number.clone(),
                    StructuredItem::Reservation { reference, .. } => reference.clone(),
                    _ => None,
                });
            field.map(|f| compact(&f)).unwrap_or_default()
        }
        Location::Link { .. } | Location::ListHeader => {
            return Err(EntityError("identifier_location"));
        }
    };
    if found == want {
        Ok(())
    } else {
        Err(EntityError("identifier_mismatch"))
    }
}

fn value_ok(input: &MessageInput, entity: &Entity) -> Result<(), EntityError> {
    match &entity.value {
        EntityValue::OneTimeCode { code, origin, .. } => {
            if !code.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return Err(EntityError("code_charset"));
            }
            if origin
                .as_deref()
                .is_some_and(|o| !bento_input::is_valid_domain(o))
            {
                return Err(EntityError("code_origin"));
            }
        }
        EntityValue::Link {
            link, destination, ..
        } => {
            let Some(l) = input.links.get(*link as usize) else {
                return Err(EntityError("link_index"));
            };
            if entity.location != (Location::Link { link: *link }) || l.href.is_none() {
                return Err(EntityError("link_location"));
            }
            if destination.host != l.host || destination.warnings != l.warnings {
                return Err(EntityError("link_destination"));
            }
        }
        EntityValue::Unsubscribe {
            targets,
            footer_link,
            ..
        } => {
            if !targets.iter().all(|t| input.list.unsubscribe.contains(t)) {
                return Err(EntityError("unsubscribe_target"));
            }
            if let Some(i) = footer_link
                && input
                    .links
                    .get(*i as usize)
                    .is_none_or(|l| l.href.is_none())
            {
                return Err(EntityError("unsubscribe_link"));
            }
        }
        EntityValue::Tracking {
            carrier, track_url, ..
        } => {
            if !name_ok(carrier, 32) {
                return Err(EntityError("carrier"));
            }
            if track_url.as_deref().is_some_and(|u| {
                !u.starts_with("https://")
                    || u.len() > MAX_URL_BYTES
                    || !u.bytes().all(|b| (0x21..=0x7e).contains(&b))
            }) {
                return Err(EntityError("track_url"));
            }
        }
        EntityValue::Amount { currency, .. } => {
            if !(currency.len() == 3 && currency.bytes().all(|b| b.is_ascii_uppercase())) {
                return Err(EntityError("currency"));
            }
        }
        EntityValue::DateTime { value, zone, .. } => {
            let time_ok = value.time.is_none_or(|(h, m)| h < 24 && m < 60);
            if !(1..=12).contains(&value.month) || !(1..=31).contains(&value.day) || !time_ok {
                return Err(EntityError("date"));
            }
            if zone
                .as_deref()
                .is_some_and(|z| z.is_empty() || z.len() > 16 || !z.is_ascii())
            {
                return Err(EntityError("zone"));
            }
        }
        EntityValue::OrderRef { .. }
        | EntityValue::BookingRef { .. }
        | EntityValue::TicketNumber { .. }
        | EntityValue::InvoiceRef { .. } => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;
    use bento_input::{Link, TextBlock};

    fn input() -> MessageInput {
        MessageInput {
            subject: "Code ４８２ ９１３".into(),
            blocks: vec![TextBlock {
                text: "Your code is 482-913.".into(),
                ..Default::default()
            }],
            links: vec![Link {
                href: Some("https://a.example.com/x".into()),
                host: Some("a.example.com".into()),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn code(location: Location) -> Entity {
        Entity {
            value: EntityValue::OneTimeCode {
                code: "482913".into(),
                purpose: CodePurpose::Unknown,
                origin: None,
                expires_in_secs: None,
            },
            confidence: Confidence::Likely,
            score: 700,
            grade: None,
            provenance: Provenance::Text,
            location,
            evidence: vec!["keyword".into()],
            extractor: "code".into(),
        }
    }

    #[test]
    fn accepts_values_at_their_location() {
        let i = input();
        assert_eq!(
            verify_entities(
                &i,
                &[code(Location::Block {
                    block: 0,
                    start: 13,
                    end: 20
                })]
            ),
            Ok(())
        );
        assert_eq!(
            verify_entities(&i, &[code(Location::Subject { start: 5, end: 12 })]),
            Ok(())
        );
    }

    #[test]
    fn refuses_values_not_in_the_input() {
        let i = input();
        assert_eq!(
            verify_entities(
                &i,
                &[code(Location::Block {
                    block: 0,
                    start: 0,
                    end: 4
                })]
            ),
            Err(EntityError("identifier_mismatch"))
        );
        assert_eq!(
            verify_entities(
                &i,
                &[code(Location::Block {
                    block: 1,
                    start: 0,
                    end: 4
                })]
            ),
            Err(EntityError("location"))
        );
        assert_eq!(
            verify_entities(&i, &[code(Location::ListHeader)]),
            Err(EntityError("identifier_location"))
        );
    }

    #[test]
    fn link_entities_must_match_their_link() {
        let i = input();
        let mut e = code(Location::Link { link: 0 });
        e.value = EntityValue::Link {
            action: LinkAction::SignIn,
            link: 0,
            destination: Destination {
                host: Some("a.example.com".into()),
                ..Default::default()
            },
        };
        assert_eq!(verify_entities(&i, std::slice::from_ref(&e)), Ok(()));
        if let EntityValue::Link { destination, .. } = &mut e.value {
            destination.host = Some("evil.example".into());
        }
        assert_eq!(
            verify_entities(&i, &[e]),
            Err(EntityError("link_destination"))
        );
    }

    #[test]
    fn refuses_bad_names() {
        let i = input();
        let mut e = code(Location::Block {
            block: 0,
            start: 13,
            end: 20,
        });
        e.evidence = vec!["Has Space".into()];
        assert_eq!(verify_entities(&i, &[e]), Err(EntityError("evidence")));
    }
}
