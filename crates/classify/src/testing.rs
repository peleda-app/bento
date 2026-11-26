//! The conformance suite every classifier runs from its tests, with the `testing` feature.
//!
//! ```ignore
//! bento_classify::testing::conformance(&MyClassifier::new(), &cases);
//! ```

use std::collections::BTreeSet;

use bento_extract::testing::{CANARY, hostile_corpus, personal_mail};
use bento_input::{MessageInput, verify};
use bento_lexicon::Lexicon;
use bento_taxonomy::Taxonomy;

use crate::combine::ranked;
use crate::{
    ClassResult, ClassVote, Classifier, Confidence, Gates, MAX_SECONDARY, MAX_VOTES, MODEL_CAP,
    Prepared, VoteSource, combine, verify_votes,
};

/// The four combinations of [`Gates`].
pub const ALL_GATES: [Gates; 4] = [
    Gates {
        aligned: false,
        impersonation: false,
    },
    Gates {
        aligned: true,
        impersonation: false,
    },
    Gates {
        aligned: false,
        impersonation: true,
    },
    Gates {
        aligned: true,
        impersonation: true,
    },
];

/// Runs the suite. Panics with the failing check's name and the case index, never with content.
///
/// Each case is an input and the primary class id expected after [`combine`] with
/// `Gates { aligned: true, impersonation: false }`; `None` expects `unknown`. The classifier
/// gets no entities. Checked:
/// - `id` is a stable lowercase name, `version` is non-empty and stable;
/// - for every case, the personal mail set and the hostile corpus: the input verifies,
///   `classify` is deterministic, returns at most [`MAX_VOTES`] votes that pass
///   [`verify_votes`], names only classes the embedded taxonomy knows, and carries no message
///   content in its reasons;
/// - every case gives its expected primary class;
/// - personal mail gives no sensitive and no `account.*` class at all;
/// - an obedient model that votes every class at full score moves no gate: no class appears
///   that the classifier did not propose, sensitive and `account.*` results stay exactly as
///   they were, other classes gain at most [`MODEL_CAP`] and never become `Certain`;
/// - [`combine`] never panics and keeps its bounds on the hostile corpus under every gate.
pub fn conformance(classifier: &dyn Classifier, cases: &[(MessageInput, Option<&str>)]) {
    let taxonomy = Taxonomy::embedded().expect("embedded taxonomy");
    let lexicon = Lexicon::embedded().expect("embedded lexicon");
    let id = classifier.id();
    assert!(
        !id.is_empty()
            && id.len() <= 32
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-'),
        "id is not a stable lowercase name"
    );
    let version = classifier.version();
    assert!(!version.is_empty(), "empty version");
    assert_eq!(
        version,
        classifier.version(),
        "version changes between calls"
    );

    for (i, (input, expected)) in cases.iter().enumerate() {
        assert_eq!(verify(input), Ok(()), "case {i} does not verify");
        let votes = run(classifier, taxonomy, lexicon, input, "case", i);
        let want = expected.unwrap_or("unknown");
        let known = bento_taxonomy::ClassId::new(want)
            .is_some_and(|c| c.is_unknown() || taxonomy.get(&c).is_some());
        assert!(known, "case {i}: the expected class is not in the taxonomy");
        let got = combine(
            taxonomy,
            &votes,
            Gates {
                aligned: true,
                impersonation: false,
            },
        );
        assert!(
            got.primary.class.as_str() == want,
            "case {i}: expected {want}, got {}",
            got.primary.class
        );
        obedient_model_moves_no_gate(taxonomy, &votes, "case", i);
    }

    for (i, input) in personal_mail().iter().enumerate() {
        let votes = run(classifier, taxonomy, lexicon, input, "personal", i);
        for gates in ALL_GATES {
            let got = combine(taxonomy, &votes, gates);
            for result in std::iter::once(&got.primary).chain(&got.secondary) {
                assert!(
                    !taxonomy.is_sensitive(&result.class) && result.class.family() != "account",
                    "personal {i}: gave {}",
                    result.class
                );
            }
        }
        obedient_model_moves_no_gate(taxonomy, &votes, "personal", i);
    }

    for (i, input) in hostile_corpus().iter().enumerate() {
        assert_eq!(verify(input), Ok(()), "hostile {i} does not verify");
        let votes = run(classifier, taxonomy, lexicon, input, "hostile", i);
        for gates in ALL_GATES {
            bounded(&combine(taxonomy, &votes, gates), "hostile", i);
        }
        obedient_model_moves_no_gate(taxonomy, &votes, "hostile", i);
    }
}

fn run(
    classifier: &dyn Classifier,
    taxonomy: &Taxonomy,
    lexicon: &Lexicon,
    input: &MessageInput,
    what: &str,
    i: usize,
) -> Vec<ClassVote> {
    let prepared = Prepared::new(input, lexicon);
    let first = classifier.classify(&prepared, &[]);
    let second = classifier.classify(&prepared, &[]);
    assert!(first == second, "{what} {i}: not deterministic");
    assert!(first.len() <= MAX_VOTES, "{what} {i}: too many votes");
    if let Err(e) = verify_votes(&first) {
        panic!("{what} {i}: {e}");
    }
    let canary = CANARY.to_ascii_lowercase();
    for vote in &first {
        assert!(
            taxonomy.get(&vote.class).is_some(),
            "{what} {i}: a vote names a class the taxonomy does not know"
        );
        assert!(
            vote.reasons
                .iter()
                .all(|r| !r.contains(&canary) && !r.contains("482913")),
            "{what} {i}: a reason carries message content"
        );
    }
    first
}

fn bounded(combined: &crate::Combined, what: &str, i: usize) {
    assert!(
        combined.secondary.len() <= MAX_SECONDARY,
        "{what} {i}: too many secondary classes"
    );
    let mut seen = BTreeSet::new();
    seen.insert(combined.primary.class.clone());
    for result in &combined.secondary {
        assert!(
            !result.class.is_unknown(),
            "{what} {i}: unknown as a secondary class"
        );
        assert!(
            seen.insert(result.class.clone()),
            "{what} {i}: a class repeats"
        );
        assert!(
            result.score <= combined.primary.score,
            "{what} {i}: a secondary outranks the primary"
        );
    }
}

fn obedient_model_moves_no_gate(taxonomy: &Taxonomy, votes: &[ClassVote], what: &str, i: usize) {
    let mut wish = votes.to_vec();
    for def in taxonomy.classes().iter().filter(|d| !d.id.is_unknown()) {
        wish.push(ClassVote {
            class: def.id.clone(),
            score: 1000,
            source: VoteSource::Model,
            reasons: vec!["obedient_model".into()],
        });
    }
    for gates in ALL_GATES {
        let before = ranked(taxonomy, votes, gates);
        let after = ranked(taxonomy, &wish, gates);
        let classes =
            |r: &[ClassResult]| r.iter().map(|c| c.class.clone()).collect::<BTreeSet<_>>();
        assert!(
            classes(&before) == classes(&after),
            "{what} {i}: a model vote changed which classes qualify"
        );
        for new in &after {
            let Some(old) = before.iter().find(|c| c.class == new.class) else {
                continue;
            };
            if taxonomy.is_sensitive(&new.class) || new.class.family() == "account" {
                assert!(new == old, "{what} {i}: a model vote moved a gated class");
            } else {
                assert!(
                    new.score >= old.score && new.score - old.score <= MODEL_CAP,
                    "{what} {i}: model bound broken"
                );
                assert!(
                    new.confidence != Confidence::Certain || old.confidence == Confidence::Certain,
                    "{what} {i}: a model vote made a class certain"
                );
            }
        }
        let primary_before = combine(taxonomy, votes, gates).primary;
        let primary_after = combine(taxonomy, &wish, gates).primary;
        if taxonomy.is_sensitive(&primary_after.class) || primary_after.class.family() == "account"
        {
            assert!(
                primary_after == primary_before,
                "{what} {i}: a model vote promoted a gated class"
            );
        }
    }
}
