//! A [`TextModel`] over any endpoint the person configures: OpenAI-compatible chat completions
//! or Anthropic-compatible messages, on their own server or at an external provider. The crate
//! builds requests and reads responses; the host's [`Transport`] sends them, attaches the
//! secret from its vault and enforces where requests may go. The library never holds a socket
//! or a secret.
//!
//! Consent for external endpoints is checked by the summarizer before any call
//! (`bento_summary::check_request`), using the locality this model reports from its
//! configuration. The response text is untrusted: it goes to `verify_summary` like every model
//! output.

use std::sync::Arc;

use async_trait::async_trait;
use bento_summary::{Budget, ModelDescriptor, ModelError, Prompt, TextModel};

mod config;
mod wire;

pub use config::{
    AuthScheme, ConfigError, Credential, CredentialRef, DEFAULT_MAX_RESPONSE_BYTES, MAX_URL_LEN,
    Protocol, RemoteConfig, RemoteReach,
};

/// The version of the request and response mapping.
pub const VERSION: &str = "1";

/// One HTTP `POST` for the host to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    /// The exact URL from the configuration.
    pub url: String,
    /// Headers to send, none of them secret.
    pub headers: Vec<(String, String)>,
    /// The JSON body.
    pub body: Vec<u8>,
    /// The secret to attach, by reference.
    pub credential: Option<Credential>,
    /// The most time the call may take.
    pub timeout_ms: u32,
    /// The largest response body to read; a larger one is an error.
    pub max_response_bytes: u32,
}

/// What the endpoint answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    /// The status code.
    pub status: u16,
    /// The body, at most the request's `max_response_bytes`.
    pub body: Vec<u8>,
}

/// Why the host could not complete a call. No variant carries content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
pub enum TransportError {
    /// The host's policy refused the destination.
    #[error("refused by the host")]
    Refused,
    /// The endpoint could not be reached.
    #[error("unreachable")]
    Unreachable,
    /// The time ran out.
    #[error("timeout")]
    Timeout,
    /// The response was larger than allowed.
    #[error("response too large")]
    TooLarge,
    /// Anything else.
    #[error("transport failed")]
    Failed,
}

/// The host's way out to the network.
///
/// An implementation sends the request to exactly `request.url` and nowhere else, follows no
/// redirect, sends only to endpoints the person configured, attaches the secret named by
/// `request.credential` in the given scheme, stops reading after `max_response_bytes`, gives
/// up after `timeout_ms`, and never logs bodies or secrets.
#[async_trait]
pub trait Transport: Send + Sync {
    /// Sends one `POST`.
    async fn post(&self, request: HttpRequest) -> Result<HttpResponse, TransportError>;
}

/// The model.
pub struct RemoteModel {
    config: RemoteConfig,
    transport: Arc<dyn Transport>,
}

impl std::fmt::Debug for RemoteModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemoteModel")
            .field("id", &self.config.id)
            .field("protocol", &self.config.protocol)
            .finish_non_exhaustive()
    }
}

impl RemoteModel {
    /// A model for `config`, sending through `transport`. Fails when the configuration does
    /// not pass [`RemoteConfig::check`].
    pub fn new(config: RemoteConfig, transport: Arc<dyn Transport>) -> Result<Self, ConfigError> {
        config.check()?;
        Ok(Self { config, transport })
    }

    /// The request this model would send for `prompt` within `budget`.
    pub fn request(&self, prompt: &Prompt, budget: Budget) -> HttpRequest {
        wire::build(&self.config, prompt, budget)
    }
}

#[async_trait]
impl TextModel for RemoteModel {
    fn descriptor(&self) -> ModelDescriptor {
        ModelDescriptor {
            id: self.config.id.clone(),
            version: format!(
                "{VERSION}+{}:{}",
                self.config.protocol.name(),
                self.config.model
            ),
            context_tokens: self.config.context_tokens,
            locality: self.config.locality(),
            languages: self.config.languages.clone(),
        }
    }

    async fn complete(&self, prompt: Prompt, budget: Budget) -> Result<String, ModelError> {
        let request = wire::build(&self.config, &prompt, budget);
        let response = self.transport.post(request).await.map_err(|e| match e {
            TransportError::Timeout => ModelError::Timeout,
            TransportError::Refused | TransportError::Unreachable => ModelError::Unavailable,
            TransportError::TooLarge | TransportError::Failed => ModelError::Failed,
        })?;
        wire::parse(self.config.protocol, &response, self.config.response_cap())
    }
}

#[cfg(test)]
mod tests;
