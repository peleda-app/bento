//! Contract of summarizers: [`Summarizer`] (task-level, platform models implement it
//! directly) and [`TextModel`] (a completion model without tools, network, files or memory),
//! the only way to make their input ([`redact`]), the check every summary passes
//! ([`verify_summary`]), consent records and eligibility. Behind `testing`: the conformance
//! suite with the prompt injection corpus and test doubles, among them an obedient model that
//! follows every instruction it finds.
//!
//! A summary is display text. It never feeds notifications, categories, trust, rules, links,
//! people or any action.

use async_trait::async_trait;

mod eligibility;
mod redact;
#[cfg(feature = "testing")]
pub mod testing;
mod types;
mod verify;

pub use eligibility::{EligibilityInput, Ineligible, eligibility};
pub use redact::{
    EXTERNAL_BUDGET_CHARS, LOCAL_BUDGET_CHARS, RedactedInput, RedactionPolicy, redact,
};
pub use types::*;
pub use verify::{MAX_RAW_BYTES, verify_summary};

/// Makes a summary of one message.
///
/// Every implementation guarantees: it reads only the [`SummaryRequest`]; it refuses an
/// external call without a covering [`ConsentRecord`] (`NotConsented`) and an input redacted
/// for a nearer reach than its own (`NotConsented`); every `Ok` summary passed
/// [`verify_summary`] against the request's input; errors carry no content; it keeps nothing
/// between calls.
#[async_trait]
pub trait Summarizer: Send + Sync {
    /// Who it is.
    fn descriptor(&self) -> SummarizerDescriptor;

    /// The summary for `request`.
    async fn summarize(&self, request: SummaryRequest) -> Result<Summary, SummaryError>;
}

/// A text completion model. It has no tools, no function calling, no network or file access
/// of its own and no memory across calls; the only thing its input can change is the returned
/// string.
#[async_trait]
pub trait TextModel: Send + Sync {
    /// Who it is.
    fn descriptor(&self) -> ModelDescriptor;

    /// Completes `prompt` within `budget`.
    async fn complete(&self, prompt: Prompt, budget: Budget) -> Result<String, ModelError>;
}

/// The checks every summarizer runs before making a summary: the input was redacted for at
/// least the summarizer's reach, and an external locality has a covering consent.
pub fn check_request(request: &SummaryRequest, locality: &Locality) -> Result<(), SummaryError> {
    if request.input.reach() < locality.reach() {
        return Err(SummaryError::NotConsented);
    }
    if locality.reach() == Reach::External {
        let covered = request.consent.as_ref().is_some_and(|c| {
            c.covers(
                &request.account,
                locality,
                request.needs,
                request.disclosure_version,
                request.now_ms,
            )
        });
        if !covered {
            return Err(SummaryError::NotConsented);
        }
    }
    Ok(())
}

#[cfg(all(test, feature = "testing"))]
mod tests;
