//! The default summarizer: always [`SummaryError::Unavailable`]. Summaries are off until the
//! person turns them on.

use async_trait::async_trait;
use bento_summary::{
    Locality, Summarizer, SummarizerDescriptor, Summary, SummaryError, SummaryRequest,
};

/// Never summarizes, never reads the request.
#[derive(Debug, Clone, Copy, Default)]
pub struct OffSummarizer;

#[async_trait]
impl Summarizer for OffSummarizer {
    fn descriptor(&self) -> SummarizerDescriptor {
        SummarizerDescriptor {
            id: "off".to_owned(),
            version: "1".to_owned(),
            locality: Locality::Device,
        }
    }

    async fn summarize(&self, _: SummaryRequest) -> Result<Summary, SummaryError> {
        Err(SummaryError::Unavailable)
    }
}
