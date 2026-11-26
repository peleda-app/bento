//! The classifier contract of bento.
//!
//! A [`Classifier`] reads a [`Prepared`] message and the entities the extractors found, and
//! returns [`ClassVote`]s: a class from the taxonomy, a score, the kind of evidence it rests on
//! and the names of the rules that fired. [`combine`] turns the votes of every classifier into one
//! primary class and up to three secondary classes, applying the trust gates of TAXONOMY "How a
//! class is decided" and the model bounds of SECURITY "K7". [`verify_votes`] is the check every
//! caller runs on a classifier's output. Nothing here does I/O, reads a clock or keeps state.

mod combine;
mod verify;

#[cfg(feature = "testing")]
pub mod testing;

#[cfg(test)]
mod tests;

use std::fmt;

use bento_input::MessageInput;
use serde::{Deserialize, Serialize};

pub use bento_extract::{Confidence, Entity, Prepared};
pub use bento_taxonomy::ClassId;
pub use combine::{
    CERTAIN, Combined, LIKELY, MAX_SECONDARY, MODEL_CAP, MODEL_FLOOR, POSSIBLE, REASON_DOMAIN_ONLY,
    REASON_IMPERSONATION, REASON_UNALIGNED_SENSITIVE, SUPPORT_CAP, combine,
};
pub use verify::{MAX_REASON_BYTES, MAX_REASONS, MAX_SCORE, MAX_VOTES, is_reason, verify_votes};

/// A classifier.
///
/// Guarantees every implementation must keep:
/// - `id` is a stable, non-empty lowercase ASCII name of at most 32 bytes
///   (`a-z`, `0-9`, `_`, `-`);
/// - `version` changes whenever output may change, including any embedded table;
/// - `classify` is deterministic for equal input, lexicon and entities, does no I/O, reads no
///   clock, never panics, and returns at most [`MAX_VOTES`] votes that pass [`verify_votes`];
/// - every vote names a class the embedded taxonomy knows, never `unknown`;
/// - reasons are rule names from the classifier's fixed set, never text, values, hosts or
///   addresses of the message;
/// - a vote that rests on forwarded content (blocks, links or structured items below a forward
///   marker, or the subject of a message with forwarded content) scores below [`LIKELY`], so
///   forwarded text never counts as the message's own claim;
/// - only a model classifier uses [`VoteSource::Model`], and a model classifier uses nothing
///   else.
pub trait Classifier: Send + Sync {
    /// The stable id.
    fn id(&self) -> &'static str;
    /// The version: an algorithm number and the hash of every embedded table.
    fn version(&self) -> String;
    /// The votes for this message.
    fn classify(&self, input: &Prepared<'_>, entities: &[Entity]) -> Vec<ClassVote>;
}

/// One classifier's vote for one class.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassVote {
    /// The class voted for.
    pub class: ClassId,
    /// How strongly, 0 to [`MAX_SCORE`].
    pub score: u16,
    /// The kind of evidence the vote rests on.
    pub source: VoteSource,
    /// Names of the rules that fired, each matching [`is_reason`], at most [`MAX_REASONS`].
    pub reasons: Vec<String>,
}

/// The kind of evidence a vote rests on, ranked by [`VoteSource::rank`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoteSource {
    /// Typed structured data or a machine-readable header field.
    Structured,
    /// The text, links and entities of the message.
    Content,
    /// What the domain tables say about the sender.
    Domain,
    /// Header signals such as list and bulk headers.
    Headers,
    /// A model. Bounded by [`combine`]: it never introduces a class, never touches a sensitive
    /// or `account.*` class, and adds at most [`MODEL_CAP`].
    Model,
}

impl VoteSource {
    /// Every source, highest rank first.
    pub const ALL: &'static [Self] = &[
        Self::Structured,
        Self::Content,
        Self::Domain,
        Self::Headers,
        Self::Model,
    ];

    /// The precedence of ARCHITECTURE "bento-classify": structured 4, content 3, domain 2,
    /// headers 1, model 0. A higher rank wins.
    pub const fn rank(self) -> u8 {
        match self {
            Self::Structured => 4,
            Self::Content => 3,
            Self::Domain => 2,
            Self::Headers => 1,
            Self::Model => 0,
        }
    }

    /// The snake_case name. Stored, so it never changes.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Structured => "structured",
            Self::Content => "content",
            Self::Domain => "domain",
            Self::Headers => "headers",
            Self::Model => "model",
        }
    }

    /// The source with this exact name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|source| source.name() == name)
    }
}

impl fmt::Display for VoteSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// One class of the combined result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassResult {
    /// The class, or `unknown` when nothing qualified.
    pub class: ClassId,
    /// How sure the combination is, after the gates.
    pub confidence: Confidence,
    /// The combined score, 0 to [`MAX_SCORE`].
    pub score: u16,
    /// Rule names from the votes in vote order, then gate reasons; unique, at most
    /// [`MAX_REASONS`], each matching [`is_reason`].
    pub reasons: Vec<String>,
}

impl ClassResult {
    /// The `unknown` result: confidence `Possible`, score 0, no reasons.
    pub fn unknown() -> Self {
        Self {
            class: ClassId::unknown(),
            confidence: Confidence::Possible,
            score: 0,
            reasons: Vec::new(),
        }
    }
}

/// What the host established about the sender, which caps classes in [`combine`].
///
/// The default is the safe one: not aligned, no impersonation seen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Gates {
    /// The sender is DMARC-aligned (`Trust::Aligned`). Without it, sensitive classes are capped
    /// at `Possible`.
    pub aligned: bool,
    /// The sender claims a brand it is not aligned with. With it, `account.*` classes are capped
    /// at `Possible`.
    pub impersonation: bool,
}

impl Gates {
    /// The gates for `input`: `aligned` from its trust state, `impersonation` as the brand check
    /// found.
    pub fn for_input(input: &MessageInput, impersonation: bool) -> Self {
        Self {
            aligned: input.auth.trust.aligned_domain().is_some(),
            impersonation,
        }
    }
}

/// Why a classifier, its table or its output was refused. Names the rule only, never content.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ClassifyError {
    /// A required table is missing.
    #[error("classifier unavailable")]
    Unavailable,
    /// An embedded table broke a rule.
    #[error("classifier table: {0}")]
    Data(&'static str),
    /// A vote list broke a rule of [`verify_votes`].
    #[error("vote rejected: {0}")]
    Vote(&'static str),
}
