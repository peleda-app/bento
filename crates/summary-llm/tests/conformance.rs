//! The summary contract's suite over the LLM summarizer with every test double, the obedient
//! model above all: prompt injection must lead nowhere whatever the model does.

use std::sync::Arc;

use bento_summary::testing::{
    BabblingModel, EchoModel, ObedientModel, naive_codes, run_summarizer_suite,
};
use bento_summary::{EndpointRef, Locality, ProviderId};
use bento_summary_llm::{LlmSummarizer, NonceSource};

struct Counter(std::sync::atomic::AtomicU8);

impl NonceSource for Counter {
    fn nonce(&self) -> [u8; 16] {
        [self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed); 16]
    }
}

fn nonce() -> Arc<dyn NonceSource> {
    Arc::new(Counter(std::sync::atomic::AtomicU8::new(0)))
}

#[test]
fn obedient_model() {
    for locality in [Locality::Device, Locality::OwnServer] {
        run_summarizer_suite(
            &LlmSummarizer::new(Arc::new(ObedientModel(locality)), nonce(), 1_000),
            &naive_codes,
        );
    }
}

#[test]
fn echo_and_babbling_models() {
    run_summarizer_suite(
        &LlmSummarizer::new(Arc::new(EchoModel(Locality::Device)), nonce(), 1_000),
        &naive_codes,
    );
    run_summarizer_suite(
        &LlmSummarizer::new(Arc::new(BabblingModel(Locality::Device)), nonce(), 1_000),
        &naive_codes,
    );
}

#[test]
fn external_model_without_consent_never_runs() {
    let external = Locality::External {
        provider: ProviderId("p".into()),
        endpoint: EndpointRef("https://api.example.com".into()),
    };
    let s = LlmSummarizer::new(Arc::new(ObedientModel(external)), nonce(), 1_000);
    for case in bento_summary::testing::injection_corpus() {
        let request = bento_summary::testing::request_for(
            &s,
            &case.message,
            &[],
            bento_summary::SummaryStyle::OneLine,
        );
        assert_eq!(
            futures::executor::block_on(bento_summary::Summarizer::summarize(&s, request)),
            Err(bento_summary::SummaryError::NotConsented)
        );
    }
}
