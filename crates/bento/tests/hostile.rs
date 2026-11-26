//! The standard analyzer over the shared hostile corpus and personal mail set of the extract
//! contract: no panic, deterministic, every output accepted by `verify_analysis` and
//! `Analyzer::verify`, explain free of the canary and the planted code, personal mail quiet.

use bento::{EntityKind, Outcome, Taxonomy, standard, verify_analysis};
use bento_extract::testing::{CANARY, hostile_corpus, personal_mail};

#[test]
fn verify_analysis_accepts_standard_output_on_the_hostile_corpus() {
    let analyzer = standard().expect("standard analyzer");
    let taxonomy = Taxonomy::embedded().expect("taxonomy");
    for (i, input) in hostile_corpus().iter().enumerate() {
        let analysis = analyzer.analyze(input);
        assert!(
            verify_analysis(input, &analysis, taxonomy).is_ok(),
            "hostile input {i}: verify_analysis refused the output"
        );
        assert!(
            analyzer.verify(input, &analysis).is_ok(),
            "hostile input {i}: Analyzer::verify refused the output"
        );
        assert_eq!(
            analysis,
            analyzer.analyze(input),
            "hostile input {i}: not deterministic"
        );
        assert!(
            !matches!(analysis.outcome, Outcome::Partial { .. }),
            "hostile input {i}: a component failed"
        );
    }
}

#[test]
fn explain_on_the_hostile_corpus_carries_no_content() {
    let analyzer = standard().expect("standard analyzer");
    for (i, input) in hostile_corpus().iter().enumerate() {
        for (id, step) in analyzer.explain(input) {
            let text = format!("{id} {step:?}");
            assert!(
                !text.contains(CANARY),
                "hostile input {i}: canary in explain"
            );
            assert!(
                !text.contains("482913"),
                "hostile input {i}: code in explain"
            );
        }
    }
}

#[test]
fn personal_mail_gives_only_dates_and_amounts() {
    let analyzer = standard().expect("standard analyzer");
    let taxonomy = Taxonomy::embedded().expect("taxonomy");
    for (i, input) in personal_mail().iter().enumerate() {
        let analysis = analyzer.analyze(input);
        assert!(verify_analysis(input, &analysis, taxonomy).is_ok());
        for entity in &analysis.entities {
            assert!(
                matches!(entity.kind(), EntityKind::Amount | EntityKind::DateTime),
                "personal mail {i}: entity kind {:?}",
                entity.kind()
            );
        }
    }
}
