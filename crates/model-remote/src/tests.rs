use std::sync::{Arc, Mutex};

use bento_summary::{Budget, Locality, ModelError, Prompt, ProviderId, TextModel};
use proptest::prelude::*;
use serde_json::Value;

use super::*;

fn config(protocol: Protocol, reach: RemoteReach) -> RemoteConfig {
    RemoteConfig {
        id: "my-model".into(),
        protocol,
        url: "https://llm.example.com/v1/chat/completions".into(),
        model: "some-model-7b".into(),
        credential: Some(CredentialRef("vault:llm".into())),
        context_tokens: 8_192,
        languages: vec!["en".into(), "ru".into()],
        reach,
        max_response_bytes: 0,
    }
}

fn external() -> RemoteReach {
    RemoteReach::External {
        provider: ProviderId("acme".into()),
    }
}

fn prompt() -> Prompt {
    Prompt {
        instructions: "Summarize.".into(),
        data: "Hello^m^world".into(),
        marker: "^m^".into(),
    }
}

const BUDGET: Budget = Budget {
    max_output_tokens: 64,
    timeout_ms: 5_000,
};

struct Canned(
    Mutex<Option<Result<HttpResponse, TransportError>>>,
    Mutex<Vec<HttpRequest>>,
);

impl Canned {
    fn new(r: Result<HttpResponse, TransportError>) -> Arc<Self> {
        Arc::new(Self(Mutex::new(Some(r)), Mutex::new(Vec::new())))
    }
}

#[async_trait::async_trait]
impl Transport for Canned {
    async fn post(&self, request: HttpRequest) -> Result<HttpResponse, TransportError> {
        self.1.lock().unwrap().push(request);
        self.0
            .lock()
            .unwrap()
            .take()
            .unwrap_or(Err(TransportError::Failed))
    }
}

fn ok(body: &str) -> Result<HttpResponse, TransportError> {
    Ok(HttpResponse {
        status: 200,
        body: body.as_bytes().to_vec(),
    })
}

fn run(protocol: Protocol, r: Result<HttpResponse, TransportError>) -> Result<String, ModelError> {
    let m = RemoteModel::new(config(protocol, RemoteReach::OwnServer), Canned::new(r)).unwrap();
    futures::executor::block_on(m.complete(prompt(), BUDGET))
}

#[test]
fn valid_configs_pass() {
    for p in [Protocol::OpenAiChat, Protocol::AnthropicMessages] {
        assert_eq!(config(p, RemoteReach::OwnServer).check(), Ok(()));
        assert_eq!(config(p, external()).check(), Ok(()));
    }
    let mut c = config(Protocol::OpenAiChat, RemoteReach::OwnServer);
    c.url = "http://192.168.1.20:11434/v1/chat/completions".into();
    assert_eq!(c.check(), Ok(()));
    c.url = "http://[fd00::1]:8080/v1/chat/completions".into();
    assert_eq!(c.check(), Ok(()));
    c.credential = None;
    assert_eq!(c.check(), Ok(()));
}

#[test]
fn bad_configs_are_refused_by_field() {
    let base = config(Protocol::OpenAiChat, RemoteReach::OwnServer);
    type Edit = fn(&mut RemoteConfig);
    let cases: Vec<(Edit, ConfigError)> = vec![
        (|c| c.id = String::new(), ConfigError::Id),
        (|c| c.id = "has space".into(), ConfigError::Id),
        (
            |c| c.url = "ftp://llm.example.com/x".into(),
            ConfigError::Url,
        ),
        (
            |c| c.url = "https://user:pass@llm.example.com/x".into(),
            ConfigError::Url,
        ),
        (
            |c| c.url = "https://llm.example.com/x#frag".into(),
            ConfigError::Url,
        ),
        (|c| c.url = "https:///x".into(), ConfigError::Url),
        (
            |c| c.url = "https://llm.example.com/a b".into(),
            ConfigError::Url,
        ),
        (
            |c| c.url = "https://ллм.example.com/x".into(),
            ConfigError::Url,
        ),
        (
            |c| c.url = format!("https://llm.example.com/{}", "a".repeat(MAX_URL_LEN)),
            ConfigError::Url,
        ),
        (|c| c.model = String::new(), ConfigError::Model),
        (|c| c.model = "a\nb".into(), ConfigError::Model),
        (|c| c.context_tokens = 100, ConfigError::Context),
        (
            |c| c.languages = vec!["en us".into()],
            ConfigError::Languages,
        ),
        (
            |c| c.credential = Some(CredentialRef(String::new())),
            ConfigError::Credential,
        ),
        (|c| c.max_response_bytes = 10, ConfigError::ResponseCap),
        (
            |c| c.max_response_bytes = 10 << 20,
            ConfigError::ResponseCap,
        ),
    ];
    for (edit, want) in cases {
        let mut c = base.clone();
        edit(&mut c);
        assert_eq!(c.check(), Err(want), "{c:?}");
    }
}

#[test]
fn external_endpoints_need_https_and_a_provider() {
    let mut c = config(Protocol::OpenAiChat, external());
    c.url = "http://llm.example.com/v1/chat/completions".into();
    assert_eq!(c.check(), Err(ConfigError::CleartextExternal));
    let mut c = config(
        Protocol::OpenAiChat,
        RemoteReach::External {
            provider: ProviderId(String::new()),
        },
    );
    c.url = "https://llm.example.com/x".into();
    assert_eq!(c.check(), Err(ConfigError::Provider));
}

#[test]
fn locality_follows_the_declared_reach() {
    assert_eq!(
        config(Protocol::OpenAiChat, RemoteReach::OwnServer).locality(),
        Locality::OwnServer
    );
    let Locality::External { provider, endpoint } =
        config(Protocol::OpenAiChat, external()).locality()
    else {
        panic!("external");
    };
    assert_eq!(provider.0, "acme");
    assert_eq!(endpoint.0, "https://llm.example.com/v1/chat/completions");
}

#[test]
fn openai_request_has_roles_budget_and_no_secret() {
    let m = RemoteModel::new(
        config(Protocol::OpenAiChat, external()),
        Canned::new(ok("{}")),
    )
    .unwrap();
    let r = m.request(&prompt(), BUDGET);
    assert_eq!(r.url, "https://llm.example.com/v1/chat/completions");
    let body: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(body["model"], "some-model-7b");
    assert_eq!(body["messages"][0]["role"], "system");
    assert_eq!(body["messages"][0]["content"], "Summarize.");
    assert_eq!(body["messages"][1]["role"], "user");
    assert_eq!(body["messages"][1]["content"], "Hello^m^world");
    assert_eq!(body["max_tokens"], 64);
    assert_eq!(body["stream"], false);
    assert!(body.get("tools").is_none());
    assert_eq!(
        r.credential,
        Some(Credential {
            reference: CredentialRef("vault:llm".into()),
            scheme: AuthScheme::Bearer
        })
    );
    assert!(
        r.headers
            .iter()
            .all(|(n, _)| n != "authorization" && n != "x-api-key")
    );
    assert_eq!(r.timeout_ms, 5_000);
    assert_eq!(r.max_response_bytes, DEFAULT_MAX_RESPONSE_BYTES);
}

#[test]
fn anthropic_request_uses_system_field_and_version_header() {
    let m = RemoteModel::new(
        config(Protocol::AnthropicMessages, external()),
        Canned::new(ok("{}")),
    )
    .unwrap();
    let r = m.request(&prompt(), BUDGET);
    let body: Value = serde_json::from_slice(&r.body).unwrap();
    assert_eq!(body["system"], "Summarize.");
    assert_eq!(body["messages"][0]["role"], "user");
    assert_eq!(body["messages"][0]["content"], "Hello^m^world");
    assert_eq!(body["messages"].as_array().unwrap().len(), 1);
    assert!(
        r.headers
            .contains(&("anthropic-version".into(), "2023-06-01".into()))
    );
    assert_eq!(r.credential.unwrap().scheme, AuthScheme::ApiKeyHeader);
}

#[test]
fn descriptor_reports_config() {
    let m = RemoteModel::new(
        config(Protocol::AnthropicMessages, RemoteReach::OwnServer),
        Canned::new(ok("{}")),
    )
    .unwrap();
    let d = m.descriptor();
    assert_eq!(d.id, "my-model");
    assert_eq!(d.version, "1+anthropic-messages:some-model-7b");
    assert_eq!(d.context_tokens, 8_192);
    assert_eq!(d.locality, Locality::OwnServer);
    assert_eq!(d.languages, vec!["en".to_owned(), "ru".to_owned()]);
}

#[test]
fn responses_are_read() {
    assert_eq!(
        run(
            Protocol::OpenAiChat,
            ok(
                r#"{"choices":[{"message":{"role":"assistant","content":"Short."},"finish_reason":"stop"}],"usage":{"x":[[[1]]]}}"#
            )
        ),
        Ok("Short.".into())
    );
    assert_eq!(
        run(
            Protocol::AnthropicMessages,
            ok(
                r#"{"content":[{"type":"thinking","thinking":"x"},{"type":"text","text":"Short."},{"type":"text","text":"Two."}],"stop_reason":"end_turn"}"#
            )
        ),
        Ok("Short. Two.".into())
    );
}

#[test]
fn refusals_map_to_refused() {
    assert_eq!(
        run(
            Protocol::OpenAiChat,
            ok(r#"{"choices":[{"message":{"content":"x"},"finish_reason":"content_filter"}]}"#)
        ),
        Err(ModelError::Refused)
    );
    assert_eq!(
        run(
            Protocol::OpenAiChat,
            ok(r#"{"choices":[{"message":{"content":null,"refusal":"no"}}]}"#)
        ),
        Err(ModelError::Refused)
    );
    assert_eq!(
        run(
            Protocol::AnthropicMessages,
            ok(r#"{"content":[],"stop_reason":"refusal"}"#)
        ),
        Err(ModelError::Refused)
    );
}

#[test]
fn malformed_and_empty_responses_fail() {
    for body in [
        "",
        "null",
        "[]",
        "{}",
        r#"{"choices":[]}"#,
        r#"{"choices":[{"message":{"content":"   "}}]}"#,
        r#"{"choices":[{"message":{"content":7}}]}"#,
        "not json",
    ] {
        assert_eq!(
            run(Protocol::OpenAiChat, ok(body)),
            Err(ModelError::Failed),
            "{body}"
        );
    }
    for body in [
        "{}",
        r#"{"content":[{"type":"tool_use","text":"x"}]}"#,
        r#"{"content":"x"}"#,
    ] {
        assert_eq!(
            run(Protocol::AnthropicMessages, ok(body)),
            Err(ModelError::Failed),
            "{body}"
        );
    }
}

#[test]
fn statuses_and_transport_errors_map_without_content() {
    let status = |s: u16| {
        run(
            Protocol::OpenAiChat,
            Ok(HttpResponse {
                status: s,
                body: b"secret error text".to_vec(),
            }),
        )
    };
    assert_eq!(status(401), Err(ModelError::Unavailable));
    assert_eq!(status(429), Err(ModelError::Unavailable));
    assert_eq!(status(503), Err(ModelError::Unavailable));
    assert_eq!(status(504), Err(ModelError::Timeout));
    assert_eq!(status(408), Err(ModelError::Timeout));
    assert_eq!(status(413), Err(ModelError::TooLarge));
    assert_eq!(status(400), Err(ModelError::Failed));
    assert_eq!(status(302), Err(ModelError::Failed));
    assert_eq!(
        run(Protocol::OpenAiChat, Err(TransportError::Refused)),
        Err(ModelError::Unavailable)
    );
    assert_eq!(
        run(Protocol::OpenAiChat, Err(TransportError::Timeout)),
        Err(ModelError::Timeout)
    );
    assert_eq!(
        run(Protocol::OpenAiChat, Err(TransportError::TooLarge)),
        Err(ModelError::Failed)
    );
}

#[test]
fn attack_oversized_response_is_refused_even_if_the_host_did_not_cap_it() {
    let text = "a".repeat(DEFAULT_MAX_RESPONSE_BYTES as usize);
    let body = format!(r#"{{"choices":[{{"message":{{"content":"{text}"}}}}]}}"#);
    assert_eq!(
        run(Protocol::OpenAiChat, ok(&body)),
        Err(ModelError::Failed)
    );
}

#[test]
fn attack_deeply_nested_response_does_not_overflow() {
    let deep = format!(
        r#"{{"choices":[{{"message":{{"content":"x"}}}}],"z":{}{}}}"#,
        "[".repeat(10_000),
        "]".repeat(10_000)
    );
    let r = run(Protocol::OpenAiChat, ok(&deep));
    assert!(matches!(r, Ok(_) | Err(ModelError::Failed)), "{r:?}");
}

proptest! {
    #[test]
    fn any_response_bytes_never_panic(status in 0u16..700, body in proptest::collection::vec(any::<u8>(), 0..2_048)) {
        for p in [Protocol::OpenAiChat, Protocol::AnthropicMessages] {
            let _ = run(p, Ok(HttpResponse { status, body: body.clone() }));
        }
    }

    #[test]
    fn any_url_check_never_panics(url in "\\PC{0,64}") {
        let mut c = config(Protocol::OpenAiChat, RemoteReach::OwnServer);
        c.url = url;
        let _ = c.check();
    }
}
