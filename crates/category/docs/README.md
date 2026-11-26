# bento-category

Contract crate. One `MessageKind` (`Personal`, `List`, `Bulk`, `Notification`) and a `TopicSet` per message, computed in stage B from stored values only.

## Public API and guarantees

- `trait Categorizer: Send + Sync { id, version, categorize(&CategoryInput) -> Option<CategoryVote> }`: deterministic, pure, never panics, never votes with `CategorySource::Override`, only known topic bits, version changes with any rule or table.
- `CategoryInput`: signals, kinds, reservation kinds, structured, forwarded, own, trust level, sender address and registrable domain. Never text.
- `Topic` (persisted bits: purchases 0, travel 1, finance 2, health 3, social 4, jobs 5, events 6, government 7; finance, health and government are sensitive), `TopicSet::gated(trust, health)`: the one gate; sensitive topics need `Aligned`, health can be turned off.
- `CategorySource` ranks `Headers < Domain < Content < Override`; `combine(votes, override, trust, health)`: per axis the strongest source wins (earlier vote on ties), an override wins its axis, then topics pass the gate whatever their source, overrides included. No kind from anywhere means `Personal`.
- `ReservationTag` / `ReservationKinds` (persisted bits), `TAXONOMY_VERSION`, `CategoryError`.

## For implementations

```rust
bento_category::testing::run_conformance(&MyCategorizer);
```

The suite runs every signal, item kind, reservation kind, trust level and flag plus hostile inputs (all unknown bits set, overlong addresses).
