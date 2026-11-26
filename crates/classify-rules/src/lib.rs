//! The rules classifier of bento (id `rules`).
//!
//! [`RulesClassifier`] implements [`bento_classify::Classifier`] per TAXONOMY "How a class
//! is decided (rules classifier)". Its rules live in `data/class-rules.toml`, a closed condition
//! language without regular expressions: each rule names a class, a source (structured, content
//! or headers), a score, the lexicon concepts whose position weighs the score, and conditions on
//! entities, structured items, header signals, computed facts and named sets. The file is parsed
//! and validated at load against the embedded taxonomy and the lexicon's concepts, and its hash is
//! part of the version.
//!
//! Text below a forward marker never gives an ordinary vote: it is read as a separate view whose
//! votes are capped below `Likely` and carry the reason [`FORWARDED`]. Quoted blocks give no
//! votes, footer blocks only marketing votes. The display name is never read.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

mod data;
mod eval;
mod view;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use bento_classify::{ClassId, ClassVote, Classifier, ClassifyError, VoteSource};
use bento_extract::{Entity, Prepared};
use bento_lexicon::Lexicon;
use bento_taxonomy::Taxonomy;

pub use data::{
    FORMAT, MAX_CONDITIONS, MAX_LEAD_CHARS, MAX_RULE_CONCEPTS, MAX_RULES, MAX_SENDER_BYTES,
    MAX_SENDERS, MAX_SETS, MAX_TEXT_BYTES,
};
pub use view::{HEADING_EMPHASIS_CHARS, PROSE_MIN_BLOCKS, PROSE_MIN_WORDS, PROSE_SENTENCE_WORDS};

/// The classifier's stable id.
pub const ID: &str = "rules";

/// The algorithm number, the first part of [`Classifier::version`]; raised whenever the engine
/// changes the output for some input and some rules file.
pub const ALGORITHM: u32 = 4;

/// The reason every vote from forwarded content carries after its rule name.
pub const FORWARDED: &str = "forwarded";

/// The deterministic rules classifier.
///
/// Guarantees, on top of the [`Classifier`] contract:
///
/// - **Closed rules.** Every vote comes from one rule of the rules file, names that rule as its
///   first reason, and carries its class and source; sources are only `structured`, `content` and
///   `headers`, never `domain` or `model`.
/// - **Positions weigh.** A rule with concepts scores its score times the weight of the best zone
///   it found them in: subject, then heading (a heading block or a short emphasized one), then the
///   lead (the first `lead_chars` characters of the part's own body), then the rest of the body.
/// - **Own content only.** Quoted blocks give nothing; footer blocks count only for rules of the
///   `marketing` family; entities in quotes, footers (unsubscribe excepted) and at locations that
///   do not exist are ignored; the display name is never read.
/// - **Forwarded content is capped.** When the message has forwarded content (a forward marker
///   header, a block below a forward marker, forwarded structured data, or, when the content
///   pipeline marked none of these, a lexicon forward marker line in the text, which makes
///   every later block and its links forwarded), that content and the
///   subject form a separate view: header rules and `person.*` rules never run on it, header
///   signals and sender facts read as absent, at most one vote per class is kept, its score is at
///   most the file's `forward_cap` (below `Likely`), its source is `content` and its reasons are
///   the rule name and [`FORWARDED`].
/// - **Bounded.** At most [`bento_classify::MAX_VOTES`] votes (the strongest), one per
///   firing rule; work is linear in the lexicon hits, blocks, links, structured items and
///   entities.
#[derive(Debug, Clone)]
pub struct RulesClassifier {
    rules: Arc<data::Rules>,
    version: String,
}

/// One rule that fired, for "why this class". Names, numbers and zone names only, never message
/// content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fired {
    /// The rule name, as in the rules file.
    pub rule: String,
    /// The class it voted for.
    pub class: ClassId,
    /// The source of its vote.
    pub source: VoteSource,
    /// The score after position weight and the forward cap.
    pub score: u16,
    /// The zone whose weight applied (`subject`, `heading`, `lead`, `body`, `footer`), for rules
    /// with concepts.
    pub zone: Option<&'static str>,
    /// The rule fired on forwarded content.
    pub forwarded: bool,
}

impl RulesClassifier {
    /// The classifier with the embedded rules, for `lexicon`. Run it on [`Prepared`] inputs built
    /// with the same lexicon. Fails with [`ClassifyError::Unavailable`] when the embedded taxonomy
    /// does not load, and with [`ClassifyError::Data`] naming the broken rule when the embedded
    /// rules file is invalid (a test makes sure it is not).
    pub fn new(lexicon: &Lexicon) -> Result<Self, ClassifyError> {
        Ok(Self::build(data::embedded()?, lexicon))
    }

    /// The classifier for [`Lexicon::embedded`].
    pub fn embedded() -> Result<Self, ClassifyError> {
        let lexicon = Lexicon::embedded().map_err(|_| ClassifyError::Unavailable)?;
        Self::new(lexicon)
    }

    /// The classifier with another rules file in the `class-rules.toml` format, validated against
    /// the embedded taxonomy. Its version carries that file's hash. Errors name the broken rule,
    /// never text from the file.
    pub fn with_rules(toml: &str, lexicon: &Lexicon) -> Result<Self, ClassifyError> {
        let taxonomy = Taxonomy::embedded().map_err(|_| ClassifyError::Unavailable)?;
        Ok(Self::build(
            Arc::new(data::Rules::parse(toml, taxonomy)?),
            lexicon,
        ))
    }

    fn build(rules: Arc<data::Rules>, lexicon: &Lexicon) -> Self {
        let fingerprint = Taxonomy::embedded()
            .map(|t| t.fingerprint().to_string())
            .unwrap_or_default();
        let version = format!(
            "{ALGORITHM}+{}+{}+{fingerprint}",
            rules.hash,
            lexicon.version()
        );
        Self { rules, version }
    }

    /// The rule names of the loaded file, in file order: every reason a vote of this classifier
    /// can carry, besides [`FORWARDED`].
    pub fn rule_names(&self) -> impl Iterator<Item = &str> {
        self.rules.rules.iter().map(|r| r.name.as_str())
    }

    /// Every rule that fires on this message, in the order [`Classifier::classify`] would vote,
    /// before the vote cap. Deterministic; carries no message content.
    pub fn explain(&self, input: &Prepared<'_>, entities: &[Entity]) -> Vec<Fired> {
        let views = view::build(&self.rules, input, entities);
        eval::explain(&self.rules, &views.own, views.forward.as_ref())
    }
}

impl Classifier for RulesClassifier {
    fn id(&self) -> &'static str {
        ID
    }

    /// `<ALGORITHM>+<first 12 hex characters of BLAKE3(class-rules.toml)>+<lexicon version>+<taxonomy fingerprint>`.
    fn version(&self) -> String {
        self.version.clone()
    }

    fn classify(&self, input: &Prepared<'_>, entities: &[Entity]) -> Vec<ClassVote> {
        let views = view::build(&self.rules, input, entities);
        eval::votes(&self.rules, &views.own, views.forward.as_ref())
    }
}
