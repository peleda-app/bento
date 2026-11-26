//! The runner of bento.
//!
//! An [`Analyzer`] turns one verified [`MessageInput`](bento_input::MessageInput) into an
//! [`Analysis`]: it prepares the text once, runs every extractor and classifier in a fixed order,
//! each isolated with `catch_unwind` and checked, merges and caps the entities, combines the class
//! votes under the trust gates and the brands table's impersonation caps, turns a sign-in link of
//! magic-link mail into a magic sign-in, sets the security grade of every one-time code and
//! security link (EXTRACTION "Security grades"), keeps one security link per input link (the
//! lowest grade, then the most cautious destination facts), one action link per action and input
//! link, and structured values over equal text ones, drops non-certain codes from
//! marketing mail, and drops non-certain codes and references from personal mail (the person
//! rule).
//!
//! [`Analyzer::verify`] is the check a consumer runs on an `Analysis` it received from another
//! node: the pure [`verify_analysis_with_brands`] first, then a full re-analysis that must give
//! an equal `Analysis`, so nothing a peer forges passes. [`analysis_fp`] fingerprints an
//! `Analysis`; [`grade`] is the one place the grade rules live, shared by the runner and the
//! checks.
//!
//! Library crate: no I/O, no clock, no randomness, no global mutable state, no unsafe code.
//! Equal input, equal components and equal tables give an equal `Analysis`.

mod analysis;
mod analyzer;
mod check;
mod grade;
mod merge;

pub use analysis::{Analysis, Outcome, analysis_fp};
pub use analyzer::Analyzer;
pub use bento_brands::Brands;
pub use check::{verify_analysis, verify_analysis_with, verify_analysis_with_brands};
pub use grade::{grade, grade_with_brands};

use bento_extract::EntityError;
use bento_input::VerifyError;

/// The number of the run algorithm: isolation, the output checks, merge, order, caps, the grade
/// rules, the rules after grading, and the promo and person rules. Part of
/// [`Analyzer::version`]; raised whenever any of them changes.
pub const RUN_ALGORITHM: u32 = 6;
/// Most extractors one analyzer runs.
pub const MAX_EXTRACTORS: usize = 32;
/// Most classifiers one analyzer runs.
pub const MAX_CLASSIFIERS: usize = 16;
/// Most bytes in one component's version string.
pub const MAX_COMPONENT_VERSION_BYTES: usize = 128;
/// Most entries in [`Outcome::Partial`]: every extractor and classifier, plus the runner's own.
pub const MAX_FAILED: usize = MAX_EXTRACTORS + MAX_CLASSIFIERS + 1;
/// Most bytes of a version string carried in an [`Analysis`].
pub const MAX_VERSION_BYTES: usize = 16 * 1024;
/// The id the runner uses for its own entries in [`Outcome::Partial`]; no component may use it.
pub const RUN_ID: &str = "run";
/// Recorded in [`Outcome::Partial`] when two different codes tie for the best place.
pub const CODE_CONFLICT: &str = "run:code_conflict";

/// Why an analyzer could not be built or an analysis was refused. Names the rule only, never
/// message content, ids or versions.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RunError {
    /// More than [`MAX_EXTRACTORS`] extractors.
    #[error("too many extractors")]
    TooManyExtractors,
    /// More than [`MAX_CLASSIFIERS`] classifiers.
    #[error("too many classifiers")]
    TooManyClassifiers,
    /// Two components share an id.
    #[error("duplicate component id")]
    DuplicateId,
    /// A component id is not a lowercase name of at most 32 bytes, or is the reserved
    /// [`RUN_ID`].
    #[error("bad component id")]
    BadId,
    /// A component version is empty, too long, not printable ASCII, holds `;` or `=`, or its
    /// `version()` panicked.
    #[error("bad component version")]
    BadVersion,
    /// The taxonomy lacks a class or family the runner's rules name.
    #[error("taxonomy lacks {0}")]
    Taxonomy(&'static str),
    /// The embedded lexicon is unavailable.
    #[error("lexicon unavailable")]
    Lexicon,
    /// The input broke a rule of [`bento_input::verify`].
    #[error("input refused: {0}")]
    Input(VerifyError),
    /// The entities broke a rule of [`bento_extract::verify_entities`].
    #[error("{0}")]
    Entities(EntityError),
    /// The analysis broke a rule of [`verify_analysis`] or [`Analyzer::verify`]; names the rule.
    /// `version` from [`Analyzer::verify`] means another analyzer version made it: analyze the
    /// input instead.
    #[error("analysis rejected: {0}")]
    Analysis(&'static str),
}

pub(crate) fn name_ok(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b':' | b'.')
        })
}

pub(crate) fn id_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s != RUN_ID
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
}

pub(crate) fn version_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_COMPONENT_VERSION_BYTES
        && s.bytes()
            .all(|b| (0x21..=0x7e).contains(&b) && b != b';' && b != b'=')
}

pub(crate) fn verify_rule(error: VerifyError) -> String {
    let (field, rule) = match error {
        VerifyError::TooMany(f) => (f, "too_many"),
        VerifyError::TooLong(f) => (f, "too_long"),
        VerifyError::Character(f) => (f, "character"),
        VerifyError::NotNfc(f) => (f, "not_nfc"),
        VerifyError::Url(f) => (f, "url"),
        VerifyError::Domain(f) => (f, "domain"),
        VerifyError::Index(f) => (f, "index"),
        VerifyError::Format(f) => (f, "format"),
    };
    format!("{field}:{rule}")
}
