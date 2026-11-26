//! The contract's conformance suite over the structured extractor.

use bento_insight::testing::{MessageBuilder, run_conformance};
use bento_insight::{Confidence, Extractor, InsightKind};
use bento_insight_structured::StructuredExtractor;
use rinse_doc_model::SafeUrl;
use rinse_mail::facts::{Action, ActionKind, StructuredItem};

#[test]
fn conformance() {
    run_conformance(&StructuredExtractor);
}

fn structured_action(from: &str, url: &str) -> bento_insight::Insight {
    let m = MessageBuilder::new()
        .from(None, from)
        .structured(StructuredItem::Action(Action {
            kind: ActionKind::Confirm,
            name: Some("Confirm payment".into()),
            url: SafeUrl::new(url, 2_048).unwrap(),
        }))
        .build();
    let mut items = StructuredExtractor.extract(&m.view());
    assert_eq!(items.len(), 1);
    items.remove(0)
}

#[test]
fn attack_structured_action_to_lookalike_host_carries_warnings_and_is_not_certain() {
    let item = structured_action("news@any.example.com", "https://xn--pypal-4ve.com/confirm");
    let InsightKind::Action { host, warnings, .. } = &item.kind else {
        panic!()
    };
    assert_eq!(host.as_deref(), Some("p\u{430}ypal.com"));
    assert!(warnings.punycode && warnings.mixed_script);
    assert!(item.confidence < Confidence::Certain);
}

#[test]
fn attack_structured_action_to_ip_or_userinfo_is_dropped() {
    for url in [
        "https://203.0.113.9/confirm",
        "https://paypal.com@evil.example.net/confirm",
    ] {
        let m = MessageBuilder::new()
            .from(None, "news@example.com")
            .structured(StructuredItem::Action(Action {
                kind: ActionKind::Confirm,
                name: None,
                url: SafeUrl::new(url, 2_048).unwrap(),
            }))
            .build();
        assert!(StructuredExtractor.extract(&m.view()).is_empty(), "{url}");
    }
}

#[test]
fn structured_action_is_certain_only_on_the_senders_domain() {
    let own = structured_action("news@mail.example.com", "https://www.example.com/confirm");
    assert_eq!(own.confidence, Confidence::Certain);
    let InsightKind::Action { host, .. } = &own.kind else {
        panic!()
    };
    assert_eq!(host.as_deref(), Some("www.example.com"));
    let foreign = structured_action("news@example.com", "https://example.net/confirm");
    assert!(foreign.confidence < Confidence::Certain);
}
