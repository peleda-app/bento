use std::cmp::Reverse;

use bento_extract::{
    Destination, Entity, EntityKind, EntityValue, Location, MAX_MESSAGE_ENTITIES, Provenance,
};
use bento_text::fold_str;

/// The entities of one message after merging, and whether two different codes tied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Merged {
    pub entities: Vec<Entity>,
    pub code_conflict: bool,
}

/// Merges the checked entities of every extractor, in extractor order.
///
/// Exact duplicates (equal value and location) are kept once, the first. At most one one-time
/// code stays: the one with the highest confidence, then score, then the earliest location; when
/// two codes with different values (ASCII case ignored) share the best confidence and score, no
/// code stays and `code_conflict` is set. Then entities are ordered by [`kind_rank`], score
/// descending, [`location_key`] (stable, so ties keep extractor order) and cut at
/// [`MAX_MESSAGE_ENTITIES`]; because codes and security links come first, the cut never drops one
/// of them for an entity of a lower kind.
pub(crate) fn merge(entities: Vec<Entity>) -> Merged {
    let mut unique: Vec<Entity> = Vec::with_capacity(entities.len());
    for entity in entities {
        if !unique
            .iter()
            .any(|u| u.value == entity.value && u.location == entity.location)
        {
            unique.push(entity);
        }
    }

    let code_conflict = keep_one_code(&mut unique);
    unique.sort_by(|a, b| {
        kind_rank(a)
            .cmp(&kind_rank(b))
            .then(Reverse(a.score).cmp(&Reverse(b.score)))
            .then(location_key(a.location).cmp(&location_key(b.location)))
    });
    unique.truncate(MAX_MESSAGE_ENTITIES);
    Merged {
        entities: unique,
        code_conflict,
    }
}

/// Explain rule of a security or action link dropped for another reading of the same link.
pub(crate) const SAME_LINK_DROPPED: &str = "same_link_dropped";
/// Explain rule of a text amount, reference or tracking number dropped for an equal structured
/// one.
pub(crate) const TEXT_DUPLICATE_DROPPED: &str = "text_duplicate_dropped";

/// The rules that run after grading, as the explain rule of each entity they drop (`None` keeps
/// it), for `entities` in analysis order.
///
/// - One security link per input link: of the security links on one link index, only the one
///   with the lowest grade stays (`Suspicious` below `Plausible` below `Verified`); of equal
///   grades the one with the most cautious destination facts ([`caution`]); of equal facts the
///   first in analysis order, so the higher score, then the earlier extractor.
/// - One action link per action and input link: the one with the most cautious destination
///   facts; of equal facts the first in analysis order.
/// - Structured values win (QUESTIONS 5): an amount from the text or the subject whose currency
///   and minor units equal a structured amount's, a reference from the text or the subject whose
///   kind and normalised value (folded, spaces and hyphens dropped) equal a structured
///   reference's, and a tracking number from the text or the subject whose normalised number
///   equals a structured one's are dropped ([`text_twin`]). Roles, booking schemes and carriers
///   are not compared.
pub(crate) fn after_grading(entities: &[Entity]) -> Vec<Option<&'static str>> {
    entities
        .iter()
        .enumerate()
        .map(|(i, entity)| {
            if !same_link_keeper(entities, i) {
                Some(SAME_LINK_DROPPED)
            } else if text_twin(entities, entity) {
                Some(TEXT_DUPLICATE_DROPPED)
            } else {
                None
            }
        })
        .collect()
}

/// `entity` comes from the text or the subject and `entities` hold a structured entity of the same
/// value, so the rules after grading drop it (structured values win).
pub(crate) fn text_twin(entities: &[Entity], entity: &Entity) -> bool {
    from_text(entity) && entities.iter().any(|s| structured_twin(s, entity))
}

/// How cautious a link's destination facts are: the number of warnings set plus one each for a
/// text host, an unwrapped host and an opaque tracker. Of two readings of one link, the one with
/// more of them tells the person more about where the link leads.
fn caution(destination: &Destination) -> u8 {
    let w = destination.warnings;
    [
        w.punycode,
        w.mixed_script,
        w.text_href_mismatch,
        w.ip_host,
        w.userinfo,
        destination.text_host.is_some(),
        destination.unwrapped_host.is_some(),
        destination.opaque_tracker,
    ]
    .into_iter()
    .map(u8::from)
    .sum()
}

fn same_link_keeper(entities: &[Entity], i: usize) -> bool {
    let EntityValue::Link { action, link, .. } = &entities[i].value else {
        return true;
    };
    let security = action.is_security();
    let rivals = entities.iter().enumerate().filter(|(_, e)| match &e.value {
        EntityValue::Link {
            action: a, link: l, ..
        } => {
            l == link
                && (if security {
                    a.is_security()
                } else {
                    a == action
                })
        }
        _ => false,
    });
    let cautious = |e: &Entity| match &e.value {
        EntityValue::Link { destination, .. } => caution(destination),
        _ => 0,
    };
    let keeper = rivals
        .min_by_key(|(j, e)| {
            let grade = if security { e.grade } else { None };
            (grade, Reverse(cautious(e)), *j)
        })
        .map(|(j, _)| j);
    keeper == Some(i)
}

fn from_text(entity: &Entity) -> bool {
    matches!(entity.provenance, Provenance::Text | Provenance::Subject)
}

fn structured_twin(structured: &Entity, text: &Entity) -> bool {
    if structured.provenance != Provenance::Structured || structured.kind() != text.kind() {
        return false;
    }
    match (&structured.value, &text.value) {
        (
            EntityValue::Amount {
                minor, currency, ..
            },
            EntityValue::Amount {
                minor: m,
                currency: c,
                ..
            },
        ) => minor == m && currency == c,
        (
            EntityValue::OrderRef { .. }
            | EntityValue::BookingRef { .. }
            | EntityValue::TicketNumber { .. }
            | EntityValue::InvoiceRef { .. },
            _,
        )
        | (EntityValue::Tracking { .. }, EntityValue::Tracking { .. }) => {
            match (structured.value.identifier(), text.value.identifier()) {
                (Some(a), Some(b)) => normalised(a) == normalised(b),
                _ => false,
            }
        }
        _ => false,
    }
}

fn normalised(value: &str) -> String {
    fold_str(value)
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '\u{2010}' | '\u{2011}'))
        .collect()
}

fn code_of(entity: &Entity) -> Option<&str> {
    match &entity.value {
        EntityValue::OneTimeCode { code, .. } => Some(code),
        _ => None,
    }
}

fn keep_one_code(entities: &mut Vec<Entity>) -> bool {
    let best = entities
        .iter()
        .filter(|e| code_of(e).is_some())
        .map(|e| (e.confidence, e.score))
        .max();
    let Some(best) = best else {
        return false;
    };
    let mut top: Option<(usize, &str)> = None;
    let mut conflict = false;
    for (i, entity) in entities.iter().enumerate() {
        let Some(code) = code_of(entity) else {
            continue;
        };
        if (entity.confidence, entity.score) != best {
            continue;
        }
        match top {
            None => top = Some((i, code)),
            Some((j, kept)) => {
                if !kept.eq_ignore_ascii_case(code) {
                    conflict = true;
                } else if location_key(entity.location) < location_key(entities[j].location) {
                    top = Some((i, code));
                }
            }
        }
    }
    let keep = if conflict { None } else { top.map(|(i, _)| i) };
    let mut i = 0;
    entities.retain(|e| {
        let stays = code_of(e).is_none() || Some(i) == keep;
        i += 1;
        stays
    });
    conflict
}

/// The order of kinds in an [`Analysis`](crate::Analysis): codes, security links, other links,
/// unsubscribe, tracking, order, booking, ticket and invoice references, amounts, dates.
pub(crate) fn kind_rank(entity: &Entity) -> u8 {
    match entity.kind() {
        EntityKind::OneTimeCode => 0,
        EntityKind::Link if entity.is_security() => 1,
        EntityKind::Link => 2,
        EntityKind::Unsubscribe => 3,
        EntityKind::Tracking => 4,
        EntityKind::OrderRef => 5,
        EntityKind::BookingRef => 6,
        EntityKind::TicketNumber => 7,
        EntityKind::InvoiceRef => 8,
        EntityKind::Amount => 9,
        EntityKind::DateTime => 10,
    }
}

/// A total order on locations: machine fields, structured items, the subject, body blocks,
/// links, list headers; then by index and offsets.
pub(crate) fn location_key(location: Location) -> (u8, u32, u32, u32) {
    match location {
        Location::MachineCode { index } => (0, index, 0, 0),
        Location::Structured { index } => (1, index, 0, 0),
        Location::Subject { start, end } => (2, start, end, 0),
        Location::Block { block, start, end } => (3, block, start, end),
        Location::Link { link } => (4, link, 0, 0),
        Location::ListHeader => (5, 0, 0, 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bento_extract::{
        AmountRole, CodePurpose, Confidence, Destination, LinkAction, SecurityGrade,
    };

    fn entity(value: EntityValue, location: Location, score: u16) -> Entity {
        Entity {
            value,
            confidence: Confidence::Likely,
            score,
            grade: None,
            provenance: Provenance::Text,
            location,
            evidence: Vec::new(),
            extractor: "fake".into(),
        }
    }

    fn code(value: &str, block: u32, confidence: Confidence, score: u16) -> Entity {
        let mut e = entity(
            EntityValue::OneTimeCode {
                code: value.into(),
                purpose: CodePurpose::Unknown,
                origin: None,
                expires_in_secs: None,
            },
            Location::Block {
                block,
                start: 0,
                end: 6,
            },
            score,
        );
        e.confidence = confidence;
        e
    }

    fn link(action: LinkAction, index: u32, score: u16) -> Entity {
        entity(
            EntityValue::Link {
                action,
                link: index,
                destination: Destination::default(),
            },
            Location::Link { link: index },
            score,
        )
    }

    fn amount(block: u32, score: u16) -> Entity {
        entity(
            EntityValue::Amount {
                minor: 100,
                currency: "EUR".into(),
                role: AmountRole::Total,
            },
            Location::Block {
                block,
                start: 0,
                end: 3,
            },
            score,
        )
    }

    #[test]
    fn exact_duplicates_are_kept_once() {
        let merged = merge(vec![amount(0, 500), amount(0, 500), amount(1, 500)]);
        assert_eq!(merged.entities.len(), 2);
        let mut other = amount(0, 400);
        other.extractor = "other".into();
        assert_eq!(merge(vec![amount(0, 500), other]).entities.len(), 1);
    }

    #[test]
    fn the_best_code_wins() {
        let merged = merge(vec![
            code("111111", 0, Confidence::Likely, 900),
            code("222222", 1, Confidence::Certain, 700),
        ]);
        assert!(!merged.code_conflict);
        assert_eq!(merged.entities.len(), 1);
        assert_eq!(code_of(&merged.entities[0]), Some("222222"));
    }

    #[test]
    fn a_tie_between_different_codes_keeps_none() {
        let merged = merge(vec![
            code("111111", 0, Confidence::Likely, 700),
            code("222222", 1, Confidence::Likely, 700),
            amount(0, 100),
        ]);
        assert!(merged.code_conflict);
        assert_eq!(merged.entities.len(), 1);
        assert_eq!(merged.entities[0].kind(), EntityKind::Amount);
    }

    #[test]
    fn a_tie_between_equal_codes_keeps_the_earliest() {
        let merged = merge(vec![
            code("AB12CD", 3, Confidence::Likely, 700),
            code("ab12cd", 1, Confidence::Likely, 700),
        ]);
        assert!(!merged.code_conflict);
        assert_eq!(merged.entities.len(), 1);
        assert_eq!(code_of(&merged.entities[0]), Some("ab12cd"));
    }

    #[test]
    fn order_is_kind_then_score_then_location() {
        let merged = merge(vec![
            amount(2, 300),
            link(LinkAction::Track, 1, 900),
            amount(1, 300),
            link(LinkAction::PasswordReset, 0, 600),
            amount(0, 800),
            code("482913", 0, Confidence::Likely, 100),
        ]);
        let ranks: Vec<(u8, u16)> = merged
            .entities
            .iter()
            .map(|e| (kind_rank(e), e.score))
            .collect();
        assert_eq!(
            ranks,
            vec![(0, 100), (1, 600), (2, 900), (9, 800), (9, 300), (9, 300)]
        );
        assert_eq!(
            merged.entities[4].location,
            Location::Block {
                block: 1,
                start: 0,
                end: 3
            }
        );
    }

    #[test]
    fn the_cap_never_drops_codes_or_security_links_for_lower_kinds() {
        let mut all: Vec<Entity> = (0..40).map(|i| amount(i, 1000)).collect();
        all.push(link(LinkAction::SignIn, 0, 10));
        all.push(code("482913", 50, Confidence::Possible, 1));
        let merged = merge(all);
        assert_eq!(merged.entities.len(), MAX_MESSAGE_ENTITIES);
        assert_eq!(merged.entities[0].kind(), EntityKind::OneTimeCode);
        assert!(merged.entities[1].is_security());
    }

    fn graded(action: LinkAction, index: u32, grade: Option<SecurityGrade>) -> Entity {
        let mut e = link(action, index, 700);
        e.grade = grade;
        e
    }

    #[test]
    fn one_security_link_per_link_keeps_the_lowest_grade_then_the_first() {
        use SecurityGrade::{Plausible, Suspicious, Verified};
        let all = vec![
            graded(LinkAction::Confirm, 0, Some(Verified)),
            graded(LinkAction::VerifyEmail, 0, Some(Suspicious)),
            graded(LinkAction::SignIn, 0, Some(Suspicious)),
            graded(LinkAction::SignIn, 1, Some(Verified)),
            graded(LinkAction::PasswordReset, 1, Some(Plausible)),
            graded(LinkAction::Track, 1, None),
        ];
        let rule = Some(SAME_LINK_DROPPED);
        assert_eq!(
            after_grading(&all),
            vec![rule, None, rule, rule, None, None]
        );
    }

    fn with_facts(mut e: Entity, facts: &[&str]) -> Entity {
        if let EntityValue::Link { destination, .. } = &mut e.value {
            for fact in facts {
                match *fact {
                    "text_host" => destination.text_host = Some("elsewhere.example".into()),
                    "unwrapped" => destination.unwrapped_host = Some("target.example".into()),
                    "tracker" => destination.opaque_tracker = true,
                    "punycode" => destination.warnings.punycode = true,
                    "userinfo" => destination.warnings.userinfo = true,
                    _ => {}
                }
            }
        }
        e
    }

    #[test]
    fn the_more_cautious_reading_of_one_link_stays() {
        use SecurityGrade::{Plausible, Suspicious};
        let rule = Some(SAME_LINK_DROPPED);
        for fact in ["text_host", "unwrapped", "tracker", "punycode", "userinfo"] {
            let all = vec![
                link(LinkAction::Track, 0, 1000),
                with_facts(link(LinkAction::Track, 0, 700), &[fact]),
            ];
            assert_eq!(after_grading(&all), vec![rule, None], "{fact}");
        }
        let all = vec![
            with_facts(link(LinkAction::Track, 0, 900), &["tracker"]),
            with_facts(link(LinkAction::Track, 0, 700), &["text_host"]),
            with_facts(link(LinkAction::Track, 0, 600), &["text_host", "unwrapped"]),
        ];
        assert_eq!(after_grading(&all), vec![rule, rule, None]);
        let all = vec![
            with_facts(link(LinkAction::Track, 0, 900), &["tracker"]),
            with_facts(link(LinkAction::Track, 0, 700), &["text_host"]),
        ];
        assert_eq!(
            after_grading(&all),
            vec![None, rule],
            "equal facts keep the first"
        );

        let all = vec![
            graded(LinkAction::Confirm, 0, Some(Suspicious)),
            with_facts(
                graded(LinkAction::VerifyEmail, 0, Some(Suspicious)),
                &["text_host"],
            ),
            with_facts(
                graded(LinkAction::SignIn, 0, Some(Plausible)),
                &["text_host", "tracker"],
            ),
        ];
        assert_eq!(
            after_grading(&all),
            vec![rule, None, rule],
            "the grade comes first, then the facts"
        );
    }

    #[test]
    fn one_action_link_per_action_and_link_keeps_the_first() {
        let all = vec![
            link(LinkAction::Track, 0, 900),
            link(LinkAction::Track, 0, 600),
            link(LinkAction::ViewOrder, 0, 500),
            link(LinkAction::Track, 1, 400),
        ];
        assert_eq!(
            after_grading(&all),
            vec![None, Some(SAME_LINK_DROPPED), None, None]
        );
    }

    #[test]
    fn structured_values_drop_equal_text_values_only() {
        let structured = |value: EntityValue| {
            let mut e = entity(value, Location::Structured { index: 0 }, 900);
            e.provenance = Provenance::Structured;
            e
        };
        let text = |value: EntityValue, provenance: Provenance| {
            let mut e = entity(
                value,
                Location::Block {
                    block: 0,
                    start: 0,
                    end: 9,
                },
                500,
            );
            e.provenance = provenance;
            e
        };
        let order = |number: &str| EntityValue::OrderRef {
            number: number.into(),
        };
        let money = |minor: i64, currency: &str, role: AmountRole| EntityValue::Amount {
            minor,
            currency: currency.into(),
            role,
        };
        let parcel = |carrier: &str, number: &str| EntityValue::Tracking {
            carrier: carrier.into(),
            number: number.into(),
            track_url: None,
        };
        let all = vec![
            structured(order("FS610369")),
            structured(money(27990, "EUR", AmountRole::Total)),
            structured(parcel("wingtip-toys", "1ZPGJ31R2948212229")),
            text(order("fs-610 369"), Provenance::Text),
            text(order("ＦＳ－６１０３６９"), Provenance::Subject),
            text(
                EntityValue::InvoiceRef {
                    number: "FS610369".into(),
                },
                Provenance::Text,
            ),
            text(order("FS610370"), Provenance::Text),
            text(money(27990, "EUR", AmountRole::Paid), Provenance::Text),
            text(money(27990, "USD", AmountRole::Paid), Provenance::Text),
            text(money(27991, "EUR", AmountRole::Paid), Provenance::Text),
            text(money(27990, "EUR", AmountRole::Paid), Provenance::Header),
            text(parcel("ups", "1ZPGJ31R2948212229"), Provenance::Text),
            text(parcel("ups", "1z pgj3-1r29 4821 2229"), Provenance::Subject),
            text(parcel("ups", "1ZPGJ31R2948212228"), Provenance::Text),
            text(order("1ZPGJ31R2948212229"), Provenance::Text),
        ];
        let rule = Some(TEXT_DUPLICATE_DROPPED);
        assert_eq!(
            after_grading(&all),
            vec![
                None, None, None, rule, rule, None, None, rule, None, None, None, rule, rule, None,
                None
            ]
        );
    }
}
