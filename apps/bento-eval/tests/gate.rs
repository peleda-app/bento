//! The zero-tolerance part of the corpus gate as a cargo test (EVALUATION "The gate", step 1):
//! `verified_wrong`, `verified_over_label`, `verified_unsafe`, `promo_as_code` at `Likely` and
//! `sensitive_unaligned` are 0 on train, holdout and regressions, the promo share at `Possible`
//! is at most 0.5%, and no regression case fails. Failure messages name metrics and counts only.

use bento_eval::{default_corpus_dir, run, zero_tolerance};

#[test]
fn zero_tolerance_metrics_are_zero_on_every_split() {
    let evaluation = run(&default_corpus_dir()).expect("the corpus evaluates");
    assert!(
        evaluation.scored.len() >= 2_000,
        "the corpus is smaller than EVALUATION's phase 2 minimum"
    );
    let failures = zero_tolerance(&evaluation.report);
    let lines: Vec<String> = failures.iter().map(ToString::to_string).collect();
    assert!(
        failures.is_empty(),
        "zero-tolerance failures:\n{}",
        lines.join("\n")
    );
}
