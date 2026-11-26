//! Property tests of the standard analyzer over generated messages: no panic, deterministic,
//! output accepted by `verify_analysis` and `Analyzer::verify`, grades only where the trust rules
//! allow them.

use bento::{
    HeaderSignal, MessageInput, SecurityGrade, SpamBucket, Taxonomy, Trust, standard, verify,
    verify_analysis,
};
use bento_extract::testing::{aligned, message};
use proptest::prelude::*;

const SUBJECTS: &[&str] = &[
    "Your verification code",
    "Код подтверждения",
    "Your order has shipped",
    "Spring sale: 20% off",
    "Reset your password",
    "Lunch on Friday?",
    "Ваш заказ отправлен",
];

const LINES: &[&str] = &[
    "Your verification code is",
    "Ваш код подтверждения:",
    "Use promo code at checkout",
    "Order number:",
    "Tracking number:",
    "Card ending in",
    "Call us at",
    "This code will expire in 10 minutes.",
    "Total: 49.90 EUR",
    "Forwarded message",
];

fn line() -> impl Strategy<Value = String> {
    prop_oneof![
        prop::sample::select(LINES).prop_map(str::to_string),
        "[0-9]{4,8}",
        "[A-Z0-9]{6}",
        (prop::sample::select(LINES), "[0-9]{3} ?[0-9]{3}").prop_map(|(l, c)| format!("{l} {c}")),
        "[a-zA-Zа-яА-Я0-9 .,:#№-]{0,40}",
    ]
}

fn input() -> impl Strategy<Value = MessageInput> {
    (
        prop::sample::select(SUBJECTS),
        prop::collection::vec(line(), 0..7),
        0u8..3,
        0u8..4,
        any::<bool>(),
        any::<u8>(),
        any::<bool>(),
    )
        .prop_map(|(subject, lines, trust, spam, fresh, emphasis, bulk)| {
            let body = lines.join("\n");
            let mut input = if trust == 0 {
                aligned("northwind-bank.example", subject, &body)
            } else {
                message(subject, &body)
            };
            if trust == 2 {
                input.auth.trust = Trust::Unverified;
            }
            input.auth.spam = match spam {
                0 => SpamBucket::Clean,
                1 => SpamBucket::Uncertain,
                2 => SpamBucket::Suspicious,
                _ => SpamBucket::NotChecked,
            };
            input.fresh = fresh;
            let n = input.blocks.len();
            if n > 0 {
                input.blocks[usize::from(emphasis) % n].emphasis = true;
            }
            if bulk {
                input.header.insert(HeaderSignal::PrecedenceBulk);
                input.header.insert(HeaderSignal::Esp);
            }
            input
        })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    #[test]
    fn standard_never_panics_is_deterministic_and_verifies(input in input()) {
        let analyzer = standard().expect("standard analyzer");
        let taxonomy = Taxonomy::embedded().expect("taxonomy");
        let analysis = analyzer.analyze(&input);
        prop_assert_eq!(&analysis, &analyzer.analyze(&input));
        if verify(&input).is_ok() {
            prop_assert!(verify_analysis(&input, &analysis, taxonomy).is_ok());
            prop_assert!(analyzer.verify(&input, &analysis).is_ok());
        }
        let verified = analysis
            .entities
            .iter()
            .any(|e| e.grade == Some(SecurityGrade::Verified));
        if verified {
            prop_assert!(input.auth.trust.aligned_domain().is_some());
            prop_assert!(input.fresh);
            prop_assert!(input.auth.spam != SpamBucket::Suspicious);
        }
    }
}
