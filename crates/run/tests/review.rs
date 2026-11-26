//! Regressions of the second adversarial review (2026-11-25) at the grade step: a brand named in
//! the block after a code, next to a code from a machine-readable field or the subject, claim
//! channels a cap left unread, and a security link whose visible text reads as another host than
//! the extractor reported. Failure messages carry case indices only.

mod common;

use std::sync::Arc;

use bento_classify::ClassResult;
use bento_extract::{Confidence, Entity, LinkAction, Location, Provenance, SecurityGrade};
use bento_input::{BlockRole, Link, MachineCode, MachineField, MessageInput, TextBlock};
use bento_run::{Brands, grade, grade_with_brands};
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

fn class_of(id: &str) -> ClassResult {
    ClassResult {
        class: class(id),
        confidence: Confidence::Likely,
        score: 750,
        reasons: Vec::new(),
    }
}

fn block(text: &str, role: BlockRole) -> TextBlock {
    TextBlock {
        text: text.into(),
        role,
        ..TextBlock::default()
    }
}

fn from(domain: &str, subject: &str, body: &str) -> MessageInput {
    bento_extract::testing::aligned(domain, subject, body)
}

fn code_grade(input: &MessageInput, entity: &Entity) -> Option<SecurityGrade> {
    grade_with_brands(
        input,
        entity,
        &[],
        &class_of("account.otp"),
        &[],
        true,
        &brands(),
    )
}

fn text_code(input: &MessageInput) -> Entity {
    code_entity(
        "code",
        CODE,
        find(input, CODE).expect("planted code"),
        Confidence::Likely,
        850,
    )
}

#[test]
fn vuln_brand_named_in_the_block_after_the_code_is_suspicious() {
    let body = format!("Your sign-in code:\n{CODE}\nUse it to sign in to Northwind Bank.");
    let input = from("attacker.example", "Your sign-in code", &body);
    assert_eq!(
        code_grade(&input, &text_code(&input)),
        Some(SecurityGrade::Suspicious)
    );
    let own = from("bank.example", "Your sign-in code", &body);
    assert_eq!(
        code_grade(&own, &text_code(&own)),
        Some(SecurityGrade::Verified)
    );
    let mut quoted = from("attacker.example", "Your sign-in code", &body);
    quoted.blocks[2].role = BlockRole::Quote;
    assert_eq!(
        code_grade(&quoted, &text_code(&quoted)),
        Some(SecurityGrade::Verified),
        "a quoted block after the code is not the message's own text"
    );
}

fn machine_mail(domain: &str) -> (MessageInput, Entity) {
    let mut input = from(
        domain,
        "Your sign-in code",
        &format!("Use this code to sign in to Northwind Bank:\n{CODE}"),
    );
    input.machine_codes.push(MachineCode {
        field: MachineField::OneTimeCode,
        code: CODE.into(),
        origin: Some(domain.into()),
        covered: true,
    });
    let mut entity = code_entity(
        "code",
        CODE,
        Location::MachineCode { index: 0 },
        Confidence::Certain,
        1000,
    );
    entity.provenance = Provenance::MachineHeader;
    (input, entity)
}

#[test]
fn vuln_machine_header_code_beside_a_brand_name_is_suspicious() {
    let (input, entity) = machine_mail("attacker.example");
    assert_eq!(code_grade(&input, &entity), Some(SecurityGrade::Suspicious));
    let (own, entity) = machine_mail("bank.example");
    assert_eq!(code_grade(&own, &entity), Some(SecurityGrade::Verified));
}

#[test]
fn vuln_subject_code_with_a_brand_named_in_the_body_is_suspicious() {
    let subject = format!("Code {CODE}");
    let input = from(
        "attacker.example",
        &subject,
        "Use the code above to sign in to Northwind Bank.",
    );
    let mut entity = code_entity(
        "code",
        CODE,
        Location::Subject { start: 5, end: 11 },
        Confidence::Likely,
        850,
    );
    entity.provenance = Provenance::Subject;
    assert_eq!(code_grade(&input, &entity), Some(SecurityGrade::Suspicious));

    let mut long = from(
        "attacker.example",
        &subject,
        &"Thank you for using our service today.\n".repeat(500),
    );
    long.blocks.push(block(
        "Use it to sign in to Northwind Bank.",
        BlockRole::Paragraph,
    ));
    assert_eq!(
        code_grade(&long, &entity),
        Some(SecurityGrade::Plausible),
        "own text longer than the claim budget is never read as clean"
    );
}

#[test]
fn vuln_claims_past_a_cap_are_never_verified() {
    let mut input = from(
        "attacker.example",
        "Your sign-in code",
        &format!("Hello,\nUse this code to sign in:\n{CODE}"),
    );
    let mut blocks: Vec<TextBlock> = (1..=32)
        .map(|i| block(&format!("Section {i}"), BlockRole::Heading))
        .collect();
    blocks.push(block("Northwind Bank", BlockRole::Heading));
    blocks.append(&mut input.blocks);
    input.blocks = blocks;
    let entity = text_code(&input);
    assert_eq!(code_grade(&input, &entity), Some(SecurityGrade::Plausible));
    assert_eq!(
        grade(&input, &entity, &[], &class_of("account.otp"), &[], true),
        Some(SecurityGrade::Verified),
        "without a table there is no claim to miss"
    );
}

fn reset_mail(text: &str) -> MessageInput {
    let mut input = from(
        "bank.example",
        "Reset your password",
        "We received a request to reset your password.\nReset password",
    );
    input.links = vec![Link {
        href: Some("https://accounts.bank.example/reset?t=1".into()),
        host: Some("accounts.bank.example".into()),
        text: text.into(),
        block: Some(1),
        button_like: true,
        ..Link::default()
    }];
    input
}

#[test]
fn vuln_link_text_naming_another_host_is_never_verified_whatever_the_extractor_says() {
    let reset = class_of("account.password_reset");
    for (case, text) in [
        "accounts.example.net",
        "https://accounts.example.net/reset",
        "ACCOUNTS.EXAMPLE.NET \u{2192}",
        "accounts\u{3002}example\u{3002}net",
        "accounts.example.net\u{FF0F}reset",
        "accounts.exa\u{200D}mple.net",
        "\u{FF41}ccounts.example.net",
    ]
    .into_iter()
    .enumerate()
    {
        let input = reset_mail(text);
        let entity = link_entity("structured", &input, 0, LinkAction::PasswordReset, 1000);
        assert_eq!(
            grade(&input, &entity, &[], &reset, &[], true),
            Some(SecurityGrade::Suspicious),
            "case {case}"
        );
    }
    for (case, text) in [
        "Reset password",
        "accounts.bank.example",
        "https://bank.example/reset",
        "Step 2.",
        "3.50",
        "v1.2.3",
    ]
    .into_iter()
    .enumerate()
    {
        let input = reset_mail(text);
        let entity = link_entity("structured", &input, 0, LinkAction::PasswordReset, 1000);
        assert_eq!(
            grade(&input, &entity, &[], &reset, &[], true),
            Some(SecurityGrade::Verified),
            "honest case {case}"
        );
    }
}
