//! The summary contract's suite over the off summarizer.

use bento_summary::testing::{naive_codes, run_summarizer_suite};
use bento_summary_off::OffSummarizer;

#[test]
fn conformance() {
    run_summarizer_suite(&OffSummarizer, &naive_codes);
}
