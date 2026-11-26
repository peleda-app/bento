//! Load: many analyses of hostile-corpus-sized inputs complete and keep the caps. Nothing here
//! measures time; the full run is ignored by default (`cargo test -p bento-run --test load
//! -- --ignored`).

mod common;

use bento_extract::testing::hostile_corpus;
use bento_extract::{EntityKind, MAX_MESSAGE_ENTITIES};
use bento_input::MessageInput;
use common::*;

fn corpus() -> Vec<MessageInput> {
    let mut all = hostile_corpus();
    all.push(sign_in_message());
    all
}

fn run(analyses: usize) {
    let a = honest_analyzer();
    let corpus = corpus();
    let mut done = 0usize;
    for input in corpus.iter().cycle().take(analyses) {
        let analysis = a.analyze(input);
        assert!(analysis.entities.len() <= MAX_MESSAGE_ENTITIES, "cap");
        assert!(
            analysis
                .entities
                .iter()
                .filter(|e| e.kind() == EntityKind::OneTimeCode)
                .count()
                <= 1,
            "codes"
        );
        done += 1;
    }
    assert_eq!(done, analyses);
}

#[test]
fn a_small_load_completes() {
    run(2 * corpus().len());
}

#[test]
#[ignore = "long: 10,000 analyses of hostile-corpus-sized inputs"]
fn ten_thousand_analyses_complete() {
    run(10_000);
}
