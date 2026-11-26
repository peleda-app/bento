use serde::{Deserialize, Serialize};

use crate::address::normalize_address;

/// An opaque account id chosen by the host.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct AccountRef(pub String);

/// The role of the folder a message arrived in, as the provider reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FolderRole {
    /// The inbox.
    Inbox,
    /// An archive folder.
    Archive,
    /// Sent mail.
    Sent,
    /// Drafts.
    Drafts,
    /// The provider's spam folder.
    Spam,
    /// Trash.
    Trash,
    /// Any other folder.
    Other,
}

/// How a message reached the person, from the provider and the node, never from the message.
///
/// Guarantees, when built with [`Arrival::new`]: `own_addresses` are normalized with
/// [`normalize_address`], sorted and unique.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Arrival {
    /// The account.
    pub account: AccountRef,
    /// The folder role.
    pub folder: FolderRole,
    /// The host's id of the folder, so a person can exclude folders from notifications.
    pub folder_id: Option<String>,
    /// When the provider or the node received the message, Unix milliseconds. Never the `Date`
    /// header.
    pub received_at_ms: i64,
    /// Arrived after the account's notification watermark: not backfill, resync, a move or an
    /// import.
    pub fresh: bool,
    /// The person's addresses for this account.
    pub own_addresses: Vec<String>,
    /// The message replies to a message the person sent (the host checked `In-Reply-To` and
    /// `References` against its sent mail).
    pub reply_to_own: bool,
}

impl Arrival {
    /// An arrival with normalized own addresses; addresses that do not normalize are dropped.
    pub fn new(
        account: AccountRef,
        folder: FolderRole,
        received_at_ms: i64,
        fresh: bool,
        own_addresses: &[&str],
    ) -> Self {
        let mut own: Vec<String> = own_addresses
            .iter()
            .filter_map(|a| normalize_address(a))
            .collect();
        own.sort();
        own.dedup();
        Self {
            account,
            folder,
            folder_id: None,
            received_at_ms,
            fresh,
            own_addresses: own,
            reply_to_own: false,
        }
    }

    /// Whether `address` (normalized) is one of the person's addresses.
    pub fn is_own_address(&self, address: &str) -> bool {
        normalize_address(address).is_some_and(|a| self.own_addresses.binary_search(&a).is_ok())
    }
}
