//! The runner with a brands table: impersonation, lookalike destinations and unverified brand
//! claims lower grades and cap `account.*` classes; the runner's QUESTIONS 31 and 33 rules
//! (values dropped from personal mail, sign-in links of magic-link mail).

mod common;

use std::sync::Arc;

use bento_classify::ClassResult;
use bento_extract::{
    Confidence, Entity, EntityKind, EntityValue, LinkAction, Provenance, SecurityGrade,
};
use bento_input::{Link, MessageInput, Trust};
use bento_run::{
    Brands, RunError, grade, grade_with_brands, verify_analysis_with, verify_analysis_with_brands,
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

fn otp() -> ClassResult {
    ClassResult {
        class: class("account.otp"),
        confidence: Confidence::Likely,
        score: 750,
        reasons: Vec::new(),
    }
}

fn impersonating(domain: &str) -> MessageInput {
    let mut input = sign_in_message();
    input.sender.display_name = Some("Northwind Bank".into());
    input.sender.address = Some(format!("alerts@{domain}"));
    input.sender.domain = Some(domain.into());
    input.sender.registrable_domain = Some(domain.into());
    input.auth.trust = Trust::Aligned {
        domain: domain.into(),
    };
    input.auth.dkim_pass_domains = vec![domain.into()];
    input
}

fn code_of(input: &MessageInput) -> Entity {
    code_entity(
        "code",
        CODE,
        find(input, CODE).expect("planted code"),
        Confidence::Likely,
        850,
    )
}

fn grade_of(analysis: &bento_run::Analysis, kind: EntityKind) -> Option<SecurityGrade> {
    analysis
        .entities
        .iter()
        .find(|e| e.kind() == kind)
        .and_then(|e| e.grade)
}

#[test]
fn the_brand_itself_stays_verified() {
    let analyzer = honest_analyzer().with_brands(brands());
    let mut input = sign_in_message();
    input.sender.display_name = Some("Northwind Bank".into());
    let analysis = analyzer.analyze(&input);
    assert_eq!(analysis.primary.class.as_str(), "account.otp");
    assert_eq!(analysis.primary.confidence, Confidence::Likely);
    assert_eq!(
        grade_of(&analysis, EntityKind::OneTimeCode),
        Some(SecurityGrade::Verified)
    );
    assert!(analyzer.verify(&input, &analysis).is_ok());
}

#[test]
fn vuln_display_name_impersonation_from_an_aligned_domain() {
    let analyzer = honest_analyzer().with_brands(brands());
    let input = impersonating("login-notice.example");
    let analysis = analyzer.analyze(&input);
    assert_eq!(analysis.primary.class.as_str(), "account.otp");
    assert_eq!(analysis.primary.confidence, Confidence::Possible);
    assert!(
        analysis
            .primary
            .reasons
            .iter()
            .any(|r| r == "impersonation")
    );
    assert_eq!(
        grade_of(&analysis, EntityKind::OneTimeCode),
        Some(SecurityGrade::Suspicious)
    );
    assert!(analyzer.verify(&input, &analysis).is_ok());
    assert!(
        verify_analysis_with_brands(&input, &analysis, taxonomy(), lexicon(), &brands()).is_ok()
    );
    assert_eq!(
        verify_analysis_with(&input, &analysis, taxonomy(), lexicon()),
        Err(RunError::Analysis("grade")),
        "an analysis made with a table is checked with the same table"
    );
    let steps = analyzer.explain(&input);
    assert!(
        steps
            .iter()
            .any(|(id, s)| id == "run" && s.rule == "impersonation")
    );
}

#[test]
fn vuln_lookalike_sender_domain() {
    let analyzer = honest_analyzer().with_brands(brands());
    let mut input = impersonating("bank.test");
    input.sender.display_name = None;
    let analysis = analyzer.analyze(&input);
    assert_eq!(
        grade_of(&analysis, EntityKind::OneTimeCode),
        Some(SecurityGrade::Suspicious)
    );
}

#[test]
fn vuln_lookalike_destination() {
    let brands = brands();
    let mut input = sign_in_message();
    input.links = vec![Link {
        href: Some("https://bank.example.attacker.example/reset".into()),
        host: Some("bank.example.attacker.example".into()),
        text: "Reset password".into(),
        block: Some(1),
        button_like: true,
        ..Link::default()
    }];
    let link = link_entity("links", &input, 0, LinkAction::PasswordReset, 850);
    let bill = ClassResult {
        class: class("finance.bill"),
        ..otp()
    };
    assert_eq!(
        grade_with_brands(&input, &link, &[], &bill, &[otp()], true, &brands),
        Some(SecurityGrade::Suspicious)
    );
    assert_eq!(
        grade(&input, &link, &[], &bill, &[otp()], true),
        Some(SecurityGrade::Plausible)
    );
}

#[test]
fn vuln_unverified_sender_claiming_a_brand() {
    let brands = brands();
    let mut input = sign_in_message();
    input.sender.display_name = Some("Northwind Bank".into());
    input.auth.trust = Trust::Unverified;
    input.auth.dkim_pass_domains.clear();
    let code = code_of(&input);
    assert_eq!(
        grade_with_brands(&input, &code, &[], &otp(), &[], true, &brands),
        Some(SecurityGrade::Suspicious)
    );
    assert_eq!(
        grade(&input, &code, &[], &otp(), &[], true),
        Some(SecurityGrade::Plausible)
    );
}

#[test]
fn the_empty_table_grades_as_grade_does() {
    let input = impersonating("login-notice.example");
    let code = code_of(&input);
    assert_eq!(
        grade_with_brands(&input, &code, &[], &otp(), &[], true, &Brands::empty()),
        grade(&input, &code, &[], &otp(), &[], true)
    );
}

#[test]
fn the_version_names_a_non_empty_table_once() {
    let plain = honest_analyzer();
    assert!(!plain.version().contains("brands="));
    let with = honest_analyzer().with_brands(brands());
    let expected = format!("{};brands={}", plain.version(), brands().version());
    assert_eq!(with.version(), expected);
    let twice = honest_analyzer()
        .with_brands(brands())
        .with_brands(brands());
    assert_eq!(twice.version(), expected);
    let back = honest_analyzer()
        .with_brands(brands())
        .with_brands(Arc::new(Brands::empty()));
    assert_eq!(back.version(), plain.version());
}

fn person_classifier() -> Arc<dyn bento_classify::Classifier> {
    classifier("rules", |_, _| vec![vote("person.direct", 750)])
}

#[test]
fn personal_mail_keeps_no_heuristic_code_or_reference() {
    let order = extractor("refs", |p| {
        let location = find(p.input, "FS-610369").expect("planted order");
        vec![Entity {
            value: EntityValue::OrderRef {
                number: "FS-610369".into(),
            },
            confidence: Confidence::Likely,
            score: 700,
            grade: None,
            provenance: Provenance::Text,
            location,
            evidence: vec!["prefix".into()],
            extractor: "refs".into(),
        }]
    });
    let analyzer = analyzer(vec![honest_code(), order], vec![person_classifier()]);
    let input = bento_extract::testing::aligned(
        "example.net",
        "Re: Saturday",
        &format!("The code is {CODE}, my order number was FS-610369.\nSee you"),
    );
    let analysis = analyzer.analyze(&input);
    assert_eq!(analysis.primary.class.as_str(), "person.direct");
    assert!(analysis.entities.is_empty(), "person mail keeps neither");
    assert!(analyzer.verify(&input, &analysis).is_ok());
    let steps = analyzer.explain(&input);
    assert_eq!(
        steps
            .iter()
            .filter(|(_, s)| s.rule == "person_value_dropped")
            .count(),
        2
    );

    let mut forged = analysis.clone();
    forged.entities.push(code_of(&input));
    assert_eq!(
        analyzer.verify(&input, &forged),
        Err(RunError::Analysis("person_code"))
    );
}

#[test]
fn a_sign_in_link_in_magic_link_mail_is_a_magic_sign_in() {
    let magic = classifier("rules", |_, _| vec![vote("account.magic_link", 800)]);
    let analyzer = analyzer(vec![honest_links()], vec![magic]);
    let mut input = sign_in_message();
    input.links[0].text = "Sign in".into();
    let analysis = analyzer.analyze(&input);
    let action = analysis.entities.iter().find_map(|e| match &e.value {
        EntityValue::Link { action, .. } => Some(*action),
        _ => None,
    });
    assert_eq!(action, Some(LinkAction::MagicSignIn));
    assert!(analyzer.verify(&input, &analysis).is_ok());

    let otp_mail = analyzer_with_otp_class();
    let analysis = otp_mail.analyze(&input);
    let action = analysis.entities.iter().find_map(|e| match &e.value {
        EntityValue::Link { action, .. } => Some(*action),
        _ => None,
    });
    assert_eq!(action, Some(LinkAction::SignIn), "only magic-link mail");
}

fn analyzer_with_otp_class() -> bento_run::Analyzer {
    analyzer(
        vec![honest_links()],
        vec![classifier("rules", |_, _| vec![vote("account.otp", 800)])],
    )
}
