use std::collections::BTreeMap;
use std::fmt;

use bento::Confidence;
use serde::{Deserialize, Serialize};

use crate::metrics::Metrics;
use crate::report::{Report, percent};
use crate::score::SplitName;

/// The format name of `baseline.json`.
pub const BASELINE_FORMAT: &str = "bento-eval-baseline/1";

/// The largest drop of a tracked rate against the baseline that the gate accepts, in percentage
/// points.
pub const MAX_DROP_POINTS: f64 = 0.5;

/// The largest share of promo-code negatives that may give a code at `Possible`.
pub const MAX_PROMO_POSSIBLE_SHARE: f64 = 0.005;

/// The languages whose holdout slices must meet the targets (out of draft).
pub const TARGET_LANGUAGES: [&str; 2] = ["en", "ru"];

/// The committed baseline: every tracked rate of [`Report::flatten`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Baseline {
    /// [`BASELINE_FORMAT`].
    pub format: String,
    /// The analyzer version that produced it, for the reviewer; the gate does not compare it.
    pub analyzer: String,
    /// `<split>/<slice>/<metric>` to percentage.
    pub metrics: BTreeMap<String, f64>,
}

impl Baseline {
    /// The baseline of `report`.
    pub fn of(report: &Report) -> Self {
        Self {
            format: BASELINE_FORMAT.to_string(),
            analyzer: report.analyzer.clone(),
            metrics: report.flatten(),
        }
    }

    /// Pretty JSON with sorted keys and a final newline; equal baselines give equal bytes.
    pub fn to_json(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).unwrap_or_default();
        text.push('\n');
        text
    }

    /// Parses `baseline.json`; `None` when it is not a baseline of this format.
    pub fn from_json(text: &str) -> Option<Self> {
        serde_json::from_str::<Self>(text)
            .ok()
            .filter(|b| b.format == BASELINE_FORMAT)
    }
}

/// One failed check of the gate. Carries split, slice and metric names and numbers only.
#[derive(Debug, Clone, PartialEq)]
pub enum Failure {
    /// A zero-tolerance metric is not zero.
    ZeroTolerance {
        /// The split.
        split: &'static str,
        /// The metric.
        metric: &'static str,
        /// Cases with the finding.
        count: usize,
    },
    /// Too many promo-code negatives gave a code at `Possible`.
    PromoPossible {
        /// The split.
        split: &'static str,
        /// Cases with a `Possible` code.
        count: usize,
        /// Promo-code negatives.
        of: usize,
    },
    /// A regression case failed.
    Regression {
        /// Failing regression cases.
        count: usize,
    },
    /// A target of EVALUATION missed on holdout.
    Target {
        /// The slice (`lang:en`).
        slice: String,
        /// The metric.
        metric: String,
        /// The value, in percent.
        value: f64,
        /// The target, in percent.
        target: f64,
    },
    /// Labelled cases under `corpus/events/` gave other proposals, another withheld reason or
    /// another signature hint.
    Events {
        /// Failing events cases.
        count: usize,
    },
    /// A tracked rate dropped by more than [`MAX_DROP_POINTS`].
    Drop {
        /// `<split>/<slice>/<metric>`.
        key: String,
        /// The baseline value.
        was: f64,
        /// The current value.
        now: f64,
    },
}

impl Failure {
    /// The gate part the failure belongs to: `zero_tolerance`, `regression`, `events`, `target`,
    /// `baseline`.
    pub fn part(&self) -> &'static str {
        match self {
            Self::ZeroTolerance { .. } | Self::PromoPossible { .. } => "zero_tolerance",
            Self::Regression { .. } => "regression",
            Self::Events { .. } => "events",
            Self::Target { .. } => "target",
            Self::Drop { .. } => "baseline",
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroTolerance {
                split,
                metric,
                count,
            } => write!(f, "zero_tolerance {split} {metric} = {count}"),
            Self::PromoPossible { split, count, of } => write!(
                f,
                "zero_tolerance {split} promo_as_code_possible = {count} of {of} (> {:.1}%)",
                MAX_PROMO_POSSIBLE_SHARE * 100.0
            ),
            Self::Regression { count } => write!(f, "regression {count} cases fail"),
            Self::Events { count } => write!(f, "events {count} cases fail"),
            Self::Target {
                slice,
                metric,
                value,
                target,
            } => write!(
                f,
                "target holdout {slice} {metric} = {value:.2}% < {target:.2}%"
            ),
            Self::Drop { key, was, now } => write!(
                f,
                "baseline {key} {was:.2}% -> {now:.2}% ({:+.2})",
                now - was
            ),
        }
    }
}

/// The zero-tolerance part of the gate: every zero-tolerance metric is 0 and the promo share at
/// `Possible` is at most [`MAX_PROMO_POSSIBLE_SHARE`] on every split; no regression case fails.
pub fn zero_tolerance(report: &Report) -> Vec<Failure> {
    let mut out = Vec::new();
    for split in SplitName::ALL {
        let Some(r) = report.split(split) else {
            continue;
        };
        let s = &r.all.security;
        for (metric, count) in s.zero_tolerance() {
            if count > 0 {
                out.push(Failure::ZeroTolerance {
                    split: split.name(),
                    metric,
                    count,
                });
            }
        }
        if s.promo_possible_share()
            .is_some_and(|share| share > MAX_PROMO_POSSIBLE_SHARE)
        {
            out.push(Failure::PromoPossible {
                split: split.name(),
                count: s.promo_as_code_possible,
                of: s.promo_cases,
            });
        }
        if split == SplitName::Regressions && r.all.failed > 0 {
            out.push(Failure::Regression {
                count: r.all.failed,
            });
        }
    }
    out
}

/// One target of EVALUATION "Metrics": a metric of a slice and its least value, in percent.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    /// The metric name, as in the gate output.
    pub metric: String,
    /// The value, when defined on the slice.
    pub value: Option<f64>,
    /// The least accepted value, in percent.
    pub target: f64,
}

/// Every target of EVALUATION for one slice. A target whose metric is undefined on the slice
/// (no labels, or nothing found for a precision) has `value: None` and is not applicable.
///
/// - codes: precision at `Likely` ≥ 99.5, recall at `Likely` ≥ 95;
/// - security links: precision at `Likely` ≥ 99, recall at `Likely` ≥ 90;
/// - tracking: precision ≥ 99.5, recall ≥ 95;
/// - order and booking references: precision ≥ 98, recall ≥ 85;
/// - amounts and dates: precision with role ≥ 98, recall of the value ≥ 80;
/// - classes: macro precision ≥ 95, per-class precision ≥ 90, per-class recall ≥ 80,
///   `person.direct` precision ≥ 98;
/// - calibration of classes and of entities: `Certain` ≥ 99.9, `Likely` ≥ 97.
pub fn targets(m: &Metrics) -> Vec<Target> {
    let mut out = Vec::new();
    let mut put = |metric: String, value: Option<f64>, target: f64| {
        out.push(Target {
            metric,
            value: value.map(percent),
            target,
        });
    };
    let kind = |k: &str| m.entities.get(k).copied().unwrap_or_default();
    for (k, p, r) in [("code", 99.5, 95.0), ("security_link", 99.0, 90.0)] {
        put(
            format!("entity.{k}.precision_likely"),
            kind(k).likely.precision(),
            p,
        );
        put(
            format!("entity.{k}.recall_likely"),
            kind(k).likely.recall(),
            r,
        );
    }
    for (k, p, r) in [
        ("tracking", 99.5, 95.0),
        ("ref_order", 98.0, 85.0),
        ("ref_booking", 98.0, 85.0),
    ] {
        put(format!("entity.{k}.precision"), kind(k).any.precision(), p);
        put(format!("entity.{k}.recall"), kind(k).any.recall(), r);
    }
    for k in ["amount", "date"] {
        let role = format!("{k}_role");
        put(
            format!("entity.{role}.precision"),
            kind(&role).any.precision(),
            98.0,
        );
        put(format!("entity.{k}.recall"), kind(k).any.recall(), 80.0);
    }
    put(
        "classes.macro_precision".to_string(),
        m.macro_precision(),
        95.0,
    );
    for (class, c) in &m.classes {
        let least = if class == "person.direct" { 98.0 } else { 90.0 };
        put(format!("class.{class}.precision"), c.precision(), least);
        put(format!("class.{class}.recall"), c.recall(), 80.0);
    }
    for (level, least) in [(Confidence::Certain, 99.9), (Confidence::Likely, 97.0)] {
        let name = crate::score::confidence_name(level);
        put(
            format!("calibration.classes.{name}"),
            m.class_calibration(level).share(),
            least,
        );
        put(
            format!("calibration.entities.{name}"),
            m.entity_calibration(level).share(),
            least,
        );
    }
    out
}

/// The target part of the gate: every applicable target on the holdout slice of each of
/// [`TARGET_LANGUAGES`].
pub fn target_failures(report: &Report) -> Vec<Failure> {
    let mut out = Vec::new();
    let Some(holdout) = report.split(SplitName::Holdout) else {
        return out;
    };
    for lang in TARGET_LANGUAGES {
        let Some(m) = holdout.languages.get(lang) else {
            continue;
        };
        for t in targets(m) {
            if let Some(value) = t.value
                && value < t.target
            {
                out.push(Failure::Target {
                    slice: format!("lang:{lang}"),
                    metric: t.metric,
                    value,
                    target: t.target,
                });
            }
        }
    }
    out
}

/// The baseline part of the gate: every tracked rate present in both that dropped by more than
/// [`MAX_DROP_POINTS`]. Also returns the baseline keys the report no longer defines (a slice or
/// metric that vanished), which the gate prints but does not fail on.
pub fn drops(report: &Report, baseline: &Baseline) -> (Vec<Failure>, Vec<String>) {
    let now = report.flatten();
    let mut failures = Vec::new();
    let mut missing = Vec::new();
    for (key, was) in &baseline.metrics {
        match now.get(key) {
            Some(value) if was - value > MAX_DROP_POINTS + 1e-9 => failures.push(Failure::Drop {
                key: key.clone(),
                was: *was,
                now: *value,
            }),
            Some(_) => {}
            None => missing.push(key.clone()),
        }
    }
    (failures, missing)
}

/// The whole gate: zero tolerance, targets, baseline; empty when it passes.
pub fn gate(report: &Report, baseline: &Baseline) -> (Vec<Failure>, Vec<String>) {
    let mut failures = zero_tolerance(report);
    failures.extend(target_failures(report));
    let (dropped, missing) = drops(report, baseline);
    failures.extend(dropped);
    (failures, missing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::{ClassCounts, Counts, KindCounts};
    use crate::report::SplitReport;

    fn report_with(split: SplitName, all: Metrics, lang: Option<(&str, Metrics)>) -> Report {
        let mut r = SplitReport {
            all,
            ..SplitReport::default()
        };
        if let Some((l, m)) = lang {
            r.languages.insert(l.to_string(), m);
        }
        let mut report = Report::default();
        report.splits.insert(split.name().to_string(), r);
        report
    }

    #[test]
    fn zero_tolerance_names_every_nonzero_metric() {
        let mut m = Metrics::default();
        m.security.verified_unsafe = 2;
        m.security.sensitive_unaligned = 1;
        let failures = zero_tolerance(&report_with(SplitName::Holdout, m, None));
        let text: Vec<String> = failures.iter().map(ToString::to_string).collect();
        assert_eq!(
            text,
            [
                "zero_tolerance holdout verified_unsafe = 2",
                "zero_tolerance holdout sensitive_unaligned = 1"
            ]
        );
        assert!(failures.iter().all(|f| f.part() == "zero_tolerance"));
    }

    #[test]
    fn promo_possible_share_has_a_half_percent_allowance() {
        let mut m = Metrics::default();
        m.security.promo_cases = 400;
        m.security.promo_as_code_possible = 2;
        assert!(zero_tolerance(&report_with(SplitName::Train, m.clone(), None)).is_empty());
        m.security.promo_as_code_possible = 3;
        let failures = zero_tolerance(&report_with(SplitName::Train, m, None));
        assert!(matches!(
            failures.as_slice(),
            [Failure::PromoPossible {
                count: 3,
                of: 400,
                ..
            }]
        ));
    }

    #[test]
    fn any_failing_regression_case_blocks() {
        let m = Metrics {
            cases: 3,
            failed: 1,
            ..Metrics::default()
        };
        let failures = zero_tolerance(&report_with(SplitName::Regressions, m.clone(), None));
        assert_eq!(failures, [Failure::Regression { count: 1 }]);
        assert!(zero_tolerance(&report_with(SplitName::Train, m, None)).is_empty());
    }

    #[test]
    fn targets_apply_to_holdout_languages_and_skip_undefined_metrics() {
        let mut m = Metrics::default();
        m.entities.insert(
            "code".into(),
            KindCounts {
                cases: 100,
                likely: Counts {
                    tp: 90,
                    fp: 1,
                    fn_: 10,
                },
                ..KindCounts::default()
            },
        );
        m.classes.insert(
            "person.direct".into(),
            ClassCounts {
                support: 10,
                predicted: 10,
                tp: 9,
                hits: 9,
            },
        );
        let all = targets(&m);
        let tracking = all
            .iter()
            .find(|t| t.metric == "entity.tracking.precision")
            .map(|t| t.value);
        assert_eq!(tracking, Some(None));
        let report = report_with(
            SplitName::Holdout,
            Metrics::default(),
            Some(("en", m.clone())),
        );
        let missed: Vec<String> = target_failures(&report)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert!(missed.contains(
            &"target holdout lang:en entity.code.precision_likely = 98.90% < 99.50%".to_string()
        ));
        assert!(missed.contains(
            &"target holdout lang:en entity.code.recall_likely = 90.00% < 95.00%".to_string()
        ));
        assert!(missed.contains(
            &"target holdout lang:en class.person.direct.precision = 90.00% < 98.00%".to_string()
        ));
        assert!(!missed.iter().any(|t| t.contains("tracking")));
        let train = report_with(
            SplitName::Train,
            Metrics::default(),
            Some(("en", m.clone())),
        );
        assert!(target_failures(&train).is_empty());
        let de = report_with(SplitName::Holdout, Metrics::default(), Some(("de", m)));
        assert!(target_failures(&de).is_empty());
    }

    #[test]
    fn drops_beyond_half_a_point_fail_and_vanished_keys_are_noted() {
        let mut m = Metrics::default();
        m.classes.insert(
            "account.otp".into(),
            ClassCounts {
                support: 1000,
                predicted: 1000,
                tp: 994,
                hits: 994,
            },
        );
        let report = report_with(SplitName::Holdout, m, None);
        let mut baseline = Baseline::of(&report);
        assert_eq!(
            baseline
                .metrics
                .get("holdout/all/class.account.otp.precision"),
            Some(&99.4)
        );
        assert_eq!(drops(&report, &baseline), (Vec::new(), Vec::new()));
        baseline
            .metrics
            .insert("holdout/all/class.account.otp.precision".into(), 99.9);
        assert!(drops(&report, &baseline).0.is_empty());
        baseline
            .metrics
            .insert("holdout/all/class.account.otp.recall".into(), 99.95);
        baseline
            .metrics
            .insert("holdout/lang:xx/classes.accuracy".into(), 50.0);
        let (failures, missing) = drops(&report, &baseline);
        assert_eq!(
            failures,
            [Failure::Drop {
                key: "holdout/all/class.account.otp.recall".into(),
                was: 99.95,
                now: 99.4
            }]
        );
        assert_eq!(missing, ["holdout/lang:xx/classes.accuracy"]);
    }

    #[test]
    fn baseline_json_round_trips_and_is_stable() {
        let m = Metrics {
            cases: 4,
            class_hits: 3,
            ..Metrics::default()
        };
        let report = report_with(SplitName::Train, m, None);
        let baseline = Baseline::of(&report);
        let text = baseline.to_json();
        assert_eq!(Baseline::from_json(&text), Some(baseline.clone()));
        assert_eq!(text, Baseline::of(&report).to_json());
        assert!(
            Baseline::from_json("{\"format\":\"other\",\"analyzer\":\"\",\"metrics\":{}}")
                .is_none()
        );
        assert!(Baseline::from_json("not json").is_none());
    }
}
