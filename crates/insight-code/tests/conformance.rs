//! The contract's conformance suite over the code extractor.

use bento_insight::testing::run_conformance;
use bento_insight_code::CodeExtractor;

#[test]
fn conformance() {
    run_conformance(&CodeExtractor::new());
}
