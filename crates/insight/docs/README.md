# bento-insight

Contract crate. What a person can act on in a message: one-time codes, action links, unsubscribe options, reservations, orders, invoices, parcels and passes, read by `Extractor`s from a `bento_insight_view::MessageView`.

## Public API and guarantees

- `trait Extractor: Send + Sync { id, version, extract(&MessageView) -> Vec<Insight>, explain(&MessageView) -> Vec<Explanation> }`. Every implementation is deterministic, pure, never fails or panics, quiet on personal mail, returns at most `limits::MAX_ITEMS_PER_EXTRACTOR` (16) items that pass `validate_insight`, never cuts identifiers, and changes `version` whenever output may change (embedded tables included, see `table_digest`).
- `Insight { kind, provenance, confidence, score, forwarded }` with `InsightKind::{Code, Action, Unsubscribe, Reservation, Order, Invoice, Parcel, Pass}`, `Provenance::{Structured, Header, Text, Link}`, `Confidence::{Possible, Likely, Certain}` (`Certain` always scores 1000). `InsightKind::Unsubscribe` carries `one_click_signed` and `signed_by` (the registrable domain whose signatures cover the list fields); `InsightKind::one_click_unlocked(aligned_domain)` is the check a host runs before proposing one-click. Times, prices, reservation, order, payment and pass enums are `rinse_mail::facts` types; money only ever comes from structured data.
- `validate_insight(&Insight)` and `validate_items(&[Insight])`: the one check every consumer runs on items it did not make (the runner on every extractor's output, a device on hints from the node). Rules: score range and certainty, identifiers (1 to 64 characters, no white space, control, bidi or invisible characters), codes (4 to 12 ASCII letters, digits or `-`, at least one digit), uppercase parcel numbers, one-line display text of at most 512 characters, `https`/`http` URLs of at most 2 KiB, mailto addresses that cannot add header fields, valid times and decimal prices; at most 32 items and 16 KiB of postcard per message.
- `Signals` / `Signal` (13 persisted bits; header signals map by name through `Signal::from_header`, an exhaustive match, so a new `HeaderSignal` fails the build and takes the next free position; then `forward_marker`, `structured`), `KindTags` / `KindTag` (8 persisted bits). Positions are append-only; unknown bits survive a round trip. `bit_set!` defines such sets for the whole workspace.
- `Explanation`: a fixed rule name, position, score, count and `Skeleton` only; never message content.
- `InsightError`: contentless variants.

## For implementations

Run the suite in your tests:

```rust
bento_insight::testing::run_conformance(&MyExtractor::new());
```

`testing` feature: `run_conformance` / `run_conformance_on` and the corpus (`ordinary`, `personal`, `hostile`, `oversized`, `CANARIES`). The suite checks determinism, the item cap, `validate_insight` on every item, silence on personal mail, deterministic `explain` without canary values, and a stable id and version. Hostile cases cover promo codes, codes in quotes, footers and forwards, placeholders in the body, duplicated `List-Unsubscribe` fields, `l=` signatures, lookalike and IP-host links, keyword floods, pathological digit runs, fake tracking numbers, 600 action links, oversized structured fields, codes in URLs, money and years, and multiple `From` fields; oversized cases sit at and above every view cap.

```sh
mise exec -- cargo test -p bento-insight --all-features
```
