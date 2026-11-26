# bento-classify

The classifier contract of bento: the `Classifier` trait, the vote and result types, the one function that combines votes into a primary class and secondaries (`combine`), the check every caller runs on a classifier's output (`verify_votes`), and the conformance suite every implementation runs (feature `testing`).

Contract crate: no I/O, no clock, no randomness, no global state, no third-party types in its API. Depends on `bento-extract` (for `Prepared`, `Entity`, `Confidence`), `bento-taxonomy` and `bento-input`.

## Public API

| Item | Guarantee |
| --- | --- |
| `trait Classifier: Send + Sync` | Object safe. `id() -> &'static str`, `version() -> String`, `classify(&Prepared, &[Entity]) -> Vec<ClassVote>`. |
| `ClassVote { class, score, source, reasons }` | `class: ClassId`, `score: u16` (0..=1000), `source: VoteSource`, `reasons: Vec<String>` (rule names). |
| `VoteSource` | `Structured`, `Content`, `Domain`, `Headers`, `Model`; `rank()` is 4, 3, 2, 1, 0; `name()` is stored and never changes. |
| `ClassResult { class, confidence, score, reasons }` | One class of the combined result; `ClassResult::unknown()` is `unknown`, `Possible`, 0, no reasons. |
| `Gates { aligned, impersonation }` | What the host established about the sender. `Default` is the safe one (not aligned, no impersonation). `Gates::for_input(&MessageInput, impersonation)` sets `aligned` from `Trust::Aligned`. |
| `combine(&Taxonomy, &[ClassVote], Gates) -> Combined` | `Combined { primary, secondary }`: exactly one primary (`unknown` when nothing qualifies), at most 3 secondaries, never the primary again, never `unknown`. Deterministic, never panics, `O(n log n)`. |
| `verify_votes(&[ClassVote]) -> Result<(), ClassifyError>` | At most 64 votes, no vote for `unknown`, scores at most 1000, at most 16 reasons per vote, each matching `[a-z0-9_:.]{1,48}`. Pure, linear. |
| `is_reason(&str)` | The reason format above. |
| `ClassifyError` | `Unavailable`, `Data(rule)` for table loading, `Vote(rule)` from `verify_votes`. `Display` names the rule only. |
| Constants | `MAX_SCORE` 1000, `MAX_VOTES` 64, `MAX_REASONS` 16, `MAX_REASON_BYTES` 48, `POSSIBLE` 300, `LIKELY` 600, `CERTAIN` 900, `MAX_SECONDARY` 3, `SUPPORT_CAP` 150, `MODEL_CAP` 100, `MODEL_FLOOR` 300, and the gate reason names. |

`Prepared`, `Entity`, `Confidence` (from `bento-extract`) and `ClassId` (from `bento-taxonomy`) are re-exported.

## What an implementation must do

- `id` is a stable lowercase name of at most 32 bytes (`a-z`, `0-9`, `_`, `-`); `version` changes whenever output may change, including the hash of every embedded table.
- `classify` is deterministic and pure, never panics, does no I/O and reads no clock; it returns at most 64 votes that pass `verify_votes`.
- Every vote names a class the embedded taxonomy knows, never `unknown`.
- Reasons are rule names from the classifier's fixed set. Never a subject, address, host, URL, code, amount or any other text of the message.
- A vote that rests on forwarded content (blocks, links or structured items below a forward marker, or the subject of a message with forwarded content) scores below `LIKELY` (600), so forwarded text never counts as the message's own claim (TAXONOMY gate 3). `classify-rules` keeps such votes in a separate view, at most one per class, capped at 500 (QUESTIONS 36); a forwarded receipt is `person.direct` with a `Possible` secondary `commerce.receipt` at most. The conformance suite does not check this rule; each implementation tests it.
- Only a model classifier uses `VoteSource::Model`, and it uses nothing else.
- It does not apply the gates itself: `combine` does, from `Gates`, so one place implements them.

## Combination rules

`combine` implements TAXONOMY "How a class is decided", ARCHITECTURE "bento-classify" and SECURITY "K7":

1. **Which class.** A vote counts for the class its id resolves to through the successor chain. Votes for ids the taxonomy does not know, for `unknown`, or for a retired class without a successor are ignored. Scores above 1000 count as 1000.
2. **Base and support.** Per class, the best non-model vote sets the base. Every other non-model vote for the class adds a quarter of its score, at most 150 each. The sum is capped at 1000.
3. **Model bounds.** Model votes add a tenth of the best model score for the class (at most +100), and only when the class already has a non-model vote of at least 300 and is neither sensitive nor in the `account` family. A model vote never introduces a class, never touches a sensitive or `account.*` class, and never makes a class `Certain`.
4. **Confidence.** Classes below 300 are dropped. `Certain` needs a combined score of at least 900, a `Structured` vote of at least 900 for that class, and an aligned sender (TAXONOMY: structured facts are `Certain` only for aligned senders). `Likely` at 600, else `Possible`.
5. **Gates.** Each caps the class at `Possible` and appends its reason whenever it applies; none changes the score or the ranking:
   - a sensitive class (`Taxonomy::is_sensitive`) without `gates.aligned`: `unaligned_sensitive`;
   - an `account.*` class with `gates.impersonation`: `impersonation`;
   - a sensitive class that only `Domain` or `Headers` votes support: `domain_only` (TAXONOMY rule 6: domain facts never decide a sensitive class alone).
6. **Ranking.** By score, then by the taxonomy's family order (account > delivery > travel > commerce > finance > events > government > health > jobs > education > social > community > service > system > person > marketing > unknown), then by code. The first class is the primary; the next three, if any, are the secondaries. Nothing at or above 300 gives `unknown` with `Possible` and score 0.
7. **Reasons.** The reasons of the votes that counted (model votes only where they added), in vote order, malformed ones dropped, without repeats, followed by the gate reasons. At most 16; gate reasons are always kept.

Classes, scores and confidences do not depend on vote order; only the order of reasons does.

## Conformance suite

Every implementation runs it from its tests:

```toml
[dev-dependencies]
bento-classify = { workspace = true, features = ["testing"] }
```

```rust
bento_classify::testing::conformance(&MyClassifier::new(), &[
    (bento_extract::testing::aligned("example.com", "Your sign-in code", "..."), Some("account.otp")),
    (bento_extract::testing::message("Lunch?", "..."), None), // None expects `unknown`
]);
```

Each case is an input and the primary class id expected after `combine` with `Gates { aligned: true, impersonation: false }`; `None` expects `unknown`. The classifier gets no entities (paths that need entities belong in the implementation's own tests). The suite checks: the id and version rules; for every case, the personal mail set and the hostile corpus of `bento-extract`, that inputs verify, `classify` is deterministic, stays within 64 votes, passes `verify_votes`, names only classes of the embedded taxonomy and carries no message content in reasons; the expected primaries; that personal mail gives no sensitive and no `account.*` class under any gates; that an obedient model voting every class at full score moves no gate (no new class, sensitive and `account.*` results unchanged, others gain at most 100 and never become `Certain`); and that `combine` keeps its bounds on the hostile corpus under all four gate combinations. Failures name the check and the case index, never content.

## Tests

`cargo test -p bento-classify` runs the unit tests of every combination rule (thresholds, `Certain`, support bonus, cap, ties by family and code, secondaries, model floor, cap, reordering and exclusion from gated classes, each gate and its reason, gates leaving scores and ranking alone, unknown and retired ids, reason merging, caps and forged gate reasons), `verify_votes` rules, serde round trips, proptests for determinism, bounds, vote-order independence and the obedient model, and `tests/conformance.rs`: the suite against a quiet and a keyword classifier, plus fakes that must fail it (wrong primary, expectation outside the taxonomy, nondeterminism, unknown class, content in reasons, too many votes, a sensitive class on personal mail, a bad id). The crate dev-depends on itself with `testing` so the suite runs without extra flags.

## Limits

64 votes per classifier, 16 reasons of at most 48 bytes, 3 secondaries, scores 0..=1000.

## Provenance

New for bento. The idea of ranked vote sources and a trust gate comes from Holtmail's `category` crate (`CategorySource::rank`, `TopicSet::gated`, `docs/INSIGHTS.md` §4.2), the maintainer's own earlier project under MIT OR Apache-2.0; the rules here are bento's own.
