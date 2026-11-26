//! The contract's conformance suite over every case, with the exact value expected for each.

mod common;

use bento_extract::testing::conformance;
use bento_extract_code::CodeExtractor;

#[test]
fn keeps_the_contract() {
    let samples = common::all();
    assert!(samples.len() >= 40, "{} cases", samples.len());
    let cases: Vec<_> = samples.iter().map(common::Sample::case).collect();
    conformance(&CodeExtractor::new(), &cases);
}
