//! How far a message's sender is verified. Trust comes only from the spam filter's DMARC
//! result or from `Authentication-Results` written by a server the account trusts and
//! corroborated by the spam filter's own DKIM verification, never from a header value the
//! sender chose freely. Display names never count.
//!
//! `AuthFacts` come from the content worker, which may be compromised: verification on the host
//! checks their grammar, not their truth. They can only narrow trust (the signature coverage
//! rules), never grant it alone.

use bento_insight_view::{Dmarc, MessageView, SpamSummary, registrable_domain};
use rinse_mail::facts::{AuthFacts, AuthMethod, AuthOutcome};
use serde::{Deserialize, Serialize};

/// The version of the trust rules; part of every stage B fingerprint.
pub const TRUST_VERSION: &str = "1";
/// The most trusted authserv-ids a [`TrustPolicy`] holds.
pub const MAX_TRUSTED_IDS: usize = 16;

/// How far the sender of a message is verified.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TrustState {
    /// The single `From` address's registrable domain passed DMARC in the spam filter, or the
    /// filter verified a DKIM signature for it without a DMARC failure and a trusted
    /// `Authentication-Results` records a DKIM pass for it, every signature with that `d=` covers
    /// `From` and has no `l=`, and every signature was readable.
    Aligned {
        /// The registrable domain that aligned.
        domain: String,
    },
    /// A known alias or forwarding service relayed and signed the message: it vouches for
    /// delivery, not for the original sender. Never grants what `Aligned` grants.
    Relayed {
        /// The relay, as the host names it.
        provider: String,
    },
    /// Some check ran and did not align, or the header has more than one `From` field or
    /// mailbox.
    Unverified,
    /// Nothing could be checked.
    Unknown,
}

/// The order used by "trust is at least": a failed check ranks below no check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TrustLevel {
    /// [`TrustState::Unverified`].
    Unverified,
    /// [`TrustState::Unknown`].
    Unknown,
    /// [`TrustState::Relayed`].
    Relayed,
    /// [`TrustState::Aligned`].
    Aligned,
}

impl TrustState {
    /// The level of this state.
    pub fn level(&self) -> TrustLevel {
        match self {
            Self::Aligned { .. } => TrustLevel::Aligned,
            Self::Relayed { .. } => TrustLevel::Relayed,
            Self::Unverified => TrustLevel::Unverified,
            Self::Unknown => TrustLevel::Unknown,
        }
    }

    /// Whether the state is [`TrustState::Aligned`], the only state that grants privilege.
    pub fn is_aligned(&self) -> bool {
        matches!(self, Self::Aligned { .. })
    }

    /// The aligned registrable domain.
    pub fn aligned_domain(&self) -> Option<&str> {
        match self {
            Self::Aligned { domain } => Some(domain),
            _ => None,
        }
    }

    /// The stored snake_case name.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Aligned { .. } => "aligned",
            Self::Relayed { .. } => "relayed",
            Self::Unverified => "unverified",
            Self::Unknown => "unknown",
        }
    }
}

/// Which `Authentication-Results` fields an account trusts.
///
/// Guarantees, when built with [`TrustPolicy::new`]: ids are lowercase, sorted, unique and at
/// most [`MAX_TRUSTED_IDS`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct TrustPolicy {
    trusted_authserv_ids: Vec<String>,
    top_fields: u8,
}

impl TrustPolicy {
    /// Trust fields whose authserv-id is in `ids` and that are among the topmost `top_fields`
    /// `Authentication-Results` fields of the header (the provider's own server adds its field
    /// on top; anything below was written before the message reached it). `top_fields` is at
    /// least 1.
    pub fn new(ids: &[&str], top_fields: u8) -> Self {
        let mut ids: Vec<String> = ids
            .iter()
            .map(|i| i.trim().to_ascii_lowercase())
            .filter(|i| !i.is_empty())
            .collect();
        ids.sort();
        ids.dedup();
        ids.truncate(MAX_TRUSTED_IDS);
        Self {
            trusted_authserv_ids: ids,
            top_fields: top_fields.max(1),
        }
    }

    /// The trusted ids.
    pub fn trusted_authserv_ids(&self) -> &[String] {
        &self.trusted_authserv_ids
    }

    /// How many fields from the top are read.
    pub fn top_fields(&self) -> u8 {
        self.top_fields.max(1)
    }
}

/// A host's knowledge that the message came through an alias or forwarding service.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AliasHint {
    /// The service, as the host names it.
    pub provider: String,
    /// The service's own signature verified (a DKIM pass for its domain).
    pub signed: bool,
}

/// What stage A keeps so stage B can decide trust later from stored values, when trust lists
/// change, without rendering the message again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustEvidence {
    /// The single `From` address, normalized; `None` when the header has no or several `From`
    /// fields or mailboxes.
    pub from: Option<String>,
    /// The header has more than one `From` field or mailbox.
    pub multiple_from: bool,
    /// The spam summary.
    pub spam: SpamSummary,
    /// The authentication grammar from the message facts.
    pub auth: AuthFacts,
}

impl TrustEvidence {
    /// The evidence in `view`.
    pub fn of(view: &MessageView<'_>) -> Self {
        let header = &view.facts.header;
        Self {
            from: view.sender().map(|s| s.address.clone()),
            multiple_from: view.rendered.headers.from.len() > 1
                || header.from_fields > 1
                || header.from_addresses > 1,
            spam: view.spam.clone(),
            auth: view.facts.auth.clone(),
        }
    }
}

/// The trust state of a message, decided in order:
///
/// 1. an alias hint gives `Relayed` when the service signed, `Unverified` otherwise;
/// 2. more than one `From` field or mailbox, or none, gives `Unverified` when anything was
///    checked and `Unknown` otherwise;
/// 3. `Aligned` when the spam filter's DMARC passed for the From's registrable domain, or the
///    spam filter's DMARC did not fail, the filter itself verified a DKIM signature of the From's
///    registrable domain (`dkim_pass_domains`), a trusted `Authentication-Results` (see
///    [`TrustPolicy`]) records `dkim=pass` for a domain with the From's registrable domain, the
///    message carries at least one `DKIM-Signature`
///    with exactly that `d=`, every signature with that `d=` covers `From` and has no `l=`, and
///    every `DKIM-Signature` field of the header was readable (no cap hit). The result names no
///    signature (`header.b` is not in the facts), so one signature with `l=` or one that could
///    not be read is enough to refuse;
/// 4. `Unverified` when any check ran;
/// 5. `Unknown`.
///
/// Pure and deterministic; never panics.
pub fn assess(
    evidence: &TrustEvidence,
    policy: &TrustPolicy,
    alias: Option<&AliasHint>,
) -> TrustState {
    if let Some(alias) = alias {
        return if alias.signed {
            TrustState::Relayed {
                provider: alias.provider.clone(),
            }
        } else {
            TrustState::Unverified
        };
    }
    let checked =
        evidence.spam.auth_checked() || trusted_results(&evidence.auth, policy).next().is_some();
    let from_domain = match (&evidence.from, evidence.multiple_from) {
        (Some(from), false) => from
            .split_once('@')
            .and_then(|(_, domain)| registrable_domain(domain)),
        _ => None,
    };
    let Some(from_domain) = from_domain else {
        return if checked || evidence.multiple_from {
            TrustState::Unverified
        } else {
            TrustState::Unknown
        };
    };
    if let Dmarc::Pass { domain } = &evidence.spam.dmarc
        && registrable_domain(domain).as_deref() == Some(from_domain.as_str())
    {
        return TrustState::Aligned {
            domain: from_domain,
        };
    }
    let filter_vouches = !matches!(evidence.spam.dmarc, Dmarc::Fail { .. })
        && evidence.spam.dkim_pass_domains.contains(&from_domain);
    if !filter_vouches {
        return if checked {
            TrustState::Unverified
        } else {
            TrustState::Unknown
        };
    }
    for result in trusted_results(&evidence.auth, policy) {
        for method in &result.methods {
            if method.method != AuthMethod::Dkim || method.result != AuthOutcome::Pass {
                continue;
            }
            let Some(d) = method.domain.as_deref() else {
                continue;
            };
            if registrable_domain(d).as_deref() != Some(from_domain.as_str()) {
                continue;
            }
            let mut matching = evidence
                .auth
                .signatures
                .iter()
                .filter(|s| s.d.as_deref().is_some_and(|sd| sd.eq_ignore_ascii_case(d)))
                .peekable();
            let signed =
                matching.peek().is_some() && matching.all(|s| !s.body_length && s.signed.from >= 1);
            if signed && all_signatures_readable(&evidence.auth) {
                return TrustState::Aligned {
                    domain: from_domain,
                };
            }
        }
    }
    if checked {
        TrustState::Unverified
    } else {
        TrustState::Unknown
    }
}

fn all_signatures_readable(auth: &AuthFacts) -> bool {
    !auth.cap_hit && auth.signatures.len() == usize::from(auth.field_counts.dkim_signature)
}

fn trusted_results<'a>(
    auth: &'a AuthFacts,
    policy: &'a TrustPolicy,
) -> impl Iterator<Item = &'a rinse_mail::facts::AuthResult> {
    auth.results.iter().filter(move |r| {
        r.position < policy.top_fields()
            && policy
                .trusted_authserv_ids
                .binary_search(&r.authserv_id.to_ascii_lowercase())
                .is_ok()
    })
}

/// Whether the message is the person's own: its single sender is one of `own_addresses` and
/// the sender is aligned. A message from the person's address without alignment is not own.
pub fn is_own(
    evidence: &TrustEvidence,
    trust: &TrustState,
    view_own: impl Fn(&str) -> bool,
) -> bool {
    trust.is_aligned() && evidence.from.as_deref().is_some_and(view_own)
}

#[cfg(test)]
mod tests;
