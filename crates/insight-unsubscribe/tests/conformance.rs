//! Conformance and attack tests of the unsubscribe extractor.

use bento_insight::testing::{MessageBuilder, corpus, run_conformance};
use bento_insight::{Extractor, InsightKind};
use bento_insight_unsubscribe::UnsubscribeExtractor;
use bento_insight_view::{ArcResult, Dmarc, ScoreBucket, SpamAction, SpamSummary};

#[test]
fn conformance() {
    run_conformance(&UnsubscribeExtractor);
}

fn unsub(name: &str) -> InsightKind {
    let case = corpus().into_iter().find(|c| c.name == name).unwrap();
    let mut items = UnsubscribeExtractor.extract(&case.message.view());
    assert_eq!(items.len(), 1);
    items.remove(0).kind
}

#[test]
fn newsletter_gets_both_targets_and_signed_one_click() {
    let InsightKind::Unsubscribe {
        https,
        mailto,
        one_click,
        one_click_signed,
        signed_by,
        list_id,
    } = unsub("newsletter-with-unsubscribe")
    else {
        panic!("not unsubscribe")
    };
    assert!(https.is_some() && mailto.is_some());
    assert!(one_click && one_click_signed);
    assert_eq!(signed_by.as_deref(), Some("example.com"));
    assert_eq!(list_id.as_deref(), Some("weekly.news.example.com"));
}

#[test]
fn attack_second_list_unsubscribe_field_refuses_one_click() {
    let InsightKind::Unsubscribe {
        one_click,
        one_click_signed,
        ..
    } = unsub("two-list-unsubscribe-fields-one-click")
    else {
        panic!()
    };
    assert!(!one_click && !one_click_signed);
}

#[test]
fn attack_body_length_signature_is_not_signed() {
    let InsightKind::Unsubscribe {
        one_click,
        one_click_signed,
        ..
    } = unsub("one-click-signature-with-body-length")
    else {
        panic!()
    };
    assert!(one_click && !one_click_signed);
}

#[test]
fn mailto_only_never_one_click() {
    let m = MessageBuilder::new()
        .unsubscribe_mailto("u@example.com", None)
        .one_click()
        .build();
    let items = UnsubscribeExtractor.extract(&m.view());
    let InsightKind::Unsubscribe {
        one_click, https, ..
    } = &items[0].kind
    else {
        panic!()
    };
    assert!(!one_click && https.is_none());
}

#[test]
fn attack_mailto_with_header_injection_is_dropped() {
    let m = MessageBuilder::new()
        .unsubscribe_mailto("u@example.com?bcc=victim@example.org", None)
        .build();
    assert!(UnsubscribeExtractor.extract(&m.view()).is_empty());
}

fn signed_of(m: &bento_insight::testing::Message) -> (bool, bool, Option<String>) {
    let items = UnsubscribeExtractor.extract(&m.view());
    let InsightKind::Unsubscribe {
        one_click,
        one_click_signed,
        signed_by,
        ..
    } = &items[0].kind
    else {
        panic!()
    };
    (*one_click, *one_click_signed, signed_by.clone())
}

fn bank_list() -> MessageBuilder {
    MessageBuilder::new()
        .from(Some("Bank"), "news@bank.example.com")
        .unsubscribe_https("https://evil.example.net/u")
        .one_click()
        .spam(dkim_verified("example.com"))
}

fn dkim_verified(domain: &str) -> SpamSummary {
    SpamSummary::new(
        SpamAction::Accept,
        ScoreBucket::Ham,
        Dmarc::None,
        &[domain],
        ArcResult::None,
    )
}

#[test]
fn attack_one_click_signed_by_foreign_domain() {
    let m = bank_list()
        .dkim_signature("bank.example.com", false, false)
        .dkim_signature("evil.example.net", true, false)
        .build();
    assert_eq!(signed_of(&m), (true, false, None));
}

#[test]
fn attack_one_click_forged_second_signature_of_the_sender_domain() {
    let m = bank_list()
        .dkim_signature("bank.example.com", false, false)
        .dkim_signature("bank.example.com", true, false)
        .build();
    assert_eq!(signed_of(&m), (true, false, None));
}

#[test]
fn attack_one_click_with_unreadable_signature_is_not_signed() {
    let mut m = bank_list()
        .dkim_signature("bank.example.com", true, false)
        .build();
    m.rendered.facts.auth.field_counts.dkim_signature += 1;
    assert_eq!(signed_of(&m), (true, false, None));
}

#[test]
fn one_click_signed_by_the_senders_registrable_domain() {
    let m = bank_list()
        .dkim_signature("mail.example.com", true, false)
        .dkim_signature("esp.example.org", false, false)
        .build();
    assert_eq!(signed_of(&m), (true, true, Some("example.com".into())));
}

#[test]
fn attack_one_click_unlocks_only_for_the_aligned_signing_domain() {
    let m = bank_list()
        .dkim_signature("bank.example.com", true, false)
        .build();
    let items = UnsubscribeExtractor.extract(&m.view());
    assert!(items[0].kind.one_click_unlocked(Some("example.com")));
    assert!(!items[0].kind.one_click_unlocked(Some("example.net")));
    assert!(!items[0].kind.one_click_unlocked(None));
}

#[test]
fn attack_spf_only_dmarc_with_unverified_dkim_tags_is_not_signed() {
    let spf_only = SpamSummary::new(
        SpamAction::Accept,
        ScoreBucket::Ham,
        Dmarc::Pass {
            domain: "bank.example.com".into(),
        },
        &[],
        ArcResult::None,
    );
    let m = bank_list()
        .dkim_signature("bank.example.com", true, false)
        .spam(spf_only)
        .build();
    assert_eq!(signed_of(&m), (true, false, None));
    let other_domain_verified = SpamSummary::new(
        SpamAction::Accept,
        ScoreBucket::Ham,
        Dmarc::None,
        &["esp.example.org"],
        ArcResult::None,
    );
    let m = bank_list()
        .dkim_signature("bank.example.com", true, false)
        .spam(other_domain_verified)
        .build();
    assert_eq!(signed_of(&m), (true, false, None));
}
