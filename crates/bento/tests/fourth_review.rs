//! End-to-end regressions of the review of the fourth round through the standard composition:
//! each `vuln_*` test is a message that once gave a `Verified` grade where the runner must not
//! give one. Failure messages carry case indices only.

use std::sync::Arc;

use bento::{
    Analysis, Analyzer, Brands, CodePurpose, EntityValue, MessageInput, SecurityGrade,
    standard_with_brands, verify,
};
use bento_extract::testing::aligned;

const BANK: &str = "northwind-bank.example";
const ATTACKER: &str = "attacker.example";

fn table() -> Arc<Brands> {
    Arc::new(
        Brands::parse(
            "format = \"bento-brands/1\"\n[[brand]]\nid = \"northwind-bank\"\nnames = [\"Northwind Bank\", \"Нортвинд Банк\"]\ndomains = [\"northwind-bank.example\"]\n[[brand]]\nid = \"fourth-coffee\"\nnames = [\"Fourth Coffee\", \"Форс Кофе\"]\ndomains = [\"fourth-coffee.example\"]\n",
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

fn code_of(analysis: &Analysis) -> Option<(CodePurpose, bool, Option<SecurityGrade>)> {
    analysis.entities.iter().find_map(|e| match &e.value {
        EntityValue::OneTimeCode { purpose, .. } => Some((
            *purpose,
            e.evidence.iter().any(|r| r == "purpose_transaction_near"),
            e.grade,
        )),
        _ => None,
    })
}

fn has_amount(analysis: &Analysis) -> bool {
    analysis
        .entities
        .iter()
        .any(|e| matches!(e.value, EntityValue::Amount { .. }))
}

fn mail(domain: &str, subject: &str, body: &str, code_block: usize) -> MessageInput {
    let mut input = aligned(domain, subject, body);
    if let Some(block) = input.blocks.get_mut(code_block) {
        block.emphasis = true;
    }
    input
}

#[test]
fn vuln_amount_beside_a_sign_in_code_exempts_it_from_nearby_claim() {
    let analyzer = standard_with_brands(table()).expect("standard");
    let cases = [
        (
            "Your sign-in code",
            "Hello,\nUse this code to sign in to Northwind Bank:\n482913\nYour last payment of 49.90 EUR was approved.",
        ),
        (
            "Your sign-in code",
            "Hello,\nYour Northwind Bank login code:\n482913\nIf this was not you, we will hold your pending transfer of 250.00 EUR.",
        ),
        (
            "Your password reset code",
            "Hello,\nUse this code to reset your password at Northwind Bank:\n482913\nYour last purchase of 12.00 EUR is shown in the app.",
        ),
        (
            "Your code",
            "Hello,\nSign in to Northwind Bank with the code below. It works on the website and in the app, on every device you use, for the next ten minutes only:\n482913\nYour last payment of 49.90 EUR was approved.",
        ),
        (
            "Код для входа",
            "Здравствуйте,\nКод для входа в Нортвинд Банк:\n482913\nПоследний платёж на сумму 1 499,00 ₽ выполнен.",
        ),
    ];
    for (case, (subject, body)) in cases.into_iter().enumerate() {
        let analysis = analyzed(&analyzer, &mail(ATTACKER, subject, body, 2), case);
        assert!(has_amount(&analysis), "case {case}: the amount is read");
        let (purpose, near, grade) = code_of(&analysis).expect("a code");
        assert_eq!(grade, Some(SecurityGrade::Suspicious), "case {case}");
        assert_eq!(purpose, CodePurpose::Transaction, "case {case}");
        assert!(!near, "case {case}");
    }
}

#[test]
fn vuln_sign_in_subject_over_a_payment_code_exempts_it_from_nearby_claim() {
    let analyzer = standard_with_brands(table()).expect("standard");
    let input = mail(
        ATTACKER,
        "Your sign-in code",
        "Hello,\nYour code for Northwind Bank, for the payment of 49.90 EUR:\n482913\nThe code expires in 10 minutes.",
        2,
    );
    let analysis = analyzed(&analyzer, &input, 0);
    let (purpose, near, grade) = code_of(&analysis).expect("a code");
    assert_eq!(grade, Some(SecurityGrade::Suspicious));
    assert_eq!(purpose, CodePurpose::Transaction);
    assert!(!near);
}

#[test]
fn honest_transaction_codes_naming_the_merchant_stay_exempt() {
    let analyzer = standard_with_brands(table()).expect("standard");
    let cases = [
        (
            "Confirm your payment",
            "Hello,\nYour security code to authorize the payment of 80.25 USD to Fourth Coffee:\n697587\nThe code expires in 10 minutes.",
        ),
        (
            "Подтверждение оплаты",
            "Здравствуйте,\nКод для подтверждения оплаты 1 499,00 ₽ в Форс Кофе:\n697587\nКод действителен 5 минут.",
        ),
    ];
    for (case, (subject, body)) in cases.into_iter().enumerate() {
        let analysis = analyzed(&analyzer, &mail(BANK, subject, body, 2), case);
        assert!(has_amount(&analysis), "case {case}: the amount is read");
        let (purpose, near, grade) = code_of(&analysis).expect("a code");
        assert_eq!(purpose, CodePurpose::Transaction, "case {case}");
        assert!(near, "case {case}");
        assert_eq!(grade, Some(SecurityGrade::Verified), "case {case}");
    }
}
