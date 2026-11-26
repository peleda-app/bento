//! The category contract's conformance suite over the signals categorizer.

use bento_category::testing::run_conformance;
use bento_category_signals::SignalsCategorizer;

#[test]
fn conformance() {
    run_conformance(&SignalsCategorizer);
}
