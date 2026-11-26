use std::collections::BTreeMap;

use bento_taxonomy::{ClassDef, Taxonomy};
use serde::{Deserialize, Serialize};

use crate::{
    ClassResult, ClassVote, Confidence, Gates, MAX_REASONS, MAX_SCORE, VoteSource, is_reason,
};

/// The lowest combined score that makes a class `Possible`; below it a class is dropped.
pub const POSSIBLE: u16 = 300;
/// The lowest combined score that makes a class `Likely`.
pub const LIKELY: u16 = 600;
/// The lowest score of a [`VoteSource::Structured`] vote that makes a class `Certain`.
pub const CERTAIN: u16 = 900;
/// Most secondary classes.
pub const MAX_SECONDARY: usize = 3;
/// Most one supporting non-model vote adds (it adds a quarter of its score, up to this).
pub const SUPPORT_CAP: u16 = 150;
/// Most model votes add to one class (a tenth of the best model score, up to this).
pub const MODEL_CAP: u16 = 100;
/// The best non-model vote a class needs before a model vote may add to it.
pub const MODEL_FLOOR: u16 = 300;
/// Reason of a sensitive class from a sender that is not aligned.
pub const REASON_UNALIGNED_SENSITIVE: &str = "unaligned_sensitive";
/// Reason of an `account.*` class from a sender that impersonates a brand.
pub const REASON_IMPERSONATION: &str = "impersonation";
/// Reason of a sensitive class that only domain or header votes support.
pub const REASON_DOMAIN_ONLY: &str = "domain_only";

/// The combined classification of one message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Combined {
    /// Exactly one class; `unknown` with confidence `Possible` and score 0 when nothing reached
    /// [`POSSIBLE`].
    pub primary: ClassResult,
    /// Up to [`MAX_SECONDARY`] other classes at or above [`POSSIBLE`], best first; never the
    /// primary class, never `unknown`.
    pub secondary: Vec<ClassResult>,
}

struct Acc<'t> {
    def: &'t ClassDef,
    best: u16,
    best_structured: u16,
    support: u32,
    strong: bool,
    model: u16,
    votes: Vec<usize>,
}

/// Combines the votes of every classifier for one message.
///
/// Rules, in order (TAXONOMY "How a class is decided", ARCHITECTURE "bento-classify", SECURITY
/// "K7"):
/// 1. A vote counts for the class its id resolves to through the successor chain. Votes for ids
///    the taxonomy does not know, for `unknown`, or for a retired class without a successor are
///    ignored. Scores above [`MAX_SCORE`] count as [`MAX_SCORE`].
/// 2. Per class, the best non-model vote sets the base; every other non-model vote adds a
///    quarter of its score, at most [`SUPPORT_CAP`] each; the sum is capped at [`MAX_SCORE`].
/// 3. Model votes add a tenth of the best model score, at most [`MODEL_CAP`], and only to a class
///    whose best non-model vote is at least [`MODEL_FLOOR`] and that is neither sensitive nor in
///    the `account` family. A model vote never introduces a class.
/// 4. Classes below [`POSSIBLE`] are dropped. A class is `Certain` when its score and its best
///    [`VoteSource::Structured`] vote are at least [`CERTAIN`] and `gates.aligned` holds
///    (structured data from an unaligned sender may be forged), `Likely` at [`LIKELY`], else
///    `Possible`.
/// 5. Gates cap at `Possible` and add their reason whenever they apply: a sensitive class
///    without `gates.aligned` ([`REASON_UNALIGNED_SENSITIVE`]); an `account.*` class with
///    `gates.impersonation` ([`REASON_IMPERSONATION`]); a sensitive class supported only by
///    domain or header votes ([`REASON_DOMAIN_ONLY`]). Gates never change the score.
/// 6. Classes are ranked by score, then by [`Taxonomy::family_rank`], then by code. The first is
///    the primary, the next up to [`MAX_SECONDARY`] the secondaries.
/// 7. Reasons: those of the votes that counted (model votes only where they added), in vote
///    order, malformed ones dropped, without repeats, then the gate reasons; at most
///    [`MAX_REASONS`], gate reasons always kept.
///
/// Deterministic: equal votes in equal order give an equal result; the classes, scores and
/// confidences do not depend on vote order. Never panics, `O(n log n)` in the number of votes.
pub fn combine(taxonomy: &Taxonomy, votes: &[ClassVote], gates: Gates) -> Combined {
    let mut ranked = ranked(taxonomy, votes, gates).into_iter();
    let primary = ranked.next().unwrap_or_else(ClassResult::unknown);
    let secondary = ranked.take(MAX_SECONDARY).collect();
    Combined { primary, secondary }
}

/// Every class at or above [`POSSIBLE`], ranked as [`combine`] ranks them.
pub(crate) fn ranked(taxonomy: &Taxonomy, votes: &[ClassVote], gates: Gates) -> Vec<ClassResult> {
    let mut classes: BTreeMap<u16, Acc<'_>> = BTreeMap::new();
    for (i, vote) in votes.iter().enumerate() {
        let Some(def) = taxonomy.resolve(&vote.class) else {
            continue;
        };
        if def.id.is_unknown() || def.deprecated.is_some() {
            continue;
        }
        let score = vote.score.min(MAX_SCORE);
        let acc = classes.entry(def.code).or_insert_with(|| Acc {
            def,
            best: 0,
            best_structured: 0,
            support: 0,
            strong: false,
            model: 0,
            votes: Vec::new(),
        });
        acc.votes.push(i);
        match vote.source {
            VoteSource::Model => acc.model = acc.model.max(score),
            source => {
                acc.support = acc.support.saturating_add(u32::from(support(score)));
                acc.best = acc.best.max(score);
                if source == VoteSource::Structured {
                    acc.best_structured = acc.best_structured.max(score);
                }
                if matches!(source, VoteSource::Structured | VoteSource::Content) {
                    acc.strong = true;
                }
            }
        }
    }

    let mut results: Vec<(usize, u16, ClassResult)> = Vec::new();
    for acc in classes.values() {
        let sensitive = taxonomy.is_sensitive(&acc.def.id);
        let account = acc.def.family == "account";
        let model_counts = acc.best >= MODEL_FLOOR && !sensitive && !account;
        let others = acc.support.saturating_sub(u32::from(support(acc.best)));
        let mut total = u32::from(acc.best).saturating_add(others);
        if model_counts {
            total = total.saturating_add(u32::from((acc.model / 10).min(MODEL_CAP)));
        }
        let score = u16::try_from(total.min(u32::from(MAX_SCORE))).unwrap_or(MAX_SCORE);
        if score < POSSIBLE {
            continue;
        }

        let mut confidence = if score >= CERTAIN && acc.best_structured >= CERTAIN && gates.aligned
        {
            Confidence::Certain
        } else if score >= LIKELY {
            Confidence::Likely
        } else {
            Confidence::Possible
        };
        let mut gate_reasons: Vec<&'static str> = Vec::new();
        if sensitive && !gates.aligned {
            gate_reasons.push(REASON_UNALIGNED_SENSITIVE);
        }
        if account && gates.impersonation {
            gate_reasons.push(REASON_IMPERSONATION);
        }
        if sensitive && !acc.strong {
            gate_reasons.push(REASON_DOMAIN_ONLY);
        }
        if !gate_reasons.is_empty() {
            confidence = Confidence::Possible;
        }

        let mut reasons: Vec<String> = Vec::new();
        let room = MAX_REASONS - gate_reasons.len();
        'votes: for &i in &acc.votes {
            let Some(vote) = votes.get(i) else { continue };
            if vote.source == VoteSource::Model && !model_counts {
                continue;
            }
            for reason in &vote.reasons {
                if reasons.len() >= room {
                    break 'votes;
                }
                if is_reason(reason)
                    && !gate_reasons.contains(&reason.as_str())
                    && !reasons.contains(reason)
                {
                    reasons.push(reason.clone());
                }
            }
        }
        reasons.extend(gate_reasons.iter().map(|r| (*r).to_string()));

        let rank = taxonomy.family_rank(&acc.def.family);
        results.push((
            rank,
            acc.def.code,
            ClassResult {
                class: acc.def.id.clone(),
                confidence,
                score,
                reasons,
            },
        ));
    }
    results.sort_by(|a, b| {
        b.2.score
            .cmp(&a.2.score)
            .then(a.0.cmp(&b.0))
            .then(a.1.cmp(&b.1))
    });
    results.into_iter().map(|(_, _, result)| result).collect()
}

fn support(score: u16) -> u16 {
    (score / 4).min(SUPPORT_CAP)
}
