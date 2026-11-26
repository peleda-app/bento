use rinse_doc_model::SafeUrl;
use rinse_mail::LinkWarnings;
use rinse_mail::facts::{Price, When};

use super::*;

fn code(value: &str, confidence: Confidence, score: u16) -> Insight {
    Insight {
        kind: InsightKind::Code {
            value: value.into(),
            origin_bound: None,
        },
        provenance: Provenance::Text,
        confidence,
        score,
        forwarded: false,
    }
}

#[test]
fn codes_are_checked() {
    assert!(validate_insight(&code("123456", Confidence::Likely, 700)).is_ok());
    assert!(validate_insight(&code("12", Confidence::Likely, 700)).is_err());
    assert!(validate_insight(&code("ABCDEF", Confidence::Likely, 700)).is_err());
    assert!(validate_insight(&code("12 34", Confidence::Likely, 700)).is_err());
    assert_eq!(
        validate_insight(&code("123456", Confidence::Certain, 900)),
        Err(InsightError::Score)
    );
    assert_eq!(
        validate_insight(&code("123456", Confidence::Possible, 1001)),
        Err(InsightError::Score)
    );
}

#[test]
fn urls_and_mailto_are_checked() {
    let action = |u: &str| Insight {
        kind: InsightKind::Action {
            action: LinkAction::Verify,
            url: SafeUrl::new(u, 4096).unwrap(),
            link: None,
            host: None,
            label: None,
            warnings: LinkWarnings::default(),
        },
        provenance: Provenance::Link,
        confidence: Confidence::Likely,
        score: 700,
        forwarded: false,
    };
    assert!(validate_insight(&action("https://example.com/v")).is_ok());
    assert_eq!(
        validate_insight(&action("mailto:a@example.com")),
        Err(InsightError::Url)
    );
    assert_eq!(
        validate_insight(&action(&format!(
            "https://example.com/{}",
            "a".repeat(3000)
        ))),
        Err(InsightError::Url)
    );
    let unsub = |address: &str| Insight {
        kind: InsightKind::Unsubscribe {
            https: None,
            mailto: Some(MailtoUnsubscribe {
                address: address.into(),
                subject: None,
                body: None,
            }),
            one_click: false,
            one_click_signed: false,
            signed_by: None,
            list_id: None,
        },
        provenance: Provenance::Header,
        confidence: Confidence::Certain,
        score: 1000,
        forwarded: false,
    };
    assert!(validate_insight(&unsub("u@example.com")).is_ok());
    assert!(validate_insight(&unsub("u@example.com?bcc=x@example.org")).is_err());
    assert!(validate_insight(&unsub("u@example.com,v@example.org")).is_err());
}

#[test]
fn prices_and_times_are_checked() {
    let order = |amount: &str, date: Option<When>| Insight {
        kind: InsightKind::Order {
            number: None,
            merchant: None,
            status: None,
            total: Some(Price {
                amount: amount.into(),
                currency: Some("EUR".into()),
            }),
            date,
            url: None,
        },
        provenance: Provenance::Structured,
        confidence: Confidence::Certain,
        score: 1000,
        forwarded: false,
    };
    assert!(validate_insight(&order("12.50", None)).is_ok());
    assert_eq!(
        validate_insight(&order("1e9", None)),
        Err(InsightError::Price)
    );
    assert_eq!(
        validate_insight(&order("1", Some(When::Instant(-5)))),
        Err(InsightError::Time)
    );
}

#[test]
fn display_helpers() {
    assert!(fits_identifier("ABC-123"));
    assert!(!fits_identifier(&"A".repeat(65)));
    assert!(!fits_identifier("A\u{202E}B"));
    let long = truncate_display(&"x".repeat(2_000)).unwrap();
    assert_eq!(long.chars().count(), limits::MAX_DISPLAY_CHARS);
    assert!(truncate_display("   ").is_none());
    assert_eq!(truncate_display("a\u{200B}b").as_deref(), Some("ab"));
}

#[test]
fn errors_carry_no_content() {
    for e in [
        InsightError::Identifier,
        InsightError::Url,
        InsightError::TooLarge,
    ] {
        assert!(!e.to_string().contains('@'));
    }
}

#[test]
fn table_digest_is_stable() {
    assert_eq!(table_digest(&[&["a", "b"]]), table_digest(&[&["a", "b"]]));
    assert_ne!(table_digest(&[&["a", "b"]]), table_digest(&[&["ab"]]));
}

#[test]
fn unsubscribe_signed_by_must_match_one_click_signed() {
    let item = |one_click_signed: bool, signed_by: Option<&str>| Insight {
        kind: InsightKind::Unsubscribe {
            https: Some(SafeUrl::new("https://news.example.com/u", 4096).unwrap()),
            mailto: None,
            one_click: true,
            one_click_signed,
            signed_by: signed_by.map(str::to_owned),
            list_id: None,
        },
        provenance: Provenance::Header,
        confidence: Confidence::Certain,
        score: 1000,
        forwarded: false,
    };
    assert!(validate_insight(&item(true, Some("example.com"))).is_ok());
    assert!(
        item(true, Some("example.com"))
            .kind
            .one_click_unlocked(Some("example.com"))
    );
    assert!(
        !item(true, Some("example.com"))
            .kind
            .one_click_unlocked(Some("example.net"))
    );
    assert!(
        !item(true, Some("example.com"))
            .kind
            .one_click_unlocked(None)
    );
    assert!(!item(false, None).kind.one_click_unlocked(None));
    assert!(validate_insight(&item(false, None)).is_ok());
    assert_eq!(
        validate_insight(&item(true, None)),
        Err(InsightError::Structure)
    );
    assert_eq!(
        validate_insight(&item(false, Some("example.com"))),
        Err(InsightError::Structure)
    );
}
