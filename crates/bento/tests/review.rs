//! End-to-end regressions of the second, independent adversarial review (2026-11-25): each
//! `vuln_*` test is a message that passes `bento_input::verify` and once gave a `Verified`
//! one-time code or security link through the standard composition where SECURITY or EXTRACTION
//! says it must not be one. Failure messages carry case indices only.

use std::sync::Arc;

use bento::{
    Analysis, Analyzer, BlockRole, Brands, EntityValue, Link, MachineCode, MachineField,
    MessageInput, SecurityGrade, StructuredAction, StructuredHint, StructuredItem, TextBlock,
    standard, standard_with_brands, verify,
};
use bento_extract::testing::aligned;

const BANK: &str = "northwind-bank.example";
const ATTACKER: &str = "attacker.example";
const CODE: &str = "482913";

fn table() -> Arc<Brands> {
    Arc::new(
        Brands::parse(
            "format = \"bento-brands/1\"\n[[brand]]\nid = \"northwind-bank\"\nnames = [\"Northwind Bank\", \"Нортвинд Банк\"]\ndomains = [\"northwind-bank.example\"]\n",
        )
        .expect("table"),
    )
}

fn analyzed(analyzer: &Analyzer, input: &MessageInput, case: usize) -> Analysis {
    assert_eq!(verify(input), Ok(()), "case {case}: input must verify");
    let analysis = analyzer.analyze(input);
    assert_eq!(analyzer.verify(input, &analysis), Ok(()), "case {case}");
    analysis
}

fn code_grade(analysis: &Analysis) -> Option<SecurityGrade> {
    analysis.entities.iter().find_map(|e| match e.value {
        EntityValue::OneTimeCode { .. } => e.grade,
        _ => None,
    })
}

fn link_grades(analysis: &Analysis) -> Vec<Option<SecurityGrade>> {
    analysis
        .entities
        .iter()
        .filter(|e| matches!(e.value, EntityValue::Link { .. }) && e.is_security())
        .map(|e| e.grade)
        .collect()
}

fn link(href: &str, text: &str, block: u32) -> Link {
    Link {
        href: Some(href.into()),
        host: bento_input::href_host(href).map(str::to_ascii_lowercase),
        text: text.into(),
        block: Some(block),
        button_like: true,
        ..Link::default()
    }
}

/// A sign-in code mail whose brand name is written as `brand` in the display name, the subject
/// and the sentence before the code.
fn otp_naming(domain: &str, brand: &str) -> MessageInput {
    let mut input = aligned(
        domain,
        &format!("Your {brand} sign-in code"),
        &format!(
            "Hello,\nUse this code to sign in to {brand}:\n{CODE}\nThis code will expire in 10 minutes. Do not share it with anyone."
        ),
    );
    input.blocks[2].emphasis = true;
    input.sender.display_name = Some(brand.to_string());
    input
}

#[test]
fn the_brands_own_code_stays_verified() {
    let analyzer = standard_with_brands(table()).expect("standard");
    let analysis = analyzed(&analyzer, &otp_naming(BANK, "Northwind Bank"), 0);
    assert_eq!(code_grade(&analysis), Some(SecurityGrade::Verified));
}

#[test]
fn vuln_invisible_character_inside_a_brand_name_hides_the_claim() {
    let analyzer = standard_with_brands(table()).expect("standard");
    let marks = [
        '\u{200D}',
        '\u{200C}',
        '\u{034F}',
        '\u{206A}',
        '\u{115F}',
        '\u{3164}',
        '\u{FFA0}',
        '\u{FE0F}',
        '\u{180B}',
        '\u{E0100}',
    ];
    for (case, mark) in marks.into_iter().enumerate() {
        let brand = format!("North{mark}wind Bank");
        let analysis = analyzed(&analyzer, &otp_naming(ATTACKER, &brand), case);
        assert_eq!(
            code_grade(&analysis),
            Some(SecurityGrade::Suspicious),
            "case {case}"
        );
    }
}

#[test]
fn vuln_confusable_capitals_and_letters_hide_the_brand_name() {
    let analyzer = standard_with_brands(table()).expect("standard");
    let brands = [
        "NORT\u{0397}WIND BANK",
        "\u{039D}ORTHWIND BANK",
        "NORTHWI\u{039D}D BANK",
        "Nort\u{04BB}wind Bank",
        "\u{0274}\u{1D0F}\u{0280}\u{1D1B}\u{029C}\u{1D21}\u{026A}\u{0274}\u{1D05} \u{0299}\u{1D00}\u{0274}\u{1D0B}",
    ];
    for (case, brand) in brands.into_iter().enumerate() {
        let analysis = analyzed(&analyzer, &otp_naming(ATTACKER, brand), case);
        assert_eq!(
            code_grade(&analysis),
            Some(SecurityGrade::Suspicious),
            "case {case}"
        );
    }
}

fn code_then_brand(domain: &str) -> MessageInput {
    let mut input = aligned(
        domain,
        "Your sign-in code",
        &format!(
            "Hello,\nYour sign-in code:\n{CODE}\nUse it to sign in to Northwind Bank. It expires in 10 minutes."
        ),
    );
    input.blocks[2].emphasis = true;
    input
}

#[test]
fn vuln_brand_named_in_the_block_after_the_code_is_suspicious() {
    let analyzer = standard_with_brands(table()).expect("standard");
    let analysis = analyzed(&analyzer, &code_then_brand(ATTACKER), 0);
    assert_eq!(code_grade(&analysis), Some(SecurityGrade::Suspicious));
    let analysis = analyzed(&analyzer, &code_then_brand(BANK), 1);
    assert_eq!(code_grade(&analysis), Some(SecurityGrade::Verified));
}

fn machine_code_mail(domain: &str) -> MessageInput {
    let mut input = aligned(
        domain,
        "Your sign-in code",
        &format!(
            "Hello,\nUse this code to sign in to Northwind Bank:\n{CODE}\nThis code will expire in 10 minutes."
        ),
    );
    input.blocks[2].emphasis = true;
    input.machine_codes.push(MachineCode {
        field: MachineField::OneTimeCode,
        code: CODE.into(),
        origin: Some(domain.into()),
        covered: true,
    });
    input
}

#[test]
fn vuln_machine_header_code_beside_a_brand_name_is_suspicious() {
    let analyzer = standard_with_brands(table()).expect("standard");
    let analysis = analyzed(&analyzer, &machine_code_mail(ATTACKER), 0);
    assert_eq!(code_grade(&analysis), Some(SecurityGrade::Suspicious));
    let analysis = analyzed(&analyzer, &machine_code_mail(BANK), 1);
    assert_eq!(code_grade(&analysis), Some(SecurityGrade::Verified));
}

fn subject_code_mail(domain: &str) -> MessageInput {
    aligned(
        domain,
        &format!("Code: {CODE}, code: {CODE}, code: {CODE}, code: {CODE}"),
        "Hello,\nUse the code above to sign in to Northwind Bank.\nIt expires in 10 minutes.",
    )
}

#[test]
fn vuln_subject_code_with_a_brand_named_in_the_body_is_suspicious() {
    let analyzer = standard_with_brands(table()).expect("standard");
    let analysis = analyzed(&analyzer, &subject_code_mail(ATTACKER), 0);
    assert!(code_grade(&analysis).is_some());
    assert_ne!(code_grade(&analysis), Some(SecurityGrade::Verified));
}

fn heading(text: &str) -> TextBlock {
    TextBlock {
        text: text.into(),
        role: BlockRole::Heading,
        alone: true,
        ..TextBlock::default()
    }
}

fn reset_mail(links_before: usize, long_heading: bool) -> MessageInput {
    let mut input = aligned(
        ATTACKER,
        "Reset your password",
        "We received a request to reset your password.\nUseful pages\nReset password",
    );
    for i in 0..links_before {
        input.links.push(Link {
            button_like: false,
            ..link(&format!("https://attacker.example/help/{i}"), "Help", 1)
        });
    }
    let mut reset = link(
        "https://attacker.example/reset/7Q3Z",
        "Reset password at Northwind Bank",
        2,
    );
    reset.aria_label = Some("Reset password".into());
    input.links.push(reset);
    if long_heading {
        input.blocks.push(heading(&"Notice ".repeat(2400)));
    }
    input
}

#[test]
fn vuln_claims_past_the_claim_caps_are_never_verified() {
    let analyzer = standard_with_brands(table()).expect("standard");

    let analysis = analyzed(&analyzer, &reset_mail(0, false), 0);
    assert_eq!(
        link_grades(&analysis),
        vec![Some(SecurityGrade::Suspicious)]
    );

    for (case, input) in [reset_mail(64, false), reset_mail(0, true)]
        .into_iter()
        .enumerate()
    {
        let analysis = analyzed(&analyzer, &input, case + 1);
        let grades = link_grades(&analysis);
        assert!(!grades.is_empty(), "case {}", case + 1);
        assert!(
            !grades.contains(&Some(SecurityGrade::Verified)),
            "case {}",
            case + 1
        );
    }

    let mut input = aligned(
        ATTACKER,
        "Your sign-in code",
        &format!("Hello,\nUse this code to sign in:\n{CODE}\nIt expires in 10 minutes."),
    );
    input.blocks[2].emphasis = true;
    let mut blocks: Vec<TextBlock> = (1..=32).map(|i| heading(&format!("Section {i}"))).collect();
    blocks.push(heading("Northwind Bank"));
    blocks.append(&mut input.blocks);
    input.blocks = blocks;
    let analysis = analyzed(&analyzer, &input, 3);
    assert!(code_grade(&analysis).is_some(), "case 3");
    assert_ne!(
        code_grade(&analysis),
        Some(SecurityGrade::Verified),
        "case 3"
    );
}

#[test]
fn vuln_structured_confirm_with_a_foreign_host_as_its_text_is_never_verified() {
    let analyzer = standard().expect("standard");
    for (case, text) in [
        "accounts.example.net",
        "https://accounts.example.net/confirm",
        "Accounts.Example.Net \u{2192}",
    ]
    .into_iter()
    .enumerate()
    {
        let mut input = aligned(
            BANK,
            "Confirm your email address",
            "Please confirm your email address.\nConfirm email",
        );
        input
            .links
            .push(link("https://northwind-bank.example/confirm/7Q3Z", text, 1));
        input.structured.push(StructuredHint {
            item: StructuredItem::Action {
                kind: StructuredAction::Confirm,
                link: 0,
            },
            below_forward: false,
        });
        let analysis = analyzed(&analyzer, &input, case);
        let grades = link_grades(&analysis);
        assert!(!grades.is_empty(), "case {case}");
        assert!(
            !grades.contains(&Some(SecurityGrade::Verified)),
            "case {case}"
        );
    }
}
