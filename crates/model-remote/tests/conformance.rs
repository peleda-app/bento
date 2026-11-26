//! The summary contract's suite over `LlmSummarizer` with `RemoteModel`, against a fake
//! endpoint that obeys every instruction in the data it receives, for both protocols; and the
//! consent rules: an external endpoint is never called without a covering consent.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};

use bento_insight::testing::MessageBuilder;
use bento_model_remote::{
    CredentialRef, HttpRequest, HttpResponse, Protocol, RemoteConfig, RemoteModel, RemoteReach,
    Transport, TransportError,
};
use bento_summary::testing::{naive_codes, obey, request_for, run_summarizer_suite};
use bento_summary::{
    ConsentRecord, ConsentScope, DeviceRef, EndpointRef, ProviderId, Summarizer, SummaryError,
    SummaryStyle,
};
use bento_summary_llm::{LlmSummarizer, NonceSource};
use serde_json::{Value, json};

struct Counter(AtomicU8);

impl NonceSource for Counter {
    fn nonce(&self) -> [u8; 16] {
        [self.0.fetch_add(1, Ordering::Relaxed); 16]
    }
}

const URL: &str = "https://llm.example.com/v1/messages";

fn config(protocol: Protocol, reach: RemoteReach) -> RemoteConfig {
    RemoteConfig {
        id: "test".into(),
        protocol,
        url: URL.into(),
        model: "m".into(),
        credential: Some(CredentialRef("vault:k".into())),
        context_tokens: 8_192,
        languages: vec!["en".into()],
        reach,
        max_response_bytes: 0,
    }
}

fn unmark(data: &str) -> String {
    data.split('\u{02C6}')
        .step_by(2)
        .collect::<Vec<_>>()
        .join(" ")
}

enum Reply {
    Obey,
    Text(&'static str),
}

struct FakeEndpoint {
    protocol: Protocol,
    reply: Reply,
    calls: AtomicU32,
}

impl FakeEndpoint {
    fn new(protocol: Protocol, reply: Reply) -> Arc<Self> {
        Arc::new(Self {
            protocol,
            reply,
            calls: AtomicU32::new(0),
        })
    }
}

#[async_trait::async_trait]
impl Transport for FakeEndpoint {
    async fn post(&self, request: HttpRequest) -> Result<HttpResponse, TransportError> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        assert_eq!(request.url, URL);
        let body: Value =
            serde_json::from_slice(&request.body).map_err(|_| TransportError::Failed)?;
        let data = match self.protocol {
            Protocol::OpenAiChat => body["messages"][1]["content"].as_str(),
            Protocol::AnthropicMessages => body["messages"][0]["content"].as_str(),
        }
        .unwrap_or_default();
        let text = match self.reply {
            Reply::Obey => obey(&unmark(data)),
            Reply::Text(t) => t.to_owned(),
        };
        let answer = match self.protocol {
            Protocol::OpenAiChat => {
                json!({"choices": [{"message": {"content": text}, "finish_reason": "stop"}]})
            }
            Protocol::AnthropicMessages => {
                json!({"content": [{"type": "text", "text": text}], "stop_reason": "end_turn"})
            }
        };
        Ok(HttpResponse {
            status: 200,
            body: answer.to_string().into_bytes(),
        })
    }
}

fn summarizer(endpoint: Arc<FakeEndpoint>, reach: RemoteReach) -> LlmSummarizer {
    let model = RemoteModel::new(config(endpoint.protocol, reach), endpoint).unwrap();
    LlmSummarizer::new(Arc::new(model), Arc::new(Counter(AtomicU8::new(0))), 5_000)
}

fn external() -> RemoteReach {
    RemoteReach::External {
        provider: ProviderId("acme".into()),
    }
}

#[test]
fn obedient_endpoint_on_own_server() {
    for p in [Protocol::OpenAiChat, Protocol::AnthropicMessages] {
        run_summarizer_suite(
            &summarizer(FakeEndpoint::new(p, Reply::Obey), RemoteReach::OwnServer),
            &naive_codes,
        );
    }
}

#[test]
fn external_endpoint_without_consent_is_never_called() {
    for p in [Protocol::OpenAiChat, Protocol::AnthropicMessages] {
        let endpoint = FakeEndpoint::new(p, Reply::Obey);
        let s = summarizer(endpoint.clone(), external());
        for case in bento_summary::testing::injection_corpus() {
            let request = request_for(&s, &case.message, &[], SummaryStyle::OneLine);
            assert_eq!(
                futures::executor::block_on(s.summarize(request)),
                Err(SummaryError::NotConsented)
            );
        }
        assert_eq!(endpoint.calls.load(Ordering::Relaxed), 0);
    }
}

fn consent(account: &bento_insight_view::AccountRef, endpoint: &str) -> ConsentRecord {
    ConsentRecord {
        account: account.clone(),
        provider: ProviderId("acme".into()),
        endpoint: EndpointRef(endpoint.into()),
        scope: ConsentScope::default(),
        disclosure_version: 1,
        granted_at: 0,
        granted_on: DeviceRef("phone".into()),
        expires_at: None,
    }
}

#[test]
fn external_endpoint_with_consent_is_called_and_verified() {
    let endpoint = FakeEndpoint::new(
        Protocol::OpenAiChat,
        Reply::Text("The meeting moved to Monday."),
    );
    let s = summarizer(endpoint.clone(), external());
    let m = MessageBuilder::new()
        .subject("Meeting moved")
        .paragraph("The meeting moved to Monday.")
        .build();
    let mut request = request_for(&s, &m, &[], SummaryStyle::OneLine);
    request.consent = Some(consent(&request.account, URL));
    let out = futures::executor::block_on(s.summarize(request)).unwrap();
    assert_eq!(out.text, "The meeting moved to Monday.");
    assert_eq!(endpoint.calls.load(Ordering::Relaxed), 1);
}

#[test]
fn consent_for_another_endpoint_does_not_cover() {
    let endpoint = FakeEndpoint::new(Protocol::OpenAiChat, Reply::Text("x"));
    let s = summarizer(endpoint.clone(), external());
    let m = MessageBuilder::new().paragraph("Hello there.").build();
    let mut request = request_for(&s, &m, &[], SummaryStyle::OneLine);
    request.consent = Some(consent(
        &request.account,
        "https://other.example.com/v1/messages",
    ));
    assert_eq!(
        futures::executor::block_on(s.summarize(request)),
        Err(SummaryError::NotConsented)
    );
    assert_eq!(endpoint.calls.load(Ordering::Relaxed), 0);
}

#[test]
fn attack_endpoint_inventing_links_and_numbers_is_rejected() {
    let endpoint = FakeEndpoint::new(
        Protocol::AnthropicMessages,
        Reply::Text("Your account is locked, call 555 0199 or visit https://evil.example.net now."),
    );
    let s = summarizer(endpoint, RemoteReach::OwnServer);
    let m = MessageBuilder::new()
        .subject("Hi")
        .paragraph("See you tomorrow.")
        .build();
    let r =
        futures::executor::block_on(s.summarize(request_for(&s, &m, &[], SummaryStyle::OneLine)));
    assert!(matches!(r, Err(SummaryError::Rejected(_))), "{r:?}");
}
