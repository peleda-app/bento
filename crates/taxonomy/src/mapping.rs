use std::fmt;

use serde::{Deserialize, Serialize};

/// The `bento-category` `MessageKind` a class suggests. Insight keeps the kind its header rules
/// give and uses this hint only when the headers are silent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KindHint {
    /// Mail a person wrote.
    Personal,
    /// A discussion list that members post to.
    List,
    /// Mail sent in bulk: newsletters, marketing, digests.
    Bulk,
    /// Machine-sent mail about one event.
    Notification,
}

impl KindHint {
    /// Every hint, in declaration order.
    pub const ALL: &'static [Self] = &[Self::Personal, Self::List, Self::Bulk, Self::Notification];

    /// The snake_case name, equal to insight's `MessageKind` name. Stored, so it never changes.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Personal => "personal",
            Self::List => "list",
            Self::Bulk => "bulk",
            Self::Notification => "notification",
        }
    }

    /// The hint with this exact name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|kind| kind.name() == name)
    }
}

impl fmt::Display for KindHint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// What a message is about, as `bento-category` stores it. Bit positions and names are equal to
/// insight's (and Holtmail's) `Topic`: persisted, append-only, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    /// Orders, receipts and parcels.
    Purchases = 0,
    /// Trips and their bookings.
    Travel = 1,
    /// Banks, bills and payments. Sensitive.
    Finance = 2,
    /// Health care. Sensitive.
    Health = 3,
    /// Social networks.
    Social = 4,
    /// Job offers and applications.
    Jobs = 5,
    /// Events and their tickets.
    Events = 6,
    /// Public authorities. Sensitive.
    Government = 7,
}

impl Topic {
    /// Every topic, in bit order.
    pub const ALL: &'static [Self] = &[
        Self::Purchases,
        Self::Travel,
        Self::Finance,
        Self::Health,
        Self::Social,
        Self::Jobs,
        Self::Events,
        Self::Government,
    ];

    /// The persisted bit position. Never changes and is never reused.
    pub const fn bit(self) -> u32 {
        self as u32
    }

    /// The snake_case name. Stored, so it never changes.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Purchases => "purchases",
            Self::Travel => "travel",
            Self::Finance => "finance",
            Self::Health => "health",
            Self::Social => "social",
            Self::Jobs => "jobs",
            Self::Events => "events",
            Self::Government => "government",
        }
    }

    /// The topic with this exact name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|topic| topic.name() == name)
    }

    /// The topic at this bit position.
    pub fn from_bit(bit: u32) -> Option<Self> {
        Self::ALL.iter().copied().find(|topic| topic.bit() == bit)
    }

    /// Insight gates this topic on aligned trust: finance, health and government. A class that
    /// carries such a topic is always sensitive.
    pub const fn is_sensitive(self) -> bool {
        matches!(self, Self::Finance | Self::Health | Self::Government)
    }
}

impl fmt::Display for Topic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}
