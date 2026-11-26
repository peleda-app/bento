//! Contract of insight extractors: what a person can act on in a message (one-time codes,
//! action links, unsubscribe options, reservations, orders, invoices, parcels, passes).
//!
//! An [`Extractor`] reads one [`MessageView`] and returns [`Insight`] items. This crate holds
//! the trait, the types in its signature, the persisted bit sets ([`Signals`], [`KindTags`]),
//! the one check every consumer runs on items it did not make ([`validate_insight`]) and, behind
//! the `testing` feature, the conformance suite and the hostile corpus.

mod bits;
mod explain;
mod item;
pub mod limits;
#[cfg(feature = "testing")]
pub mod testing;
mod validate;

pub use bento_insight_view::{MessageView, Skeleton};
pub use bits::{KindTag, KindTags, Signal, Signals};
pub use explain::Explanation;
pub use item::{
    Carrier, Confidence, Insight, InsightKind, LinkAction, MailtoUnsubscribe, Provenance,
    ReservationItem, fits_identifier, truncate_display, web_destination,
};
pub use validate::{encoded_len, validate_insight, validate_items};

/// Reads insights out of one message.
///
/// Every implementation guarantees:
///
/// - **Deterministic.** Equal input gives equal output, item for item and in order. No clock,
///   randomness, locale or hash-map order reaches the output.
/// - **Pure.** No I/O, no shared mutable state, no dependence on another extractor.
/// - **Never fails, never panics.** Unreadable input gives fewer items. The runner still
///   isolates every call.
/// - **Quiet on personal mail.** A plain message one person wrote to another gives no items.
/// - **Bounded.** At most [`limits::MAX_ITEMS_PER_EXTRACTOR`] items, each passing
///   [`validate_insight`]; identifiers are never cut.
/// - **Versioned.** [`Extractor::version`] changes whenever output may change, including the
///   hash of every embedded table.
pub trait Extractor: Send + Sync {
    /// A short stable name (`code`, `unsubscribe`, ...), lowercase ASCII.
    fn id(&self) -> &'static str;

    /// The behavior version, equal for the life of the process.
    fn version(&self) -> String;

    /// The items in `view`, most relevant first.
    fn extract(&self, view: &MessageView<'_>) -> Vec<Insight>;

    /// Why [`Extractor::extract`] gives what it gives, as rule names, positions, scores, counts
    /// and skeletons only. Deterministic; never panics. The default explains nothing.
    fn explain(&self, _view: &MessageView<'_>) -> Vec<Explanation> {
        Vec::new()
    }
}

/// Why an item broke the contract. No variant carries content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InsightError {
    /// An identifier is empty, too long or has forbidden characters.
    #[error("invalid identifier")]
    Identifier,
    /// Display text is too long or has forbidden characters.
    #[error("invalid display text")]
    Display,
    /// A URL has a forbidden scheme or is too long.
    #[error("invalid url")]
    Url,
    /// A score is out of range or does not match the confidence.
    #[error("invalid score")]
    Score,
    /// A time is out of range.
    #[error("invalid time")]
    Time,
    /// A price is malformed.
    #[error("invalid price")]
    Price,
    /// Fields contradict each other.
    #[error("inconsistent item")]
    Structure,
    /// More items than allowed.
    #[error("too many items")]
    TooMany,
    /// The items are too large.
    #[error("items too large")]
    TooLarge,
}

/// A stable hex digest of embedded table text, for extractor versions.
pub fn table_digest(parts: &[&[&str]]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for list in parts {
        for s in *list {
            for b in s.bytes().chain(std::iter::once(0)) {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        }
        h ^= 0xff;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

#[cfg(test)]
mod tests;
