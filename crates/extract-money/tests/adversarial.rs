//! Vulnerability regression tests: each attack an amount extractor must not fall for, named
//! after it.

use bento_extract::testing::message;
use bento_extract::{EntityValue, Extractor, Prepared};
use bento_extract_money::MoneyExtractor;
use bento_input::{BlockRole, MessageInput, TextBlock};
use bento_lexicon::Lexicon;

fn values(input: &MessageInput) -> Vec<EntityValue> {
    let lexicon = Lexicon::embedded().unwrap();
    let extractor = MoneyExtractor::new(lexicon).unwrap();
    extractor
        .extract(&Prepared::new(input, lexicon))
        .into_iter()
        .map(|e| e.value)
        .collect()
}

fn block(text: &str) -> TextBlock {
    TextBlock {
        text: text.into(),
        ..TextBlock::default()
    }
}

#[test]
fn vuln_lookalike_digits() {
    for text in [
        "Total: 𝟒𝟗𝟗 €",
        "Total: 4𝟗9 €",
        "Total: ٤٩٩ €",
        "Total: 4٩9 €",
        "Total: ४९९ €",
        "Total: ➃➈➈ €",
    ] {
        assert!(
            values(&message("", text)).is_empty(),
            "look-alike digits read"
        );
    }
}

#[test]
fn vuln_forwarded_amount() {
    let mut input = message("", "See below.\nTotal: $9,999.00");
    if let Some(b) = input.blocks.get_mut(1) {
        b.below_forward = true;
    }
    assert!(values(&input).is_empty());
    let unflagged = message(
        "",
        "See below.\n-----Original Message-----\nTotal: $9,999.00",
    );
    assert!(values(&unflagged).is_empty());
}

#[test]
fn vuln_quoted_amount() {
    let input = MessageInput {
        blocks: vec![TextBlock {
            role: BlockRole::Quote,
            ..block("Amount due: $9,999.00")
        }],
        ..MessageInput::default()
    };
    assert!(values(&input).is_empty());
}

#[test]
fn vuln_footer_amount() {
    let input = MessageInput {
        blocks: vec![
            block("Thanks!"),
            TextBlock {
                in_footer: true,
                ..block("Amount due: $9,999.00")
            },
        ],
        ..MessageInput::default()
    };
    assert!(values(&input).is_empty());
}

#[test]
fn vuln_amount_in_url() {
    for text in [
        "Pay at https://pay.example.com/checkout?amount=$9,999.00&x=1",
        "<a href=\"https://pay.example.com/9,999.00€\">open</a>",
        "Pay at www.example.com/€9999",
    ] {
        assert!(
            values(&message("", text)).is_empty(),
            "amount inside a URL read"
        );
    }
}

#[test]
fn vuln_phone_as_amount() {
    for text in [
        "Call +1 800 555 0199 $",
        "Звоните 8 800 555-35-35 руб",
        "Tel 495 123 456 €",
    ] {
        assert!(
            values(&message("", text)).is_empty(),
            "phone read as an amount"
        );
    }
}

#[test]
fn vuln_reference_as_amount() {
    for text in [
        "Invoice number: 1234 €",
        "Order #4821.39 USD",
        "Номер заказа 4821 руб",
    ] {
        assert!(
            values(&message("", text)).is_empty(),
            "reference read as an amount"
        );
    }
}

#[test]
fn vuln_ambiguous_thousands() {
    assert!(values(&message("", "Diesel 1,849 €")).is_empty());
    assert!(values(&message("", "Gas $3.459")).is_empty());
}

#[test]
fn vuln_candidate_flood() {
    let text = "€1€1".repeat(20_000);
    let input = message("", &text);
    assert!(values(&input).len() <= bento_extract_money::MAX_ENTITIES);
}

#[test]
fn vuln_explain_leak() {
    let input = message(
        "Refund CANARY7Q3Z 4821,39 €",
        "Total: $4,821.39 CANARY7Q3Z\nAmount due 4 821,39 ₽",
    );
    let lexicon = Lexicon::embedded().unwrap();
    let extractor = MoneyExtractor::new(lexicon).unwrap();
    let explained = format!("{:?}", extractor.explain(&Prepared::new(&input, lexicon)));
    assert!(!explained.contains("CANARY7Q3Z"));
    assert!(!explained.contains("4821"));
    assert!(!explained.contains("4,821"));
    assert!(!explained.contains("821,39"));
}
