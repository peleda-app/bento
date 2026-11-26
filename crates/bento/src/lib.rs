//! The reference composition of bento.
//!
//! [`standard`] builds the [`Analyzer`] this repository measures: the embedded lexicon and
//! taxonomy, the extractors in a fixed order ([`EXTRACTOR_IDS`]) and the rules classifier
//! ([`CLASSIFIER_IDS`]), each with its embedded tables. The end-to-end tests run this
//! composition; the corpus gate and the golden snapshot (`apps/bento-eval`) run
//! [`standard_with_brands`] with the corpus world's brands table.
//!
//! Hosts outside tests compose their own `Analyzer` in their composition root (the
//! insight layer's adapter, and through it `app` and `rowboat`) from the same
//! implementation crates, handing in `Arc<dyn Extractor>` and `Arc<dyn Classifier>`; `standard`
//! is the reference they compare against, not a service locator. This crate re-exports the types
//! a host needs to fill a [`MessageInput`], read an [`Analysis`] and check one received from
//! another node ([`Analyzer::verify`], which runs the pure [`verify_analysis_with_brands`] and then
//! re-analyzes the input, accepting only an equal analysis).
//!
//! Library crate: no I/O, no clock, no randomness, no global mutable state, no unsafe code;
//! builds for `wasm32-unknown-unknown`.

use std::sync::Arc;

use bento_classify::{Classifier, ClassifyError};
use bento_classify_rules::RulesClassifier;
use bento_extract::{ExtractError, Extractor};
use bento_extract_code::CodeExtractor;
use bento_extract_dates::DateExtractor;
use bento_extract_links::LinksExtractor;
use bento_extract_money::MoneyExtractor;
use bento_extract_parcel::ParcelExtractor;
use bento_extract_refs::RefsExtractor;
use bento_extract_structured::StructuredExtractor;
use bento_extract_unsubscribe::UnsubscribeExtractor;

pub use bento_brands::{Brands, BrandsError, Check};
pub use bento_classify::{ClassResult, ClassVote, VoteSource};
pub use bento_extract::{
    AmountRole, BookingScheme, CodePurpose, Confidence, DateRole, Destination, Entity, EntityKind,
    EntityValue, Explanation, LinkAction, LocalDateTime, Location, Provenance, SecurityGrade,
};
pub use bento_input::{
    AttachmentSummary, BlockRole, ContentFindings, HeaderSignal, HeaderSignals, Link, LinkWarnings,
    ListInfo, MachineCode, MachineField, MessageInput, Money, PassKind, ReservationKind, Sender,
    SenderAuth, SpamBucket, StructuredAction, StructuredHint, StructuredItem, TextBlock, Trust,
    UnsubscribeTarget, VerifyError, verify,
};
pub use bento_lexicon::Lexicon;
pub use bento_run::{
    Analysis, Analyzer, Outcome, RunError, analysis_fp, grade, grade_with_brands, verify_analysis,
    verify_analysis_with, verify_analysis_with_brands,
};
pub use bento_taxonomy::{ClassId, TAXONOMY_VERSION, Taxonomy};

/// The ids of the extractors [`standard`] runs, in the order it runs them. The order is part of
/// the composition: the runner keeps the first of two equal entities, so changing it may change
/// an analysis (and changes [`Analyzer::version`]).
pub const EXTRACTOR_IDS: [&str; 8] = [
    bento_extract_structured::ID,
    bento_extract_code::ID,
    bento_extract_links::ID,
    bento_extract_parcel::ID,
    bento_extract_unsubscribe::ID,
    bento_extract_refs::ID,
    bento_extract_money::ID,
    bento_extract_dates::ID,
];

/// The ids of the classifiers [`standard`] runs, in order.
pub const CLASSIFIER_IDS: [&str; 1] = [bento_classify_rules::ID];

/// Why the standard composition could not be built. Names the component and the rule only, never
/// message or table content.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BentoError {
    /// The embedded lexicon did not compile.
    #[error("embedded lexicon unavailable")]
    Lexicon,
    /// The embedded taxonomy did not load.
    #[error("embedded taxonomy unavailable")]
    Taxonomy,
    /// An extractor's embedded table broke a rule.
    #[error("extractor {id}: {source}")]
    Extractor {
        /// The extractor id.
        id: &'static str,
        /// What broke.
        #[source]
        source: ExtractError,
    },
    /// The classifier's embedded rules broke a rule.
    #[error("classifier {id}: {source}")]
    Classifier {
        /// The classifier id.
        id: &'static str,
        /// What broke.
        #[source]
        source: ClassifyError,
    },
    /// The runner refused the composition.
    #[error("runner: {0}")]
    Run(#[from] RunError),
}

/// The standard analyzer: [`Lexicon::embedded`], [`Taxonomy::embedded`], the extractors of
/// [`standard_extractors`] and the classifiers of [`standard_classifiers`].
///
/// Guarantees: equal builds give analyzers with equal [`Analyzer::version`] and equal output for
/// equal input; every component's embedded table is checked here, so a broken table fails the
/// build of the analyzer instead of silently giving nothing. Fails only when an embedded table
/// is broken (tests keep that from shipping). Each call compiles nothing new: the lexicon,
/// taxonomy and tables are parsed once per process.
pub fn standard() -> Result<Analyzer, BentoError> {
    let lexicon = Lexicon::embedded().map_err(|_| BentoError::Lexicon)?;
    let taxonomy = Taxonomy::embedded().map_err(|_| BentoError::Taxonomy)?;
    Ok(Analyzer::new(
        standard_extractors(lexicon)?,
        standard_classifiers(lexicon)?,
        lexicon,
        taxonomy,
    )?)
}

/// [`standard`] with `brands` as the brands table ([`Analyzer::with_brands`]): impersonation
/// and lookalike checks against it lower grades and cap `account.*` classes. `standard()` runs
/// with the empty table. Check its output with [`Analyzer::verify`] or
/// [`verify_analysis_with_brands`] and the same table.
pub fn standard_with_brands(brands: Arc<Brands>) -> Result<Analyzer, BentoError> {
    Ok(standard()?.with_brands(brands))
}

/// The standard extractors for `lexicon`, in the order of [`EXTRACTOR_IDS`]: structured facts,
/// one-time codes, links, parcel tracking, unsubscribe, references, amounts, dates. Run them only on `Prepared`
/// inputs built with the same lexicon. Fails when an embedded table broke a rule.
pub fn standard_extractors(lexicon: &Lexicon) -> Result<Vec<Arc<dyn Extractor>>, BentoError> {
    let fail = |id: &'static str| move |source| BentoError::Extractor { id, source };
    Ok(vec![
        Arc::new(StructuredExtractor::embedded().map_err(fail(bento_extract_structured::ID))?),
        Arc::new(CodeExtractor::try_new().map_err(fail(bento_extract_code::ID))?),
        Arc::new(LinksExtractor::try_new().map_err(fail(bento_extract_links::ID))?),
        Arc::new(ParcelExtractor::new(lexicon).map_err(fail(bento_extract_parcel::ID))?),
        Arc::new(UnsubscribeExtractor::new(lexicon).map_err(fail(bento_extract_unsubscribe::ID))?),
        Arc::new(RefsExtractor::new(lexicon).map_err(fail(bento_extract_refs::ID))?),
        Arc::new(MoneyExtractor::new(lexicon).map_err(fail(bento_extract_money::ID))?),
        Arc::new(DateExtractor::new(lexicon).map_err(fail(bento_extract_dates::ID))?),
    ])
}

/// The standard classifiers for `lexicon`, in the order of [`CLASSIFIER_IDS`]: the rules
/// classifier. Fails when its embedded rules broke a rule.
pub fn standard_classifiers(lexicon: &Lexicon) -> Result<Vec<Arc<dyn Classifier>>, BentoError> {
    let rules = RulesClassifier::new(lexicon).map_err(|source| BentoError::Classifier {
        id: bento_classify_rules::ID,
        source,
    })?;
    Ok(vec![Arc::new(rules)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ids_match_the_components() {
        let lexicon = Lexicon::embedded().unwrap();
        let ids: Vec<&str> = standard_extractors(lexicon)
            .unwrap()
            .iter()
            .map(|e| e.id())
            .collect();
        assert_eq!(ids, EXTRACTOR_IDS);
        let ids: Vec<&str> = standard_classifiers(lexicon)
            .unwrap()
            .iter()
            .map(|c| c.id())
            .collect();
        assert_eq!(ids, CLASSIFIER_IDS);
    }

    #[test]
    fn errors_name_the_component_and_rule_only() {
        let e = BentoError::Extractor {
            id: "code",
            source: ExtractError::Data("phrase"),
        };
        assert_eq!(e.to_string(), "extractor code: extractor table: phrase");
        assert_eq!(
            BentoError::Run(RunError::DuplicateId).to_string(),
            "runner: duplicate component id"
        );
    }
}
