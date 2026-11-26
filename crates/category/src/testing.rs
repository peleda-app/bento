//! The conformance suite every [`Categorizer`] runs. Behind the `testing` feature.

use bento_insight::{KindTag, KindTags, Signal, Signals};
use bento_trust::TrustLevel;

use crate::{
    Categorizer, CategoryInput, CategorySource, ReservationKinds, ReservationTag, TopicSet,
};

/// Inputs covering every signal, kind, reservation, trust level and flag, plus hostile ones
/// (unknown bits, long addresses).
pub fn inputs() -> Vec<CategoryInput> {
    let mut out = Vec::new();
    let trusts = [
        None,
        Some(TrustLevel::Unverified),
        Some(TrustLevel::Unknown),
        Some(TrustLevel::Relayed),
        Some(TrustLevel::Aligned),
    ];
    for (i, signal) in Signal::ALL.iter().enumerate() {
        for (j, kind) in KindTag::ALL.iter().enumerate() {
            let trust = trusts[(i + j) % trusts.len()];
            out.push(CategoryInput {
                signals: Signals::from(*signal),
                kinds: KindTags::from(*kind),
                reservations: ReservationKinds::from(
                    ReservationTag::ALL[(i + j) % ReservationTag::ALL.len()],
                ),
                structured: (i + j) % 2 == 0,
                forwarded: (i + j) % 3 == 0,
                own: (i + j) % 5 == 0,
                trust,
                sender_address: Some("someone@example.com".into()),
                sender_domain: Some("example.com".into()),
            });
        }
    }
    out.push(CategoryInput::default());
    out.push(CategoryInput {
        signals: Signals::from_bits(u64::MAX),
        kinds: KindTags::from_bits(u64::MAX),
        reservations: ReservationKinds::from_bits(u64::MAX),
        structured: true,
        forwarded: true,
        own: false,
        trust: Some(TrustLevel::Unverified),
        sender_address: Some(format!("{}@example.com", "a".repeat(300))),
        sender_domain: Some("x".repeat(300)),
    });
    out
}

/// Runs the suite: stable lowercase id, stable non-empty version, deterministic votes, never
/// the `Override` source, only known topic bits.
pub fn run_conformance(categorizer: &dyn Categorizer) {
    let id = categorizer.id();
    assert!(
        !id.is_empty()
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_' || b == b'-')
    );
    assert!(!categorizer.version().is_empty());
    assert_eq!(categorizer.version(), categorizer.version());
    let known: TopicSet = crate::Topic::ALL.iter().copied().collect();
    for (i, input) in inputs().iter().enumerate() {
        let first = categorizer.categorize(input);
        assert_eq!(
            first,
            categorizer.categorize(input),
            "{id}: input {i} not deterministic"
        );
        if let Some(vote) = first {
            assert_ne!(
                vote.kind_source,
                CategorySource::Override,
                "{id}: input {i} claims override"
            );
            assert_ne!(
                vote.source,
                CategorySource::Override,
                "{id}: input {i} claims override"
            );
            assert_eq!(
                vote.topics.bits() & !known.bits(),
                0,
                "{id}: input {i} unknown topic bits"
            );
        }
    }
}
