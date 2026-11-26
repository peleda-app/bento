//! The contract's conformance suite over the parcel extractor.

use bento_insight::testing::run_conformance;
use bento_insight_parcel::ParcelExtractor;

#[test]
fn conformance() {
    run_conformance(&ParcelExtractor::new());
}
