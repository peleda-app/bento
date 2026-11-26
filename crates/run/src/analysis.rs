use bento_classify::ClassResult;
use bento_extract::Entity;
use serde::{Deserialize, Serialize};

/// Everything bento found in one message.
///
/// Serializable so a node can send it to another; a receiver treats it as a hint and either
/// analyzes the input itself or checks it with [`Analyzer::verify`](crate::Analyzer::verify),
/// which re-analyzes the input and accepts only an equal analysis (the pure
/// [`verify_analysis`](crate::verify_analysis) checks only what the input decides). Fields
/// serialize in declaration order and hold no maps, so [`analysis_fp`] is stable and a serde round
/// trip gives an equal value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Analysis {
    /// The taxonomy version the classes come from (`major.minor`).
    pub taxonomy: String,
    /// The [`Analyzer::version`](crate::Analyzer::version) that produced it.
    pub analyzer: String,
    /// Exactly one class; `unknown` with `Possible` and score 0 when nothing qualified or the
    /// input was refused.
    pub primary: ClassResult,
    /// At most three other classes, best first; never the primary class, never `unknown`.
    pub secondary: Vec<ClassResult>,
    /// At most 32 entities that passed every check, ordered by kind (codes, security links,
    /// other links, unsubscribe, tracking, order, booking, ticket and invoice references,
    /// amounts, dates), then score descending, then location. At most one one-time code. Codes
    /// and security links carry a grade, nothing else does.
    pub entities: Vec<Entity>,
    /// The code of the language with most lexicon hits (`en`, `ru`, ...); `None` when the
    /// lexicon found nothing to guess from or the input was refused.
    pub language: Option<String>,
    /// Whether every component ran and passed its checks.
    pub outcome: Outcome,
}

/// Whether every component ran and passed its checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "status")]
pub enum Outcome {
    /// Every extractor and classifier ran and passed its checks.
    Complete,
    /// Some output was dropped. Each entry is a component id and a rule (`code:panic`,
    /// `links:verify`, `rules:votes`) or a runner rule ([`CODE_CONFLICT`](crate::CODE_CONFLICT)),
    /// in the order they happened; never empty, at most [`MAX_FAILED`](crate::MAX_FAILED).
    Partial {
        /// What was dropped and why.
        failed: Vec<String>,
    },
    /// The input failed [`bento_input::verify`]; nothing ran.
    Refused {
        /// The field and rule of the verify error (`subject:character`).
        rule: String,
    },
}

/// The fingerprint of an analysis: 16 lowercase hex characters of BLAKE3 over its canonical
/// JSON form. Equal analyses give equal fingerprints across runs, builds and machines; any change
/// to any field changes it (up to hash collisions). Never panics.
pub fn analysis_fp(analysis: &Analysis) -> String {
    let bytes = serde_json::to_vec(analysis).unwrap_or_default();
    let hex = blake3::hash(&bytes).to_hex();
    hex.as_str().get(..16).unwrap_or_default().to_string()
}
