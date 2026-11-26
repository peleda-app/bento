//! The insight runner. Stage A runs the extractors over a [`MessageView`] once per message and
//! extractor version: each call isolated with `catch_unwind`, each output capped and validated,
//! then merged and capped per message ([`Runner::run`]). Stage B derives trust, ownership, the
//! sender's person and the category from stored stage A values only ([`derive`]), so it can be
//! recomputed when trust lists, people, overrides or settings change.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use bento_category::{
    Categorizer, Category, CategoryInput, CategoryOverride, ReservationKinds, ReservationTag,
    TAXONOMY_VERSION, combine,
};
use bento_insight::limits::{MAX_ITEMS_BYTES, MAX_ITEMS_PER_EXTRACTOR, MAX_ITEMS_PER_MESSAGE};
use bento_insight::{
    Confidence, Explanation, Extractor, Insight, InsightKind, KindTags, MessageView, Signal,
    Signals, encoded_len, table_digest, validate_insight,
};
use bento_insight_view::{PSL_VERSION, registrable_domain};
use bento_people::{GROUPING_VERSION, People, PersonId};
use bento_trust::{AliasHint, TRUST_VERSION, TrustEvidence, TrustPolicy, TrustState, assess};
use serde::{Deserialize, Serialize};

/// The version of the runner's own rules (caps, merge, validation).
pub const RUNNER_VERSION: &str = "1";
/// The version of stage B's own rules.
pub const DERIVE_VERSION: &str = "1";

/// How a stage A run went.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Outcome {
    /// Every extractor returned.
    Complete,
    /// These extractors panicked; their output was dropped.
    Partial {
        /// The ids of the extractors that panicked, in run order.
        failed: Vec<String>,
    },
}

/// What stage A stores for a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageA {
    /// The merged items, at most `MAX_ITEMS_PER_MESSAGE` and `MAX_ITEMS_BYTES`.
    pub items: Vec<Insight>,
    /// Header and content signals.
    pub signals: Signals,
    /// Kinds of items at `Likely` or higher that are not forwarded.
    pub kinds: KindTags,
    /// Reservation kinds of those items.
    pub reservations: ReservationKinds,
    /// Structured facts were present.
    pub structured: bool,
    /// The body has an inline-forward marker.
    pub forwarded: bool,
    /// The best confidence of a code item that is not forwarded.
    pub code: Option<Confidence>,
    /// Some item is a sensitive action (verify, confirm, activate, reset, sign in, magic link).
    pub sensitive_action: bool,
    /// What trust is decided from later.
    pub trust_evidence: TrustEvidence,
    /// Whether every extractor returned.
    pub outcome: Outcome,
    /// A view cap was hit or items were cut by a message cap.
    pub truncated: bool,
    /// Items dropped because they broke the contract or a merge rule.
    pub dropped: u32,
    /// The fingerprint the run was made under.
    pub extract_fp: String,
}

/// Runs extractors in a fixed order.
pub struct Runner {
    extractors: Vec<Arc<dyn Extractor>>,
    extract_fp: String,
}

impl std::fmt::Debug for Runner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runner")
            .field(
                "extractors",
                &self.extractors.iter().map(|e| e.id()).collect::<Vec<_>>(),
            )
            .field("extract_fp", &self.extract_fp)
            .finish()
    }
}

/// Installs a panic hook that prints no payload and no location, only that a panic happened,
/// so a panic message can never carry message content into logs. Global state: only the
/// composition root calls it, once.
pub fn install_quiet_panic_hook() {
    std::panic::set_hook(Box::new(|_| {
        eprintln!("panic in bento-insight (payload suppressed)");
    }));
}

impl Runner {
    /// A runner over `extractors` in the given order. The recommended order, as in the
    /// architecture: unsubscribe, structured, parcel, links, code (earlier ones win merges).
    pub fn new(extractors: Vec<Arc<dyn Extractor>>) -> Self {
        let lines: Vec<String> = std::iter::once(format!("runner={RUNNER_VERSION}"))
            .chain(
                extractors
                    .iter()
                    .map(|e| format!("{}={}", e.id(), e.version())),
            )
            .collect();
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        Self {
            extract_fp: table_digest(&[&refs]),
            extractors,
        }
    }

    /// The stage A fingerprint: the runner version and every extractor's id and version in
    /// order. A change means stage A should be recomputed at the host's pace.
    pub fn extract_fp(&self) -> &str {
        &self.extract_fp
    }

    /// Stage A for one message. Never panics because of an extractor and never fails.
    pub fn run(&self, view: &MessageView<'_>) -> StageA {
        let mut failed = Vec::new();
        let mut dropped = 0u32;
        let mut all: Vec<Insight> = Vec::new();
        for extractor in &self.extractors {
            let result = catch_unwind(AssertUnwindSafe(|| extractor.extract(view)));
            let Ok(items) = result else {
                failed.push(extractor.id().to_owned());
                continue;
            };
            if items.len() > MAX_ITEMS_PER_EXTRACTOR {
                dropped += u32::try_from(items.len() - MAX_ITEMS_PER_EXTRACTOR).unwrap_or(u32::MAX);
            }
            for item in items.into_iter().take(MAX_ITEMS_PER_EXTRACTOR) {
                if validate_insight(&item).is_ok() {
                    all.push(item);
                } else {
                    dropped += 1;
                }
            }
        }
        let before = all.len();
        let mut items = merge(all);
        dropped += u32::try_from(before - items.len()).unwrap_or(u32::MAX);
        let mut cut = false;
        if items.len() > MAX_ITEMS_PER_MESSAGE {
            items.truncate(MAX_ITEMS_PER_MESSAGE);
            cut = true;
        }
        while !items.is_empty() && encoded_len(&items) > MAX_ITEMS_BYTES {
            items.pop();
            cut = true;
        }
        let counted = items
            .iter()
            .filter(|i| i.confidence >= Confidence::Likely && !i.forwarded);
        let mut kinds = KindTags::EMPTY;
        let mut reservations = ReservationKinds::EMPTY;
        let mut code = None;
        let mut sensitive_action = false;
        for item in counted {
            kinds.insert(item.kind.tag());
            match &item.kind {
                InsightKind::Reservation(r) => reservations.insert(ReservationTag::from(r.kind)),
                InsightKind::Code { .. } => code = code.max(Some(item.confidence)),
                InsightKind::Action { action, .. } if action.is_sensitive() => {
                    sensitive_action = true
                }
                _ => {}
            }
        }
        let signals = Signals::of(view.facts);
        StageA {
            items,
            signals,
            kinds,
            reservations,
            structured: signals.contains(Signal::Structured),
            forwarded: signals.contains(Signal::ForwardMarker),
            code,
            sensitive_action,
            trust_evidence: TrustEvidence::of(view),
            outcome: if failed.is_empty() {
                Outcome::Complete
            } else {
                Outcome::Partial { failed }
            },
            truncated: cut || view.truncation().any(),
            dropped,
            extract_fp: self.extract_fp.clone(),
        }
    }

    /// Every extractor's explanation in run order, each call isolated; a panicking extractor
    /// contributes one `panicked` step.
    pub fn explain(&self, view: &MessageView<'_>) -> Vec<Explanation> {
        let mut out = Vec::new();
        for extractor in &self.extractors {
            match catch_unwind(AssertUnwindSafe(|| extractor.explain(view))) {
                Ok(steps) => out.extend(steps),
                Err(_) => out.push(Explanation::rule(extractor.id(), "panicked")),
            }
        }
        out
    }
}

fn merge_key(item: &Insight) -> (u32, Vec<String>) {
    let mut key: Vec<String> = item
        .kind
        .identifiers()
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    match &item.kind {
        InsightKind::Action { url, .. } => key.push(url.as_str().to_owned()),
        InsightKind::Unsubscribe { .. } => key.push(String::new()),
        InsightKind::Pass {
            organization,
            relevant,
            ..
        } => {
            key.push(organization.clone());
            key.push(format!("{relevant:?}"));
        }
        _ => {}
    }
    (item.kind.tag().bit(), key)
}

/// Merges items of all extractors, keeping the first of equals (extractor order is priority):
/// an item with the same kind and identifiers (or URL) as an earlier one is dropped; a code
/// equal to a number of an order, invoice, reservation or parcel is dropped; an action that
/// points at the unsubscribe URL is dropped; items with no identifier and no URL are kept.
pub fn merge(items: Vec<Insight>) -> Vec<Insight> {
    let numbers: Vec<String> = items
        .iter()
        .filter(|i| !matches!(i.kind, InsightKind::Code { .. }))
        .flat_map(|i| i.kind.identifiers().into_iter().map(str::to_owned))
        .collect();
    let unsubscribe: Vec<String> = items
        .iter()
        .filter_map(|i| match &i.kind {
            InsightKind::Unsubscribe { https: Some(u), .. } => Some(u.as_str().to_owned()),
            _ => None,
        })
        .collect();
    let mut seen: Vec<(u32, Vec<String>)> = Vec::new();
    let mut out = Vec::new();
    for item in items {
        match &item.kind {
            InsightKind::Code { value, .. } if numbers.contains(value) => continue,
            InsightKind::Action { url, .. } if unsubscribe.iter().any(|u| u == url.as_str()) => {
                continue;
            }
            _ => {}
        }
        let key = merge_key(&item);
        let identified = !key.1.is_empty();
        if identified && seen.contains(&key) {
            continue;
        }
        if identified {
            seen.push(key);
        }
        out.push(item);
    }
    out
}

/// Everything stage B reads besides the stored stage A values.
#[derive(Clone, Copy)]
pub struct DeriveContext<'a> {
    /// The account's trusted `Authentication-Results` sources.
    pub policy: &'a TrustPolicy,
    /// The host's alias knowledge for this message.
    pub alias: Option<&'a AliasHint>,
    /// The person's addresses for the account, normalized.
    pub own_addresses: &'a [String],
    /// The message is in the Sent folder.
    pub in_sent: bool,
    /// The categorizers in vote order.
    pub categorizers: &'a [Arc<dyn Categorizer>],
    /// The person's category override for this message, sender or domain.
    pub category_override: Option<&'a CategoryOverride>,
    /// Whether the health topic may be derived.
    pub health: bool,
    /// The people grouping.
    pub people: Option<&'a People>,
}

impl std::fmt::Debug for DeriveContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeriveContext")
            .field("health", &self.health)
            .finish_non_exhaustive()
    }
}

/// What stage B gives for a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Derived {
    /// The sender's trust.
    pub trust: TrustState,
    /// The person sent it: aligned own address, or the Sent folder.
    pub own: bool,
    /// The sender uses one of the person's addresses without alignment (neither own nor
    /// silenced as own).
    pub own_unverified: bool,
    /// The category.
    pub category: Category,
    /// The sender's person.
    pub person: Option<PersonId>,
    /// The sender's person's anchor, the key of host preferences.
    pub person_anchor: Option<String>,
    /// The sender's registrable domain.
    pub sender_domain: Option<String>,
    /// The fingerprint it was derived under.
    pub derive_fp: String,
}

/// The stage B fingerprint: derive, trust, taxonomy, grouping and suffix list versions, each
/// categorizer's id and version in order, the trust policy and the health flag. Overrides and
/// people are inputs, not part of it.
pub fn derive_fp(ctx: &DeriveContext<'_>) -> String {
    let mut lines = vec![
        format!("derive={DERIVE_VERSION}"),
        format!("trust={TRUST_VERSION}"),
        format!("taxonomy={TAXONOMY_VERSION}"),
        format!("grouping={GROUPING_VERSION}"),
        format!("psl={PSL_VERSION}"),
        format!("health={}", ctx.health),
        format!("top={}", ctx.policy.top_fields()),
    ];
    lines.extend(
        ctx.policy
            .trusted_authserv_ids()
            .iter()
            .map(|i| format!("authserv={i}")),
    );
    lines.extend(
        ctx.categorizers
            .iter()
            .map(|c| format!("{}={}", c.id(), c.version())),
    );
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    table_digest(&[&refs])
}

/// Stage B for one message, from stored values only. Deterministic; never panics because of a
/// categorizer (a panicking categorizer abstains).
pub fn derive(stage_a: &StageA, ctx: &DeriveContext<'_>) -> Derived {
    let evidence = &stage_a.trust_evidence;
    let trust = assess(evidence, ctx.policy, ctx.alias);
    let own_address = evidence
        .from
        .as_deref()
        .is_some_and(|f| ctx.own_addresses.iter().any(|o| o == f));
    let own = ctx.in_sent || (own_address && trust.is_aligned());
    let sender_domain = evidence
        .from
        .as_deref()
        .and_then(|f| f.split_once('@'))
        .and_then(|(_, d)| registrable_domain(d));
    let input = CategoryInput {
        signals: stage_a.signals,
        kinds: stage_a.kinds,
        reservations: stage_a.reservations,
        structured: stage_a.structured,
        forwarded: stage_a.forwarded,
        own,
        trust: Some(trust.level()),
        sender_address: evidence.from.clone(),
        sender_domain: sender_domain.clone(),
    };
    let votes: Vec<_> = ctx
        .categorizers
        .iter()
        .filter_map(|c| {
            catch_unwind(AssertUnwindSafe(|| c.categorize(&input)))
                .ok()
                .flatten()
        })
        .collect();
    let category = combine(&votes, ctx.category_override, trust.level(), ctx.health);
    let person = evidence
        .from
        .as_deref()
        .and_then(|f| ctx.people.and_then(|p| p.lookup(f)));
    Derived {
        own_unverified: own_address && !own,
        own,
        category,
        person: person.map(|p| p.id),
        person_anchor: person.map(|p| p.anchor.clone()),
        sender_domain,
        trust,
        derive_fp: derive_fp(ctx),
    }
}

#[cfg(test)]
mod tests;
