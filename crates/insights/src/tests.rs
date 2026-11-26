use std::sync::Arc;

use bento_insight::testing::{MessageBuilder, corpus};
use bento_insight::{Confidence, Extractor, Insight, InsightKind, MessageView, Provenance};

use super::*;

struct Fixed(&'static str, Vec<Insight>);

impl Extractor for Fixed {
    fn id(&self) -> &'static str {
        self.0
    }
    fn version(&self) -> String {
        "1".into()
    }
    fn extract(&self, _: &MessageView<'_>) -> Vec<Insight> {
        self.1.clone()
    }
}

struct Panics;

impl Extractor for Panics {
    fn id(&self) -> &'static str {
        "panics"
    }
    fn version(&self) -> String {
        "1".into()
    }
    fn extract(&self, _: &MessageView<'_>) -> Vec<Insight> {
        panic!("secret content must not matter")
    }
    fn explain(&self, _: &MessageView<'_>) -> Vec<Explanation> {
        panic!("boom")
    }
}

fn code(value: &str) -> Insight {
    Insight {
        kind: InsightKind::Code {
            value: value.into(),
            origin_bound: None,
        },
        provenance: Provenance::Text,
        confidence: Confidence::Likely,
        score: 700,
        forwarded: false,
    }
}

fn order(number: &str) -> Insight {
    Insight {
        kind: InsightKind::Order {
            number: Some(number.into()),
            merchant: None,
            status: None,
            total: None,
            date: None,
            url: None,
        },
        provenance: Provenance::Structured,
        confidence: Confidence::Certain,
        score: 1000,
        forwarded: false,
    }
}

#[test]
fn a_panicking_extractor_makes_the_run_partial_only() {
    let runner = Runner::new(vec![
        Arc::new(Panics),
        Arc::new(Fixed("fixed", vec![code("123456")])),
    ]);
    let m = MessageBuilder::new().build();
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let a = runner.run(&m.view());
    let explained = runner.explain(&m.view());
    std::panic::set_hook(previous);
    assert_eq!(
        a.outcome,
        Outcome::Partial {
            failed: vec!["panics".into()]
        }
    );
    assert_eq!(a.items.len(), 1);
    assert_eq!(explained[0].rule, "panicked");
}

#[test]
fn invalid_and_excess_items_are_dropped() {
    let mut many: Vec<Insight> = (0..40)
        .map(|i| code(&format!("{:06}", 100_000 + i)))
        .collect();
    many.push(code("x"));
    let runner = Runner::new(vec![Arc::new(Fixed("many", many))]);
    let m = MessageBuilder::new().build();
    let a = runner.run(&m.view());
    assert_eq!(a.items.len(), 16);
    assert_eq!(a.dropped, 25);
}

#[test]
fn message_caps_apply_after_merge() {
    let a: Vec<Insight> = (0..16)
        .map(|i| code(&format!("{:06}", 200_000 + i)))
        .collect();
    let b: Vec<Insight> = (0..16)
        .map(|i| code(&format!("{:06}", 300_000 + i)))
        .collect();
    let c: Vec<Insight> = (0..16)
        .map(|i| code(&format!("{:06}", 400_000 + i)))
        .collect();
    let runner = Runner::new(vec![
        Arc::new(Fixed("a", a)),
        Arc::new(Fixed("b", b)),
        Arc::new(Fixed("c", c)),
    ]);
    let m = MessageBuilder::new().build();
    let out = runner.run(&m.view());
    assert_eq!(out.items.len(), 32);
    assert!(out.truncated);
    assert!(encoded_len(&out.items) <= MAX_ITEMS_BYTES);
}

#[test]
fn merge_drops_codes_equal_to_order_numbers_and_duplicates() {
    let merged = merge(vec![
        order("774411"),
        code("774411"),
        code("123456"),
        code("123456"),
    ]);
    assert_eq!(merged, [order("774411"), code("123456")]);
}

#[test]
fn kinds_count_only_likely_and_unforwarded() {
    let mut weak = code("111111");
    weak.confidence = Confidence::Possible;
    weak.score = 500;
    let mut fwd = order("A1");
    fwd.forwarded = true;
    let runner = Runner::new(vec![Arc::new(Fixed("f", vec![weak, fwd]))]);
    let m = MessageBuilder::new().build();
    let a = runner.run(&m.view());
    assert!(a.kinds.is_empty());
    assert_eq!(a.code, None);
}

#[test]
fn fingerprint_changes_with_versions_and_order() {
    let a = Runner::new(vec![
        Arc::new(Fixed("a", vec![])),
        Arc::new(Fixed("b", vec![])),
    ]);
    let b = Runner::new(vec![
        Arc::new(Fixed("b", vec![])),
        Arc::new(Fixed("a", vec![])),
    ]);
    assert_ne!(a.extract_fp(), b.extract_fp());
}

#[test]
fn null_extractor_passes_the_conformance_suite() {
    bento_insight::testing::run_conformance(&Fixed("null", vec![]));
    assert!(corpus().len() > 20);
}
