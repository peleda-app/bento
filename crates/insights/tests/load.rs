//! Load: stage A and stage B over a large synthetic batch (100,000 messages in release builds,
//! 5,000 in debug builds). Asserts bounded, valid output; prints throughput.

mod common;

use std::sync::Arc;
use std::time::Instant;

use bento_category::Categorizer;
use bento_category_signals::SignalsCategorizer;
use bento_insight::testing::{Message, MessageBuilder, corpus};
use bento_insight::validate_items;
use bento_insights::{DeriveContext, Outcome, derive};
use bento_trust::TrustPolicy;

fn synthetic(i: usize, templates: &[Message]) -> Message {
    match i % 4 {
        0 => templates[i % templates.len()].clone(),
        1 => MessageBuilder::new()
            .from(None, &format!("no-reply@s{}.example.com", i % 97))
            .subject("Your verification code")
            .paragraph(&format!("Your code is {:06}.", (i * 7_919) % 1_000_000))
            .build(),
        2 => MessageBuilder::new()
            .from(Some("Friend"), &format!("friend{}@example.org", i % 13))
            .subject("Dinner")
            .paragraph(&format!("See you at {} pm, table for {}.", i % 12, i % 6))
            .build(),
        _ => MessageBuilder::new()
            .from(None, &format!("news@n{}.example.com", i % 31))
            .list_id("news.example.com")
            .unsubscribe_https("https://news.example.com/u")
            .button("Track package", &format!("https://shop.example.com/t/{i}"))
            .paragraph(&"Lorem ipsum dolor sit amet. ".repeat(40))
            .build(),
    }
}

#[test]
fn stage_a_and_b_over_a_large_batch() {
    let n = if cfg!(debug_assertions) {
        5_000
    } else {
        100_000
    };
    let templates: Vec<Message> = corpus()
        .into_iter()
        .filter(|c| c.name != "text-at-doc-limit" && c.name != "blocks-over-view-cap")
        .map(|c| c.message)
        .collect();
    let runner = common::runner();
    let policy = TrustPolicy::new(&["mx.example.org"], 1);
    let cats: Vec<Arc<dyn Categorizer>> = vec![Arc::new(SignalsCategorizer)];
    let ctx = DeriveContext {
        policy: &policy,
        alias: None,
        own_addresses: &[],
        in_sent: false,
        categorizers: &cats,
        category_override: None,
        health: true,
        people: None,
    };
    let messages: Vec<Message> = (0..n).map(|i| synthetic(i, &templates)).collect();
    let started = Instant::now();
    let mut items = 0usize;
    let mut stage_a = Vec::with_capacity(messages.len());
    for m in &messages {
        let a = runner.run(&m.view());
        assert_eq!(a.outcome, Outcome::Complete);
        assert!(validate_items(&a.items).is_ok());
        items += a.items.len();
        stage_a.push(a);
    }
    let a_time = started.elapsed();
    let started = Instant::now();
    for a in &stage_a {
        let _ = derive(a, &ctx);
    }
    let b_time = started.elapsed();
    assert!(items > 0);
    println!(
        "stage A: {n} messages in {a_time:?} ({:.1} µs each); stage B: {b_time:?} ({:.2} µs each)",
        a_time.as_secs_f64() * 1e6 / n as f64,
        b_time.as_secs_f64() * 1e6 / n as f64
    );
}

#[test]
fn hostile_caps_finish() {
    let runner = common::runner();
    for case in corpus() {
        let started = Instant::now();
        let a = runner.run(&case.message.view());
        assert!(validate_items(&a.items).is_ok());
        println!("{}: {:?}", case.name, started.elapsed());
    }
}
