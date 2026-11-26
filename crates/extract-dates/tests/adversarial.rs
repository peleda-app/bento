//! Vulnerability regression tests: each attack a date extractor must not fall for, named after
//! it.

use bento_extract::testing::message;
use bento_extract::{EntityValue, Extractor, Prepared};
use bento_extract_dates::DateExtractor;
use bento_input::{BlockRole, MessageInput, TextBlock};
use bento_lexicon::Lexicon;

fn values(input: &MessageInput) -> Vec<EntityValue> {
    let lexicon = Lexicon::embedded().unwrap();
    let extractor = DateExtractor::new(lexicon).unwrap();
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
        "Valid until 𝟑𝟏.𝟏𝟐.𝟐𝟎𝟐𝟕",
        "Valid until 31.12.2𝟎27",
        "Valid until ٣١.١٢.٢٠٢٧",
        "Valid until 3١.12.2027",
        "Valid until ➂➀ December 2027",
    ] {
        assert!(
            values(&message("", text)).is_empty(),
            "look-alike digits read"
        );
    }
}

#[test]
fn vuln_forwarded_date() {
    let mut input = message("", "See below.\nValid until 31 December 2027");
    if let Some(b) = input.blocks.get_mut(1) {
        b.below_forward = true;
    }
    assert!(values(&input).is_empty());
    let unflagged = message(
        "",
        "See below.\n---------- Forwarded message ---------\nValid until 31 December 2027",
    );
    assert!(values(&unflagged).is_empty());
}

#[test]
fn vuln_quoted_date() {
    let input = MessageInput {
        blocks: vec![
            block("On Mon, 1 March 2027 at 10:00, Alex wrote:"),
            TextBlock {
                role: BlockRole::Quote,
                ..block("Valid until 31 December 2027")
            },
        ],
        ..MessageInput::default()
    };
    assert!(values(&input).is_empty());
}

#[test]
fn vuln_footer_date() {
    let input = MessageInput {
        blocks: vec![
            block("Thanks!"),
            TextBlock {
                in_footer: true,
                ..block("Valid until 31 December 2027")
            },
        ],
        ..MessageInput::default()
    };
    assert!(values(&input).is_empty());
}

#[test]
fn vuln_date_in_url() {
    for text in [
        "Open https://example.com/e?until=2027-12-31&x=1",
        "<a href=\"https://example.com/31.12.2027\">open</a>",
        "Open www.example.com/2027-12-31",
        "Open example.com/2027/12/31/sale",
    ] {
        assert!(
            values(&message("", text)).is_empty(),
            "date inside a URL read"
        );
    }
}

#[test]
fn vuln_contradicting_weekday() {
    for text in [
        "Monday, 31 December 2027",
        "31.12.2027 (Thursday)",
        "суббота, 31.12.2027",
    ] {
        assert!(
            values(&message("", text)).is_empty(),
            "contradicting weekday accepted"
        );
    }
}

#[test]
fn vuln_ambiguous_order() {
    assert!(values(&message("", "Valid until 03/04/2027")).is_empty());
    assert!(values(&message("", "Thu 01/07/2027")).is_empty());
}

#[test]
fn vuln_reference_as_date() {
    for text in [
        "Order number: 2027-12-31",
        "Ticket #31.12.2027",
        "Invoice no 2027-12-31",
        "Tel 31-12-2027",
    ] {
        assert!(
            values(&message("", text)).is_empty(),
            "reference read as a date"
        );
    }
}

#[test]
fn vuln_candidate_flood() {
    let input = message("", &"31.12.2027 ".repeat(20_000));
    assert!(values(&input).len() <= bento_extract_dates::MAX_ENTITIES);
    let months = message("", &"may 5 may 2027 ".repeat(10_000));
    assert!(values(&months).len() <= bento_extract_dates::MAX_ENTITIES);
}

#[test]
fn vuln_explain_leak() {
    let input = message(
        "CANARY7Q3Z 17.09.2031",
        "Valid until 17 September 2031 at 18:47 CANARY7Q3Z",
    );
    let lexicon = Lexicon::embedded().unwrap();
    let extractor = DateExtractor::new(lexicon).unwrap();
    let explained = format!("{:?}", extractor.explain(&Prepared::new(&input, lexicon)));
    assert!(!explained.contains("CANARY7Q3Z"));
    assert!(!explained.contains("2031"));
    assert!(!explained.contains("September"));
}
