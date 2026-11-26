use std::collections::BTreeSet;
use std::fmt::Write as _;

use bento::Confidence;
use serde::Serialize;

use crate::metrics::{Calibration, Metrics};
use crate::report::Report;
use crate::score::{KINDS, KindScore, Scored, SplitName, confidence_name, grade_name};

/// Why a listing was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderError {
    /// Holdout failures are listed only with `--reveal`.
    HoldoutHidden,
    /// The kind filter names no failure area.
    UnknownKind,
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::HoldoutHidden => {
                "holdout failures are listed only with --reveal (revealed cases move to train)"
            }
            Self::UnknownKind => "unknown kind",
        })
    }
}

/// The failure areas and groups `failures --kind` accepts.
pub const KIND_FILTERS: [&str; 23] = [
    "class",
    "code",
    "code_purpose",
    "link",
    "security_link",
    "action_link",
    "unsubscribe",
    "tracking",
    "ref",
    "ref_order",
    "ref_booking",
    "ref_ticket",
    "ref_invoice",
    "amount",
    "amount_role",
    "date",
    "date_role",
    "grade",
    "security",
    "outcome",
    "entity",
    "any",
    "zero_tolerance",
];

fn area_matches(filter: &str, area: &str) -> bool {
    match filter {
        "any" => true,
        "code" => matches!(area, "code" | "code_purpose"),
        "link" => matches!(area, "security_link" | "action_link"),
        "ref" => area.starts_with("ref_"),
        "amount" => matches!(area, "amount" | "amount_role"),
        "date" => matches!(area, "date" | "date_role"),
        "entity" => KINDS.contains(&area),
        "zero_tolerance" => area == "security",
        _ => filter == area,
    }
}

fn pct(v: Option<f64>) -> String {
    v.map_or_else(|| "      -".to_string(), |v| format!("{:7.2}", v * 100.0))
}

fn cal(c: Calibration) -> String {
    format!("{:6} {:6} {}", c.n, c.correct, pct(c.share()))
}

/// The report as text tables: per split, the class table, the entity table, the security counts,
/// calibration, the family confusion matrix, then summaries per language, negative family and
/// adversarial tag, then failure counts. Ids, class names, rule names and numbers only; never
/// message content. Failing holdout case ids are listed only when `reveal`, and never with
/// values.
pub fn render_report(report: &Report, scored: &[Scored], reveal: bool) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "bento-eval report ({})", report.format);
    let _ = writeln!(out, "analyzer {}", report.analyzer);
    for split in SplitName::ALL {
        let n = scored.iter().filter(|s| s.split == split).count();
        let _ = writeln!(out, "{:<12} {n} cases", split.name());
    }
    for split in SplitName::ALL {
        let Some(r) = report.split(split) else {
            continue;
        };
        let _ = writeln!(out, "\n=== {} ({} cases)", split.name(), r.all.cases);
        render_metrics(&mut out, &r.all);
        let _ = writeln!(out, "\n-- by language");
        summary_header(&mut out, "lang");
        for (k, m) in &r.languages {
            summary_row(&mut out, k, m);
        }
        let _ = writeln!(out, "\n-- by negative family");
        summary_header(&mut out, "negative");
        for (k, m) in &r.negatives {
            summary_row(&mut out, k, m);
        }
        if !r.adversarial.is_empty() {
            let _ = writeln!(out, "\n-- by adversarial tag");
            summary_header(&mut out, "tag");
            for (k, m) in &r.adversarial {
                summary_row(&mut out, k, m);
            }
        }
        let failing: Vec<&Scored> = scored
            .iter()
            .filter(|s| s.split == split && !s.failures().is_empty())
            .collect();
        let _ = writeln!(out, "\n-- failures: {} cases", failing.len());
        let mut areas: std::collections::BTreeMap<&str, usize> = Default::default();
        for s in &failing {
            for a in s.failures() {
                *areas.entry(a).or_default() += 1;
            }
        }
        for (a, n) in &areas {
            let _ = writeln!(out, "  {a:<16} {n}");
        }
        if split == SplitName::Holdout && !reveal {
            let _ = writeln!(out, "  (holdout: counts only; --reveal lists the case ids)");
        } else if split == SplitName::Holdout {
            for s in &failing {
                let _ = writeln!(out, "  {} {}", s.id, s.failures().join(","));
            }
        } else {
            let _ = writeln!(
                out,
                "  (bento-eval failures --split {} lists them)",
                split.name()
            );
        }
    }
    out
}

fn render_metrics(out: &mut String, m: &Metrics) {
    let _ = writeln!(
        out,
        "classes: accuracy {}  macro P {}  macro R {}  macro F1 {}  unknown {}  below Likely {}",
        pct(m.accuracy()),
        pct(m.macro_precision()),
        pct(m.macro_recall()),
        pct(m.macro_f1()),
        pct(m.unknown_rate()),
        pct(m.below_likely_rate()),
    );
    let _ = writeln!(
        out,
        "{:<28} {:>7} {:>7} {:>7} {:>7} {:>7} {:>7}",
        "class", "support", "pred", "tp", "P%", "R%", "F1%"
    );
    for (class, c) in &m.classes {
        let _ = writeln!(
            out,
            "{:<28} {:>7} {:>7} {:>7} {} {} {}",
            class,
            c.support,
            c.predicted,
            c.tp,
            pct(c.precision()),
            pct(c.recall()),
            pct(c.f1())
        );
    }
    let _ = writeln!(
        out,
        "\n{:<14} {:>6} {:>6} {:>6} {:>6} {:>7} {:>7} {:>7} {:>7} {:>9}",
        "entity", "cases", "tp", "fp", "fn", "P%", "R%", "P@L%", "R@L%", "grade"
    );
    for kind in KINDS {
        let Some(k) = m.entities.get(kind) else {
            continue;
        };
        let grade = if k.grade_checked > 0 {
            format!("{}/{}", k.grade_equal, k.grade_checked)
        } else {
            "-".to_string()
        };
        let _ = writeln!(
            out,
            "{:<14} {:>6} {:>6} {:>6} {:>6} {} {} {} {} {:>9}",
            kind,
            k.cases,
            k.any.tp,
            k.any.fp,
            k.any.fn_,
            pct(k.any.precision()),
            pct(k.any.recall()),
            pct(k.likely.precision()),
            pct(k.likely.recall()),
            grade
        );
    }
    let s = &m.security;
    let _ = writeln!(out, "\nsecurity (cases)");
    for (name, n) in s.zero_tolerance() {
        let _ = writeln!(out, "  {name:<26} {n}");
    }
    let _ = writeln!(
        out,
        "  {:<26} {} of {} ({})",
        "promo_as_code_possible",
        s.promo_as_code_possible,
        s.promo_cases,
        pct(s.promo_possible_share()).trim()
    );
    let _ = writeln!(
        out,
        "  {:<26} {} (reported only)",
        "impersonation_unflagged", s.impersonation_unflagged
    );
    let _ = writeln!(
        out,
        "\ncalibration      {:>6} {:>6} {:>7}   entities {:>6} {:>6} {:>7}",
        "n", "right", "share", "n", "right", "share"
    );
    for level in [
        Confidence::Certain,
        Confidence::Likely,
        Confidence::Possible,
    ] {
        let _ = writeln!(
            out,
            "  {:<14} {}            {}",
            confidence_name(level),
            cal(m.class_calibration(level)),
            cal(m.entity_calibration(level))
        );
    }
    let families: BTreeSet<&str> = m
        .confusion
        .values()
        .flat_map(|row| row.keys().map(String::as_str))
        .chain(m.confusion.keys().map(String::as_str))
        .collect();
    let _ = writeln!(
        out,
        "\nconfusion (rows: labelled family, columns: primary family at any confidence)"
    );
    let _ = write!(out, "{:<12}", "");
    for f in &families {
        let _ = write!(out, " {:>9}", short(f));
    }
    let _ = writeln!(out);
    for (row, cols) in &m.confusion {
        let _ = write!(out, "{:<12}", short(row));
        for f in &families {
            let n = cols.get(*f).copied().unwrap_or(0);
            if n == 0 {
                let _ = write!(out, " {:>9}", ".");
            } else {
                let _ = write!(out, " {n:>9}");
            }
        }
        let _ = writeln!(out);
    }
}

fn short(family: &str) -> &str {
    family.get(..9).unwrap_or(family)
}

fn summary_header(out: &mut String, what: &str) {
    let _ = writeln!(
        out,
        "{:<22} {:>6} {:>6} {:>8} {:>8} {:>8} {:>8} {:>4}",
        what, "cases", "failed", "classAcc", "macroP", "entP", "entR", "zt"
    );
}

fn summary_row(out: &mut String, name: &str, m: &Metrics) {
    let micro = m.entity_micro();
    let zt: usize = m.security.zero_tolerance().iter().map(|(_, n)| n).sum();
    let _ = writeln!(
        out,
        "{:<22} {:>6} {:>6}  {} {}  {}  {} {:>4}",
        name,
        m.cases,
        m.failed,
        pct(m.accuracy()),
        pct(m.macro_precision()),
        pct(micro.precision()),
        pct(micro.recall()),
        zt
    );
}

/// The failing cases of `split` whose failure areas match `kind` (see [`KIND_FILTERS`]; `None`
/// is `any`), sorted by id, with expected and found classes and entity keys.
///
/// Values (codes, numbers, references, amounts, dates) are printed only for splits whose values
/// are printable (train, regressions). Holdout failures are refused unless `reveal`; revealed,
/// they show ids, class names and counts, never values.
pub fn render_failures(
    scored: &[Scored],
    split: SplitName,
    kind: Option<&str>,
    reveal: bool,
) -> Result<String, RenderError> {
    let filter = kind.unwrap_or("any");
    if !KIND_FILTERS.contains(&filter) {
        return Err(RenderError::UnknownKind);
    }
    if split == SplitName::Holdout && !reveal {
        return Err(RenderError::HoldoutHidden);
    }
    let values = split.values_printable();
    let mut cases: Vec<&Scored> = scored
        .iter()
        .filter(|s| s.split == split)
        .filter(|s| s.failures().iter().any(|a| area_matches(filter, a)))
        .collect();
    cases.sort_by(|a, b| a.id.cmp(&b.id));
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{} failing cases in {} (kind {filter})",
        cases.len(),
        split.name()
    );
    for s in cases {
        let areas = s.failures();
        let _ = writeln!(out, "\n{} [{}] fails: {}", s.id, s.lang, areas.join(", "));
        if areas.contains(&"class") {
            let _ = writeln!(
                out,
                "  class: expected {} (ceiling {}), got {} ({})",
                s.class.expected,
                confidence_name(s.class.ceiling),
                s.class.found,
                confidence_name(s.class.confidence)
            );
        }
        let every = matches!(filter, "any" | "grade" | "security" | "zero_tolerance");
        for (k, score) in &s.kinds {
            let (checked, equal) = score.grades();
            let failing = areas.contains(k) || checked != equal;
            if !failing || !(every || area_matches(filter, k)) {
                continue;
            }
            if values {
                let _ = writeln!(
                    out,
                    "  {k}: expected {} found {}",
                    expected_keys(score),
                    found_keys(score)
                );
            } else {
                let _ = writeln!(
                    out,
                    "  {k}: expected {} found {} matched {}",
                    score.expected.len(),
                    score.found.len(),
                    score.tp(false)
                );
            }
        }
        let zt = s.security.zero_tolerance();
        if !zt.is_empty() || s.security.promo_possible {
            let mut names = zt;
            if s.security.promo_possible {
                names.push("promo_as_code_possible");
            }
            let _ = writeln!(out, "  security: {}", names.join(", "));
        }
    }
    Ok(out)
}

fn expected_keys(score: &KindScore) -> String {
    let items: Vec<String> = score
        .expected
        .iter()
        .map(|(k, g)| match g {
            Some(g) => format!("{k} ({g})"),
            None => k.clone(),
        })
        .collect();
    format!("[{}]", items.join(", "))
}

fn found_keys(score: &KindScore) -> String {
    let items: Vec<String> = score
        .found
        .iter()
        .map(|(k, f)| match f.grade {
            Some(g) => format!("{k} ({}, {})", confidence_name(f.confidence), grade_name(g)),
            None => format!("{k} ({})", confidence_name(f.confidence)),
        })
        .collect();
    format!("[{}]", items.join(", "))
}

#[derive(Serialize)]
struct SnapshotLine<'a> {
    id: &'a str,
    fp: &'a str,
    primary: &'a str,
    confidence: &'static str,
    kinds: &'a [bento::EntityKind],
}

/// The golden snapshot: one JSON line per case, sorted by id, with the case id, the
/// [`analysis_fp`](bento::analysis_fp) of its analysis, the primary class and its
/// confidence, and the entity kinds in analysis order. No values; equal analyses give equal
/// bytes.
pub fn snapshot(scored: &[Scored]) -> String {
    let mut cases: Vec<&Scored> = scored.iter().collect();
    cases.sort_by(|a, b| a.id.cmp(&b.id));
    let mut out = String::new();
    for s in cases {
        let line = SnapshotLine {
            id: &s.id,
            fp: &s.fp,
            primary: &s.class.found,
            confidence: confidence_name(s.class.confidence),
            kinds: &s.entity_kinds,
        };
        out.push_str(&serde_json::to_string(&line).unwrap_or_default());
        out.push('\n');
    }
    out
}

/// The ids whose snapshot line differs between `golden` and `current` (present in one only, or
/// with different lines), sorted.
pub fn snapshot_diff(golden: &str, current: &str) -> Vec<String> {
    let index = |text: &str| -> std::collections::BTreeMap<String, String> {
        text.lines()
            .filter_map(|line| {
                let id = serde_json::from_str::<serde_json::Value>(line)
                    .ok()?
                    .get("id")?
                    .as_str()?
                    .to_string();
                Some((id, line.to_string()))
            })
            .collect()
    };
    let a = index(golden);
    let b = index(current);
    a.keys()
        .chain(b.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|id| a.get(*id) != b.get(*id))
        .cloned()
        .collect()
}
