//! Property tests of the counting: for any expected and found keys, true positives, false
//! positives and false negatives add up, the `Likely` counts never exceed the counts at any
//! confidence, and every rate is within 0 and 1.

use std::collections::BTreeMap;

use bento::Confidence;
use bento_eval::{Counts, Found, KindScore};
use proptest::prelude::*;

fn confidence() -> impl Strategy<Value = Confidence> {
    prop_oneof![
        Just(Confidence::Possible),
        Just(Confidence::Likely),
        Just(Confidence::Certain),
    ]
}

proptest! {
    #[test]
    fn counts_add_up(
        expected in prop::collection::btree_set("[a-d]{1,2}", 0..6),
        found in prop::collection::btree_map("[a-d]{1,2}", confidence(), 0..6),
    ) {
        let score = KindScore {
            expected: expected.iter().map(|k| (k.clone(), None)).collect(),
            found: found
                .iter()
                .map(|(k, c)| (k.clone(), Found { confidence: *c, grade: None }))
                .collect::<BTreeMap<_, _>>(),
        };
        prop_assert_eq!(score.tp(false) + score.fn_(false), expected.len());
        prop_assert_eq!(score.tp(false) + score.fp(false), found.len());
        prop_assert!(score.tp(true) <= score.tp(false));
        prop_assert!(score.fp(true) <= score.fp(false));
        prop_assert!(score.fn_(true) >= score.fn_(false));
        prop_assert_eq!(score.exact(), expected.iter().eq(found.keys()));
        let counts = Counts { tp: score.tp(false), fp: score.fp(false), fn_: score.fn_(false) };
        for rate in [counts.precision(), counts.recall(), counts.f1()].into_iter().flatten() {
            prop_assert!((0.0..=1.0).contains(&rate));
        }
    }
}
