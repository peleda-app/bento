use std::collections::BTreeMap;

use bento::Confidence;
use serde::{Deserialize, Serialize};

use crate::metrics::Metrics;
use crate::score::{Scored, SplitName};

/// The format name of the JSON report.
pub const REPORT_FORMAT: &str = "bento-eval/1";

/// The metrics of one split: all cases, then per language, negative family (`none` for cases
/// without one) and adversarial tag.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SplitReport {
    /// Every case of the split.
    pub all: Metrics,
    /// Per language.
    pub languages: BTreeMap<String, Metrics>,
    /// Per hard-negative family; `none` for cases without one.
    pub negatives: BTreeMap<String, Metrics>,
    /// Per adversarial tag.
    pub adversarial: BTreeMap<String, Metrics>,
}

impl SplitReport {
    /// The report over `cases` (one split's cases).
    pub fn of<'a>(cases: impl IntoIterator<Item = &'a Scored>) -> Self {
        let mut r = Self::default();
        for case in cases {
            r.all.add(case);
            r.languages.entry(case.lang.clone()).or_default().add(case);
            r.negatives
                .entry(case.negative.clone().unwrap_or_else(|| "none".to_string()))
                .or_default()
                .add(case);
            if let Some(tag) = &case.adversarial {
                r.adversarial.entry(tag.clone()).or_default().add(case);
            }
        }
        r
    }

    /// The slices whose full metrics enter the baseline: `all`, then `lang:<code>`.
    pub fn full_slices(&self) -> Vec<(String, &Metrics)> {
        let mut full = vec![("all".to_string(), &self.all)];
        full.extend(self.languages.iter().map(|(l, m)| (format!("lang:{l}"), m)));
        full
    }

    /// The slices whose summary enters the baseline: `negative:<family>`, then
    /// `adversarial:<tag>`.
    pub fn summary_slices(&self) -> Vec<(String, &Metrics)> {
        let mut summary: Vec<(String, &Metrics)> = self
            .negatives
            .iter()
            .map(|(n, m)| (format!("negative:{n}"), m))
            .collect();
        summary.extend(
            self.adversarial
                .iter()
                .map(|(t, m)| (format!("adversarial:{t}"), m)),
        );
        summary
    }
}

/// The whole evaluation: counts and rates per split and slice, never ids or message content.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Report {
    /// [`REPORT_FORMAT`].
    pub format: String,
    /// The analyzer version that produced it.
    pub analyzer: String,
    /// Per split name (`train`, `holdout`, `regressions`); a split without cases is left out.
    pub splits: BTreeMap<String, SplitReport>,
}

impl Report {
    /// The report over every evaluated case.
    pub fn of(analyzer: &str, scored: &[Scored]) -> Self {
        let mut splits = BTreeMap::new();
        for split in SplitName::ALL {
            let cases: Vec<&Scored> = scored.iter().filter(|s| s.split == split).collect();
            if !cases.is_empty() {
                splits.insert(split.name().to_string(), SplitReport::of(cases));
            }
        }
        Self {
            format: REPORT_FORMAT.to_string(),
            analyzer: analyzer.to_string(),
            splits,
        }
    }

    /// The report of `split`, when it has cases.
    pub fn split(&self, split: SplitName) -> Option<&SplitReport> {
        self.splits.get(split.name())
    }

    /// Every defined rate that the baseline tracks, as percentages rounded to two decimals,
    /// keyed `<split>/<slice>/<metric>`. Higher is better for every one of them.
    ///
    /// Full slices (`all`, `lang:<code>`): `classes.accuracy`, `classes.macro_precision`,
    /// `classes.macro_recall`, `class.<id>.precision`, `class.<id>.recall`,
    /// `entity.<kind>.precision`, `entity.<kind>.recall` (any confidence),
    /// `entity.<kind>.precision_likely`, `entity.<kind>.recall_likely` (codes and security links),
    /// `entity.<kind>.grade` (share of matched grades equal to the label),
    /// `calibration.classes.<level>`, `calibration.entities.<level>`. Summary slices
    /// (`negative:<family>`, `adversarial:<tag>`): `classes.accuracy`, `entities.precision`,
    /// `entities.recall` (micro over the calibrated entity metrics).
    pub fn flatten(&self) -> BTreeMap<String, f64> {
        let mut out = BTreeMap::new();
        for (split, report) in &self.splits {
            for (slice, m) in report.full_slices() {
                let mut put = |metric: String, v: Option<f64>| {
                    if let Some(v) = v {
                        out.insert(format!("{split}/{slice}/{metric}"), percent(v));
                    }
                };
                put("classes.accuracy".into(), m.accuracy());
                put("classes.macro_precision".into(), m.macro_precision());
                put("classes.macro_recall".into(), m.macro_recall());
                for (class, c) in &m.classes {
                    put(format!("class.{class}.precision"), c.precision());
                    put(format!("class.{class}.recall"), c.recall());
                }
                for (kind, k) in &m.entities {
                    put(format!("entity.{kind}.precision"), k.any.precision());
                    put(format!("entity.{kind}.recall"), k.any.recall());
                    if matches!(kind.as_str(), "code" | "security_link") {
                        put(
                            format!("entity.{kind}.precision_likely"),
                            k.likely.precision(),
                        );
                        put(format!("entity.{kind}.recall_likely"), k.likely.recall());
                    }
                    put(
                        format!("entity.{kind}.grade"),
                        crate::metrics::ratio(k.grade_equal, k.grade_checked),
                    );
                }
                for level in [
                    Confidence::Certain,
                    Confidence::Likely,
                    Confidence::Possible,
                ] {
                    let name = crate::score::confidence_name(level);
                    put(
                        format!("calibration.classes.{name}"),
                        m.class_calibration(level).share(),
                    );
                    put(
                        format!("calibration.entities.{name}"),
                        m.entity_calibration(level).share(),
                    );
                }
            }
            for (slice, m) in report.summary_slices() {
                let micro = m.entity_micro();
                for (metric, v) in [
                    ("classes.accuracy", m.accuracy()),
                    ("entities.precision", micro.precision()),
                    ("entities.recall", micro.recall()),
                ] {
                    if let Some(v) = v {
                        out.insert(format!("{split}/{slice}/{metric}"), percent(v));
                    }
                }
            }
        }
        out
    }
}

/// A ratio as a percentage rounded to two decimals.
pub fn percent(ratio: f64) -> f64 {
    (ratio * 10_000.0).round() / 100.0
}
