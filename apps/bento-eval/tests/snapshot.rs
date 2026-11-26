//! The golden snapshot of the standard analyzer over the corpus (EVALUATION "The gate", step 4):
//! one line per case with its id, `analysis_fp`, primary class and entity kinds, compared with
//! `golden/analysis.jsonl`. Regenerate after review with `BENTO_BLESS=1`.

use bento_eval::{default_corpus_dir, default_golden_path, run, snapshot, snapshot_diff};

#[test]
fn golden_snapshot_matches() {
    let evaluation = run(&default_corpus_dir()).expect("the corpus evaluates");
    let current = snapshot(&evaluation.scored);
    let path = default_golden_path();
    if std::env::var_os("BENTO_BLESS").is_some_and(|v| v == "1") {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("golden directory");
        }
        std::fs::write(&path, &current).expect("golden snapshot written");
        return;
    }
    let golden = std::fs::read_to_string(&path)
        .expect("golden/analysis.jsonl exists; write it with BENTO_BLESS=1");
    let diff = snapshot_diff(&golden, &current);
    let first: Vec<&str> = diff.iter().take(20).map(String::as_str).collect();
    assert!(
        diff.is_empty(),
        "{} cases differ from the golden snapshot (first: {}); review, bump the affected \
         versions and rerun with BENTO_BLESS=1",
        diff.len(),
        first.join(", ")
    );
    assert_eq!(golden, current, "the golden snapshot is not byte-identical");
}

#[test]
fn snapshot_lines_are_sorted_and_hold_no_values() {
    let evaluation = run(&default_corpus_dir()).expect("the corpus evaluates");
    let text = snapshot(&evaluation.scored);
    let mut last = String::new();
    let mut lines = 0;
    for line in text.lines() {
        let value: serde_json::Value = serde_json::from_str(line).expect("a JSON line");
        let object = value.as_object().expect("an object");
        let keys: Vec<&str> = object.keys().map(String::as_str).collect();
        assert_eq!(keys, ["confidence", "fp", "id", "kinds", "primary"]);
        let id = object["id"].as_str().unwrap_or_default().to_string();
        assert!(id > last, "snapshot ids are not sorted and unique");
        assert_eq!(object["fp"].as_str().map(str::len), Some(16));
        last = id;
        lines += 1;
    }
    assert_eq!(lines, evaluation.scored.len());
}
