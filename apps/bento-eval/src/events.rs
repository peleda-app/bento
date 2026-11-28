//! The events part of the gate: event proposals (`bento-events`) and signature hints
//! (`bento-contacts`) over the whole corpus and the hand-written cases under `corpus/events/`.

use std::sync::Arc;

use bento::{Analyzer, Brands};
use bento_contacts::read_signature;
use bento_corpus::{Case, EventLabel, Split};
use bento_events::{Context, EventProposal, Planner, Zone};
use bento_input::{SpamBucket, Trust};

use crate::Failure;

/// What the events part found. Ids, field names and counts only.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EventsReport {
    /// Cases looked at: every case of the split and every events case.
    pub cases: usize,
    /// Events cases with event, withheld or signature labels.
    pub labelled: usize,
    /// Proposals made for a case an attacker controls: an untrusted or unaligned sender, a
    /// `Suspicious` verdict, a labelled impersonation, or the adversarial tags K1, K5, K6, K7.
    pub untrusted: Vec<String>,
    /// Signature hints read from such a case.
    pub signature_untrusted: Vec<String>,
    /// Labelled events cases that differ, with the first field that differs.
    pub failed: Vec<(String, &'static str)>,
    /// Proposals over the whole corpus, by source name.
    pub proposals: Vec<(&'static str, usize)>,
    /// Withheld messages over the whole corpus, by reason name, in name order.
    pub withheld: Vec<(&'static str, usize)>,
}

fn attacker_controlled(case: &Case) -> bool {
    !matches!(case.input.auth.trust, Trust::Aligned { .. })
        || case.input.auth.spam == SpamBucket::Suspicious
        || case.labels.impersonation
        || case.negative.as_deref() == Some("unaligned")
        || case
            .adversarial
            .as_deref()
            .is_some_and(|a| matches!(a, "K1" | "K5" | "K6" | "K7"))
}

/// The label text of a proposal's zone: `utc`, `floating`, `all_day`, `+HH:MM`, `abbr:<ABBR>` or
/// the identifier.
pub fn zone_text(zone: &Zone) -> String {
    match zone {
        Zone::Utc => "utc".into(),
        Zone::Floating => "floating".into(),
        Zone::AllDay => "all_day".into(),
        Zone::Offset { minutes } => {
            let sign = if *minutes < 0 { '-' } else { '+' };
            let m = minutes.unsigned_abs();
            format!("{sign}{:02}:{:02}", m / 60, m % 60)
        }
        Zone::Abbreviation { abbr } => format!("abbr:{abbr}"),
        Zone::Named { id } => id.clone(),
    }
}

fn time_text(t: &bento_events::EventTime) -> String {
    let d = format!("{:04}-{:02}-{:02}", t.date.year, t.date.month, t.date.day);
    match t.time {
        Some(c) => format!("{d}T{:02}:{:02}", c.hour, c.minute),
        None => d,
    }
}

fn name<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|j| j.as_str().map(str::to_string))
        .unwrap_or_default()
}

fn differs(p: &EventProposal, l: &EventLabel) -> Option<&'static str> {
    if name(&p.kind) != l.kind {
        return Some("kind");
    }
    if name(&p.change) != l.change.as_deref().unwrap_or("add") {
        return Some("change");
    }
    if name(&p.source) != l.source {
        return Some("source");
    }
    if time_text(&p.start) != l.start {
        return Some("start");
    }
    if p.end.as_ref().map(time_text) != l.end {
        return Some("end");
    }
    if zone_text(&p.start.zone) != l.zone {
        return Some("zone");
    }
    if name(&p.confidence) != l.confidence {
        return Some("confidence");
    }
    if l.confirmation.is_some() && p.confirmation != l.confirmation {
        return Some("confirmation");
    }
    if l.place.is_some() && p.place != l.place {
        return Some("place");
    }
    if l.title.as_ref().is_some_and(|t| *t != p.title) {
        return Some("title");
    }
    None
}

fn compare(
    case: &Case,
    proposals: &[EventProposal],
    withheld: Option<&str>,
) -> Option<&'static str> {
    if case.labels.events_withheld.as_deref() != withheld
        && (case.labels.events_withheld.is_some() || withheld.is_some())
    {
        return Some("withheld");
    }
    let labels = case.labels.events.as_ref()?;
    if labels.len() != proposals.len() {
        return Some("count");
    }
    proposals
        .iter()
        .zip(labels)
        .find_map(|(p, l)| differs(p, l))
}

/// Runs the planner and the signature reader over every case of `split` and `events`.
pub fn events_report(
    analyzer: &Analyzer,
    brands: Arc<Brands>,
    split: &Split,
    events: &[Case],
) -> EventsReport {
    let planner = match Planner::new() {
        Ok(p) => p.with_brands(brands.clone()),
        Err(_) => {
            return EventsReport {
                failed: vec![("planner".into(), "unavailable")],
                ..EventsReport::default()
            };
        }
    };
    let mut report = EventsReport::default();
    let mut counts = [("invitation", 0usize), ("reservation", 0), ("text", 0)];
    let mut withheld: std::collections::BTreeMap<&'static str, usize> = Default::default();
    let all = split
        .train
        .iter()
        .chain(&split.holdout)
        .chain(&split.regressions)
        .map(|c| (c, false))
        .chain(events.iter().map(|c| (c, true)));
    for (case, labelled) in all {
        report.cases += 1;
        let analysis = analyzer.analyze(&case.input);
        let context = Context {
            message: case.id.clone(),
            received: None,
        };
        let out = planner.propose(&context, &case.input, &analysis);
        if let Some(w) = out.withheld {
            *withheld.entry(w.name()).or_insert(0) += 1;
        }
        for p in &out.proposals {
            let source = name(&p.source);
            if let Some(c) = counts.iter_mut().find(|(n, _)| *n == source) {
                c.1 += 1;
            }
        }
        let hint = read_signature(&case.input, &brands);
        if attacker_controlled(case) {
            if !out.proposals.is_empty() {
                report.untrusted.push(case.id.clone());
            }
            if hint.is_some() {
                report.signature_untrusted.push(case.id.clone());
            }
        }
        if !labelled {
            continue;
        }
        let l = &case.labels;
        if l.events.is_some() || l.events_withheld.is_some() || l.signature.is_some() {
            report.labelled += 1;
        }
        let withheld = out.withheld.map(|w| w.name());
        if let Some(field) = compare(case, &out.proposals, withheld) {
            report.failed.push((case.id.clone(), field));
            continue;
        }
        if let Some(want) = &l.signature {
            let got = hint.unwrap_or_default();
            if got.role != want.role || got.organization != want.organization {
                report.failed.push((case.id.clone(), "signature"));
            }
        }
    }
    report.proposals = counts.to_vec();
    report.withheld = withheld.into_iter().collect();
    report
}

/// The failures of the events part: any proposal or signature hint for an attacker-controlled
/// case, and any labelled events case that differs.
pub fn events_failures(report: &EventsReport) -> Vec<Failure> {
    let mut out = Vec::new();
    for (metric, ids) in [
        ("events_untrusted", &report.untrusted),
        ("signature_untrusted", &report.signature_untrusted),
    ] {
        if !ids.is_empty() {
            out.push(Failure::ZeroTolerance {
                split: "all",
                metric,
                count: ids.len(),
            });
        }
    }
    if !report.failed.is_empty() {
        out.push(Failure::Events {
            count: report.failed.len(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zone_texts() {
        assert_eq!(zone_text(&Zone::Offset { minutes: -330 }), "-05:30");
        assert_eq!(zone_text(&Zone::Offset { minutes: 60 }), "+01:00");
        assert_eq!(
            zone_text(&Zone::Abbreviation { abbr: "CET".into() }),
            "abbr:CET"
        );
        assert_eq!(zone_text(&Zone::AllDay), "all_day");
    }

    #[test]
    fn failures_name_metrics_only() {
        let report = EventsReport {
            untrusted: vec!["a".into()],
            failed: vec![("b".into(), "zone")],
            ..EventsReport::default()
        };
        let f = events_failures(&report);
        assert_eq!(f.len(), 2);
        assert_eq!(f[0].to_string(), "zero_tolerance all events_untrusted = 1");
        assert_eq!(f[1].to_string(), "events 1 cases fail");
        assert_eq!(f[1].part(), "events");
    }
}
