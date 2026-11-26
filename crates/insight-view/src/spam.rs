use serde::{Deserialize, Serialize};

use crate::address::registrable_domain;

/// The most DKIM pass domains a [`SpamSummary`] keeps.
pub const MAX_DKIM_PASS_DOMAINS: usize = 8;

/// What the spam filter decided to do with the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SpamAction {
    /// Delivered as normal mail.
    Accept,
    /// Delivered, marked as spam.
    Tag,
    /// Deferred; a greylisted message is never handed to insight.
    Greylist,
    /// Refused.
    Reject,
    /// The filter did not run.
    NotChecked,
}

/// A coarse score, so derived values never depend on small score drift.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ScoreBucket {
    /// Clearly not spam.
    Ham,
    /// Neither clearly good nor suspicious.
    Unsure,
    /// Suspicious: never summarized, never alerts above `Silent`.
    Suspicious,
    /// Spam.
    Spam,
    /// The filter did not score the message.
    NotChecked,
}

impl ScoreBucket {
    /// Whether the bucket is [`ScoreBucket::Suspicious`] or [`ScoreBucket::Spam`].
    pub const fn is_suspicious(self) -> bool {
        matches!(self, Self::Suspicious | Self::Spam)
    }
}

/// A DMARC policy as published by the From domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DmarcPolicy {
    /// `p=none`.
    None,
    /// `p=quarantine`.
    Quarantine,
    /// `p=reject`.
    Reject,
}

/// The spam filter's DMARC result for the From domain.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Dmarc {
    /// DMARC passed for `domain`, a registrable domain in lowercase.
    Pass {
        /// The registrable domain DMARC passed for.
        domain: String,
    },
    /// DMARC failed under `policy`.
    Fail {
        /// The published policy.
        policy: DmarcPolicy,
    },
    /// The From domain publishes no DMARC record.
    None,
    /// A DNS error stopped the check.
    TempError,
    /// The check did not run.
    NotChecked,
}

/// The spam filter's ARC result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ArcResult {
    /// The ARC chain validated.
    Pass,
    /// The ARC chain is broken.
    Fail,
    /// No ARC set.
    None,
    /// The check did not run.
    NotChecked,
}

/// The spam verdict reduced to what insight reads, built by the host from the filter's verdict.
///
/// Guarantees, when built with [`SpamSummary::new`]: every domain is a lowercase registrable
/// domain, `dkim_pass_domains` is sorted, unique and at most [`MAX_DKIM_PASS_DOMAINS`] long.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SpamSummary {
    /// What the filter did.
    pub action: SpamAction,
    /// The coarse score.
    pub score: ScoreBucket,
    /// The DMARC result for the From domain.
    pub dmarc: Dmarc,
    /// Registrable domains with a passing DKIM signature.
    pub dkim_pass_domains: Vec<String>,
    /// The ARC result.
    pub arc: ArcResult,
}

impl SpamSummary {
    /// A summary with every domain reduced to its registrable domain; domains without one are
    /// dropped, and a DMARC pass without a registrable domain becomes [`Dmarc::NotChecked`].
    pub fn new(
        action: SpamAction,
        score: ScoreBucket,
        dmarc: Dmarc,
        dkim_pass_domains: &[&str],
        arc: ArcResult,
    ) -> Self {
        let dmarc = match dmarc {
            Dmarc::Pass { domain } => match registrable_domain(&domain) {
                Some(domain) => Dmarc::Pass { domain },
                None => Dmarc::NotChecked,
            },
            other => other,
        };
        let mut domains: Vec<String> = dkim_pass_domains
            .iter()
            .filter_map(|d| registrable_domain(d))
            .collect();
        domains.sort();
        domains.dedup();
        domains.truncate(MAX_DKIM_PASS_DOMAINS);
        Self {
            action,
            score,
            dmarc,
            dkim_pass_domains: domains,
            arc,
        }
    }

    /// The summary of a message no filter looked at.
    pub fn not_checked() -> Self {
        Self {
            action: SpamAction::NotChecked,
            score: ScoreBucket::NotChecked,
            dmarc: Dmarc::NotChecked,
            dkim_pass_domains: Vec::new(),
            arc: ArcResult::NotChecked,
        }
    }

    /// Whether any authentication check ran: DMARC was evaluated or some DKIM signature passed.
    pub fn auth_checked(&self) -> bool {
        !matches!(self.dmarc, Dmarc::NotChecked) || !self.dkim_pass_domains.is_empty()
    }
}
