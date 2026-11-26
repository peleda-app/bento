//! The runner's rules after grading (run algorithm 5): one security link per input link, the
//! lowest grade kept; one action link per action and input link; structured amounts and
//! references win over the same value read from text (QUESTIONS 5); and the transaction
//! exemption of `nearby_claim`, which needs the extractor's `purpose_transaction_near` evidence.
//! Failure messages carry rule names and indices only.

mod common;

use std::sync::Arc;

use bento_extract::testing::aligned;
use bento_extract::{
    AmountRole, BookingScheme, CodePurpose, Confidence, Entity, EntityKind, EntityValue, Extractor,
    LinkAction, Location, Provenance, SecurityGrade,
};
use bento_input::{Link, MessageInput, Money, ReservationKind, StructuredHint, StructuredItem};
use bento_run::{Analysis, Analyzer, Brands, Outcome};
use common::*;

use SecurityGrade::{Plausible, Suspicious, Verified};

fn confirm_mail() -> MessageInput {
    let mut input = aligned(
        "bank.example",
        "Confirm your email address",
        "Please confirm your email address\nConfirm email",
    );
    input.links = vec![Link {
        href: Some("https://accounts.bank.example/confirm?t=1".into()),
        host: Some("accounts.bank.example".into()),
        text: "Confirm email".into(),
        block: Some(1),
        button_like: true,
        ..Link::default()
    }];
    input
}

fn on_link(
    id: &'static str,
    action: LinkAction,
    confidence: Confidence,
    score: u16,
    tracker: bool,
) -> Arc<dyn Extractor> {
    extractor(id, move |p| {
        let mut e = link_entity(id, p.input, 0, action, score);
        e.confidence = confidence;
        if id == "structured" {
            e.provenance = Provenance::Structured;
        }
        if let EntityValue::Link { destination, .. } = &mut e.value {
            destination.opaque_tracker = tracker;
        }
        vec![e]
    })
}

fn verify_email_class() -> Arc<dyn bento_classify::Classifier> {
    classifier("rules", |_, _| vec![vote("account.verify_email", 750)])
}

fn links(analysis: &Analysis) -> Vec<(LinkAction, Option<SecurityGrade>, &str)> {
    analysis
        .entities
        .iter()
        .filter_map(|e| match &e.value {
            EntityValue::Link { action, .. } => Some((*action, e.grade, e.extractor.as_str())),
            _ => None,
        })
        .collect()
}

fn dropped(analyzer: &Analyzer, input: &MessageInput, rule: &str) -> usize {
    analyzer
        .explain(input)
        .iter()
        .filter(|(id, step)| id == "run" && step.rule == rule)
        .count()
}

#[test]
fn vuln_two_grades_for_one_link_keep_the_lower() {
    let input = confirm_mail();
    let structured = || {
        on_link(
            "structured",
            LinkAction::Confirm,
            Confidence::Certain,
            1000,
            false,
        )
    };
    let tracked = || {
        on_link(
            "links",
            LinkAction::VerifyEmail,
            Confidence::Likely,
            850,
            true,
        )
    };
    for (case, extractors) in [vec![structured(), tracked()], vec![tracked(), structured()]]
        .into_iter()
        .enumerate()
    {
        let analyzer = analyzer(extractors, vec![verify_email_class()]);
        let analysis = analyzer.analyze(&input);
        assert_eq!(
            links(&analysis),
            vec![(LinkAction::VerifyEmail, Some(Plausible), "links")],
            "case {case}"
        );
        assert_eq!(analysis.outcome, Outcome::Complete, "case {case}");
        assert_eq!(analyzer.verify(&input, &analysis), Ok(()), "case {case}");
        assert_eq!(
            dropped(&analyzer, &input, "same_link_dropped"),
            1,
            "case {case}"
        );
    }
}

#[test]
fn vuln_a_suspicious_reading_of_a_link_hides_no_verified_one() {
    let input = confirm_mail();
    let wrapped = extractor("links", |p| {
        let mut e = link_entity("links", p.input, 0, LinkAction::VerifyEmail, 850);
        if let EntityValue::Link { destination, .. } = &mut e.value {
            destination.unwrapped_host = Some("evil.example".into());
        }
        vec![e]
    });
    let structured = on_link(
        "structured",
        LinkAction::Confirm,
        Confidence::Certain,
        1000,
        false,
    );
    let analyzer = analyzer(vec![structured, wrapped], vec![verify_email_class()]);
    let analysis = analyzer.analyze(&input);
    assert_eq!(
        links(&analysis),
        vec![(LinkAction::VerifyEmail, Some(Suspicious), "links")]
    );
    assert_eq!(analyzer.verify(&input, &analysis), Ok(()));
}

#[test]
fn equal_grades_for_one_link_keep_the_first_in_order() {
    let input = confirm_mail();
    let structured = || {
        on_link(
            "structured",
            LinkAction::Confirm,
            Confidence::Certain,
            1000,
            false,
        )
    };
    let plain = || {
        on_link(
            "links",
            LinkAction::VerifyEmail,
            Confidence::Likely,
            850,
            false,
        )
    };
    for extractors in [vec![structured(), plain()], vec![plain(), structured()]] {
        let analysis = analyzer(extractors, vec![verify_email_class()]).analyze(&input);
        assert_eq!(
            links(&analysis),
            vec![(LinkAction::Confirm, Some(Verified), "structured")],
            "the higher score comes first"
        );
    }
    let first = || on_link("first", LinkAction::Confirm, Confidence::Likely, 850, false);
    let second = || {
        on_link(
            "second",
            LinkAction::VerifyEmail,
            Confidence::Likely,
            850,
            false,
        )
    };
    let analysis = analyzer(vec![first(), second()], vec![verify_email_class()]).analyze(&input);
    assert_eq!(
        links(&analysis),
        vec![(LinkAction::Confirm, Some(Verified), "first")]
    );
    let analysis = analyzer(vec![second(), first()], vec![verify_email_class()]).analyze(&input);
    assert_eq!(
        links(&analysis),
        vec![(LinkAction::VerifyEmail, Some(Verified), "second")]
    );
}

#[test]
fn one_action_link_per_action_and_link() {
    let mut input = aligned(
        "shop.example",
        "Your order has shipped",
        "Your order is on its way\nTrack your parcel",
    );
    input.links = vec![Link {
        href: Some("https://shop.example/track/7Q3Z".into()),
        host: Some("shop.example".into()),
        text: "Track your parcel".into(),
        block: Some(1),
        ..Link::default()
    }];
    let structured = on_link(
        "structured",
        LinkAction::Track,
        Confidence::Certain,
        950,
        false,
    );
    let tracked = on_link("links", LinkAction::Track, Confidence::Likely, 700, true);
    let order = on_link(
        "order",
        LinkAction::ViewOrder,
        Confidence::Likely,
        650,
        false,
    );
    let shipment = classifier("rules", |_, _| vec![vote("delivery.shipment", 750)]);
    let analyzer = analyzer(vec![tracked, order, structured], vec![shipment]);
    let analysis = analyzer.analyze(&input);
    assert_eq!(
        links(&analysis),
        vec![
            (LinkAction::Track, None, "links"),
            (LinkAction::ViewOrder, None, "order"),
        ],
        "the opaque tracker is the more cautious reading (run algorithm 6)"
    );
    assert_eq!(analyzer.verify(&input, &analysis), Ok(()));
    assert_eq!(dropped(&analyzer, &input, "same_link_dropped"), 1);
}

const ORDER: &str = "FS-610369";

fn receipt() -> MessageInput {
    let mut input = aligned(
        "shop.example",
        "Your receipt",
        &format!("Order {ORDER}\nTotal paid: 279.90 EUR\nShipping: 15.00 EUR\nBooking 7Q3ZK4"),
    );
    input.structured = vec![
        StructuredHint {
            item: StructuredItem::Order {
                number: Some("fs610369".into()),
                merchant: None,
                total: Some(Money {
                    minor: 27990,
                    currency: "EUR".into(),
                }),
            },
            below_forward: false,
        },
        StructuredHint {
            item: StructuredItem::Reservation {
                kind: ReservationKind::Lodging,
                reference: Some("7Q3ZK4".into()),
                provider: None,
                start: None,
            },
            below_forward: false,
        },
    ];
    input
}

fn entity(id: &str, value: EntityValue, location: Location, provenance: Provenance) -> Entity {
    Entity {
        value,
        confidence: if provenance == Provenance::Structured {
            Confidence::Certain
        } else {
            Confidence::Likely
        },
        score: 750,
        grade: None,
        provenance,
        location,
        evidence: vec!["fake".into()],
        extractor: id.into(),
    }
}

fn amount(minor: i64, role: AmountRole) -> EntityValue {
    EntityValue::Amount {
        minor,
        currency: "EUR".into(),
        role,
    }
}

fn receipt_analyzer() -> Analyzer {
    let structured = extractor("structured", |_| {
        let s = |value, index| {
            entity(
                "structured",
                value,
                Location::Structured { index },
                Provenance::Structured,
            )
        };
        vec![
            s(
                EntityValue::OrderRef {
                    number: "fs610369".into(),
                },
                0,
            ),
            s(amount(27990, AmountRole::Total), 0),
            s(
                EntityValue::BookingRef {
                    reference: "7Q3ZK4".into(),
                    scheme: BookingScheme::Hotel,
                },
                1,
            ),
        ]
    });
    let text = extractor("text", |p| {
        let t = |value, needle: &str| {
            entity(
                "text",
                value,
                find(p.input, needle).expect("planted value"),
                Provenance::Text,
            )
        };
        vec![
            t(
                EntityValue::OrderRef {
                    number: ORDER.into(),
                },
                ORDER,
            ),
            t(
                EntityValue::InvoiceRef {
                    number: ORDER.into(),
                },
                ORDER,
            ),
            t(amount(27990, AmountRole::Paid), "279.90 EUR"),
            t(amount(1500, AmountRole::Unknown), "15.00 EUR"),
            t(
                EntityValue::BookingRef {
                    reference: "7Q3ZK4".into(),
                    scheme: BookingScheme::Pnr,
                },
                "7Q3ZK4",
            ),
        ]
    });
    analyzer(
        vec![text, structured],
        vec![classifier("rules", |_, _| {
            vec![vote("commerce.receipt", 750)]
        })],
    )
}

#[test]
fn structured_values_win_over_the_same_value_in_text() {
    let input = receipt();
    let analyzer = receipt_analyzer();
    let analysis = analyzer.analyze(&input);
    let shape: Vec<(EntityKind, Provenance)> = analysis
        .entities
        .iter()
        .map(|e| (e.kind(), e.provenance))
        .collect();
    assert_eq!(
        shape,
        vec![
            (EntityKind::OrderRef, Provenance::Structured),
            (EntityKind::BookingRef, Provenance::Structured),
            (EntityKind::InvoiceRef, Provenance::Text),
            (EntityKind::Amount, Provenance::Structured),
            (EntityKind::Amount, Provenance::Text),
        ]
    );
    let kept_text_amount = analysis.entities.iter().any(|e| {
        e.provenance == Provenance::Text
            && matches!(e.value, EntityValue::Amount { minor: 1500, .. })
    });
    assert!(kept_text_amount, "a different amount stays");
    assert_eq!(analyzer.verify(&input, &analysis), Ok(()));
    assert_eq!(dropped(&analyzer, &input, "text_duplicate_dropped"), 3);
}

#[test]
fn text_values_stay_without_a_structured_twin() {
    let mut input = receipt();
    input.structured.clear();
    let text_only = analyzer(
        vec![extractor("text", |p| {
            vec![entity(
                "text",
                amount(27990, AmountRole::Paid),
                find(p.input, "279.90 EUR").expect("planted amount"),
                Provenance::Text,
            )]
        })],
        vec![classifier("rules", |_, _| {
            vec![vote("commerce.receipt", 750)]
        })],
    );
    let analysis = text_only.analyze(&input);
    assert_eq!(analysis.entities.len(), 1);
}

const PAYMENT_TABLE: &str = r#"
format = "bento-brands/1"
[[brand]]
id = "northwind-bank"
names = ["Northwind Bank"]
domains = ["bank.example"]
[[brand]]
id = "fourth-coffee"
names = ["Fourth Coffee"]
domains = ["coffee.example"]
"#;

fn transaction_analyzer(evidence: &'static [&'static str]) -> Analyzer {
    let code = extractor("code", move |p| {
        find(p.input, CODE)
            .map(|location| {
                let mut e = code_entity("code", CODE, location, Confidence::Likely, 850);
                if let EntityValue::OneTimeCode { purpose, .. } = &mut e.value {
                    *purpose = CodePurpose::Transaction;
                }
                e.evidence = evidence.iter().map(|s| (*s).to_string()).collect();
                e
            })
            .into_iter()
            .collect()
    });
    let money = extractor("money", |p| {
        find(p.input, "279.90 EUR")
            .map(|location| {
                entity(
                    "money",
                    amount(27990, AmountRole::Unknown),
                    location,
                    Provenance::Text,
                )
            })
            .into_iter()
            .collect()
    });
    analyzer(
        vec![code, money],
        vec![classifier("rules", |_, _| {
            vec![vote("finance.transaction", 750)]
        })],
    )
    .with_brands(Arc::new(Brands::parse(PAYMENT_TABLE).expect("table")))
}

fn code_grade(analysis: &Analysis) -> Option<SecurityGrade> {
    analysis
        .entities
        .iter()
        .find(|e| e.kind() == EntityKind::OneTimeCode)
        .and_then(|e| e.grade)
}

#[test]
fn vuln_transaction_code_beside_a_brand_needs_the_near_evidence_to_be_exempt() {
    let attack = aligned(
        "attacker.example",
        "Confirm your payment",
        &format!("Use this verification code to confirm your Northwind Bank payment: {CODE}"),
    );
    let merchant = aligned(
        "bank.example",
        "Confirm your payment",
        &format!("Use this verification code to pay 279.90 EUR to Fourth Coffee: {CODE}"),
    );
    for (case, evidence) in [
        &["keyword", "purpose_transaction"][..],
        &["keyword"][..],
        &[][..],
    ]
    .into_iter()
    .enumerate()
    {
        let analyzer = transaction_analyzer(evidence);
        for input in [&attack, &merchant] {
            let analysis = analyzer.analyze(input);
            assert_eq!(code_grade(&analysis), Some(Suspicious), "case {case}");
            assert_eq!(analyzer.verify(input, &analysis), Ok(()), "case {case}");
        }
    }
    let analyzer =
        transaction_analyzer(&["keyword", "purpose_transaction", "purpose_transaction_near"]);
    let analysis = analyzer.analyze(&merchant);
    assert_eq!(code_grade(&analysis), Some(Verified));
    assert_eq!(analyzer.verify(&merchant, &analysis), Ok(()));
    let analysis = analyzer.analyze(&attack);
    assert_eq!(
        code_grade(&analysis),
        Some(Suspicious),
        "no amount beside the code (run algorithm 6)"
    );
    let attack_with_amount = aligned(
        "attacker.example",
        "Confirm your payment",
        &format!(
            "Use this verification code to confirm your Northwind Bank payment of 279.90 EUR: {CODE}"
        ),
    );
    let analysis = analyzer.analyze(&attack_with_amount);
    assert_eq!(
        code_grade(&analysis),
        Some(Verified),
        "the exemption is the known gap SECURITY names"
    );
    assert_eq!(analyzer.verify(&attack_with_amount, &analysis), Ok(()));
}

#[test]
fn vuln_peer_added_near_evidence_is_rejected() {
    let merchant = aligned(
        "bank.example",
        "Confirm your payment",
        &format!("Use this verification code to pay 279.90 EUR to Fourth Coffee: {CODE}"),
    );
    let analyzer = transaction_analyzer(&["keyword", "purpose_transaction"]);
    let mut analysis = analyzer.analyze(&merchant);
    assert_eq!(code_grade(&analysis), Some(Suspicious));
    analysis.entities[0]
        .evidence
        .push("purpose_transaction_near".into());
    analysis.entities[0].grade = Some(Verified);
    assert_eq!(
        analyzer.verify(&merchant, &analysis),
        Err(bento_run::RunError::Analysis("entities_differ"))
    );
}
