//! A lying peer (SECURITY K11), third pass: `Analyzer::verify` re-analyzes the input and accepts
//! only an equal analysis, so nothing a peer forges in an entity, a flag or a class passes. Each
//! `vuln_*` test is a forged analysis the previous check, which reproduced only codes, security
//! links and tracking URLs, accepted. Failure messages carry rule names and indices only.

mod common;

use std::sync::Arc;

use bento_classify::{ClassResult, REASON_IMPERSONATION};
use bento_extract::testing::aligned;
use bento_extract::{
    AmountRole, BookingScheme, CodePurpose, Confidence, DateRole, Entity, EntityKind, EntityValue,
    LinkAction, LocalDateTime, Location, Provenance, SecurityGrade,
};
use bento_input::{
    BlockRole, Link, MessageInput, StructuredHint, StructuredItem, UnsubscribeTarget,
};
use bento_run::{
    Analysis, Analyzer, Brands, RunError, grade_with_brands, verify_analysis,
    verify_analysis_with_brands,
};
use common::*;

const TABLE: &str = r#"
format = "bento-brands/1"
[[brand]]
id = "northwind-bank"
names = ["Northwind Bank"]
domains = ["bank.example"]
"#;

fn brands() -> Arc<Brands> {
    Arc::new(Brands::parse(TABLE).expect("table"))
}

fn regrade(input: &MessageInput, analysis: &mut Analysis, brands: &Brands) {
    let full = matches!(analysis.language.as_deref(), Some("en" | "ru"));
    let (primary, secondary) = (analysis.primary.clone(), analysis.secondary.clone());
    let entities = analysis.entities.clone();
    for entity in &mut analysis.entities {
        entity.grade =
            grade_with_brands(input, entity, &entities, &primary, &secondary, full, brands);
    }
}

fn newsletter() -> MessageInput {
    let mut input = aligned(
        "news.example",
        "This week at Example News",
        "Read the stories of the week\nUnsubscribe\nManage preferences",
    );
    input.list.unsubscribe = vec![UnsubscribeTarget::Https {
        url: "https://news.example/unsubscribe?u=7".into(),
    }];
    input.list.one_click = true;
    input.list.one_click_covered = false;
    input.links = vec![
        Link {
            href: Some("https://news.example/unsubscribe?u=7".into()),
            host: Some("news.example".into()),
            text: "Unsubscribe".into(),
            block: Some(1),
            in_footer: true,
            ..Link::default()
        },
        Link {
            href: Some("https://elsewhere.example/prefs".into()),
            host: Some("elsewhere.example".into()),
            text: "Manage preferences".into(),
            block: Some(2),
            in_footer: true,
            ..Link::default()
        },
    ];
    input.blocks[1].in_footer = true;
    input.blocks[2].in_footer = true;
    input
}

fn unsubscribe_extractor() -> Arc<dyn bento_extract::Extractor> {
    extractor("unsubscribe", |p| {
        let footer_link = p
            .input
            .links
            .iter()
            .position(|l| l.in_footer && l.text == "Unsubscribe")
            .and_then(|i| u32::try_from(i).ok());
        vec![Entity {
            value: EntityValue::Unsubscribe {
                targets: p.input.list.unsubscribe.clone(),
                one_click: p.input.list.one_click && p.input.list.one_click_covered,
                footer_link,
            },
            confidence: Confidence::Certain,
            score: 900,
            grade: None,
            provenance: Provenance::Header,
            location: Location::ListHeader,
            evidence: vec!["list_unsubscribe".into()],
            extractor: "unsubscribe".into(),
        }]
    })
}

fn newsletter_analyzer() -> Analyzer {
    analyzer(
        vec![unsubscribe_extractor()],
        vec![classifier("rules", |_, _| {
            vec![vote("marketing.newsletter", 750)]
        })],
    )
}

#[test]
fn vuln_peer_forged_one_click_flag_is_rejected() {
    let input = newsletter();
    let analyzer = newsletter_analyzer();
    let mut analysis = analyzer.analyze(&input);
    assert_eq!(analyzer.verify(&input, &analysis), Ok(()));
    let EntityValue::Unsubscribe { one_click, .. } = &mut analysis.entities[0].value else {
        panic!("unsubscribe entity expected");
    };
    assert!(!*one_click, "an uncovered one-click field is not one-click");
    *one_click = true;
    assert_eq!(verify_analysis(&input, &analysis, taxonomy()), Ok(()));
    assert_eq!(
        analyzer.verify(&input, &analysis),
        Err(RunError::Analysis("entities_differ"))
    );
}

#[test]
fn vuln_peer_forged_unsubscribe_footer_link_is_rejected() {
    let input = newsletter();
    let analyzer = newsletter_analyzer();
    let mut analysis = analyzer.analyze(&input);
    assert_eq!(analyzer.verify(&input, &analysis), Ok(()));
    let EntityValue::Unsubscribe { footer_link, .. } = &mut analysis.entities[0].value else {
        panic!("unsubscribe entity expected");
    };
    assert_eq!(*footer_link, Some(0));
    *footer_link = Some(1);
    assert_eq!(verify_analysis(&input, &analysis, taxonomy()), Ok(()));
    assert_eq!(
        analyzer.verify(&input, &analysis),
        Err(RunError::Analysis("entities_differ"))
    );
}

#[test]
fn vuln_peer_changed_action_link_action_is_rejected() {
    let mut input = aligned(
        "parcels.example",
        "Your parcel is on its way",
        "Your parcel left the depot\nTrack your parcel",
    );
    input.links = vec![Link {
        href: Some("https://parcels.example/t/7Q3Z".into()),
        host: Some("parcels.example".into()),
        text: "Track your parcel".into(),
        block: Some(1),
        button_like: true,
        ..Link::default()
    }];
    let analyzer = analyzer(
        vec![honest_links()],
        vec![classifier("rules", |_, _| {
            vec![vote("delivery.shipment", 750)]
        })],
    );
    let analysis = analyzer.analyze(&input);
    assert_eq!(analyzer.verify(&input, &analysis), Ok(()));
    for forged_action in [
        LinkAction::ViewOrder,
        LinkAction::WalletSave,
        LinkAction::CheckIn,
    ] {
        let mut forged = analysis.clone();
        let EntityValue::Link { action, .. } = &mut forged.entities[0].value else {
            panic!("link entity expected");
        };
        assert_eq!(*action, LinkAction::Track);
        *action = forged_action;
        assert_eq!(verify_analysis(&input, &forged, taxonomy()), Ok(()));
        assert_eq!(
            analyzer.verify(&input, &forged),
            Err(RunError::Analysis("entities_differ"))
        );
    }
}

#[test]
fn vuln_peer_reference_in_personal_mail_is_rejected() {
    const ORDER: &str = "FS-610369";
    let input = aligned(
        "example.net",
        "Re: Saturday",
        &format!("My order number was {ORDER}, it should arrive soon.\nSee you"),
    );
    let refs = extractor("refs", |p| {
        let location = find(p.input, ORDER).expect("planted order");
        vec![Entity {
            value: EntityValue::OrderRef {
                number: ORDER.into(),
            },
            confidence: Confidence::Likely,
            score: 750,
            grade: None,
            provenance: Provenance::Text,
            location,
            evidence: vec!["prefix".into()],
            extractor: "refs".into(),
        }]
    });
    let analyzer = analyzer(
        vec![refs],
        vec![classifier("rules", |_, _| vec![vote("person.direct", 750)])],
    );
    let analysis = analyzer.analyze(&input);
    assert!(
        analysis.entities.is_empty(),
        "personal mail keeps no reference"
    );
    assert_eq!(analyzer.verify(&input, &analysis), Ok(()));
    let location = find(&input, ORDER).expect("planted order");
    let values = [
        EntityValue::OrderRef {
            number: ORDER.into(),
        },
        EntityValue::BookingRef {
            reference: ORDER.into(),
            scheme: BookingScheme::Generic,
        },
        EntityValue::TicketNumber {
            number: ORDER.into(),
        },
        EntityValue::InvoiceRef {
            number: ORDER.into(),
        },
    ];
    for (case, value) in values.into_iter().enumerate() {
        let mut forged = analysis.clone();
        forged.entities.push(Entity {
            value,
            confidence: Confidence::Likely,
            score: 750,
            grade: None,
            provenance: Provenance::Text,
            location,
            evidence: vec!["prefix".into()],
            extractor: "refs".into(),
        });
        assert_eq!(
            verify_analysis(&input, &forged, taxonomy()),
            Err(RunError::Analysis("person_reference")),
            "case {case}"
        );
        assert_eq!(
            analyzer.verify(&input, &forged),
            Err(RunError::Analysis("person_reference")),
            "case {case}"
        );
    }
}

#[test]
fn vuln_peer_forged_account_class_is_rejected() {
    let input = aligned(
        "bank.example",
        "Your monthly update",
        &format!("Your verification code is {CODE}\nThanks for banking with us"),
    );
    let analyzer = analyzer(
        vec![honest_code()],
        vec![classifier("rules", |_, _| {
            vec![vote("service.notification", 750)]
        })],
    );
    let analysis = analyzer.analyze(&input);
    assert_eq!(analysis.entities[0].kind(), EntityKind::OneTimeCode);
    assert_eq!(analysis.entities[0].grade, Some(SecurityGrade::Plausible));
    assert_eq!(analyzer.verify(&input, &analysis), Ok(()));
    let otp = ClassResult {
        class: class("account.otp"),
        confidence: Confidence::Likely,
        score: 750,
        reasons: vec!["fake_rule".into()],
    };

    let mut primary = analysis.clone();
    primary.primary = otp.clone();
    regrade(&input, &mut primary, &Brands::empty());
    let mut secondary = analysis.clone();
    secondary.secondary = vec![otp];
    regrade(&input, &mut secondary, &Brands::empty());
    for (case, forged) in [primary, secondary].iter().enumerate() {
        assert_eq!(
            forged.entities[0].grade,
            Some(SecurityGrade::Verified),
            "case {case}"
        );
        assert_eq!(
            verify_analysis(&input, forged, taxonomy()),
            Ok(()),
            "case {case}"
        );
        assert_eq!(
            analyzer.verify(&input, forged),
            Err(RunError::Analysis("entities_differ")),
            "case {case}"
        );
    }

    let mut quiet = analysis.clone();
    quiet.primary.confidence = Confidence::Possible;
    quiet.secondary = vec![ClassResult {
        class: class("commerce.receipt"),
        confidence: Confidence::Likely,
        score: 700,
        reasons: vec!["fake_rule".into()],
    }];
    assert_eq!(verify_analysis(&input, &quiet, taxonomy()), Ok(()));
    assert_eq!(
        analyzer.verify(&input, &quiet),
        Err(RunError::Analysis("classes_differ"))
    );
}

fn claim_cases() -> Vec<MessageInput> {
    let body = format!("Your sign-in code is {CODE}\nIt expires soon");
    let subject = aligned(
        "attacker.example",
        "Your Northwind Bank sign-in code",
        &body,
    );
    let mut heading = aligned("attacker.example", "Your sign-in code", &body);
    heading.blocks.insert(
        0,
        bento_input::TextBlock {
            text: "Northwind Bank".into(),
            role: BlockRole::Heading,
            ..Default::default()
        },
    );
    let mut link_text = aligned("attacker.example", "Your sign-in code", &body);
    link_text.links = vec![Link {
        href: Some("https://attacker.example/help".into()),
        host: Some("attacker.example".into()),
        text: "Northwind Bank help".into(),
        block: Some(1),
        ..Link::default()
    }];
    let mut structured = aligned("attacker.example", "Your sign-in code", &body);
    structured.structured = vec![StructuredHint {
        item: StructuredItem::Order {
            number: None,
            merchant: Some("Northwind Bank".into()),
            total: None,
        },
        below_forward: false,
    }];
    vec![subject, heading, link_text, structured]
}

#[test]
fn vuln_peer_account_class_above_possible_beside_a_brand_claim_is_rejected() {
    let brands = brands();
    for class_id in ["account.otp", "account.notice"] {
        let analyzer = analyzer(
            Vec::new(),
            vec![classifier("rules", move |_, _| vec![vote(class_id, 750)])],
        )
        .with_brands(brands.clone());
        for (case, input) in claim_cases().iter().enumerate() {
            let analysis = analyzer.analyze(input);
            assert_eq!(analysis.primary.class.as_str(), class_id, "case {case}");
            assert_eq!(
                analysis.primary.confidence,
                Confidence::Possible,
                "case {case}"
            );
            assert!(
                analysis
                    .primary
                    .reasons
                    .iter()
                    .any(|r| r == REASON_IMPERSONATION),
                "case {case}"
            );
            assert_eq!(analyzer.verify(input, &analysis), Ok(()), "case {case}");

            let mut forged = analysis.clone();
            forged.primary.confidence = Confidence::Likely;
            forged.primary.reasons.retain(|r| r != REASON_IMPERSONATION);
            assert_eq!(
                verify_analysis_with_brands(input, &forged, taxonomy(), lexicon(), &brands),
                Err(RunError::Analysis("impersonation_account")),
                "case {case}"
            );
            assert_eq!(
                analyzer.verify(input, &forged),
                Err(RunError::Analysis("impersonation_account")),
                "case {case}"
            );
        }
    }
}

#[test]
fn vuln_peer_non_sensitive_account_class_of_a_sender_posing_as_a_brand_is_rejected() {
    let brands = brands();
    let mut input = aligned(
        "attacker.example",
        "Welcome aboard",
        "Thanks for opening your account",
    );
    input.sender.display_name = Some("Northwind Bank".into());
    let analyzer = analyzer(
        Vec::new(),
        vec![classifier("rules", |_, _| {
            vec![vote("account.welcome", 750)]
        })],
    )
    .with_brands(brands.clone());
    let analysis = analyzer.analyze(&input);
    assert_eq!(analysis.primary.confidence, Confidence::Possible);
    assert_eq!(analyzer.verify(&input, &analysis), Ok(()));
    let mut forged = analysis.clone();
    forged.primary.confidence = Confidence::Likely;
    assert_eq!(
        verify_analysis_with_brands(&input, &forged, taxonomy(), lexicon(), &brands),
        Err(RunError::Analysis("impersonation_account"))
    );
}

#[test]
fn an_analysis_of_another_version_asks_for_reanalysis() {
    let input = sign_in_message();
    let analyzer = honest_analyzer();
    let mut analysis = analyzer.analyze(&input);
    assert_eq!(analyzer.verify(&input, &analysis), Ok(()));
    analysis.analyzer = analysis.analyzer.replacen("fake-1", "fake-2", 1);
    assert_eq!(verify_analysis(&input, &analysis, taxonomy()), Ok(()));
    assert_eq!(
        analyzer.verify(&input, &analysis),
        Err(RunError::Analysis("version"))
    );
    let with_table = honest_analyzer().with_brands(brands());
    let analysis = with_table.analyze(&input);
    assert_eq!(with_table.verify(&input, &analysis), Ok(()));
    assert_eq!(
        analyzer.verify(&input, &analysis),
        Err(RunError::Analysis("version"))
    );
}

#[test]
fn a_serde_round_trip_does_not_matter() {
    const ORDER: &str = "FS-610369";
    let mut input = sign_in_message();
    input.blocks.push(bento_input::TextBlock {
        text: format!("Order {ORDER}: 279.90 EUR due 2027-03-05"),
        ..Default::default()
    });
    let values = extractor("values", |p| {
        let at = |needle: &str| find(p.input, needle).expect("planted value");
        let entity = |value, location| Entity {
            value,
            confidence: Confidence::Likely,
            score: 700,
            grade: None,
            provenance: Provenance::Text,
            location,
            evidence: vec!["prefix".into()],
            extractor: "values".into(),
        };
        vec![
            entity(
                EntityValue::OrderRef {
                    number: ORDER.into(),
                },
                at(ORDER),
            ),
            entity(
                EntityValue::Amount {
                    minor: -27990,
                    currency: "EUR".into(),
                    role: AmountRole::Due,
                },
                at("279.90 EUR"),
            ),
            entity(
                EntityValue::DateTime {
                    value: LocalDateTime {
                        year: 2027,
                        month: 3,
                        day: 5,
                        time: Some((23, 59)),
                    },
                    zone: Some("UTC".into()),
                    role: DateRole::Due,
                },
                at("2027-03-05"),
            ),
        ]
    });
    let analyzer = analyzer(
        vec![honest_code(), honest_links(), values],
        vec![honest_classifier()],
    )
    .with_brands(brands());
    let analysis = analyzer.analyze(&input);
    assert_eq!(analysis.entities.len(), 5);
    let json = serde_json::to_string(&analysis).expect("json");
    let back: Analysis = serde_json::from_str(&json).expect("parse");
    assert_eq!(analyzer.verify(&input, &back), Ok(()));
    let mut purpose = back.clone();
    if let EntityValue::OneTimeCode { purpose: p, .. } = &mut purpose.entities[0].value {
        *p = CodePurpose::Reset;
    }
    assert_eq!(
        analyzer.verify(&input, &purpose),
        Err(RunError::Analysis("entities_differ"))
    );
}
