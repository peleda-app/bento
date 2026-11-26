//! The extractor contract of bento.
//!
//! An [`Extractor`] reads a [`Prepared`] message and returns [`Entity`]s: one-time codes, action
//! links, unsubscribe options, tracking numbers, references, amounts and dates. Every
//! implementation must be deterministic, pure, panic-free on any verified input, quiet on
//! personal mail, and must report only values that appear in the input at their location;
//! [`verify_entities`] checks the last part and is run on every result, local or received from
//! another node.

mod entity;
mod prepared;
mod verify;

#[cfg(feature = "testing")]
pub mod testing;

pub use entity::*;
pub use prepared::Prepared;
pub use verify::{
    EntityError, MAX_EVIDENCE, MAX_EXTRACTOR_ENTITIES, MAX_MESSAGE_ENTITIES, verify_entities,
};

use serde::{Deserialize, Serialize};

/// An extractor.
///
/// Guarantees every implementation must keep:
/// - `id` is a stable, non-empty lowercase ASCII name;
/// - `version` changes whenever output may change, including any embedded table;
/// - `extract` is deterministic for equal input and lexicon, does no I/O, reads no clock, never
///   panics, returns at most [`MAX_EXTRACTOR_ENTITIES`] entities that pass [`verify_entities`],
///   never sets [`Entity::grade`], and returns nothing for plain personal mail other than dates
///   and amounts;
/// - `explain` carries only rule names, positions, scores, table phrases and skeletons, never a
///   value, host, address or text of the message.
pub trait Extractor: Send + Sync {
    /// The stable id.
    fn id(&self) -> &'static str;
    /// The version: an algorithm number and the hash of every embedded table.
    fn version(&self) -> String;
    /// The entities found.
    fn extract(&self, input: &Prepared<'_>) -> Vec<Entity>;
    /// The steps of the same run, for "why was this found".
    fn explain(&self, input: &Prepared<'_>) -> Vec<Explanation> {
        let _ = input;
        Vec::new()
    }
}

/// One step of an extractor's run. Never carries message content.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Explanation {
    /// The rule name.
    pub rule: String,
    /// Where it applied.
    pub at: Option<Location>,
    /// The score it gave or the running score.
    pub score: Option<i32>,
    /// The shape of the value it applied to (`dddddd`).
    pub skeleton: Option<String>,
    /// The table phrase that matched, as written in the table.
    pub keyword: Option<String>,
}

impl Explanation {
    /// A step with only a rule name.
    pub fn rule(rule: impl Into<String>) -> Self {
        Self {
            rule: rule.into(),
            ..Self::default()
        }
    }
}

/// Why an extractor or its table could not be built.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ExtractError {
    /// A required table is missing.
    #[error("extractor unavailable")]
    Unavailable,
    /// An embedded table broke a rule; names the rule only.
    #[error("extractor table: {0}")]
    Data(&'static str),
}
