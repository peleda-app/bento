use bento_summary::{EndpointRef, Locality, ProviderId};
use serde::{Deserialize, Serialize};

/// The longest endpoint URL accepted, in bytes.
pub const MAX_URL_LEN: usize = 2_048;
/// The response size cap used when the configuration leaves it at zero.
pub const DEFAULT_MAX_RESPONSE_BYTES: u32 = 64 << 10;
const MAX_RESPONSE_CAP: u32 = 1 << 20;
const MIN_RESPONSE_CAP: u32 = 1 << 10;

/// The wire protocol an endpoint speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Protocol {
    /// OpenAI-compatible chat completions (`messages` with `system` and `user` roles,
    /// `choices[0].message.content`), as served by OpenAI, most hosted providers, llama-server,
    /// Ollama, vLLM and LM Studio.
    OpenAiChat,
    /// Anthropic-compatible messages (`system` field, `content` blocks of type `text`).
    AnthropicMessages,
}

impl Protocol {
    /// A short stable name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::OpenAiChat => "openai-chat",
            Self::AnthropicMessages => "anthropic-messages",
        }
    }

    /// How the host attaches the secret for this protocol.
    pub const fn auth_scheme(self) -> AuthScheme {
        match self {
            Self::OpenAiChat => AuthScheme::Bearer,
            Self::AnthropicMessages => AuthScheme::ApiKeyHeader,
        }
    }
}

/// How the host's [`crate::Transport`] attaches the secret a [`CredentialRef`] names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AuthScheme {
    /// `Authorization: Bearer <secret>`.
    Bearer,
    /// `x-api-key: <secret>`.
    ApiKeyHeader,
}

/// The name of a secret in the host's vault. The library never sees the secret itself.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CredentialRef(pub String);

/// A secret the host attaches to one request.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Credential {
    /// Which secret.
    pub reference: CredentialRef,
    /// How to attach it.
    pub scheme: AuthScheme,
}

/// Whose machine an endpoint runs on, as the person declared when adding it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RemoteReach {
    /// The person's own server or a service they run on their machine or network. No consent
    /// beyond turning summaries on; input redacted for own-server reach.
    OwnServer,
    /// Someone else's service. Needs a consent record per account and provider; input redacted
    /// for external reach; `https` only.
    External {
        /// The provider id consent records name.
        provider: ProviderId,
    },
}

/// One model endpoint the person configured. Stored by the host; checked by
/// [`crate::RemoteModel::new`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RemoteConfig {
    /// A stable id for this configuration: 1 to 64 printable ASCII characters, no spaces.
    pub id: String,
    /// The protocol.
    pub protocol: Protocol,
    /// The exact URL requests go to (for example `https://api.example.com/v1/chat/completions`
    /// or `http://192.168.1.20:11434/v1/chat/completions`); nothing is appended.
    pub url: String,
    /// The model name sent in every request.
    pub model: String,
    /// The secret to attach, if the endpoint needs one.
    pub credential: Option<CredentialRef>,
    /// The model's context window in tokens, 512 to 2,000,000.
    pub context_tokens: u32,
    /// BCP 47 languages the person says the model handles well; at most 32.
    pub languages: Vec<String>,
    /// Whose machine it is.
    pub reach: RemoteReach,
    /// The response size cap in bytes; 0 for [`DEFAULT_MAX_RESPONSE_BYTES`], else 1 KiB to 1 MiB.
    pub max_response_bytes: u32,
}

/// Why a [`RemoteConfig`] was refused. Names the field, never its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
pub enum ConfigError {
    /// The id is empty, too long or not printable ASCII without spaces.
    #[error("invalid id")]
    Id,
    /// The URL is malformed, too long, not `https`/`http`, carries user info or a fragment.
    #[error("invalid url")]
    Url,
    /// Plain `http` for an external endpoint.
    #[error("external endpoints need https")]
    CleartextExternal,
    /// The model name is empty, too long or holds control characters.
    #[error("invalid model name")]
    Model,
    /// The context window is out of range.
    #[error("invalid context window")]
    Context,
    /// A language tag is malformed or there are too many.
    #[error("invalid languages")]
    Languages,
    /// The provider id is malformed.
    #[error("invalid provider")]
    Provider,
    /// The credential reference is malformed.
    #[error("invalid credential reference")]
    Credential,
    /// The response cap is out of range.
    #[error("invalid response cap")]
    ResponseCap,
}

fn token_ok(s: &str, max: usize) -> bool {
    !s.is_empty() && s.len() <= max && s.bytes().all(|b| b.is_ascii_graphic())
}

pub(crate) fn url_is_https(url: &str) -> Option<bool> {
    if url.len() > MAX_URL_LEN || !url.bytes().all(|b| b.is_ascii_graphic()) || url.contains('#') {
        return None;
    }
    let lower = url.to_ascii_lowercase();
    let (https, rest) = if let Some(rest) = lower.strip_prefix("https://") {
        (true, rest)
    } else {
        (false, lower.strip_prefix("http://")?)
    };
    let authority = rest.split(['/', '?']).next().unwrap_or_default();
    let host = authority.strip_prefix('[').map_or_else(
        || authority.split(':').next().unwrap_or_default(),
        |v6| v6.split(']').next().unwrap_or_default(),
    );
    if host.is_empty() || authority.contains('@') || authority.contains('\\') {
        return None;
    }
    Some(https)
}

impl RemoteConfig {
    /// Checks every field; see [`ConfigError`].
    pub fn check(&self) -> Result<(), ConfigError> {
        if !token_ok(&self.id, 64) {
            return Err(ConfigError::Id);
        }
        let https = url_is_https(&self.url).ok_or(ConfigError::Url)?;
        if let RemoteReach::External { provider } = &self.reach {
            if !https {
                return Err(ConfigError::CleartextExternal);
            }
            if !token_ok(&provider.0, 64) {
                return Err(ConfigError::Provider);
            }
        }
        if self.model.is_empty()
            || self.model.len() > 256
            || self.model.chars().any(char::is_control)
        {
            return Err(ConfigError::Model);
        }
        if !(512..=2_000_000).contains(&self.context_tokens) {
            return Err(ConfigError::Context);
        }
        let tag_ok = |t: &String| {
            !t.is_empty()
                && t.len() <= 35
                && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        };
        if self.languages.len() > 32 || !self.languages.iter().all(tag_ok) {
            return Err(ConfigError::Languages);
        }
        if let Some(c) = &self.credential
            && !token_ok(&c.0, 128)
        {
            return Err(ConfigError::Credential);
        }
        if self.max_response_bytes != 0
            && !(MIN_RESPONSE_CAP..=MAX_RESPONSE_CAP).contains(&self.max_response_bytes)
        {
            return Err(ConfigError::ResponseCap);
        }
        Ok(())
    }

    /// The locality this endpoint reports: own server, or external with the URL as the
    /// endpoint consent records name.
    pub fn locality(&self) -> Locality {
        match &self.reach {
            RemoteReach::OwnServer => Locality::OwnServer,
            RemoteReach::External { provider } => Locality::External {
                provider: provider.clone(),
                endpoint: EndpointRef(self.url.clone()),
            },
        }
    }

    pub(crate) fn response_cap(&self) -> u32 {
        if self.max_response_bytes == 0 {
            DEFAULT_MAX_RESPONSE_BYTES
        } else {
            self.max_response_bytes
        }
    }
}
