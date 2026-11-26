//! The classifier never panics, is deterministic, keeps its bounds and names only its own rules,
//! on random and adversarial inputs and entities.

mod common;

use bento_classify::testing::ALL_GATES;
use bento_classify::{Classifier, MAX_VOTES, combine, verify_votes};
use bento_classify_rules::FORWARDED;
use bento_extract::testing::{CANARY, hostile_corpus};
use bento_extract::{
    CodePurpose, Confidence, Destination, Entity, EntityValue, LinkAction, Location, Prepared,
    Provenance,
};
use bento_input::{BlockRole, HeaderSignals, Link, MessageInput, TextBlock, verify};
use common::{classifier, lexicon, taxonomy};
use proptest::prelude::*;

const PIECES: &[&str] = &[
    "Your verification code",
    "код подтверждения",
    "Reset your password",
    "сброс пароля",
    "Your order has shipped",
    "заказ отправлен",
    "Flash sale",
    "распродажа",
    "Your statement is ready",
    "boarding pass",
    "out of office",
    "unsubscribe",
    "Thank you for your order.",
    "482913",
    "CANARY7Q3Z",
    "Hi Sam,",
    "See you soon.",
    "验证码",
    "?",
    ".",
    "\n",
    " ",
];

fn text() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(PIECES), 0..24).prop_map(|p| p.join(" "))
}

fn role() -> impl Strategy<Value = BlockRole> {
    prop::sample::select(vec![
        BlockRole::Paragraph,
        BlockRole::Heading,
        BlockRole::ListItem,
        BlockRole::TableCell,
        BlockRole::Quote,
        BlockRole::Preformatted,
    ])
}

fn blocks() -> impl Strategy<Value = Vec<TextBlock>> {
    prop::collection::vec(
        (text(), role(), any::<[bool; 4]>()).prop_map(|(text, role, f)| TextBlock {
            text,
            role,
            emphasis: f[0],
            alone: f[1],
            below_forward: f[2],
            in_footer: f[3],
        }),
        0..12,
    )
}

fn input() -> impl Strategy<Value = MessageInput> {
    (text(), blocks(), any::<u16>(), any::<[bool; 3]>()).prop_map(|(subject, blocks, bits, l)| {
        let n = blocks.len() as u32;
        let links = (0..3)
            .map(|i| Link {
                href: Some(format!("https://example.com/{i}")),
                host: Some("example.com".into()),
                text: "Open".into(),
                block: (n > 0).then_some(i % n.max(1)),
                button_like: l[0],
                in_footer: l[1],
                below_forward: l[2],
                ..Link::default()
            })
            .collect();
        MessageInput {
            subject: subject.replace('\n', " "),
            blocks,
            links,
            header: HeaderSignals::from_bits(u64::from(bits)),
            ..MessageInput::default()
        }
    })
}

fn entities() -> impl Strategy<Value = Vec<Entity>> {
    prop::collection::vec(
        (0u32..16, any::<u8>(), 0u8..3).prop_map(|(block, kind, conf)| {
            let confidence = match conf {
                0 => Confidence::Possible,
                1 => Confidence::Likely,
                _ => Confidence::Certain,
            };
            let (value, location) = match kind % 3 {
                0 => (
                    EntityValue::OneTimeCode {
                        code: "482913".into(),
                        purpose: if kind % 2 == 0 {
                            CodePurpose::Transaction
                        } else {
                            CodePurpose::SignIn
                        },
                        origin: None,
                        expires_in_secs: None,
                    },
                    Location::Block {
                        block,
                        start: 0,
                        end: 6,
                    },
                ),
                1 => (
                    EntityValue::Link {
                        action: LinkAction::PasswordReset,
                        link: block % 4,
                        destination: Destination::default(),
                    },
                    Location::Link { link: block % 4 },
                ),
                _ => (
                    EntityValue::OrderRef {
                        number: "123456".into(),
                    },
                    Location::Subject { start: 0, end: 6 },
                ),
            };
            Entity {
                value,
                confidence,
                score: 700,
                grade: None,
                provenance: Provenance::Text,
                location,
                evidence: Vec::new(),
                extractor: "test".into(),
            }
        }),
        0..6,
    )
}

fn check(input: &MessageInput, entities: &[Entity]) {
    let c = classifier();
    let prepared = Prepared::new(input, lexicon());
    let first = c.classify(&prepared, entities);
    let second = c.classify(&prepared, entities);
    assert!(first == second, "not deterministic");
    assert!(first.len() <= MAX_VOTES, "too many votes");
    assert_eq!(verify_votes(&first), Ok(()));
    let names: Vec<&str> = c.rule_names().collect();
    for vote in &first {
        let rule = vote.reasons.first().map(String::as_str).unwrap_or_default();
        assert!(names.contains(&rule), "a reason is not a rule name");
        assert!(taxonomy().get(&vote.class).is_some());
        if vote.reasons.iter().any(|r| r == FORWARDED) {
            assert!(vote.score < 600, "a forwarded vote reached likely");
            assert_eq!(vote.reasons.len(), 2);
        } else {
            assert_eq!(vote.reasons.len(), 1);
        }
        assert!(
            vote.reasons
                .iter()
                .all(|r| !r.contains(&CANARY.to_lowercase()) && !r.contains("482913"))
        );
    }
    for gates in ALL_GATES {
        let result = combine(taxonomy(), &first, gates);
        assert!(result.secondary.len() <= 3);
    }
    let explained = format!("{:?}", c.explain(&prepared, entities));
    assert!(!explained.contains(CANARY));
    assert!(!explained.contains("482913"));
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn never_panics_is_deterministic_and_bounded(input in input(), entities in entities()) {
        prop_assume!(verify(&input).is_ok());
        check(&input, &entities);
    }

    #[test]
    fn entity_order_does_not_change_classes(input in input(), entities in entities()) {
        prop_assume!(verify(&input).is_ok());
        let c = classifier();
        let prepared = Prepared::new(&input, lexicon());
        let mut reversed = entities.clone();
        reversed.reverse();
        let a = c.classify(&prepared, &entities);
        let b = c.classify(&prepared, &reversed);
        prop_assert_eq!(a, b);
    }
}

#[test]
fn hostile_corpus_stays_bounded() {
    for input in hostile_corpus() {
        assert_eq!(verify(&input), Ok(()));
        check(&input, &[]);
    }
}
