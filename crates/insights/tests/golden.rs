//! A golden snapshot of stage A over the corpus: any output change must come with a version
//! change (a new extract fingerprint). Regenerate with `UPDATE_GOLDEN=1`.

mod common;

use bento_insight::testing::corpus;
use serde_json::{Value, json};

const PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/stage_a.json");

#[test]
fn golden_snapshot() {
    let runner = common::runner();
    let cases: Vec<Value> = corpus()
        .iter()
        .map(|c| {
            let a = runner.run(&c.message.view());
            json!({
                "name": c.name,
                "items": a.items,
                "signals": a.signals,
                "kinds": a.kinds,
                "truncated": a.truncated,
                "dropped": a.dropped,
            })
        })
        .collect();
    let now = json!({ "extract_fp": runner.extract_fp(), "cases": cases });
    let text = serde_json::to_string_pretty(&now).unwrap() + "\n";
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(PATH, &text).unwrap();
        return;
    }
    let stored: Value = serde_json::from_str(
        &std::fs::read_to_string(PATH).expect("golden file; run with UPDATE_GOLDEN=1"),
    )
    .unwrap();
    if stored["cases"] != now["cases"] {
        assert_ne!(
            stored["extract_fp"], now["extract_fp"],
            "stage A output changed without a version change: bump the extractor's version"
        );
        panic!("stage A output and version changed: review and regenerate with UPDATE_GOLDEN=1");
    }
    assert_eq!(
        stored["extract_fp"], now["extract_fp"],
        "version changed: regenerate with UPDATE_GOLDEN=1"
    );
}
