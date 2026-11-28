//! The corpus evaluation of bento (EVALUATION "Metrics" and "The gate").
//!
//! [`run`] reads the corpus with `bento_corpus::load_split`, analyzes every case with
//! [`analyzer`] (the standard composition with the corpus world's brands table) and scores it
//! against its labels ([`Scored`]); [`Report`] holds the
//! metrics per split and slice (language, negative family, adversarial tag); [`gate`] checks the
//! zero-tolerance metrics, the targets on holdout and the baseline; [`snapshot`] renders the
//! golden snapshot.
//!
//! This is an app: [`run`] and the binary read files. Scoring, metrics, the gate and rendering
//! are pure. Nothing here prints message content: reports hold ids, class names, rule names and
//! numbers; values are listed only by [`render_failures`] for train and regression cases.

mod events;
mod gate;
mod metrics;
mod render;
mod report;
mod score;

use std::path::{Path, PathBuf};

pub use events::{EventsReport, events_failures, events_report, zone_text};
pub use gate::{
    BASELINE_FORMAT, Baseline, Failure, MAX_DROP_POINTS, MAX_PROMO_POSSIBLE_SHARE,
    TARGET_LANGUAGES, Target, drops, gate, target_failures, targets, zero_tolerance,
};
pub use metrics::{Calibration, ClassCounts, Counts, KindCounts, Metrics, SecurityCounts};
pub use render::{
    KIND_FILTERS, RenderError, render_failures, render_report, snapshot, snapshot_diff,
};
pub use report::{REPORT_FORMAT, Report, SplitReport, percent};
pub use score::{
    CALIBRATED, ClassScore, Found, IMPORTED_FAMILY, KINDS, KindScore, Scored, Security, SplitName,
    confidence_name, evaluate, grade_name, score,
};

/// Why the evaluation could not run. Carries paths and rule names, never message content.
#[derive(Debug, thiserror::Error)]
pub enum EvalError {
    /// The corpus could not be read.
    #[error("corpus: {0}")]
    Corpus(#[from] bento_corpus::CorpusError),
    /// The standard analyzer could not be built.
    #[error("analyzer: {0}")]
    Bento(#[from] bento::BentoError),
    /// The embedded taxonomy did not load.
    #[error("embedded taxonomy unavailable")]
    Taxonomy,
    /// The corpus world's brands table was refused.
    #[error("brands: {0}")]
    Brands(#[from] bento::BrandsError),
}

/// One evaluation of the corpus.
#[derive(Debug, Clone)]
pub struct Run {
    /// The analyzer version.
    pub analyzer: String,
    /// Every case, scored, in split and file order.
    pub scored: Vec<Scored>,
    /// The metrics.
    pub report: Report,
}

/// The repository's `corpus/` directory.
pub fn default_corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus")
}

/// This app's `baseline.json`.
pub fn default_baseline_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("baseline.json")
}

/// This app's `golden/analysis.jsonl`.
pub fn default_golden_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("golden/analysis.jsonl")
}

/// The analyzer the corpus is measured with: [`bento::standard_with_brands`] with the
/// brands table of the invented corpus world (`bento_corpus::brands_table`), the analog of
/// the signed brands table a host loads for real mail.
pub fn analyzer() -> Result<bento::Analyzer, EvalError> {
    Ok(bento::standard_with_brands(std::sync::Arc::new(brands()?))?)
}

/// The brands table of the invented corpus world (`bento_corpus::brands_table`), checked.
/// [`analyzer`] runs with it, and [`score`] reads it for the class ceiling.
pub fn brands() -> Result<bento::Brands, EvalError> {
    Ok(bento::Brands::parse(&bento_corpus::brands_table())?)
}

/// Reads the corpus under `dir`, including `dir/events`, and runs the events part of the gate
/// with [`analyzer`] and the corpus world's [`brands`].
pub fn run_events(dir: &Path) -> Result<EventsReport, EvalError> {
    let split = bento_corpus::load_split(dir)?;
    let events = bento_corpus::load_events(dir, &split)?;
    let brands = std::sync::Arc::new(brands()?);
    let analyzer = bento::standard_with_brands(brands.clone())?;
    Ok(events_report(&analyzer, brands, &split, &events))
}

/// Reads the corpus under `dir` and evaluates every case with [`analyzer`].
pub fn run(dir: &Path) -> Result<Run, EvalError> {
    let split = bento_corpus::load_split(dir)?;
    run_with(&analyzer()?, &split)
}

/// Evaluates `split` with `analyzer`, scoring against the corpus world's [`brands`].
pub fn run_with(analyzer: &bento::Analyzer, split: &bento_corpus::Split) -> Result<Run, EvalError> {
    let taxonomy = bento::Taxonomy::embedded().map_err(|_| EvalError::Taxonomy)?;
    let version = analyzer.version();
    let scored = evaluate(analyzer, split, taxonomy, &brands()?);
    let report = Report::of(&version, &scored);
    Ok(Run {
        analyzer: version,
        scored,
        report,
    })
}
