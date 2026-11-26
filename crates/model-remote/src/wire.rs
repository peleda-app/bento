use bento_summary::{Budget, ModelError, Prompt};
use serde::Deserialize;
use serde_json::json;

use crate::config::{Protocol, RemoteConfig};
use crate::{Credential, HttpRequest, HttpResponse};

const ANTHROPIC_VERSION: &str = "2023-06-01";

pub(crate) fn build(config: &RemoteConfig, prompt: &Prompt, budget: Budget) -> HttpRequest {
    let mut headers = vec![
        ("content-type".to_owned(), "application/json".to_owned()),
        ("accept".to_owned(), "application/json".to_owned()),
    ];
    let body = match config.protocol {
        Protocol::OpenAiChat => json!({
            "model": config.model,
            "messages": [
                {"role": "system", "content": prompt.instructions},
                {"role": "user", "content": prompt.data},
            ],
            "max_tokens": budget.max_output_tokens,
            "temperature": 0,
            "stream": false,
        }),
        Protocol::AnthropicMessages => {
            headers.push(("anthropic-version".to_owned(), ANTHROPIC_VERSION.to_owned()));
            json!({
                "model": config.model,
                "max_tokens": budget.max_output_tokens,
                "temperature": 0,
                "system": prompt.instructions,
                "messages": [{"role": "user", "content": prompt.data}],
            })
        }
    };
    HttpRequest {
        url: config.url.clone(),
        headers,
        body: body.to_string().into_bytes(),
        credential: config.credential.clone().map(|reference| Credential {
            reference,
            scheme: config.protocol.auth_scheme(),
        }),
        timeout_ms: budget.timeout_ms,
        max_response_bytes: config.response_cap(),
    }
}

#[derive(Deserialize)]
struct OpenAiResponse {
    #[serde(default)]
    choices: Vec<OpenAiChoice>,
}

#[derive(Deserialize)]
struct OpenAiChoice {
    message: Option<OpenAiMessage>,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct OpenAiMessage {
    content: Option<String>,
    refusal: Option<String>,
}

#[derive(Deserialize)]
struct AnthropicResponse {
    #[serde(default)]
    content: Vec<AnthropicBlock>,
    stop_reason: Option<String>,
}

#[derive(Deserialize)]
struct AnthropicBlock {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}

fn status_error(status: u16) -> ModelError {
    match status {
        408 | 504 => ModelError::Timeout,
        413 => ModelError::TooLarge,
        401 | 403 | 404 | 429 | 500..=599 => ModelError::Unavailable,
        _ => ModelError::Failed,
    }
}

pub(crate) fn parse(
    protocol: Protocol,
    response: &HttpResponse,
    cap: u32,
) -> Result<String, ModelError> {
    if !(200..300).contains(&response.status) {
        return Err(status_error(response.status));
    }
    if response.body.len() > usize::try_from(cap).unwrap_or(usize::MAX) {
        return Err(ModelError::Failed);
    }
    let text = match protocol {
        Protocol::OpenAiChat => {
            let r: OpenAiResponse =
                serde_json::from_slice(&response.body).map_err(|_| ModelError::Failed)?;
            let choice = r.choices.into_iter().next().ok_or(ModelError::Failed)?;
            let message = choice.message.ok_or(ModelError::Failed)?;
            if choice.finish_reason.as_deref() == Some("content_filter")
                || message.refusal.is_some_and(|r| !r.trim().is_empty())
            {
                return Err(ModelError::Refused);
            }
            message.content.unwrap_or_default()
        }
        Protocol::AnthropicMessages => {
            let r: AnthropicResponse =
                serde_json::from_slice(&response.body).map_err(|_| ModelError::Failed)?;
            if r.stop_reason.as_deref() == Some("refusal") {
                return Err(ModelError::Refused);
            }
            r.content
                .into_iter()
                .filter(|b| b.kind == "text")
                .filter_map(|b| b.text)
                .collect::<Vec<_>>()
                .join(" ")
        }
    };
    if text.trim().is_empty() {
        return Err(ModelError::Failed);
    }
    Ok(text)
}
