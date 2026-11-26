//! The standard composition with a brands table: the brand's own mail stays `Verified`, while a
//! display-name or lookalike-sender impersonation from the attacker's own aligned domain is
//! `Suspicious` and capped at `Possible` (SECURITY K1, K5).

use std::sync::Arc;

use bento::{
    Brands, Confidence, EntityValue, MessageInput, SecurityGrade, Trust, standard,
    standard_with_brands, verify_analysis_with_brands,
};
use bento_extract::testing::aligned;

const CODE: &str = "731846";

fn table() -> Arc<Brands> {
    Arc::new(
        Brands::parse(
            "format = \"bento-brands/1\"\n[[brand]]\nid = \"northwind-bank\"\nnames = [\"Northwind Bank\", \"Нортвинд Банк\"]\ndomains = [\"northwind-bank.example\"]\n",
        )
        .expect("table"),
    )
}

fn otp_from(domain: &str) -> MessageInput {
    let mut input = aligned(
        domain,
        "Your Northwind Bank sign-in code",
        &format!(
            "Hello,\nUse this code to sign in to Northwind Bank:\n{CODE}\nThis code will expire in 10 minutes. Do not share it with anyone."
        ),
    );
    if let Some(block) = input.blocks.get_mut(2) {
        block.emphasis = true;
    }
    input.sender.display_name = Some("Northwind Bank".into());
    input
}

fn code_grade(analysis: &bento::Analysis) -> Option<SecurityGrade> {
    analysis.entities.iter().find_map(|e| match &e.value {
        EntityValue::OneTimeCode { code, .. } if code == CODE => e.grade,
        _ => None,
    })
}

#[test]
fn the_version_names_the_table() {
    let plain = standard().expect("standard").version();
    let with = standard_with_brands(table()).expect("standard").version();
    assert_eq!(with, format!("{plain};brands={}", table().version()));
}

#[test]
fn the_brands_own_mail_stays_verified() {
    let analyzer = standard_with_brands(table()).expect("standard");
    let input = otp_from("northwind-bank.example");
    let analysis = analyzer.analyze(&input);
    assert_eq!(analysis.primary.class.as_str(), "account.otp");
    assert!(analysis.primary.confidence >= Confidence::Likely);
    assert_eq!(code_grade(&analysis), Some(SecurityGrade::Verified));
    assert!(analyzer.verify(&input, &analysis).is_ok());
}

#[test]
fn vuln_display_name_impersonation_otp_is_suspicious() {
    let analyzer = standard_with_brands(table()).expect("standard");
    let input = otp_from("login-notice.example");
    let analysis = analyzer.analyze(&input);
    assert_eq!(analysis.primary.class.as_str(), "account.otp");
    assert_eq!(analysis.primary.confidence, Confidence::Possible);
    assert_eq!(code_grade(&analysis), Some(SecurityGrade::Suspicious));
    let taxonomy = bento::Taxonomy::embedded().expect("taxonomy");
    let lexicon = bento::Lexicon::embedded().expect("lexicon");
    assert!(verify_analysis_with_brands(&input, &analysis, taxonomy, lexicon, &table()).is_ok());
    let without = standard().expect("standard").analyze(&input);
    assert_eq!(
        code_grade(&without),
        Some(SecurityGrade::Verified),
        "without a table the check cannot fire, which is why hosts pass one"
    );
}

#[test]
fn vuln_lookalike_sender_otp_is_suspicious() {
    let analyzer = standard_with_brands(table()).expect("standard");
    for domain in ["northwind-bank-secure.test", "northwlnd-bank.example"] {
        let mut input = otp_from(domain);
        input.sender.display_name = None;
        let analysis = analyzer.analyze(&input);
        assert_eq!(code_grade(&analysis), Some(SecurityGrade::Suspicious));
    }
}

#[test]
fn vuln_unverified_sender_naming_the_brand_is_suspicious() {
    let analyzer = standard_with_brands(table()).expect("standard");
    let mut input = otp_from("northwind-bank.example");
    input.auth.trust = Trust::Unverified;
    input.auth.dkim_pass_domains.clear();
    let analysis = analyzer.analyze(&input);
    assert_eq!(code_grade(&analysis), Some(SecurityGrade::Suspicious));
}
