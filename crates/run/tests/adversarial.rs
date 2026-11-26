//! Regressions of the 2026-11-25 adversarial review: each `vuln_*` test is an attack that once
//! gave a `Verified` grade, a class above its gate or an accepted forged analysis.

mod common;

use std::sync::Arc;

use bento_classify::{ClassResult, REASON_IMPERSONATION};
use bento_extract::testing::aligned;
use bento_extract::{Confidence, Entity, EntityValue, LinkAction, Provenance, SecurityGrade};
use bento_input::{Link, MessageInput};
use bento_run::{
    Analysis, Analyzer, Brands, Outcome, RunError, grade, grade_with_brands, verify_analysis,
};
use common::*;

use SecurityGrade::{Plausible, Suspicious, Verified};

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

fn result(id: &str) -> ClassResult {
    ClassResult {
        class: class(id),
        confidence: Confidence::Likely,
        score: 750,
        reasons: Vec::new(),
    }
}

fn certain(mut entity: Entity) -> Entity {
    entity.confidence = Confidence::Certain;
    entity.score = 1000;
    entity
}

fn regrade(input: &MessageInput, analysis: &mut Analysis) {
    let full = matches!(analysis.language.as_deref(), Some("en" | "ru"));
    let (primary, secondary) = (analysis.primary.clone(), analysis.secondary.clone());
    let entities = analysis.entities.clone();
    for entity in &mut analysis.entities {
        entity.grade = grade(input, entity, &entities, &primary, &secondary, full);
    }
}

fn reset_link(host: &str, text: &str) -> MessageInput {
    let mut input = aligned(
        "bank.example",
        "Reset your password",
        "Someone asked to reset your password\nReset password",
    );
    input.links = vec![Link {
        href: Some(format!("https://{host}/reset?t=1")),
        host: Some(host.into()),
        text: text.into(),
        block: Some(1),
        button_like: true,
        ..Link::default()
    }];
    input
}

fn reset_grade(input: &MessageInput) -> Option<SecurityGrade> {
    let entity = certain(link_entity(
        "links",
        input,
        0,
        LinkAction::PasswordReset,
        1000,
    ));
    grade(
        input,
        &entity,
        &[],
        &result("account.password_reset"),
        &[],
        true,
    )
}

fn code_at(code: &str, needle: &str) -> Analyzer {
    let (code, needle) = (code.to_string(), needle.to_string());
    analyzer(
        vec![common::extractor("code", move |p| {
            find(p.input, &needle)
                .map(|location| code_entity("code", &code, location, Confidence::Likely, 850))
                .into_iter()
                .collect()
        })],
        vec![honest_classifier()],
    )
}

#[test]
fn a_clear_https_link_with_a_label_is_verified() {
    assert_eq!(
        reset_grade(&reset_link("accounts.bank.example", "Reset password")),
        Some(Verified)
    );
}

#[test]
fn vuln_image_only_security_link_is_never_verified() {
    let mut input = reset_link("accounts.bank.example", "Reset password");
    input.links[0].text_is_alt = true;
    assert_eq!(reset_grade(&input), Some(Plausible));
}

#[test]
fn vuln_security_link_without_a_visible_label_is_never_verified() {
    for text in ["", "→", "  "] {
        let input = reset_link("accounts.bank.example", text);
        assert_eq!(
            reset_grade(&input),
            Some(Plausible),
            "label {:?}",
            text.len()
        );
    }
}

#[test]
fn vuln_plain_http_security_link_is_never_verified() {
    let mut input = reset_link("accounts.bank.example", "Reset password");
    input.links[0].href = Some("http://accounts.bank.example/reset?t=1".into());
    assert_eq!(reset_grade(&input), Some(Plausible));
    input.links[0].href = Some("HTTPS://accounts.bank.example/reset?t=1".into());
    input.links[0].host = None;
    assert_ne!(reset_grade(&input), Some(Verified));
}

#[test]
fn vuln_lookalike_host_hidden_behind_an_unwrapped_host_is_suspicious() {
    let input = reset_link("northwind-bank-secure.example", "Reset password");
    let mut entity = certain(link_entity(
        "links",
        &input,
        0,
        LinkAction::PasswordReset,
        1000,
    ));
    let table = Brands::parse(
        "format = \"bento-brands/1\"\n[[brand]]\nid = \"northwind-bank\"\nnames = [\"Northwind Bank\"]\ndomains = [\"northwind-bank.example\", \"bank.example\"]\n",
    )
    .expect("table");
    if let EntityValue::Link { destination, .. } = &mut entity.value {
        destination.unwrapped_host = Some("accounts.bank.example".into());
    }
    assert_eq!(
        grade_with_brands(
            &input,
            &entity,
            &[],
            &result("account.password_reset"),
            &[],
            true,
            &table
        ),
        Some(Suspicious)
    );
}

#[test]
fn vuln_peer_unwrapped_host_lie_is_rejected_by_the_analyzer() {
    let input = reset_link("evil.example", "Reset password");
    let analyzer = honest_analyzer();
    let mut analysis = analyzer.analyze(&input);
    assert_eq!(analyzer.verify(&input, &analysis), Ok(()));
    assert_eq!(analysis.entities[0].grade, Some(Suspicious));
    for entity in &mut analysis.entities {
        if let EntityValue::Link { destination, .. } = &mut entity.value {
            destination.unwrapped_host = Some("bank.example".into());
        }
        *entity = certain(entity.clone());
    }
    regrade(&input, &mut analysis);
    assert_eq!(analysis.entities[0].grade, Some(Verified));
    assert_eq!(
        analyzer.verify(&input, &analysis),
        Err(RunError::Analysis("entities_differ"))
    );
}

#[test]
fn vuln_peer_raised_confidence_and_dropped_evidence_are_rejected_by_the_analyzer() {
    let input = sign_in_message();
    let analyzer = honest_analyzer();
    let mut analysis = analyzer.analyze(&input);
    assert_eq!(analyzer.verify(&input, &analysis), Ok(()));
    let mut raised = analysis.clone();
    raised.entities[0] = certain(raised.entities[0].clone());
    regrade(&input, &mut raised);
    assert_eq!(
        analyzer.verify(&input, &raised),
        Err(RunError::Analysis("entities_differ"))
    );
    analysis.entities[0].evidence.clear();
    assert_eq!(
        analyzer.verify(&input, &analysis),
        Err(RunError::Analysis("entities_differ"))
    );
}

#[test]
fn vuln_peer_destination_hosts_must_be_domains() {
    let input = reset_link("accounts.bank.example", "Reset password");
    let analyzer = honest_analyzer();
    for bad in ["not a host".to_string(), "a".repeat(300), String::new()] {
        for field in 0..2 {
            let mut analysis = analyzer.analyze(&input);
            if let EntityValue::Link { destination, .. } = &mut analysis.entities[0].value {
                if field == 0 {
                    destination.unwrapped_host = Some(bad.clone());
                } else {
                    destination.text_host = Some(bad.clone());
                }
            }
            regrade(&input, &mut analysis);
            assert_eq!(
                verify_analysis(&input, &analysis, taxonomy()),
                Err(RunError::Analysis("destination")),
                "field {field}"
            );
        }
    }
}

#[test]
fn vuln_origin_bound_line_relabelled_as_text_keeps_its_origin() {
    let input = aligned(
        "bank.example",
        "Your sign-in code",
        &format!("Use this code to sign in\n@evil.example #{CODE}"),
    );
    let entity = certain(code_entity(
        "code",
        CODE,
        find(&input, CODE).expect("code"),
        Confidence::Certain,
        1000,
    ));
    assert_eq!(entity.provenance, Provenance::Text);
    assert_eq!(
        grade(&input, &entity, &[], &result("account.otp"), &[], true),
        Some(Plausible)
    );
    let mut unverified = input.clone();
    unverified.auth.trust = bento_input::Trust::Unverified;
    assert_eq!(
        grade(&unverified, &entity, &[], &result("account.otp"), &[], true),
        Some(Suspicious)
    );

    let analyzer = analyzer(
        vec![common::extractor("code", move |p| {
            find(p.input, CODE)
                .map(|l| certain(code_entity("code", CODE, l, Confidence::Certain, 1000)))
                .into_iter()
                .collect()
        })],
        vec![honest_classifier()],
    );
    let mut analysis = analyzer.analyze(&input);
    assert_eq!(analysis.entities[0].grade, Some(Plausible));
    analysis.entities[0].grade = Some(Verified);
    assert_eq!(
        verify_analysis(&input, &analysis, taxonomy()),
        Err(RunError::Analysis("grade"))
    );
}

#[test]
fn vuln_peer_code_case_change_is_rejected() {
    let input = aligned(
        "bank.example",
        "Your sign-in code",
        "Use this code to sign in: AbX7cD",
    );
    let analyzer = code_at("AbX7cD", "AbX7cD");
    let mut analysis = analyzer.analyze(&input);
    assert_eq!(verify_analysis(&input, &analysis, taxonomy()), Ok(()));
    if let EntityValue::OneTimeCode { code, .. } = &mut analysis.entities[0].value {
        *code = "abx7cd".into();
    }
    assert_eq!(
        verify_analysis(&input, &analysis, taxonomy()),
        Err(RunError::Analysis("code_text"))
    );
}

#[test]
fn vuln_code_shown_differently_from_its_text_is_dropped() {
    for (text, shown) in [
        ("Your code is 𝟒𝟖𝟐𝟗𝟏𝟑", "482913"),
        ("Your code is ⁴⁸²⁹¹³", "482913"),
        ("Your code is ㎢4829", "KM24829"),
    ] {
        let input = aligned("bank.example", "Your sign-in code", text);
        let needle = text.trim_start_matches("Your code is ");
        let analysis = code_at(shown, needle).analyze(&input);
        assert!(
            analysis.entities.is_empty(),
            "a code shown otherwise than written stays"
        );
        assert_eq!(
            analysis.outcome,
            Outcome::Partial {
                failed: vec!["code:code_text".into()]
            }
        );
    }
    let input = aligned(
        "bank.example",
        "Your sign-in code",
        "Your code is ４８２ ９１３",
    );
    let analysis = code_at("482913", "４８２ ９１３").analyze(&input);
    assert_eq!(analysis.outcome, Outcome::Complete);
    assert_eq!(analysis.entities.len(), 1);
}

#[test]
fn vuln_impersonated_sensitive_class_is_capped() {
    let mut input = aligned(
        "attacker.example",
        "Your statement is ready",
        "Your monthly statement is ready",
    );
    input.sender.display_name = Some("Northwind Bank".into());
    let analyzer = analyzer(
        Vec::new(),
        vec![common::classifier("rules", |_, _| {
            vec![vote("finance.statement", 800)]
        })],
    )
    .with_brands(brands());
    let mut analysis = analyzer.analyze(&input);
    assert_eq!(analysis.primary.class.as_str(), "finance.statement");
    assert_eq!(analysis.primary.confidence, Confidence::Possible);
    assert!(
        analysis
            .primary
            .reasons
            .iter()
            .any(|r| r == REASON_IMPERSONATION)
    );
    assert_eq!(analyzer.verify(&input, &analysis), Ok(()));
    analysis.primary.confidence = Confidence::Likely;
    assert_eq!(
        analyzer.verify(&input, &analysis),
        Err(RunError::Analysis("impersonation_sensitive"))
    );
}

#[test]
fn vuln_brand_named_beside_the_code_by_another_domain_is_suspicious() {
    let mut input = aligned(
        "attacker.example",
        "Your sign-in code",
        &format!("Use this code to sign in to Northwind Bank:\n{CODE}\nIt expires soon."),
    );
    input.blocks[1].emphasis = true;
    let analyzer = honest_analyzer().with_brands(brands());
    let analysis = analyzer.analyze(&input);
    let code = analysis
        .entities
        .iter()
        .find(|e| matches!(e.value, EntityValue::OneTimeCode { .. }))
        .expect("code");
    assert_eq!(code.grade, Some(Suspicious));
    assert_eq!(analyzer.verify(&input, &analysis), Ok(()));
    let steps = analyzer.explain(&input);
    assert!(
        steps
            .iter()
            .any(|(id, s)| id == "run" && s.rule == "suspicious:nearby_claim")
    );

    let own = aligned(
        "bank.example",
        "Your sign-in code",
        &format!("Use this code to sign in to Northwind Bank:\n{CODE}\nIt expires soon."),
    );
    let analysis = analyzer.analyze(&own);
    assert!(analysis.entities.iter().any(|e| e.grade == Some(Verified)));
}

#[test]
fn the_analyzer_accepts_its_own_output() {
    let analyzer = honest_analyzer().with_brands(brands());
    for input in [
        sign_in_message(),
        reset_link("evil.example", "Reset password"),
        reset_link("accounts.bank.example", "Reset password"),
        aligned("shop.example", "Big sale", &format!("Use code {CODE}")),
    ] {
        let analysis = analyzer.analyze(&input);
        assert_eq!(analyzer.verify(&input, &analysis), Ok(()));
    }
}

#[test]
fn vuln_peer_invented_track_url_is_rejected_by_the_analyzer() {
    const NUMBER: &str = "1Z999AA10123456784";
    let input = aligned(
        "parcels.example",
        "Your parcel is on its way",
        &format!("Tracking number: {NUMBER}"),
    );
    let analyzer = analyzer(
        vec![common::extractor("parcel", |p| {
            find(p.input, NUMBER)
                .map(|location| Entity {
                    value: EntityValue::Tracking {
                        carrier: "ups".into(),
                        number: NUMBER.into(),
                        track_url: Some(format!("https://carrier.example/track?n={NUMBER}")),
                    },
                    confidence: Confidence::Likely,
                    score: 800,
                    grade: None,
                    provenance: Provenance::Text,
                    location,
                    evidence: vec!["check_digit".into()],
                    extractor: "parcel".into(),
                })
                .into_iter()
                .collect()
        })],
        vec![honest_classifier()],
    );
    let mut analysis = analyzer.analyze(&input);
    assert_eq!(analyzer.verify(&input, &analysis), Ok(()));
    if let EntityValue::Tracking { track_url, .. } = &mut analysis.entities[0].value {
        *track_url = Some("https://evil.example/track".into());
    }
    assert_eq!(verify_analysis(&input, &analysis, taxonomy()), Ok(()));
    assert_eq!(
        analyzer.verify(&input, &analysis),
        Err(RunError::Analysis("entities_differ"))
    );
}

#[test]
fn vuln_punycode_or_userinfo_destination_without_the_pipeline_flag_is_suspicious() {
    let mut input = aligned(
        "xn--bcher-kva.example",
        "Reset your password",
        "Someone asked to reset your password\nReset password",
    );
    input.links = vec![Link {
        href: Some("https://xn--bcher-kva.example/reset?t=1".into()),
        host: Some("xn--bcher-kva.example".into()),
        text: "Reset password".into(),
        block: Some(1),
        button_like: true,
        ..Link::default()
    }];
    assert_eq!(reset_grade(&input), Some(Suspicious));

    let mut input = reset_link("accounts.bank.example", "Reset password");
    input.links[0].href = Some("https://secure-login@accounts.bank.example/reset?t=1".into());
    assert_eq!(reset_grade(&input), Some(Suspicious));
}
