use bento_insight_view::{FolderRole, ScoreBucket, SpamAction};
use bento_trust::TrustLevel;
use serde::{Deserialize, Serialize};

use crate::types::{ConsentScope, Reach};

/// What eligibility reads, all stored values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EligibilityInput {
    /// Summaries are on for the account and the summarizer is available.
    pub enabled: bool,
    /// The summarizer's reach.
    pub reach: Reach,
    /// The spam filter's action.
    pub spam_action: SpamAction,
    /// The score bucket.
    pub score: ScoreBucket,
    /// The sender's trust.
    pub trust: TrustLevel,
    /// The person opted into summaries for unverified senders.
    pub unverified_opt_in: bool,
    /// The message has a sensitive topic (finance, government, health).
    pub sensitive: bool,
    /// The message has the health topic.
    pub health: bool,
    /// The message has a code item or a sensitive action (sign in, reset, verify, ...).
    pub security: bool,
    /// The folder role.
    pub folder: FolderRole,
}

/// Why a message is not summarized.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, thiserror::Error)]
pub enum Ineligible {
    /// Summaries are off or unavailable.
    #[error("off")]
    Off,
    /// The spam filter did not accept it, or the score is suspicious.
    #[error("spam")]
    Spam,
    /// The sender is not aligned or relayed and the person did not opt in.
    #[error("unverified sender")]
    Unverified,
    /// A sensitive topic for an external summarizer without that consent.
    #[error("sensitive topic")]
    Sensitive,
    /// Health is never sent to an external summarizer.
    #[error("health")]
    Health,
    /// A code or a security action for an external summarizer.
    #[error("security message")]
    Security,
    /// Spam, Sent or Drafts.
    #[error("folder")]
    Folder,
}

/// Whether a message may be summarized (PRIVACY, "Which messages are eligible"), and the
/// consent scope an external summarizer needs for it. `consented_sensitive` is whether the
/// external consent covers sensitive topics.
pub fn eligibility(
    e: &EligibilityInput,
    consented_sensitive: bool,
) -> Result<ConsentScope, Ineligible> {
    if !e.enabled {
        return Err(Ineligible::Off);
    }
    if e.spam_action != SpamAction::Accept || e.score.is_suspicious() {
        return Err(Ineligible::Spam);
    }
    if matches!(
        e.folder,
        FolderRole::Spam | FolderRole::Sent | FolderRole::Drafts
    ) {
        return Err(Ineligible::Folder);
    }
    let verified = matches!(e.trust, TrustLevel::Aligned | TrustLevel::Relayed);
    if !verified && !e.unverified_opt_in {
        return Err(Ineligible::Unverified);
    }
    let external = e.reach == Reach::External;
    if external && e.health {
        return Err(Ineligible::Health);
    }
    if external && e.sensitive && !consented_sensitive {
        return Err(Ineligible::Sensitive);
    }
    if external && e.security {
        return Err(Ineligible::Security);
    }
    Ok(ConsentScope {
        sensitive: external && e.sensitive,
        unverified: external && !verified,
    })
}
