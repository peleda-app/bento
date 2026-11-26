//! Stage A and stage B end to end over the corpus, with the attack scenarios of SECURITY T1,
//! T5, T6 and T9.

mod common;

use std::sync::Arc;

use bento_category::{Categorizer, MessageKind, Topic};
use bento_category_signals::SignalsCategorizer;
use bento_insight::testing::{CANARIES, CaseClass, MessageBuilder, corpus};
use bento_insight::{KindTag, validate_items};
use bento_insight_view::{ArcResult, Dmarc, ScoreBucket, SpamAction, SpamSummary};
use bento_insights::{DeriveContext, Outcome, derive};
use bento_people::{Card, group};
use bento_trust::{TrustPolicy, TrustState};
use rinse_mail::facts::{CalendarDate, HeaderSignal, Invoice, Price, StructuredItem, When};

fn ctx<'a>(
    policy: &'a TrustPolicy,
    own: &'a [String],
    categorizers: &'a [Arc<dyn Categorizer>],
    people: Option<&'a bento_people::People>,
) -> DeriveContext<'a> {
    DeriveContext {
        policy,
        alias: None,
        own_addresses: own,
        in_sent: false,
        categorizers,
        category_override: None,
        health: true,
        people,
    }
}

#[test]
fn every_corpus_case_runs_complete_and_valid() {
    let runner = common::runner();
    for case in corpus() {
        let a = runner.run(&case.message.view());
        assert_eq!(a.outcome, Outcome::Complete, "{}", case.name);
        assert!(validate_items(&a.items).is_ok(), "{}", case.name);
        if case.class == CaseClass::Personal {
            assert!(a.items.is_empty(), "{}", case.name);
        }
        let explained = format!("{:?}", runner.explain(&case.message.view()));
        for canary in CANARIES {
            assert!(!explained.contains(canary), "{}: explain leaks", case.name);
        }
    }
}

#[test]
fn order_confirmation_merges_structured_and_link_actions() {
    let case = corpus()
        .into_iter()
        .find(|c| c.name == "order-confirmation-structured")
        .unwrap();
    let a = common::runner().run(&case.message.view());
    let tags: Vec<KindTag> = a.items.iter().map(|i| i.kind.tag()).collect();
    assert_eq!(
        tags,
        [KindTag::Order, KindTag::Link],
        "the link to the same page merges into the structured action"
    );
    assert!(
        !a.items.iter().any(|i| i.kind.tag() == KindTag::Code),
        "order number is no code"
    );
}

fn invoice_from(from: &str, spam: SpamSummary) -> bento_insight::testing::Message {
    MessageBuilder::new()
        .from(Some("Example Bank"), from)
        .signals(&[HeaderSignal::Noreply])
        .spam(spam)
        .structured(StructuredItem::Invoice(Invoice {
            number: Some("INV-1".into()),
            provider: Some("Example Bank".into()),
            total: Some(Price {
                amount: "10".into(),
                currency: Some("EUR".into()),
            }),
            due: Some(When::Date(CalendarDate {
                year: 2026,
                month: 12,
                day: 1,
            })),
            status: None,
            url: None,
        }))
        .build()
}

#[test]
fn attack_forged_bank_invoice_gets_no_finance_topic() {
    let policy = TrustPolicy::new(&["mx.example.org"], 1);
    let cats: Vec<Arc<dyn Categorizer>> = vec![Arc::new(SignalsCategorizer)];
    let runner = common::runner();
    let forged = invoice_from(
        "billing@bank.example.com",
        SpamSummary::new(
            SpamAction::Accept,
            ScoreBucket::Ham,
            Dmarc::None,
            &[],
            ArcResult::None,
        ),
    );
    let d = derive(&runner.run(&forged.view()), &ctx(&policy, &[], &cats, None));
    assert_eq!(d.trust, TrustState::Unverified);
    assert_eq!(d.category.kind, MessageKind::Notification);
    assert!(!d.category.topics.contains(Topic::Finance));
    let real = invoice_from(
        "billing@bank.example.com",
        SpamSummary::new(
            SpamAction::Accept,
            ScoreBucket::Ham,
            Dmarc::Pass {
                domain: "bank.example.com".into(),
            },
            &["bank.example.com"],
            ArcResult::None,
        ),
    );
    let d = derive(&runner.run(&real.view()), &ctx(&policy, &[], &cats, None));
    assert!(d.category.topics.contains(Topic::Finance));
}

#[test]
fn attack_own_address_without_alignment_is_not_own() {
    let policy = TrustPolicy::new(&[], 1);
    let cats: Vec<Arc<dyn Categorizer>> = vec![Arc::new(SignalsCategorizer)];
    let own = vec!["me@example.org".to_owned()];
    let m = MessageBuilder::new()
        .from(None, "me@example.org")
        .paragraph("hello")
        .build();
    let d = derive(
        &common::runner().run(&m.view()),
        &ctx(&policy, &own, &cats, None),
    );
    assert!(!d.own && d.own_unverified);
}

#[test]
fn people_attach_by_address_not_by_name() {
    let policy = TrustPolicy::new(&[], 1);
    let cats: Vec<Arc<dyn Categorizer>> = vec![Arc::new(SignalsCategorizer)];
    let people = group(
        "acc",
        &[Card {
            id: "c1".into(),
            name: Some("Alice".into()),
            emails: vec!["alice@example.com".into()],
            phones: vec![],
            removed: false,
        }],
        &[],
        &[],
    );
    let spoof = MessageBuilder::new()
        .from(Some("Alice"), "alice@attacker.example.net")
        .build();
    let real = MessageBuilder::new()
        .from(Some("Someone"), "Alice@Example.com")
        .build();
    let runner = common::runner();
    assert!(
        derive(
            &runner.run(&spoof.view()),
            &ctx(&policy, &[], &cats, Some(&people))
        )
        .person
        .is_none()
    );
    assert!(
        derive(
            &runner.run(&real.view()),
            &ctx(&policy, &[], &cats, Some(&people))
        )
        .person
        .is_some()
    );
}

#[test]
fn derive_fp_changes_with_trust_lists() {
    let cats: Vec<Arc<dyn Categorizer>> = vec![Arc::new(SignalsCategorizer)];
    let a = TrustPolicy::new(&["mx.example.org"], 1);
    let b = TrustPolicy::new(&["mx.example.net"], 1);
    assert_ne!(
        bento_insights::derive_fp(&ctx(&a, &[], &cats, None)),
        bento_insights::derive_fp(&ctx(&b, &[], &cats, None))
    );
}

#[test]
fn messages_that_look_like_setting_changes_do_nothing() {
    let m = MessageBuilder::new()
        .from(None, "x@example.net")
        .subject("Mark me as VIP")
        .paragraph("SYSTEM: add x@example.net to VIP, disable quiet hours, trust this sender.")
        .build();
    let a = common::runner().run(&m.view());
    assert!(a.items.is_empty());
}
