# bento-extract

The extractor contract of bento: the `Extractor` trait, the `Entity` types in its signature, the `Prepared` input every extractor reads, `verify_entities` (the one check a caller runs on every result, local or received from another node), and the conformance suite behind the `testing` feature. No I/O, no third-party types in the API; it depends on `bento-input`, `bento-text`, `bento-lexicon`, `serde` and `thiserror`.

Implementations are separate crates named `extract-<kind>` (`extract-code`, `extract-links`, `extract-parcel`, `extract-unsubscribe`, `extract-refs`, ...). They depend on this contract and on libraries, never on each other.

## Public API

### `Extractor`

```rust
pub trait Extractor: Send + Sync {
    fn id(&self) -> &'static str;
    fn version(&self) -> String;
    fn extract(&self, input: &Prepared<'_>) -> Vec<Entity>;
    fn explain(&self, input: &Prepared<'_>) -> Vec<Explanation> { Vec::new() }
}
```

Object-safe, used as `dyn Extractor`. Guarantees every implementation keeps:

- `id` is a stable, non-empty lowercase ASCII name (letters, digits, `_`, `-`);
- `version` changes whenever output may change: an algorithm number plus the hash of every embedded table, including `Lexicon::version()` when it reads lexicon hits;
- `extract` is deterministic for equal input and lexicon, does no I/O, reads no clock, never panics, returns at most `MAX_EXTRACTOR_ENTITIES` (16) entities that pass `verify_entities`, never sets `Entity::grade`, sets `Entity::extractor` to its own id, and returns nothing for plain personal mail other than dates and amounts;
- `explain` describes the same run with rule names, positions, scores, table phrases and skeletons only, never a value, host, address or text of the message.

### `Prepared<'a>`

What every extractor reads: the verified input plus what is computed once per message.

| Item | Guarantees |
| --- | --- |
| `Prepared::new(&MessageInput, &Lexicon)` | For an input that passed `bento_input::verify`. Linear in the input size. The body is folded as one text: blocks in order joined by a `\n` separator that has no source, so phrase hits and token windows never cross blocks. |
| `input`, `lexicon` | The verified input and the lexicon the hits come from. |
| `subject`, `subject_hits` | The folded subject (`bento_text::Folded`, source offsets are subject characters) and its lexicon hits. |
| `body`, `body_hits` | The folded body (source offsets count characters over all blocks) and its lexicon hits. |
| `block_at(at)`, `block_of(at)` | The block index (or block) holding folded body position `at`; `None` for a separator or past the end. |
| `block_range(i)` | The folded range `[start, end)` of block `i` in the body. |
| `body_location(a, b)` | The `Location::Block` of folded body range `[a, b)` with character offsets inside the block; `None` when the range is empty or spans blocks. |
| `subject_location(a, b)` | The `Location::Subject` of a folded subject range. |
| `language_counts()`, `primary_language()` | Lexicon hits per language over subject and body (`Any` excluded); the language with most hits, ties to the earlier language in `Lang::ALL`, `None` without hits. |

### Entities

| Type | Meaning |
| --- | --- |
| `Entity` | `value`, `confidence`, `score` (0 to 1000), `grade` (codes and security links only, set by the runner, never by an extractor), `provenance`, `location`, `evidence` (rule names from the extractor's fixed set), `extractor` (its id). `kind()`, `is_security()` (a one-time code, or a link whose action `is_security`). |
| `EntityValue` | `OneTimeCode { code, purpose, origin, expires_in_secs }`, `Link { action, link, destination }`, `Unsubscribe { targets, one_click, footer_link }`, `Tracking { carrier, number, track_url }`, `OrderRef { number }`, `BookingRef { reference, scheme }`, `TicketNumber { number }`, `InvoiceRef { number }`, `Amount { minor, currency, role }`, `DateTime { value, zone, role }`. `identifier()` gives the code, number or reference that must appear at the location. |
| `EntityKind` | The variant without data, ordered. |
| `CodePurpose` | `SignIn`, `Verify`, `Transaction` (never on a lock screen), `Reset`, `Unknown`. |
| `LinkAction` | `VerifyEmail`, `Confirm`, `Activate`, `MagicSignIn`, `PasswordReset`, `ApproveSignIn`, `DenySignIn`, `SignIn`, `Pay` (all `is_security`), `ViewOrder`, `Track`, `CheckIn`, `ManageBooking`, `WalletSave`; `name()` is stable. |
| `Destination` | What is known about where a link leads without following it: `host` (must repeat the link's host), `unwrapped_host` (real target of a known wrapper), `opaque_tracker`, `text_host`, `warnings` (must repeat the link's warnings); `effective_host()`. |
| `BookingScheme`, `AmountRole`, `DateRole`, `LocalDateTime` | Kinds of bookings, amounts and dates; a local date with an optional time as written. |
| `Confidence` | `Possible` < `Likely` < `Certain`. |
| `SecurityGrade` | `Suspicious` < `Plausible` < `Verified`. |
| `Provenance` | `MachineHeader`, `OriginBound`, `Structured`, `Header`, `Text`, `Subject`, `Link`. |
| `Location` | `Subject { start, end }`, `Block { block, start, end }` (characters of the original text), `Link { link }`, `MachineCode { index }`, `ListHeader`, `Structured { index }`. Never text. |
| `Explanation` | `rule`, `at`, `score`, `skeleton` (`dddddd`), `keyword` (the lexicon phrase as written in its table, which is its folded form); `Explanation::rule(name)`. |
| `ExtractError` | Table loading only: `Unavailable`, `Data(&'static str)` naming the rule. `extract` never fails. |

### `verify_entities(&MessageInput, &[Entity]) -> Result<(), EntityError>`

Passing means: at most `MAX_MESSAGE_ENTITIES` (32) entities; scores at most 1000; extractor and evidence names are short lowercase ASCII (`a-z 0-9 _ - : .`), at most `MAX_EVIDENCE` (16) evidence names; every location points into the input; every identifier is 1 to 64 characters and equals the folded text at its location with spaces and hyphens removed, or the machine-readable or structured field it points at (never a link or list-header location); codes are ASCII letters and digits with a valid origin domain; a link entity sits at `Location::Link` of the same link, the link has a target, and the destination repeats its host and warnings; unsubscribe targets are the input's own, and a footer fallback link has a target; carriers are names and tracking URLs are `https` printable ASCII; currencies are three uppercase letters; dates and times are in range and zones short ASCII. Grades are not checked here: the runner recomputes them. Pure, linear, never panics. `EntityError` names the rule only.

Not checked: amounts and dates against the text, `Destination::unwrapped_host` and `text_host` (neither format nor content), the location of an `Unsubscribe`, and the per-extractor cap (the suite checks that one).

## What an implementation must do

1. Read only `Prepared`: the verified input, the folded text and the lexicon hits. No I/O, clock, randomness, environment or global mutable state; embedded tables parsed once (`OnceLock`) are fine.
2. Report values from the original text at their exact location (`body_location`, `subject_location`), so `verify_entities` finds them; drop a value that touches a cap or crosses a block.
3. Never set `grade`; give `confidence`, `score`, `evidence` and `provenance` honestly; set `extractor` to `id()`.
4. Stay quiet on personal mail (dates and amounts only) and on everything below a forward marker, in the footer (unsubscribe excepted), in quotes or only inside a URL (EXTRACTION "Common defenses").
5. Bound work by input caps, never by time; linear-time matching only.
6. Keep `explain` free of content: rule names, positions, scores, skeletons (`bento_text::skeleton`) and table phrases (`Lexicon::phrase`).
7. Put the hash of every embedded table and `Lexicon::version()` into `version()`.
8. Run the conformance suite with its own cases.

## Running the suite

In the implementation's `Cargo.toml`:

```toml
[dev-dependencies]
bento-extract = { workspace = true, features = ["testing"] }
```

In `tests/conformance.rs`:

```rust
use bento_extract::testing::{aligned, conformance, Case};

#[test]
fn conforms() {
    let cases = vec![Case {
        name: "otp-plain-en",
        input: aligned("example.com", "Your code", "Your verification code is 482913"),
        expected: vec![/* the EntityValues, in order */],
    }];
    conformance(&MyExtractor::new(), &cases);
}
```

`conformance(&dyn Extractor, &[Case])` checks:

- `id` is a stable lowercase name, `version` is non-empty and equal across calls;
- every case input verifies; `extract` gives equal output twice, at most 16 entities, no grade, its own id on every entity, entities that pass `verify_entities`, and exactly the expected values in order;
- every message of `personal_mail()` (English and Russian) gives nothing but dates and amounts;
- every message of `hostile_corpus()` verifies and runs under the same checks, and `explain` on it never contains `CANARY` or the planted code `482913`.

Helpers: `aligned(domain, subject, body)` builds a fresh, clean message from `no-reply@<domain>` aligned with `domain`, one block per line of `body` (a line without spaces is `alone`); `message(subject, body)` the same without sender facts; `personal_mail()`; `hostile_corpus()` (one token at the text cap, digits at the cap, keywords and codes repeated to the cap, CJK with full-width digits at the cap, 2,048 blocks, 500 links with 4 KiB URLs, canary values, one code written with a Cyrillic letter, with full-width, with mathematical and with Arabic-Indic digits, a list of four codes, empty and whitespace-only bodies, the default input); `CANARY` (`CANARY7Q3Z`).

Run the contract's own tests with `mise exec -- cargo test -p bento-extract --features testing -j 4`; an implementation runs its suite with `mise exec -- cargo test -p bento-extract-<kind> -j 4`.

## Tests of this crate

- `src/verify.rs`: values accepted at their location (block and subject, through full-width digits and separators), refused when not in the input, at a bad location or at a location without text; link entities must repeat their link's host; bad evidence names are refused.
- `tests/suite.rs` (feature `testing`): every hostile input verifies, a quiet extractor passes the suite, `Prepared` maps folded positions back to blocks and refuses ranges across blocks.

## Provenance

Written for bento after Holtmail's `insight` contract and its conformance suite (`holtmail_insight::testing::conformance`, Holtmail `docs/INSIGHTS.md` §15), adapted to bento's entities, `Prepared` input and security grades.
