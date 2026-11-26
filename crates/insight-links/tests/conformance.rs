//! The contract's conformance suite over the links extractor.

use bento_insight::testing::run_conformance;
use bento_insight_links::LinksExtractor;

#[test]
fn conformance() {
    run_conformance(&LinksExtractor::new());
}
