//! The summary contract's suite (with the injection corpus) over the extractive summarizer.

use bento_summary::testing::{naive_codes, run_summarizer_suite};
use bento_summary_extractive::ExtractiveSummarizer;

#[test]
fn conformance() {
    run_summarizer_suite(&ExtractiveSummarizer, &naive_codes);
}
