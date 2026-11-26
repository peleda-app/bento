//! Contract of categorizers: one [`MessageKind`] and a [`TopicSet`] per message, computed in
//! stage B from stored values only ([`CategoryInput`]), combined per axis by source rank and
//! gated by trust ([`TopicSet::gated`], [`combine`]).

use bento_insight::{KindTags, Signals, bit_set};
use bento_trust::TrustLevel;
use rinse_mail::facts::ReservationKind;
use serde::{Deserialize, Serialize};

#[cfg(feature = "testing")]
pub mod testing;

/// The version of the taxonomy (kinds, topics, sensitivity, gate). Part of `derive_fp`.
pub const TAXONOMY_VERSION: &str = "1";

/// Who sent a message and how. Exactly one per message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum MessageKind {
    /// Mail a person wrote, the person's own mail and out-of-office replies included.
    Personal,
    /// A discussion list members post to.
    List,
    /// Mail sent in bulk: newsletters and marketing.
    Bulk,
    /// Machine-sent mail about one event: receipts, alerts, codes.
    Notification,
}

impl MessageKind {
    /// The stored snake_case name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Personal => "personal",
            Self::List => "list",
            Self::Bulk => "bulk",
            Self::Notification => "notification",
        }
    }

    /// The kind with this name.
    pub fn from_name(name: &str) -> Result<Self, CategoryError> {
        [Self::Personal, Self::List, Self::Bulk, Self::Notification]
            .into_iter()
            .find(|k| k.name() == name)
            .ok_or(CategoryError::UnknownName)
    }
}

bit_set! {
    /// What a message is about. Positions are persisted, append-only and never reused.
    Topic;
    /// A set of topics.
    TopicSet;
    /// Orders, receipts and parcels.
    Purchases = 0, "purchases";
    /// Trips and their bookings.
    Travel = 1, "travel";
    /// Banks, invoices and payments. Sensitive.
    Finance = 2, "finance";
    /// Health care. Sensitive, and can be turned off.
    Health = 3, "health";
    /// Social networks.
    Social = 4, "social";
    /// Jobs.
    Jobs = 5, "jobs";
    /// Events and their tickets.
    Events = 6, "events";
    /// Public authorities. Sensitive.
    Government = 7, "government";
}

impl Topic {
    /// Whether the topic needs aligned trust from every source, overrides included: finance,
    /// health and government.
    pub const fn is_sensitive(self) -> bool {
        matches!(self, Self::Finance | Self::Health | Self::Government)
    }
}

impl TopicSet {
    /// The set without sensitive topics unless `trust` is aligned, and without `health` when
    /// `health` is off. The one gate every source passes through.
    #[must_use]
    pub fn gated(self, trust: TrustLevel, health: bool) -> Self {
        let mut out = self;
        if trust != TrustLevel::Aligned {
            for t in Topic::ALL.iter().copied().filter(|t| t.is_sensitive()) {
                out.remove(t);
            }
        }
        if !health {
            out.remove(Topic::Health);
        }
        out
    }

    /// Whether any sensitive topic is in the set.
    pub fn has_sensitive(self) -> bool {
        self.iter().any(Topic::is_sensitive)
    }
}

bit_set! {
    /// A reservation kind, as stored. Positions are append-only.
    ReservationTag;
    /// The reservation kinds of a message's items.
    ReservationKinds;
    /// A flight.
    Flight = 0, "flight";
    /// Lodging.
    Lodging = 1, "lodging";
    /// A train.
    Train = 2, "train";
    /// A bus.
    Bus = 3, "bus";
    /// A rental car.
    RentalCar = 4, "rental_car";
    /// An event.
    Event = 5, "event";
    /// A restaurant table.
    Food = 6, "food";
}

impl From<ReservationKind> for ReservationTag {
    fn from(kind: ReservationKind) -> Self {
        match kind {
            ReservationKind::Flight => Self::Flight,
            ReservationKind::Lodging => Self::Lodging,
            ReservationKind::Train => Self::Train,
            ReservationKind::Bus => Self::Bus,
            ReservationKind::RentalCar => Self::RentalCar,
            ReservationKind::Event => Self::Event,
            ReservationKind::Food => Self::Food,
        }
    }
}

/// Where a vote comes from, weakest first. Per axis the strongest source wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum CategorySource {
    /// Header signals.
    Headers,
    /// The sender's domain in a table.
    Domain,
    /// Extracted items.
    Content,
    /// The person's own override. Never produced by a categorizer.
    Override,
}

/// What a categorizer sees: stored values from stages A and B only, never message text.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct CategoryInput {
    /// The message's signals.
    pub signals: Signals,
    /// Item kinds at `Likely` or higher, not forwarded.
    pub kinds: KindTags,
    /// Reservation kinds of such items.
    pub reservations: ReservationKinds,
    /// Structured data was found.
    pub structured: bool,
    /// The message is an inline forward.
    pub forwarded: bool,
    /// The person sent it (aligned own address, or the Sent folder).
    pub own: bool,
    /// The sender's trust level.
    pub trust: Option<TrustLevel>,
    /// The single sender's normalized address.
    pub sender_address: Option<String>,
    /// Its registrable domain.
    pub sender_domain: Option<String>,
}

/// One categorizer's vote.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CategoryVote {
    /// The kind, when the categorizer has an opinion.
    pub kind: Option<MessageKind>,
    /// The source of the kind.
    pub kind_source: CategorySource,
    /// The topics, possibly none.
    pub topics: TopicSet,
    /// The source of the topics.
    pub source: CategorySource,
}

/// Decides a kind and topics from stored values.
///
/// Every implementation guarantees: deterministic and pure; never panics; never votes with
/// [`CategorySource::Override`]; only known topic bits; [`Categorizer::version`] changes
/// whenever a vote may change, including embedded tables.
pub trait Categorizer: Send + Sync {
    /// A stable lowercase ASCII id.
    fn id(&self) -> &'static str;

    /// The behavior version.
    fn version(&self) -> String;

    /// The vote for `input`, or `None` to abstain.
    fn categorize(&self, input: &CategoryInput) -> Option<CategoryVote>;
}

/// The person's override for one message, sender or domain, as the host stores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct CategoryOverride {
    /// The kind to use.
    pub kind: Option<MessageKind>,
    /// The topics to use.
    pub topics: Option<TopicSet>,
}

/// The category of a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Category {
    /// The kind.
    pub kind: MessageKind,
    /// Its source.
    pub kind_source: CategorySource,
    /// The topics after the gate.
    pub topics: TopicSet,
    /// Their source; `None` when no source gave topics.
    pub topics_source: Option<CategorySource>,
}

/// Combines votes in categorizer order with the person's override. Per axis the strongest
/// source wins, earlier votes break ties; an override wins its axis. Topics then pass
/// [`TopicSet::gated`] whatever their source, overrides included. With no kind from any
/// source the kind is `Personal` from `Headers`.
pub fn combine(
    votes: &[CategoryVote],
    over: Option<&CategoryOverride>,
    trust: TrustLevel,
    health: bool,
) -> Category {
    let mut kind = (MessageKind::Personal, CategorySource::Headers, false);
    for vote in votes {
        let source = vote.kind_source.min(CategorySource::Content);
        if let Some(k) = vote.kind
            && (!kind.2 || source > kind.1)
        {
            kind = (k, source, true);
        }
    }
    let mut topics: Option<(TopicSet, CategorySource)> = None;
    for vote in votes {
        let source = vote.source.min(CategorySource::Content);
        let known = TopicSet::from_bits(vote.topics.bits())
            .iter()
            .collect::<TopicSet>();
        if !known.is_empty() && topics.is_none_or(|(_, s)| source > s) {
            topics = Some((known, source));
        }
    }
    if let Some(o) = over {
        if let Some(k) = o.kind {
            kind = (k, CategorySource::Override, true);
        }
        if let Some(t) = o.topics {
            topics = Some((t, CategorySource::Override));
        }
    }
    let (set, source) = topics.map_or((TopicSet::EMPTY, None), |(t, s)| (t, Some(s)));
    Category {
        kind: kind.0,
        kind_source: kind.1,
        topics: set.gated(trust, health),
        topics_source: source,
    }
}

/// Why a stored value could not be read. Carries no content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CategoryError {
    /// A name is not a known kind or topic.
    #[error("unknown name")]
    UnknownName,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vote(
        kind: Option<MessageKind>,
        ks: CategorySource,
        topics: &[Topic],
        ts: CategorySource,
    ) -> CategoryVote {
        CategoryVote {
            kind,
            kind_source: ks,
            topics: topics.iter().copied().collect(),
            source: ts,
        }
    }

    #[test]
    fn strongest_source_wins_per_axis() {
        let votes = [
            vote(
                Some(MessageKind::Bulk),
                CategorySource::Headers,
                &[Topic::Social],
                CategorySource::Domain,
            ),
            vote(
                Some(MessageKind::Notification),
                CategorySource::Content,
                &[Topic::Purchases],
                CategorySource::Content,
            ),
        ];
        let c = combine(&votes, None, TrustLevel::Aligned, true);
        assert_eq!(c.kind, MessageKind::Notification);
        assert_eq!(c.topics, TopicSet::from(Topic::Purchases));
    }

    #[test]
    fn sensitive_topics_need_alignment_even_from_overrides() {
        let votes = [vote(
            None,
            CategorySource::Content,
            &[Topic::Finance, Topic::Travel],
            CategorySource::Content,
        )];
        let c = combine(&votes, None, TrustLevel::Unverified, true);
        assert_eq!(c.topics, TopicSet::from(Topic::Travel));
        let over = CategoryOverride {
            kind: None,
            topics: Some([Topic::Health, Topic::Government].into_iter().collect()),
        };
        assert!(
            combine(&[], Some(&over), TrustLevel::Relayed, true)
                .topics
                .is_empty()
        );
        let c = combine(&[], Some(&over), TrustLevel::Aligned, false);
        assert_eq!(c.topics, TopicSet::from(Topic::Government));
    }

    #[test]
    fn override_wins_kind_and_votes_cannot_claim_override() {
        let votes = [vote(
            Some(MessageKind::Bulk),
            CategorySource::Override,
            &[],
            CategorySource::Override,
        )];
        let c = combine(&votes, None, TrustLevel::Aligned, true);
        assert_eq!(c.kind_source, CategorySource::Content);
        let over = CategoryOverride {
            kind: Some(MessageKind::Personal),
            topics: None,
        };
        assert_eq!(
            combine(&votes, Some(&over), TrustLevel::Aligned, true).kind,
            MessageKind::Personal
        );
    }

    #[test]
    fn nothing_is_personal() {
        let c = combine(&[], None, TrustLevel::Unknown, true);
        assert_eq!(
            (c.kind, c.kind_source),
            (MessageKind::Personal, CategorySource::Headers)
        );
    }

    #[test]
    fn persisted_positions() {
        let names: Vec<_> = Topic::ALL.iter().map(|t| (t.bit(), t.name())).collect();
        assert_eq!(names[2], (2, "finance"));
        assert_eq!(names[7], (7, "government"));
        assert_eq!(MessageKind::from_name("bulk"), Ok(MessageKind::Bulk));
        assert!(MessageKind::from_name("x").is_err());
    }
}
