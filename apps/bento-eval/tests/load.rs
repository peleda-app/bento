//! A load test: the whole corpus 50 times through one analyzer; no case may change its
//! `analysis_fp` between passes. Ignored by default (`-- --ignored`); nothing measures time.

use bento::analysis_fp;
use bento_corpus::load_dir;
use bento_eval::{analyzer, default_corpus_dir};

const PASSES: usize = 50;

#[test]
#[ignore = "runs the corpus 50 times; run with -- --ignored"]
fn fifty_passes_keep_every_fingerprint() {
    let cases = load_dir(&default_corpus_dir()).expect("the corpus loads");
    let analyzer = analyzer().expect("the corpus analyzer");
    let first: Vec<String> = cases
        .iter()
        .map(|c| analysis_fp(&analyzer.analyze(&c.input)))
        .collect();
    for pass in 1..PASSES {
        for (case, fp) in cases.iter().zip(&first) {
            assert_eq!(
                &analysis_fp(&analyzer.analyze(&case.input)),
                fp,
                "case {} changed its fingerprint in pass {pass}",
                case.id
            );
        }
    }
}
