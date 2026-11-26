//! The `signals` categorizer: the kind from header signals, `notification` from content when
//! the content gate allows it, and the topics the item kinds imply. Ported from Holtmail's
//! rules; reads stored values only.

use bento_category::{
    Categorizer, CategoryInput, CategorySource, CategoryVote, MessageKind, ReservationTag, Topic,
    TopicSet,
};
use bento_insight::{KindTag, Signal};

/// The categorizer's id.
pub const ID: &str = "signals";
/// The version of the rules.
pub const VERSION: &str = "1";

/// Always votes: kind and topics (possibly none). Its rules are compiled in.
#[derive(Debug, Clone, Copy, Default)]
pub struct SignalsCategorizer;

impl Categorizer for SignalsCategorizer {
    fn id(&self) -> &'static str {
        ID
    }

    fn version(&self) -> String {
        VERSION.to_owned()
    }

    fn categorize(&self, input: &CategoryInput) -> Option<CategoryVote> {
        let header = header_kind(input);
        let (kind, kind_source) = if content_notification(input, header) {
            (MessageKind::Notification, CategorySource::Content)
        } else {
            (header, CategorySource::Headers)
        };
        Some(CategoryVote {
            kind: Some(kind),
            kind_source,
            topics: content_topics(input),
            source: CategorySource::Content,
        })
    }
}

/// The kind from header rules alone, first match wins: own or auto-replied is personal; a
/// `List-Id` with `List-Post` is a list; `List-Unsubscribe` with bulk evidence (precedence,
/// feedback id, ESP fields, or a `List-Id` without `List-Post`) is bulk; `Auto-Submitted`,
/// a no-reply sender, or ESP fields without unsubscribe are notifications; else personal.
pub fn header_kind(input: &CategoryInput) -> MessageKind {
    let s = input.signals;
    let has = |signal| s.contains(signal);
    if input.own || has(Signal::AutoReplied) {
        MessageKind::Personal
    } else if has(Signal::ListId) && has(Signal::ListPost) {
        MessageKind::List
    } else if has(Signal::Unsubscribe)
        && (has(Signal::PrecedenceBulk)
            || has(Signal::FeedbackId)
            || has(Signal::Esp)
            || (has(Signal::ListId) && !has(Signal::ListPost)))
    {
        MessageKind::Bulk
    } else if has(Signal::AutoSubmitted)
        || has(Signal::Noreply)
        || (has(Signal::Esp) && !has(Signal::Unsubscribe))
    {
        MessageKind::Notification
    } else {
        MessageKind::Personal
    }
}

fn content_notification(input: &CategoryInput, header: MessageKind) -> bool {
    let evidence = input.structured
        || input.kinds.iter().any(|k| k != KindTag::Unsubscribe)
        || !input.reservations.is_empty();
    !input.own
        && !input.forwarded
        && evidence
        && (input.structured || matches!(header, MessageKind::Bulk | MessageKind::Notification))
}

/// The topics the item kinds imply: travel for flight, lodging, train, bus and rental car
/// reservations, events for event reservations, purchases for orders and parcels, finance for
/// invoices. Sensitive ones are gated later by [`bento_category::combine`].
pub fn content_topics(input: &CategoryInput) -> TopicSet {
    let mut topics = TopicSet::EMPTY;
    for r in input.reservations.iter() {
        match r {
            ReservationTag::Flight
            | ReservationTag::Lodging
            | ReservationTag::Train
            | ReservationTag::Bus
            | ReservationTag::RentalCar => topics.insert(Topic::Travel),
            ReservationTag::Event => topics.insert(Topic::Events),
            ReservationTag::Food => {}
        }
    }
    if input.kinds.contains(KindTag::Order) || input.kinds.contains(KindTag::Parcel) {
        topics.insert(Topic::Purchases);
    }
    if input.kinds.contains(KindTag::Invoice) {
        topics.insert(Topic::Finance);
    }
    topics
}

#[cfg(test)]
mod tests {
    use bento_category::{CategoryInput, MessageKind, Topic, combine};
    use bento_insight::{KindTag, KindTags, Signal, Signals};
    use bento_trust::TrustLevel;

    use super::*;

    fn input(signals: &[Signal], kinds: &[KindTag]) -> CategoryInput {
        CategoryInput {
            signals: signals.iter().copied().collect::<Signals>(),
            kinds: kinds.iter().copied().collect::<KindTags>(),
            ..CategoryInput::default()
        }
    }

    #[test]
    fn header_rules() {
        assert_eq!(
            header_kind(&input(&[Signal::ListId, Signal::ListPost], &[])),
            MessageKind::List
        );
        assert_eq!(
            header_kind(&input(&[Signal::Unsubscribe, Signal::Esp], &[])),
            MessageKind::Bulk
        );
        assert_eq!(
            header_kind(&input(&[Signal::Noreply], &[])),
            MessageKind::Notification
        );
        assert_eq!(header_kind(&input(&[], &[])), MessageKind::Personal);
        let mut own = input(&[Signal::Unsubscribe, Signal::Esp], &[]);
        own.own = true;
        assert_eq!(header_kind(&own), MessageKind::Personal);
    }

    #[test]
    fn content_makes_notifications_and_topics() {
        let v = SignalsCategorizer
            .categorize(&input(&[Signal::Noreply], &[KindTag::Order]))
            .unwrap();
        assert_eq!(v.kind, Some(MessageKind::Notification));
        assert_eq!(v.kind_source, CategorySource::Content);
        assert!(v.topics.contains(Topic::Purchases));
        let personal = SignalsCategorizer
            .categorize(&input(&[], &[KindTag::Code]))
            .unwrap();
        assert_eq!(
            personal.kind,
            Some(MessageKind::Personal),
            "a code in personal mail needs structure or bulk headers"
        );
    }

    #[test]
    fn attack_forged_invoice_gets_no_finance_without_alignment() {
        let v = SignalsCategorizer
            .categorize(&input(&[Signal::Noreply], &[KindTag::Invoice]))
            .unwrap();
        assert!(v.topics.contains(Topic::Finance));
        assert!(
            !combine(&[v], None, TrustLevel::Unverified, true)
                .topics
                .contains(Topic::Finance)
        );
        assert!(
            combine(&[v], None, TrustLevel::Aligned, true)
                .topics
                .contains(Topic::Finance)
        );
    }
}
