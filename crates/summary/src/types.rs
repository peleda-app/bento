use bento_insight_view::AccountRef;
use serde::{Deserialize, Serialize};

use crate::RedactedInput;

/// The version of the redaction rules; stored with every summary and part of the consent
/// disclosure.
pub const REDACTION_VERSION: u32 = 1;

/// A fixed provider id from a remote model profile.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ProviderId(pub String);

/// The exact endpoint a person agreed to.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EndpointRef(pub String);

/// An opaque device or node id.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct DeviceRef(pub String);

/// Where a summary is made, and so who could see its input.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Locality {
    /// On the person's device; nothing leaves it.
    Device,
    /// On the person's own server or an endpoint they run.
    OwnServer,
    /// A commercial provider, under its own terms; needs consent.
    External {
        /// The provider.
        provider: ProviderId,
        /// The endpoint.
        endpoint: EndpointRef,
    },
}

/// How far a locality is from the person, nearest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Reach {
    /// [`Locality::Device`].
    Device,
    /// [`Locality::OwnServer`].
    OwnServer,
    /// [`Locality::External`].
    External,
}

impl Locality {
    /// The reach of this locality.
    pub fn reach(&self) -> Reach {
        match self {
            Self::Device => Reach::Device,
            Self::OwnServer => Reach::OwnServer,
            Self::External { .. } => Reach::External,
        }
    }
}

/// Who a summarizer is.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SummarizerDescriptor {
    /// A stable id.
    pub id: String,
    /// The behavior version, model version included.
    pub version: String,
    /// Where it runs.
    pub locality: Locality,
}

/// Who a text model is.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModelDescriptor {
    /// A stable id.
    pub id: String,
    /// The weights or API version.
    pub version: String,
    /// The context window in tokens.
    pub context_tokens: u32,
    /// Where it runs.
    pub locality: Locality,
    /// BCP 47 languages it is good at.
    pub languages: Vec<String>,
}

/// The summary's form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SummaryStyle {
    /// One line for a notification, at most 140 characters.
    OneLine,
    /// A short reader card, at most 400 characters.
    Short,
}

impl SummaryStyle {
    /// The most characters, the `…` of a cut included.
    pub const fn max_chars(self) -> usize {
        match self {
            Self::OneLine => 140,
            Self::Short => 400,
        }
    }
}

/// A BCP 47 language tag.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LanguageTag(pub String);

/// What a consent covers beyond ordinary topics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct ConsentScope {
    /// Sensitive topics (finance, government; never health).
    pub sensitive: bool,
    /// Senders that are not aligned or relayed.
    pub unverified: bool,
}

/// The person's consent to send redacted mail of one account to one provider's endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ConsentRecord {
    /// The account.
    pub account: AccountRef,
    /// The provider.
    pub provider: ProviderId,
    /// The endpoint.
    pub endpoint: EndpointRef,
    /// The scope.
    pub scope: ConsentScope,
    /// The disclosure text version the person saw.
    pub disclosure_version: u32,
    /// When it was granted, Unix milliseconds.
    pub granted_at: i64,
    /// Where it was granted.
    pub granted_on: DeviceRef,
    /// When it lapses.
    pub expires_at: Option<i64>,
}

impl ConsentRecord {
    /// Whether the record covers a call for `account` to `locality` needing `needs` at
    /// `now_ms`, under the current `disclosure_version`. Local localities need no record.
    pub fn covers(
        &self,
        account: &AccountRef,
        locality: &Locality,
        needs: ConsentScope,
        disclosure_version: u32,
        now_ms: i64,
    ) -> bool {
        let Locality::External { provider, endpoint } = locality else {
            return true;
        };
        self.account == *account
            && self.provider == *provider
            && self.endpoint == *endpoint
            && self.disclosure_version == disclosure_version
            && (!needs.sensitive || self.scope.sensitive)
            && (!needs.unverified || self.scope.unverified)
            && now_ms >= self.granted_at
            && self.expires_at.is_none_or(|e| now_ms < e)
    }
}

/// One summary request. The input is made only by [`crate::redact`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryRequest {
    /// The redacted input.
    pub input: RedactedInput,
    /// The account the message belongs to.
    pub account: AccountRef,
    /// What the message needs from a consent (sensitive topic, unverified sender).
    pub needs: ConsentScope,
    /// The consent the host holds for the summarizer's provider, when external.
    pub consent: Option<ConsentRecord>,
    /// The disclosure version the host shows today.
    pub disclosure_version: u32,
    /// Now, Unix milliseconds, from the host.
    pub now_ms: i64,
    /// The form.
    pub style: SummaryStyle,
    /// The language to write in.
    pub language: Option<LanguageTag>,
}

/// A verified summary: display text only. It never feeds notifications, categories, trust,
/// rules, links, people or any action.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Summary {
    /// One line of text that passed [`crate::verify_summary`].
    pub text: String,
    /// The form.
    pub style: SummaryStyle,
    /// The reach of the input it was made from.
    pub reach: Reach,
    /// [`REDACTION_VERSION`] of that input.
    pub redaction_version: u32,
}

impl Summary {
    /// Always true: summaries are shown as machine-made.
    pub const fn machine_made(&self) -> bool {
        true
    }
}

/// Why a summary was rejected by [`crate::verify_summary`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RejectReason {
    /// Nothing left after normalization.
    Empty,
    /// The raw output is longer than the check reads.
    TooLong,
    /// A redaction placeholder appears.
    Placeholder,
    /// A URL or a domain not in the input appears.
    Url,
    /// An email address not in the input appears.
    Email,
    /// A token with a digit (code, phone, amount, date) not in the input appears.
    Ungrounded,
    /// Markup appears.
    Markup,
}

/// Why a summary could not be made. No variant carries content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error, Serialize, Deserialize)]
pub enum SummaryError {
    /// No summarizer or model is available.
    #[error("summarizer unavailable")]
    Unavailable,
    /// The call needs a consent the request does not carry.
    #[error("not consented")]
    NotConsented,
    /// The input does not fit.
    #[error("input too large")]
    InputTooLarge,
    /// The model's own guardrail refused.
    #[error("refused by the model")]
    Refused,
    /// The output failed verification.
    #[error("summary rejected: {0:?}")]
    Rejected(RejectReason),
    /// The budget ran out.
    #[error("timeout")]
    Timeout,
    /// Anything else.
    #[error("summarizer failed")]
    Failed,
}

/// Why a text model call failed. No variant carries content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error, Serialize, Deserialize)]
pub enum ModelError {
    /// Not available now.
    #[error("model unavailable")]
    Unavailable,
    /// Its guardrail refused.
    #[error("refused")]
    Refused,
    /// The budget ran out.
    #[error("timeout")]
    Timeout,
    /// The prompt does not fit.
    #[error("prompt too large")]
    TooLarge,
    /// Anything else.
    #[error("model failed")]
    Failed,
}

impl From<ModelError> for SummaryError {
    fn from(e: ModelError) -> Self {
        match e {
            ModelError::Unavailable => Self::Unavailable,
            ModelError::Refused => Self::Refused,
            ModelError::Timeout => Self::Timeout,
            ModelError::TooLarge => Self::InputTooLarge,
            ModelError::Failed => Self::Failed,
        }
    }
}

/// A prompt for a text model: fixed instructions and untrusted data marked with a per-call
/// marker (spotlighting).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    /// The instructions, written by the summarizer.
    pub instructions: String,
    /// The untrusted data, every whitespace run replaced by `marker`.
    pub data: String,
    /// The per-call marker.
    pub marker: String,
}

/// Limits for one model call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Budget {
    /// The most output tokens.
    pub max_output_tokens: u32,
    /// The most time.
    pub timeout_ms: u32,
}
