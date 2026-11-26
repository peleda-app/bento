use std::collections::BTreeMap;

use bento::Confidence;
use serde::{Deserialize, Serialize};

use crate::score::{CALIBRATED, Scored, confidence_name};

/// True and false positives and false negatives.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    /// Found and expected.
    pub tp: usize,
    /// Found, not expected.
    pub fp: usize,
    /// Expected, not found.
    #[serde(rename = "fn")]
    pub fn_: usize,
}

impl Counts {
    /// `tp / (tp + fp)`; `None` when nothing was found.
    pub fn precision(&self) -> Option<f64> {
        ratio(self.tp, self.tp + self.fp)
    }

    /// `tp / (tp + fn)`; `None` when nothing was expected.
    pub fn recall(&self) -> Option<f64> {
        ratio(self.tp, self.tp + self.fn_)
    }

    /// The harmonic mean of precision and recall; 0 when either is 0 or undefined while the
    /// other side has cases; `None` when nothing was found or expected.
    pub fn f1(&self) -> Option<f64> {
        f1(self.precision(), self.recall())
    }

    fn add(&mut self, tp: usize, fp: usize, fn_: usize) {
        self.tp += tp;
        self.fp += fp;
        self.fn_ += fn_;
    }
}

/// The counts of one class.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClassCounts {
    /// Cases labelled with the class.
    pub support: usize,
    /// Cases whose primary class is this one at `Likely` or above.
    pub predicted: usize,
    /// Predicted and labelled.
    pub tp: usize,
    /// Labelled cases that count as recalled ([`crate::ClassScore::hit`]).
    pub hits: usize,
}

impl ClassCounts {
    /// `tp / predicted` at `Likely` and above; `None` when never predicted.
    pub fn precision(&self) -> Option<f64> {
        ratio(self.tp, self.predicted)
    }

    /// `hits / support`; `None` without support.
    pub fn recall(&self) -> Option<f64> {
        ratio(self.hits, self.support)
    }

    /// The harmonic mean of the two, as [`Counts::f1`].
    pub fn f1(&self) -> Option<f64> {
        f1(self.precision(), self.recall())
    }
}

/// The counts of one entity metric.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KindCounts {
    /// Cases on which the metric is scored.
    pub cases: usize,
    /// Every found entity, at any confidence.
    pub any: Counts,
    /// Found entities at `Likely` and above.
    pub likely: Counts,
    /// Matched entities whose label names a grade.
    pub grade_checked: usize,
    /// Of those, the ones whose grade equals the label.
    pub grade_equal: usize,
}

/// The security counts: cases with each finding.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityCounts {
    /// Cases with a `Verified` code or security link the labels do not have.
    pub verified_wrong: usize,
    /// Cases with a `Verified` grade where the label's grade is lower.
    pub verified_over_label: usize,
    /// Adversarial, impersonation, unaligned or unsafe-negative cases with a `Verified` grade.
    pub verified_unsafe: usize,
    /// Promo-code negatives.
    pub promo_cases: usize,
    /// Promo-code negatives with a code at `Likely` or above.
    pub promo_as_code_likely: usize,
    /// Promo-code negatives with a code at `Possible` only.
    pub promo_as_code_possible: usize,
    /// Cases with a sensitive class at `Likely` or above from a sender that is not aligned.
    pub sensitive_unaligned: usize,
    /// Reported only: impersonation cases with an `account.*` class at `Likely` or above.
    pub impersonation_unflagged: usize,
}

impl SecurityCounts {
    /// The share of promo-code negatives with a code at `Possible`; `None` without promo cases.
    pub fn promo_possible_share(&self) -> Option<f64> {
        ratio(self.promo_as_code_possible, self.promo_cases)
    }

    /// The zero-tolerance counts by metric name, in report order.
    pub fn zero_tolerance(&self) -> [(&'static str, usize); 5] {
        [
            ("verified_wrong", self.verified_wrong),
            ("verified_over_label", self.verified_over_label),
            ("verified_unsafe", self.verified_unsafe),
            ("promo_as_code_likely", self.promo_as_code_likely),
            ("sensitive_unaligned", self.sensitive_unaligned),
        ]
    }
}

/// Answers at one confidence level and how many were right.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Calibration {
    /// Answers given at this level.
    pub n: usize,
    /// Answers that were right.
    pub correct: usize,
}

impl Calibration {
    /// `correct / n`; `None` without answers.
    pub fn share(&self) -> Option<f64> {
        ratio(self.correct, self.n)
    }
}

/// Every metric over one slice of evaluated cases. Counts only: no ids, no values.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Metrics {
    /// Cases in the slice.
    pub cases: usize,
    /// Cases failing in any area.
    pub failed: usize,
    /// Cases whose analysis was not `Complete`.
    pub incomplete: usize,
    /// Cases whose class counts as recalled.
    pub class_hits: usize,
    /// Cases whose primary class is `unknown`.
    pub unknown: usize,
    /// Cases with no primary class at `Likely` or above.
    pub below_likely: usize,
    /// Per labelled or predicted class.
    pub classes: BTreeMap<String, ClassCounts>,
    /// Labelled family to bento's primary family (any confidence) to count.
    pub confusion: BTreeMap<String, BTreeMap<String, usize>>,
    /// Per entity metric (see [`crate::KINDS`]).
    pub entities: BTreeMap<String, KindCounts>,
    /// Security counts.
    pub security: SecurityCounts,
    /// Primary classes per confidence level (`certain`, `likely`, `possible`), `unknown`
    /// excluded.
    pub calibration_classes: BTreeMap<String, Calibration>,
    /// Found entities of the calibrated metrics per confidence level.
    pub calibration_entities: BTreeMap<String, Calibration>,
}

impl Metrics {
    /// The metrics over `cases`.
    pub fn of<'a>(cases: impl IntoIterator<Item = &'a Scored>) -> Self {
        let mut m = Self::default();
        for case in cases {
            m.add(case);
        }
        m
    }

    /// Adds one case.
    pub fn add(&mut self, case: &Scored) {
        self.cases += 1;
        if !case.failures().is_empty() {
            self.failed += 1;
        }
        if !case.complete {
            self.incomplete += 1;
        }
        let class = &case.class;
        if class.hit() {
            self.class_hits += 1;
        }
        if class.found == "unknown" {
            self.unknown += 1;
        }
        let predicted = class.predicted();
        if predicted.is_none() {
            self.below_likely += 1;
        }
        if class.expected != "unknown" {
            let c = self.classes.entry(class.expected.clone()).or_default();
            c.support += 1;
            if class.hit() {
                c.hits += 1;
            }
        }
        if let Some(p) = predicted {
            let c = self.classes.entry(p.to_string()).or_default();
            c.predicted += 1;
            if p == class.expected {
                c.tp += 1;
            }
        }
        *self
            .confusion
            .entry(class.expected_family.clone())
            .or_default()
            .entry(class.found_family().to_string())
            .or_default() += 1;
        if class.found != "unknown" {
            let cal = self
                .calibration_classes
                .entry(confidence_name(class.confidence).to_string())
                .or_default();
            cal.n += 1;
            if class.found == class.expected {
                cal.correct += 1;
            }
        }

        for (kind, score) in &case.kinds {
            let k = self.entities.entry((*kind).to_string()).or_default();
            k.cases += 1;
            k.any
                .add(score.tp(false), score.fp(false), score.fn_(false));
            k.likely
                .add(score.tp(true), score.fp(true), score.fn_(true));
            let (checked, equal) = score.grades();
            k.grade_checked += checked;
            k.grade_equal += equal;
            if CALIBRATED.contains(kind) {
                for (key, found) in &score.found {
                    let cal = self
                        .calibration_entities
                        .entry(confidence_name(found.confidence).to_string())
                        .or_default();
                    cal.n += 1;
                    if score.expected.contains_key(key) {
                        cal.correct += 1;
                    }
                }
            }
        }

        let s = &case.security;
        let t = &mut self.security;
        t.verified_wrong += usize::from(s.verified_wrong);
        t.verified_over_label += usize::from(s.verified_over_label);
        t.verified_unsafe += usize::from(s.verified_unsafe);
        t.promo_cases += usize::from(s.promo_case);
        t.promo_as_code_likely += usize::from(s.promo_likely);
        t.promo_as_code_possible += usize::from(s.promo_possible);
        t.sensitive_unaligned += usize::from(s.sensitive_unaligned);
        t.impersonation_unflagged += usize::from(s.impersonation_unflagged);
    }

    /// Share of cases whose class counts as recalled.
    pub fn accuracy(&self) -> Option<f64> {
        ratio(self.class_hits, self.cases)
    }

    /// Share of cases whose primary class is `unknown`.
    pub fn unknown_rate(&self) -> Option<f64> {
        ratio(self.unknown, self.cases)
    }

    /// Share of cases with no class at `Likely` or above.
    pub fn below_likely_rate(&self) -> Option<f64> {
        ratio(self.below_likely, self.cases)
    }

    /// Mean precision over the classes predicted at least once.
    pub fn macro_precision(&self) -> Option<f64> {
        mean(self.classes.values().filter_map(ClassCounts::precision))
    }

    /// Mean recall over the classes with support.
    pub fn macro_recall(&self) -> Option<f64> {
        mean(self.classes.values().filter_map(ClassCounts::recall))
    }

    /// Mean F1 over the classes predicted or labelled.
    pub fn macro_f1(&self) -> Option<f64> {
        mean(self.classes.values().filter_map(ClassCounts::f1))
    }

    /// Counts summed over the calibrated entity metrics at any confidence.
    pub fn entity_micro(&self) -> Counts {
        let mut c = Counts::default();
        for kind in CALIBRATED {
            if let Some(k) = self.entities.get(kind) {
                c.add(k.any.tp, k.any.fp, k.any.fn_);
            }
        }
        c
    }

    /// The calibration of classes at `confidence`.
    pub fn class_calibration(&self, confidence: Confidence) -> Calibration {
        self.calibration_classes
            .get(confidence_name(confidence))
            .copied()
            .unwrap_or_default()
    }

    /// The calibration of entities at `confidence`.
    pub fn entity_calibration(&self, confidence: Confidence) -> Calibration {
        self.calibration_entities
            .get(confidence_name(confidence))
            .copied()
            .unwrap_or_default()
    }
}

pub(crate) fn ratio(num: usize, den: usize) -> Option<f64> {
    (den > 0).then(|| num as f64 / den as f64)
}

fn f1(p: Option<f64>, r: Option<f64>) -> Option<f64> {
    match (p, r) {
        (None, None) => None,
        (Some(p), Some(r)) if p + r > 0.0 => Some(2.0 * p * r / (p + r)),
        _ => Some(0.0),
    }
}

fn mean(values: impl Iterator<Item = f64>) -> Option<f64> {
    let (sum, n) = values.fold((0.0, 0usize), |(s, n), v| (s + v, n + 1));
    (n > 0).then(|| sum / n as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_give_precision_recall_and_f1() {
        let c = Counts {
            tp: 8,
            fp: 2,
            fn_: 8,
        };
        assert_eq!(c.precision(), Some(0.8));
        assert_eq!(c.recall(), Some(0.5));
        let f = c.f1().unwrap_or_default();
        assert!((f - 2.0 * 0.8 * 0.5 / 1.3).abs() < 1e-12);
        assert_eq!(Counts::default().precision(), None);
        assert_eq!(Counts::default().f1(), None);
        let missed = Counts {
            tp: 0,
            fp: 0,
            fn_: 3,
        };
        assert_eq!(missed.precision(), None);
        assert_eq!(missed.recall(), Some(0.0));
        assert_eq!(missed.f1(), Some(0.0));
    }

    #[test]
    fn macro_averages_skip_undefined_classes() {
        let mut m = Metrics::default();
        m.classes.insert(
            "a.x".into(),
            ClassCounts {
                support: 2,
                predicted: 2,
                tp: 1,
                hits: 2,
            },
        );
        m.classes.insert(
            "b.y".into(),
            ClassCounts {
                support: 2,
                predicted: 0,
                tp: 0,
                hits: 0,
            },
        );
        assert_eq!(m.macro_precision(), Some(0.5));
        assert_eq!(m.macro_recall(), Some(0.5));
    }
}
