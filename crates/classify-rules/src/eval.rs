use bento_classify::{ClassVote, MAX_VOTES, VoteSource};

use crate::data::{Rule, Rules, ZONES};
use crate::view::View;
use crate::{FORWARDED, Fired};

/// One rule that fired in one view.
struct Firing<'r> {
    rule: &'r Rule,
    score: u16,
    zone: Option<&'static str>,
    forwarded: bool,
}

fn fire<'r>(rules: &'r Rules, view: &View<'_, '_>) -> Vec<Firing<'r>> {
    let mut out = Vec::new();
    for rule in &rules.rules {
        if view.forwarded && (rule.source == VoteSource::Headers || rule.person) {
            continue;
        }
        if !view.passes(&rule.test) {
            continue;
        }
        let (score, zone) = if rule.concepts.is_empty() {
            (rule.score, None)
        } else {
            let present = view.zones_of(&rule.concepts) & rule.zones;
            let Some((bit, name)) = ZONES.iter().find(|(z, _)| present & z != 0) else {
                continue;
            };
            let weighted = u32::from(rule.score) * u32::from(rules.weight(*bit)) / 1000;
            (u16::try_from(weighted).unwrap_or(rule.score), Some(*name))
        };
        if score == 0 {
            continue;
        }
        out.push(Firing {
            rule,
            score,
            zone,
            forwarded: view.forwarded,
        });
    }
    out
}

/// Every rule that fired, own content first in rule order, then the best forwarded rule per
/// class with its score capped.
fn firings<'r>(
    rules: &'r Rules,
    own: &View<'_, '_>,
    forward: Option<&View<'_, '_>>,
) -> Vec<Firing<'r>> {
    let mut out = fire(rules, own);
    if let Some(forward) = forward {
        let mut best: Vec<Firing<'r>> = Vec::new();
        for mut f in fire(rules, forward) {
            f.score = f.score.min(rules.forward_cap);
            match best.iter_mut().find(|b| b.rule.class == f.rule.class) {
                Some(b) if b.score < f.score => *b = f,
                Some(_) => {}
                None => best.push(f),
            }
        }
        out.extend(best);
    }
    out
}

/// The votes of `rules` over the two views: one per firing rule, at most [`MAX_VOTES`] (the
/// strongest kept, in rule order).
pub(crate) fn votes(
    rules: &Rules,
    own: &View<'_, '_>,
    forward: Option<&View<'_, '_>>,
) -> Vec<ClassVote> {
    let mut all: Vec<(usize, Firing<'_>)> = firings(rules, own, forward)
        .into_iter()
        .enumerate()
        .collect();
    if all.len() > MAX_VOTES {
        all.sort_by(|(i, a), (j, b)| b.score.cmp(&a.score).then(i.cmp(j)));
        all.truncate(MAX_VOTES);
        all.sort_by_key(|(i, _)| *i);
    }
    all.into_iter()
        .map(|(_, f)| {
            let mut reasons = vec![f.rule.name.clone()];
            if f.forwarded {
                reasons.push(FORWARDED.to_string());
            }
            ClassVote {
                class: f.rule.class.clone(),
                score: f.score,
                source: if f.forwarded {
                    VoteSource::Content
                } else {
                    f.rule.source
                },
                reasons,
            }
        })
        .collect()
}

/// Every rule that fired, as [`votes`] sees them before the vote cap.
pub(crate) fn explain(
    rules: &Rules,
    own: &View<'_, '_>,
    forward: Option<&View<'_, '_>>,
) -> Vec<Fired> {
    firings(rules, own, forward)
        .into_iter()
        .map(|f| Fired {
            rule: f.rule.name.clone(),
            class: f.rule.class.clone(),
            source: if f.forwarded {
                VoteSource::Content
            } else {
                f.rule.source
            },
            score: f.score,
            zone: f.zone,
            forwarded: f.forwarded,
        })
        .collect()
}
