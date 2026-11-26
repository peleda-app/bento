# bento-insights

Library. The runner.

## Stage A: `Runner`

- `Runner::new(Vec<Arc<dyn Extractor>>)`: the composition root picks extractors and order; recommended unsubscribe, structured, parcel, links, code (earlier ones win merges).
- `extract_fp()`: digest of `RUNNER_VERSION` and every `id=version` in order.
- `run(&MessageView) -> StageA`: each extractor isolated with `catch_unwind` (a panic makes the outcome `Partial { failed }` and drops that output), output capped at 16 and validated, then `merge`d (first of equals wins; a code equal to an order, invoice, reservation or parcel number is dropped; an action pointing at the unsubscribe URL is dropped), capped at 32 items and 16 KiB. `StageA` also stores signals, kinds (`Likely`+, not forwarded), reservation kinds, the best code confidence, whether a sensitive action is present, the `TrustEvidence`, `truncated` and `dropped`.
- `explain(&MessageView)`: every extractor's steps, isolated.
- `install_quiet_panic_hook()`: for the composition root; prints no payload.

Panic isolation holds only where panics unwind (`panic = "unwind"`, the default on native targets). On `wasm32-unknown-unknown` and any build with `panic = "abort"`, an extractor panic aborts the whole module: a wasm host must isolate at the instance level (as the content wasm worker does for `rinse-mail`) and treat a trap as a failed message. `Runner::new` calls `id()` and `version()` outside `catch_unwind`: they read no content, so a panic there is a programming error at start-up, not something a message can cause.

## Stage B: `derive`

`derive(&StageA, &DeriveContext) -> Derived` from stored values only: trust (`bento-trust`), `own` (aligned own address or Sent) and `own_unverified`, the category (categorizers in order, each isolated, `combine` with the person's override and the trust gate), the sender's person and anchor (`bento-people`), the sender's registrable domain, and `derive_fp` (derive, trust, taxonomy, grouping and suffix-list versions, trust policy, health flag, categorizer versions).

## Tests

- `tests/pipeline.rs`: the corpus end to end, forged bank invoice without `finance`, own address without alignment, people by address not name, messages that look like setting changes.
- `tests/golden.rs` and `tests/golden/stage_a.json`: the golden snapshot; an output change without a fingerprint change fails. Regenerate with `UPDATE_GOLDEN=1 mise exec -- cargo test -p bento-insights --test golden`.
- `tests/load.rs`: 100,000 synthetic messages through stage A and B in release builds (5,000 in debug), and every hostile case timed.

```sh
mise exec -- cargo test -p bento-insights
mise exec -- cargo test --release -p bento-insights --test load -- --nocapture
```
