//! The third review of the runner (run algorithm 6), each test written failing first: a
//! structured tracking number drops the same number read from text; of two readings of one link
//! the one with the more cautious destination facts stays; a security link in bulk mail is never
//! `Verified` (`bulk`); and the transaction exemption of `nearby_claim` needs an amount beside the
//! code. Failure messages carry rule names and case indices only.

mod common;

use std::sync::Arc;

use bento_extract::testing::aligned;
use bento_extract::{
    AmountRole, CodePurpose, Confidence, Entity, EntityKind, EntityValue, Extractor, LinkAction,
    Location, Prepared, Provenance, SecurityGrade,
};
use bento_input::{
    HeaderSignal, HeaderSignals, Link, MachineCode, MachineField, MessageInput, Money,
    StructuredHint, StructuredItem,
};
use bento_run::{Analysis, Analyzer, Brands};
use common::*;

use SecurityGrade::{Plausible, Suspicious, Verified};

fn steps(analyzer: &Analyzer, input: &MessageInput, rule: &str) -> usize {
    analyzer
        .explain(input)
        .iter()
        .filter(|(id, step)| id == "run" && step.rule == rule)
        .count()
}

const TRACKING: &str = "1ZPGJ31R2948212229";
const TEXT_TRACKING: &str = "1z-pgj31r2948212229";
const OTHER_TRACKING: &str = "20464105359298";

fn tracking(carrier: &str, number: &str, url: Option<&str>) -> EntityValue {
    EntityValue::Tracking {
        carrier: carrier.into(),
        number: number.into(),
        track_url: url.map(str::to_string),
    }
}

fn plain(id: &str, value: EntityValue, location: Location, provenance: Provenance) -> Entity {
    Entity {
        value,
        confidence: if provenance == Provenance::Structured {
            Confidence::Certain
        } else {
            Confidence::Likely
        },
        score: if provenance == Provenance::Structured {
            950
        } else {
            800
        },
        grade: None,
        provenance,
        location,
        evidence: vec!["fake".into()],
        extractor: id.into(),
    }
}

#[test]
fn a_structured_tracking_number_drops_the_same_number_read_from_text() {
    let mut input = aligned(
        "shop.example",
        "Your parcel was delivered",
        &format!(
            "Your parcel was delivered.\nTracking number: {TEXT_TRACKING}\nSecond parcel: {OTHER_TRACKING}"
        ),
    );
    input.structured = vec![StructuredHint {
        item: StructuredItem::Parcel {
            carrier: Some("Shop Example".into()),
            tracking_number: Some(TRACKING.into()),
        },
        below_forward: false,
    }];
    let structured = extractor("structured", |_| {
        vec![plain(
            "structured",
            tracking("shop-example", TRACKING, None),
            Location::Structured { index: 0 },
            Provenance::Structured,
        )]
    });
    let parcel = extractor("parcel", |p| {
        let t = |number: &str, carrier: &str| {
            plain(
                "parcel",
                tracking(
                    carrier,
                    number,
                    Some("https://parcels.example/track?n=7Q3Z"),
                ),
                find(p.input, number).expect("planted number"),
                Provenance::Text,
            )
        };
        vec![t(TEXT_TRACKING, "ups"), t(OTHER_TRACKING, "russian_post")]
    });
    let shipment = || classifier("rules", |_, _| vec![vote("delivery.shipment", 750)]);
    for (case, extractors) in [
        vec![structured.clone(), parcel.clone()],
        vec![parcel.clone(), structured.clone()],
    ]
    .into_iter()
    .enumerate()
    {
        let analyzer = analyzer(extractors, vec![shipment()]);
        let analysis = analyzer.analyze(&input);
        let kept: Vec<(&str, Provenance)> = analysis
            .entities
            .iter()
            .filter(|e| e.kind() == EntityKind::Tracking)
            .map(|e| (e.extractor.as_str(), e.provenance))
            .collect();
        assert_eq!(
            kept,
            vec![
                ("structured", Provenance::Structured),
                ("parcel", Provenance::Text)
            ],
            "case {case}"
        );
        let other_kept = analysis.entities.iter().any(|e| {
            matches!(&e.value, EntityValue::Tracking { number, .. } if number == OTHER_TRACKING)
        });
        assert!(other_kept, "case {case}: a different number stays");
        assert_eq!(analyzer.verify(&input, &analysis), Ok(()), "case {case}");
        assert_eq!(
            steps(&analyzer, &input, "text_duplicate_dropped"),
            1,
            "case {case}"
        );
    }
}

fn track_mail(text: &str) -> MessageInput {
    let mut input = aligned(
        "shop.example",
        "Your order has shipped",
        &format!("Your order is on its way\n{text}"),
    );
    input.links = vec![Link {
        href: Some("https://shop.example/track/7Q3Z".into()),
        host: Some("shop.example".into()),
        text: text.into(),
        block: Some(1),
        ..Link::default()
    }];
    input
}

#[derive(Clone, Copy)]
enum Fact {
    None,
    TextHost,
    Unwrapped,
    Tracker,
    TwoFacts,
}

fn reading(
    id: &'static str,
    action: LinkAction,
    confidence: Confidence,
    score: u16,
    fact: Fact,
) -> Arc<dyn Extractor> {
    extractor(id, move |p| {
        let mut e = link_entity(id, p.input, 0, action, score);
        e.confidence = confidence;
        if id == "structured" {
            e.provenance = Provenance::Structured;
        }
        if let EntityValue::Link { destination, .. } = &mut e.value {
            match fact {
                Fact::None => {}
                Fact::TextHost => destination.text_host = Some("elsewhere.example".into()),
                Fact::Unwrapped => destination.unwrapped_host = Some("shop.example".into()),
                Fact::Tracker => destination.opaque_tracker = true,
                Fact::TwoFacts => {
                    destination.text_host = Some("elsewhere.example".into());
                    destination.opaque_tracker = true;
                }
            }
        }
        vec![e]
    })
}

fn kept_links(analysis: &Analysis) -> Vec<(LinkAction, &str)> {
    analysis
        .entities
        .iter()
        .filter_map(|e| match &e.value {
            EntityValue::Link { action, .. } => Some((*action, e.extractor.as_str())),
            _ => None,
        })
        .collect()
}

#[test]
fn of_two_readings_of_one_action_link_the_more_cautious_facts_stay() {
    let input = track_mail("Track your parcel at elsewhere.example");
    let shipment = || classifier("rules", |_, _| vec![vote("delivery.shipment", 750)]);
    let structured = || {
        reading(
            "structured",
            LinkAction::Track,
            Confidence::Certain,
            1000,
            Fact::None,
        )
    };
    for (case, fact) in [Fact::TextHost, Fact::Unwrapped, Fact::Tracker]
        .into_iter()
        .enumerate()
    {
        let links = || reading("links", LinkAction::Track, Confidence::Likely, 700, fact);
        for (order, extractors) in [vec![structured(), links()], vec![links(), structured()]]
            .into_iter()
            .enumerate()
        {
            let analyzer = analyzer(extractors, vec![shipment()]);
            let analysis = analyzer.analyze(&input);
            assert_eq!(
                kept_links(&analysis),
                vec![(LinkAction::Track, "links")],
                "case {case} order {order}"
            );
            assert_eq!(
                analyzer.verify(&input, &analysis),
                Ok(()),
                "case {case} order {order}"
            );
            assert_eq!(
                steps(&analyzer, &input, "same_link_dropped"),
                1,
                "case {case} order {order}"
            );
        }
    }

    let duplicates = analyzer(
        vec![
            reading(
                "links",
                LinkAction::Track,
                Confidence::Likely,
                700,
                Fact::None,
            ),
            structured(),
        ],
        vec![shipment()],
    );
    let analysis = duplicates.analyze(&input);
    assert_eq!(
        kept_links(&analysis),
        vec![(LinkAction::Track, "links")],
        "exact duplicates are merged before grading, keeping the first extractor"
    );
    assert_eq!(steps(&duplicates, &input, "same_link_dropped"), 0);

    let first = || {
        reading(
            "first",
            LinkAction::Track,
            Confidence::Likely,
            900,
            Fact::Tracker,
        )
    };
    let second = || {
        reading(
            "second",
            LinkAction::Track,
            Confidence::Likely,
            700,
            Fact::TextHost,
        )
    };
    let analysis = analyzer(vec![second(), first()], vec![shipment()]).analyze(&input);
    assert_eq!(
        kept_links(&analysis),
        vec![(LinkAction::Track, "first")],
        "as many facts keep the first in order"
    );
    let more = || {
        reading(
            "second",
            LinkAction::Track,
            Confidence::Likely,
            700,
            Fact::TwoFacts,
        )
    };
    let analysis = analyzer(vec![first(), more()], vec![shipment()]).analyze(&input);
    assert_eq!(
        kept_links(&analysis),
        vec![(LinkAction::Track, "second")],
        "more facts stay"
    );
}

fn confirm_mail(text: &str) -> MessageInput {
    let mut input = aligned(
        "bank.example",
        "Confirm your email address",
        &format!("Please confirm your email address\n{text}"),
    );
    input.links = vec![Link {
        href: Some("https://accounts.bank.example/confirm?t=1".into()),
        host: Some("accounts.bank.example".into()),
        text: text.into(),
        block: Some(1),
        button_like: true,
        ..Link::default()
    }];
    input
}

fn verify_email_class() -> Arc<dyn bento_classify::Classifier> {
    classifier("rules", |_, _| vec![vote("account.verify_email", 750)])
}

#[test]
fn of_two_equal_grades_for_one_security_link_the_more_cautious_facts_stay() {
    let input = confirm_mail("elsewhere.example");
    let structured = || {
        reading(
            "structured",
            LinkAction::Confirm,
            Confidence::Certain,
            1000,
            Fact::None,
        )
    };
    let links = || {
        reading(
            "links",
            LinkAction::VerifyEmail,
            Confidence::Likely,
            850,
            Fact::TextHost,
        )
    };
    for (order, extractors) in [vec![structured(), links()], vec![links(), structured()]]
        .into_iter()
        .enumerate()
    {
        let analyzer = analyzer(extractors, vec![verify_email_class()]);
        let analysis = analyzer.analyze(&input);
        let kept: Vec<(LinkAction, &str, Option<SecurityGrade>)> = analysis
            .entities
            .iter()
            .filter_map(|e| match &e.value {
                EntityValue::Link { action, .. } => Some((*action, e.extractor.as_str(), e.grade)),
                _ => None,
            })
            .collect();
        assert_eq!(
            kept,
            vec![(LinkAction::VerifyEmail, "links", Some(Suspicious))],
            "order {order}"
        );
        assert_eq!(analyzer.verify(&input, &analysis), Ok(()), "order {order}");
    }
}

fn header(signals: &[HeaderSignal]) -> HeaderSignals {
    signals
        .iter()
        .fold(HeaderSignals::EMPTY, |set, s| set.with(*s))
}

fn link_grade(analysis: &Analysis) -> Option<SecurityGrade> {
    analysis
        .entities
        .iter()
        .find(|e| matches!(e.value, EntityValue::Link { .. }) && e.is_security())
        .and_then(|e| e.grade)
}

#[test]
fn vuln_security_link_in_bulk_mail_is_never_verified() {
    use HeaderSignal::{Esp, FeedbackId, ListId, ListPost, PrecedenceBulk, Unsubscribe};
    let confirm = || {
        reading(
            "structured",
            LinkAction::Confirm,
            Confidence::Certain,
            1000,
            Fact::None,
        )
    };
    let analyzer = analyzer(vec![confirm()], vec![verify_email_class()]);
    for (case, (signals, expected)) in [
        (&[][..], Verified),
        (&[Unsubscribe, PrecedenceBulk][..], Plausible),
        (&[Unsubscribe, FeedbackId][..], Plausible),
        (&[Unsubscribe, Esp][..], Plausible),
        (&[Unsubscribe, ListId][..], Plausible),
        (&[Unsubscribe][..], Verified),
        (&[Unsubscribe, ListId, ListPost][..], Verified),
        (&[PrecedenceBulk, FeedbackId, Esp, ListId][..], Verified),
    ]
    .into_iter()
    .enumerate()
    {
        let mut input = confirm_mail("Confirm email");
        input.header = header(signals);
        let analysis = analyzer.analyze(&input);
        assert_eq!(link_grade(&analysis), Some(expected), "case {case}");
        assert_eq!(analyzer.verify(&input, &analysis), Ok(()), "case {case}");
        let refused = steps(&analyzer, &input, "not_verified:bulk");
        assert_eq!(refused, usize::from(expected != Verified), "case {case}");
    }

    let mut input = sign_in_message();
    input.header = header(&[Unsubscribe, FeedbackId]);
    let analysis = honest_analyzer().analyze(&input);
    let code = analysis
        .entities
        .iter()
        .find(|e| e.kind() == EntityKind::OneTimeCode)
        .and_then(|e| e.grade);
    assert_eq!(
        code,
        Some(Verified),
        "the bulk condition is a link condition"
    );
    assert_ne!(link_grade(&analysis), Some(Verified));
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

const AMOUNT: &str = "279.90 EUR";

fn subject_location(input: &MessageInput, needle: &str) -> Option<Location> {
    let at = input.subject.find(needle)?;
    let start = input.subject.get(..at)?.chars().count();
    Some(Location::Subject {
        start: u32::try_from(start).ok()?,
        end: u32::try_from(start + needle.chars().count()).ok()?,
    })
}

fn transaction_code(p: &Prepared<'_>) -> Vec<Entity> {
    let (location, provenance) = if !p.input.machine_codes.is_empty() {
        (
            Location::MachineCode { index: 0 },
            Provenance::MachineHeader,
        )
    } else if let Some(at) = find(p.input, CODE) {
        (at, Provenance::Text)
    } else if let Some(at) = subject_location(p.input, CODE) {
        (at, Provenance::Subject)
    } else {
        return Vec::new();
    };
    let mut e = code_entity("code", CODE, location, Confidence::Likely, 850);
    e.provenance = provenance;
    if let EntityValue::OneTimeCode { purpose, .. } = &mut e.value {
        *purpose = CodePurpose::Transaction;
    }
    e.evidence = vec![
        "keyword".into(),
        "purpose_transaction".into(),
        "purpose_transaction_near".into(),
    ];
    vec![e]
}

fn money(p: &Prepared<'_>) -> Vec<Entity> {
    let value = || EntityValue::Amount {
        minor: 27990,
        currency: "EUR".into(),
        role: AmountRole::Unknown,
    };
    let mut found: Vec<Entity> = Vec::new();
    for (i, block) in p.input.blocks.iter().enumerate() {
        if let Some(at) = block.text.find(AMOUNT) {
            let start = block.text[..at].chars().count();
            found.push(plain(
                "money",
                value(),
                Location::Block {
                    block: u32::try_from(i).unwrap_or(u32::MAX),
                    start: u32::try_from(start).unwrap_or(u32::MAX),
                    end: u32::try_from(start + AMOUNT.len()).unwrap_or(u32::MAX),
                },
                Provenance::Text,
            ));
        }
    }
    if let Some(at) = subject_location(p.input, AMOUNT) {
        found.push(plain("money", value(), at, Provenance::Subject));
    }
    found
}

fn payment_analyzer() -> Analyzer {
    let structured = extractor("structured", |p| {
        p.input
            .structured
            .iter()
            .enumerate()
            .filter_map(|(i, h)| match &h.item {
                StructuredItem::Order {
                    total: Some(total), ..
                } => Some(plain(
                    "structured",
                    EntityValue::Amount {
                        minor: total.minor,
                        currency: total.currency.clone(),
                        role: AmountRole::Total,
                    },
                    Location::Structured {
                        index: u32::try_from(i).ok()?,
                    },
                    Provenance::Structured,
                )),
                _ => None,
            })
            .collect()
    });
    analyzer(
        vec![
            structured,
            extractor("code", transaction_code),
            extractor("money", money),
        ],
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
fn vuln_transaction_exemption_needs_an_amount_beside_the_code() {
    let analyzer = payment_analyzer();
    let cases: Vec<(&str, &str, String, SecurityGrade)> = vec![
        (
            "attacker.example",
            "Your sign-in code",
            format!(
                "Use this code to sign in to Northwind Bank: {CODE}. Never share it, not even for a payment."
            ),
            Suspicious,
        ),
        (
            "bank.example",
            "Confirm your payment",
            format!("Use this code to pay {AMOUNT} to Fourth Coffee: {CODE}"),
            Verified,
        ),
        (
            "bank.example",
            "Confirm your payment",
            format!("Payment of {AMOUNT} to Fourth Coffee\nYour code: {CODE}"),
            Verified,
        ),
        (
            "bank.example",
            "Confirm your payment",
            format!("Your code for Fourth Coffee: {CODE}\nAmount: {AMOUNT}"),
            Verified,
        ),
        (
            "bank.example",
            "Confirm your payment",
            format!("Amount: {AMOUNT}\nHello\nYour code for Fourth Coffee: {CODE}"),
            Suspicious,
        ),
        (
            "bank.example",
            "Confirm your payment of 279.90 EUR",
            format!("Your code for Fourth Coffee: {CODE}"),
            Suspicious,
        ),
        (
            "bank.example",
            "Pay 279.90 EUR with code 482913",
            "Your payment to Fourth Coffee is waiting.".to_string(),
            Verified,
        ),
        (
            "bank.example",
            "Your payment code 482913",
            "Your payment to Fourth Coffee is waiting.".to_string(),
            Suspicious,
        ),
    ];
    for (case, (domain, subject, body, expected)) in cases.iter().enumerate() {
        let input = aligned(domain, subject, body);
        let analysis = analyzer.analyze(&input);
        assert_eq!(code_grade(&analysis), Some(*expected), "case {case}");
        assert_eq!(analyzer.verify(&input, &analysis), Ok(()), "case {case}");
    }
}

#[test]
fn vuln_transaction_exemption_reads_only_amounts_the_analysis_keeps() {
    let analyzer = payment_analyzer();
    let mut input = aligned(
        "bank.example",
        "Confirm your payment",
        &format!("Use this code to pay {AMOUNT} to Fourth Coffee: {CODE}"),
    );
    input.structured = vec![StructuredHint {
        item: StructuredItem::Order {
            number: None,
            merchant: None,
            total: Some(Money {
                minor: 27990,
                currency: "EUR".into(),
            }),
        },
        below_forward: false,
    }];
    let analysis = analyzer.analyze(&input);
    let text_amount = analysis
        .entities
        .iter()
        .any(|e| e.kind() == EntityKind::Amount && e.provenance == Provenance::Text);
    assert!(!text_amount, "the structured amount wins");
    assert_eq!(code_grade(&analysis), Some(Suspicious));
    assert_eq!(analyzer.verify(&input, &analysis), Ok(()));
}

#[test]
fn vuln_machine_header_transaction_code_is_never_exempt() {
    let analyzer = payment_analyzer();
    let mut input = aligned(
        "bank.example",
        "Confirm your payment",
        &format!("Use the code we sent to pay {AMOUNT} to Fourth Coffee."),
    );
    input.machine_codes = vec![MachineCode {
        field: MachineField::OneTimeCode,
        code: CODE.into(),
        origin: Some("bank.example".into()),
        covered: true,
    }];
    let analysis = analyzer.analyze(&input);
    assert_eq!(code_grade(&analysis), Some(Suspicious));
    assert_eq!(analyzer.verify(&input, &analysis), Ok(()));

    let mut own = aligned(
        "bank.example",
        "Confirm your payment",
        &format!("Use the code we sent to pay {AMOUNT}."),
    );
    own.machine_codes = input.machine_codes.clone();
    let analysis = analyzer.analyze(&own);
    assert_eq!(
        code_grade(&analysis),
        Some(Verified),
        "no brand named, nothing to exempt"
    );
}
