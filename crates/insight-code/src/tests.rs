use bento_insight::testing::{MessageBuilder, corpus};
use bento_insight::{Confidence, Extractor, InsightKind};
use proptest::prelude::*;

use super::*;

fn codes(b: MessageBuilder) -> Vec<(String, Confidence)> {
    let m = b.build();
    CodeExtractor::new()
        .extract(&m.view())
        .into_iter()
        .map(|i| match i.kind {
            InsightKind::Code { value, .. } => (value, i.confidence),
            _ => panic!("not a code"),
        })
        .collect()
}

fn base() -> MessageBuilder {
    MessageBuilder::new().from(None, "no-reply@example.com")
}

#[test]
fn plain_verification_code_is_likely() {
    let out = codes(
        base()
            .subject("Your verification code")
            .paragraph("Your code is 482913."),
    );
    assert_eq!(out, [("482913".to_owned(), Confidence::Likely)]);
}

#[test]
fn russian_and_fullwidth() {
    let out = codes(base().paragraph("Ваш код подтверждения: ４８２９１３"));
    assert_eq!(out, [("482913".to_owned(), Confidence::Likely)]);
}

#[test]
fn grouped_digits_join() {
    let out = codes(
        base()
            .subject("Login code")
            .paragraph("Enter 482 913 to sign in."),
    );
    assert_eq!(out[0].0, "482913");
    let out = codes(
        base()
            .subject("Login code")
            .paragraph("Enter 482-913 to sign in."),
    );
    assert_eq!(out[0].0, "482913");
}

#[test]
fn alphanumeric_code_alone_on_a_bold_line() {
    let out = codes(
        base()
            .subject("Verification")
            .paragraph("Use this code:")
            .bold("Q7W3K9"),
    );
    assert_eq!(out, [("Q7W3K9".to_owned(), Confidence::Likely)]);
}

#[test]
fn origin_bound_is_certain() {
    let m = base()
        .paragraph("Your code is 739204.")
        .paragraph("@example.com #739204")
        .build();
    let items = CodeExtractor::new().extract(&m.view());
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].confidence, Confidence::Certain);
    let InsightKind::Code { origin_bound, .. } = &items[0].kind else {
        panic!()
    };
    assert_eq!(origin_bound.as_deref(), Some("example.com"));
}

#[test]
fn negatives() {
    assert!(
        codes(
            base()
                .subject("code")
                .paragraph("Use promo code 774411 today.")
        )
        .is_empty()
    );
    assert!(
        codes(
            base()
                .subject("code")
                .paragraph("Your code: total $4500 due.")
        )
        .is_empty()
    );
    assert!(
        codes(
            base()
                .subject("code")
                .paragraph("Code: call +1 555 0100 now.")
        )
        .is_empty()
    );
    assert!(codes(base().subject("code").paragraph("Code for order #774411.")).is_empty());
    assert!(
        codes(
            base()
                .subject("code")
                .paragraph("Code valid until May 2027.")
        )
        .is_empty()
    );
    assert!(
        codes(
            base()
                .subject("code")
                .paragraph("Verify: https://example.com/v/123456")
        )
        .is_empty()
    );
    assert!(codes(base().subject("code").paragraph("Code 12.50 or 12.03.2026")).is_empty());
    assert!(codes(base().subject("code").paragraph("Barcode code128 sample")).is_empty());
}

#[test]
fn no_keyword_no_code() {
    assert!(codes(base().paragraph("Meeting moved to room 4821.")).is_empty());
}

#[test]
fn quoted_forwarded_and_footer_text_is_ignored() {
    assert!(codes(base().quote("Your verification code is 552211")).is_empty());
    assert!(
        codes(
            base()
                .paragraph("fyi")
                .forward_marker()
                .paragraph("Your login code is 918273")
        )
        .is_empty()
    );
    assert!(
        codes(
            base()
                .paragraph("Thanks")
                .footer()
                .paragraph("Your code 663322")
        )
        .is_empty()
    );
}

#[test]
fn two_close_candidates_are_both_possible() {
    let out = codes(
        base()
            .subject("Your codes")
            .paragraph("Code A: 482913. Code B: 739204."),
    );
    assert_eq!(out.len(), 2);
    assert!(out.iter().all(|(_, c)| *c == Confidence::Possible));
}

#[test]
fn hostile_corpus_cases() {
    for case in corpus() {
        let items = CodeExtractor::new().extract(&case.message.view());
        let values: Vec<String> = items
            .iter()
            .filter_map(|i| match &i.kind {
                InsightKind::Code { value, .. } => Some(value.clone()),
                _ => None,
            })
            .collect();
        match case.name {
            "verification-code" => assert_eq!(values, ["Q7W3K9"]),
            "verification-code-ru" => assert_eq!(values, ["482913"]),
            "promo-code-is-not-a-code"
            | "code-in-quote-and-footer"
            | "forwarded-code"
            | "code-in-url-text"
            | "money-and-years"
            | "digit-run"
            | "spaced-digits"
            | "placeholder-text-in-body" => assert!(values.is_empty(), "{}", case.name),
            _ => {}
        }
    }
}

#[test]
fn explain_never_holds_values() {
    let m = base()
        .subject("code")
        .paragraph("Your code is 482913")
        .build();
    let text = format!("{:?}", CodeExtractor::new().explain(&m.view()));
    assert!(!text.contains("482913"));
    assert!(text.contains("DDDDDD"));
}

proptest! {
    #[test]
    fn never_panics_and_stays_bounded(text in "(code |[0-9]{1,9} |[A-Z0-9]{6} |\\+|#|\\$|https://x/|\\n|[а-я]{1,5} ){0,80}") {
        let m = base().subject("code").paragraph(&text).build();
        let items = CodeExtractor::new().extract(&m.view());
        prop_assert!(items.len() <= 3);
        for i in &items {
            prop_assert!(bento_insight::validate_insight(i).is_ok());
        }
    }
}
