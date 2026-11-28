//! Properties of the planner over generated messages.

mod common;

use bento_events::{Confidence, MAX_PLACE_CHARS, MAX_PROPOSALS, MAX_TITLE_CHARS, Source, Zone};
use bento_input::{CalendarMethod, EventStatus, Trust, When};
use common::*;
use proptest::prelude::*;

fn when() -> impl Strategy<Value = When> {
    prop_oneof![
        (0i64..=7_289_654_399).prop_map(When::Instant),
        (1970u16..2201, 1u8..13, 1u8..29, 0u8..24, 0u8..60)
            .prop_map(|(y, m, d, h, mi)| at(y, m, d, h, mi)),
        (1970u16..2201, 1u8..13, 1u8..29).prop_map(|(y, m, d)| When::Date(date(y, m, d))),
    ]
}

fn method() -> impl Strategy<Value = CalendarMethod> {
    prop_oneof![
        Just(CalendarMethod::Request),
        Just(CalendarMethod::Reply),
        Just(CalendarMethod::Cancel),
        Just(CalendarMethod::Publish),
        Just(CalendarMethod::Add),
        Just(CalendarMethod::Counter),
        Just(CalendarMethod::Other),
    ]
}

fn trust() -> impl Strategy<Value = Trust> {
    prop_oneof![
        Just(Trust::Aligned {
            domain: "example.com".into()
        }),
        Just(Trust::Unverified),
        Just(Trust::Unknown),
        Just(Trust::Relayed {
            provider: "alias.example.net".into()
        }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn invitations_are_bounded_and_gated(
        start in proptest::option::of(when()),
        end in proptest::option::of(when()),
        zone in proptest::option::of(prop_oneof![
            Just("Europe/Berlin".to_string()),
            Just("UTC".to_string()),
            Just("W. Europe Standard Time".to_string()),
        ]),
        method in method(),
        cancelled in any::<bool>(),
        seq in proptest::option::of(0u32..5),
        summary in "\\PC{0,300}",
        trust in trust(),
        received in proptest::option::of(0i64..7_289_654_399),
    ) {
        let mut input = invitation_mail();
        if let Some(i) = input.invitation.as_mut() {
            i.start = start;
            i.end = end;
            i.time_zone = zone;
            i.method = method;
            i.sequence = seq;
            i.summary = Some(summary);
            if cancelled {
                i.status = Some(EventStatus::Cancelled);
            }
        }
        input.auth.trust = trust.clone();
        let ctx = bento_events::Context { message: "m".into(), received };
        let out = propose_with(&input, &ctx);
        prop_assert!(out.proposals.len() <= MAX_PROPOSALS);
        if trust.aligned_domain().is_none() {
            prop_assert!(out.proposals.is_empty());
            prop_assert!(out.withheld.is_some());
        }
        if out.withheld.is_some() {
            prop_assert!(out.proposals.is_empty());
        }
        for p in &out.proposals {
            prop_assert!(!p.title.trim().is_empty());
            prop_assert!(p.title.chars().count() <= MAX_TITLE_CHARS);
            prop_assert!(p.place.as_ref().is_none_or(|x| x.chars().count() <= MAX_PLACE_CHARS));
            prop_assert_eq!(p.key.len(), 16);
            let fixed = matches!(p.start.zone, Zone::Utc | Zone::Offset { .. });
            prop_assert!(p.start.utc.is_none() || fixed);
            if !p.warnings.is_empty() {
                prop_assert!(p.confidence < Confidence::Certain);
            }
            if p.source == Source::Text {
                prop_assert!(p.confidence <= Confidence::Likely);
            }
        }
        prop_assert_eq!(propose_with(&input, &ctx), out);
    }

    #[test]
    fn text_never_panics_and_never_beats_likely(
        lines in proptest::collection::vec("\\PC{0,80}", 0..6),
        subject in "\\PC{0,60}",
    ) {
        let mut input = from("anna@example.com", "Anna Petrova");
        let text = lines.join("\n");
        body(&mut input, &subject, &[text.as_str()]);
        if bento_input::verify(&input).is_ok() {
            let out = propose(&input);
            for p in out.proposals {
                prop_assert!(p.confidence <= Confidence::Likely);
            }
        }
    }
}
