# Architecture

bento understands an email message in three layers, each a set of crates in this one workspace. Each crate's `docs/README.md` holds its full API and guarantees; where a sketch below differs from what shipped, the crate docs and [DECISIONS.md](DECISIONS.md) are authoritative.

```
rinse-mail (sandboxed worker, open repository rinse) ──► Rendered + MessageFacts
                                                │ verify_rendered, verify_facts (host side)
                                                ▼
1. input boundary      bento-insight-view (MessageView) ──► adapter ──► bento-input::MessageInput (verify)
                                                │
2. understanding       bento-run Analyzer: extractors (bento-extract-*) and the rules classifier
                       (bento-classify-rules) ──► Analysis: classes, entities, security grades
                                                │
3. insight             bento-trust, bento-insights (stage A and B), bento-category, bento-people,
                       bento-notify, bento-summary (+ bento-model-remote) ──► Decision, Summary
```

- **Input boundary.** Layer 2 reads only `bento-input::MessageInput`, its own small checked value type, and depends on nothing in Peleda: no `rinse-mail`, no insight crate. The insight layer reads `rinse-mail`'s `Rendered` and `MessageFacts` through `bento-insight-view` and is the only part of this repository that depends on `rinse`.
- **Classification and extraction** (part 1 below) say what a message is and what is in it, deterministically and with security grades.
- **Insight** (part 2 below) decides what that means for the person: trust, notifications, categories, people, summaries.

Today the insight layer still runs its own extractors (`insight-code`, `insight-links`, `insight-parcel`, `insight-structured`, `insight-unsubscribe`) and categorizer (`category-signals`), which layer 2 is designed to replace. They are kept as they are until the follow-up in [PLAN.md](PLAN.md) "Replacing insight's extractors" connects the two layers through an adapter (part 1, "Boundary with the insight layer").

## Part 1: classification and extraction

Layer 2: what it reads, what it returns, the contracts between its parts and which crates exist. The built parts are described from the code. Planned parts are marked as planned.

### Data flow

```
raw bytes ──► rinse-mail worker (rinse sandbox walls) ──► Rendered + MessageFacts
                                                          │ verify_rendered, verify_facts (host)
Pellet verdict ──► bento-insight trust ──► TrustState ───┤
                                                          ▼
                         bento-insight adapter (insight-bento): build MessageInput
                                                          │
                                                          ▼
   ┌──────────────────── bento run: Analyzer::analyze ────────────────────┐
   │ verify:   bento_input::verify (a Refused analysis on failure)  │
   │ prepare:  fold subject and body, lexicon hits, language counts        │
   │ extract:  structured, code, links, parcel, unsubscribe, refs,         │
   │           money, dates; each call checked ──► entities                │
   │ merge:    duplicates once, one code, order, cap of 32                 │
   │ classify: rules ──► combine under the trust gates                     │
   │ brands:   impersonation caps (with a host-supplied brands table)      │
   │ relabel:  a sign-in link in magic-link mail becomes magic sign-in     │
   │ grade:    security grades for codes and security links                │
   │ after:    one security link per link (lowest grade), structured wins  │
   │ rules:    promo rule, person rule ──► Analysis                        │
   └────────────────────────────────────────────────────────────────────────┘
                                                          │
                     bento-insight: map classes to kind and topics, store items,
                     notify policy, lock-screen rules, summaries, people
```

bento runs once per message and per `Analyzer::version` (below). Everything after it in `bento-insight` is recomputed from stored values. The runner's own output always passes `Analyzer::verify`; a consumer runs that check on an analysis it did not compute itself ("Checking an analysis").

### The input: `bento-input`

bento does not depend on `rinse-mail`. Its input is its own value type, `MessageInput`, filled by `bento-insight`'s adapter: the subject, the visible body as blocks with layout flags (`role`, `emphasis`, `alone`, `below_forward`, `in_footer`), the links with their flags and the content pipeline's warnings (`text_is_alt` for image-only anchors, `from_plain_text` for URLs found in text), header signals, list facts, the sender as it claims to be, `SenderAuth` (trust, trusted DKIM domains, spam bucket), typed structured facts, machine-readable code fields, the pipeline's hidden-content findings, attachment counts, a locale hint and `fresh`. Every string is already safe display text; `verify` checks the caps and character rules again, so a bug in the adapter cannot widen what bento reads. The input README lists every field, cap and rule: [crates/input/docs/README.md](../crates/input/docs/README.md).

`verify` does not check that `Sender::registrable_domain` belongs to the sender's domain or that `Trust::Aligned` matches the sender: both are the adapter's computation, and the link destination rule trusts the registrable domain (EXTRACTION "Security grades"). Facts new for `rinse-mail` (QUESTIONS 3) include per-block `emphasis` and `alone` and the parsed `One-Time-Code` / `OTP-Token` header values with their DKIM coverage.

### The output: `Analysis`

From `crates/run/src/analysis.rs`, with the types it uses from the contracts:

```rust
pub struct Analysis {
    pub taxonomy: String,                // taxonomy version (`1.0`)
    pub analyzer: String,                // the Analyzer::version that produced it
    pub primary: ClassResult,            // exactly one; `unknown`, Possible, score 0 when nothing qualified or the input was refused
    pub secondary: Vec<ClassResult>,     // ≤ 3, best first, never the primary, never `unknown`
    pub entities: Vec<Entity>,           // ≤ 32, ordered by kind, score, location; at most one one-time code
    pub language: Option<String>,        // code of the language with most lexicon hits; None without hits or when refused
    pub outcome: Outcome,
}
pub enum Outcome {                       // serialized with the tag `status`
    Complete,
    Partial { failed: Vec<String> },     // `<id>:<rule>` (`code:panic`, `links:verify`, `rules:votes`, `run:code_conflict`), 1 to 49
    Refused { rule: String },            // the input failed verify: `<field>:<rule>`, nothing ran
}
pub struct ClassResult { pub class: ClassId, pub confidence: Confidence, pub score: u16, pub reasons: Vec<String> } // score ≤ 1000, ≤ 16 rule names
pub enum Confidence { Possible, Likely, Certain }               // ordered Possible < Likely < Certain
pub struct Entity {
    pub value: EntityValue,              // typed, see EXTRACTION "Entities"
    pub confidence: Confidence,
    pub score: u16,                      // 0 to 1000
    pub grade: Option<SecurityGrade>,    // set by the runner, only on one-time codes and security links
    pub provenance: Provenance,          // MachineHeader | OriginBound | Structured | Header | Text | Subject | Link
    pub location: Location,              // Subject, Block, Link, MachineCode, ListHeader or Structured; offsets, never text
    pub evidence: Vec<String>,           // rule names, ≤ 16
    pub extractor: String,               // the id of the extractor that found it
}
pub enum SecurityGrade { Suspicious, Plausible, Verified }
```

Entities are ordered by kind (codes, security links, other links, unsubscribe, tracking, order, booking, ticket and invoice references, amounts, dates), then score descending, then location, so the cap of 32 never drops a code or security link for a lower kind. An analysis serializes in declaration order with no maps, so `analysis_fp(&Analysis)` (16 hex characters of BLAKE3 over its JSON) fingerprints one output across runs, builds and machines.

Planned, not in the type:

- **`impersonation`.** There is no typed impersonation field. With a brands table, impersonation shows as the `impersonation` reason on capped classes, `Suspicious` grades, and an `impersonation` step in `Analyzer::explain`. A typed field naming the claimed brand would be added in `run`.
- **`sender_facts`.** What the domain tables say about the sender domain. It needs the `domains` crate, which does not exist yet; it would join `Prepared` and the output then.

The runner, its steps and its limits: [crates/run/docs/README.md](../crates/run/docs/README.md).

### Checking an analysis

Four checks exist, from the cheapest to the strongest:

| Check | Tables | Use |
| --- | --- | --- |
| `verify_analysis(input, analysis, taxonomy)` | the embedded lexicon, the empty brands table | a quick check of an analysis made without a brands table |
| `verify_analysis_with(input, analysis, taxonomy, lexicon)` | a given lexicon, the empty brands table | the same for an analyzer built with another lexicon |
| `verify_analysis_with_brands(input, analysis, taxonomy, lexicon, brands)` | a given lexicon and brands table | the full pure check, with the tables the analysis was made with |
| `Analyzer::verify(input, analysis)` | the analyzer's own lexicon, taxonomy, brands table, extractors and classifiers | **the check for an analysis received from another node** (SECURITY K11) |

The pure checks (`verify_analysis*`) are cheap structural checks for a caller without an analyzer. They accept an analysis only when: the input verifies (so a `Refused` outcome never passes); outcome and version strings are well formed; the entities pass `verify_entities` (every value at its location); classes are known, unique and within the caps; no sensitive class is above `Possible` and nothing is `Certain` unless the sender is aligned, no sensitive class is above `Possible` when the brands table finds the sender itself posing as a brand, and no `account.*` class is above `Possible` when it finds any impersonation (a brand named in the subject, a heading, a link text or structured data included, the `combine` gate); there is at most one code, its provenance agrees with its location and a code in text is the text as written (`provenance`, `code_text`); link destination hosts are domains (`destination`); no non-certain code sits in `marketing.*` or `person.*` mail and no non-certain reference in `person.*` mail; the language is the one the lexicon finds; and every grade equals the grade recomputed from the input, the entity, the analysis's amounts, the classes and the brands table. An analysis made with a brands table that flagged the message fails a check without that table (`grade`).

What the pure checks cannot catch is what only an extractor or classifier knows: an entity's confidence, score or evidence (`lookalike_present` dropped, `purpose_transaction_near` added), an amount added beside a transaction code (an amount's value is not checked against the text), a code's purpose (a `Transaction` code relabelled `SignIn`), `opaque_tracker`, `text_host`, `unwrapped_host`, an unsubscribe entity's `one_click` flag and `footer_link`, an action link's action, a value a merge rule drops, and classes no gate caps. Most such lies raise a grade only where every condition the input decides already holds. An invented `unwrapped_host` is worse: it moves the destination condition itself, so a reset link to `evil.example` could pass as `Verified`.

`Analyzer::verify` closes them all. It runs `verify_analysis_with_brands` first; then, when the analysis's `analyzer` field is not its own `Analyzer::version`, it refuses with `Analysis("version")`, which tells the host that another composition or table set made it and that it should analyze the input itself; otherwise it analyzes the input again and accepts only an analysis equal to its own in every field (`entities_differ`, `classes_differ`, `analysis_differs` otherwise). A serde round trip changes nothing. Nothing remains the peer's word, and the check costs one analysis on top of the pure checks, so a device that receives a peer's analysis either re-analyzes the input or calls `Analyzer::verify` (QUESTIONS 44).

### Contracts

#### `bento-extract`

The contract crate `bento-extract`.

```rust
pub trait Extractor: Send + Sync {
    fn id(&self) -> &'static str;
    fn version(&self) -> String;                       // algorithm number + hash of every embedded table (+ lexicon version)
    fn extract(&self, input: &Prepared<'_>) -> Vec<Entity>;
    fn explain(&self, input: &Prepared<'_>) -> Vec<Explanation> { Vec::new() }
}
```

`Prepared` is the verified input plus what the runner computes once: `input`, `lexicon`, the folded `subject` and `body` (blocks joined by a separator with no source, so hits never cross blocks) with a map back to source characters, `subject_hits` and `body_hits`, and methods for block positions (`block_at`, `block_of`, `block_range`), locations (`body_location`, `subject_location`) and the language counts (`language_counts`, `primary_language`). Sender facts from the domain tables are planned to join it with the `domains` crate.

Guarantees every implementation keeps: deterministic, pure, never panics, at most 16 entities, every entity passes `verify_entities` (each value is in the input at its location), `extractor` set to its own id, no grade set, no value cut at a cap or across blocks, quiet on personal mail (the conformance suite allows nothing but dates and amounts there), and `explain` carries only rule names, positions, scores, table phrases and skeletons. Grades are not set by extractors: the runner's grade step sets them from the entity, the input, the classes and the brands table, so one place implements EXTRACTION "Security grades". The contract: [crates/extract/docs/README.md](../crates/extract/docs/README.md).

#### `bento-classify`

The contract crate `bento-classify`.

```rust
pub trait Classifier: Send + Sync {
    fn id(&self) -> &'static str;
    fn version(&self) -> String;
    fn classify(&self, input: &Prepared<'_>, entities: &[Entity]) -> Vec<ClassVote>;
}
pub struct ClassVote { pub class: ClassId, pub score: u16, pub source: VoteSource, pub reasons: Vec<String> }
pub enum VoteSource { Structured, Content, Domain, Headers, Model }
```

A classifier returns at most 64 votes that pass `verify_votes` (no `unknown`, scores ≤ 1000, at most 16 reasons of the form `[a-z0-9_:.]{1,48}`) and never applies a gate itself. `combine(taxonomy, votes, gates)` turns all votes into the primary class and up to three secondaries:

1. A vote counts for the class its id resolves to through successors; unknown ids, `unknown` and retired classes without a successor are ignored.
2. Per class, the best non-model vote is the base; every other non-model vote adds a quarter of its score, at most 150 each; the sum is capped at 1000.
3. Model votes add a tenth of the best model score, at most 100, only to a class whose best non-model vote is at least 300 and that is neither sensitive nor `account.*`. A model vote never introduces a class (SECURITY K7).
4. Below 300 a class is dropped; from 600 it is `Likely`; `Certain` needs a score of at least 900, a `Structured` vote of at least 900 for that class and an aligned sender.
5. Gates cap a class at `Possible` and add their reason, never changing score or ranking: a sensitive class without an aligned sender (`unaligned_sensitive`), an `account.*` class when the brands table found impersonation (`impersonation`), a sensitive class that only `Domain` or `Headers` votes support (`domain_only`).
6. Classes are ranked by score, then the taxonomy's family order, then code.

`VoteSource::rank` (structured 4 down to model 0) is a stored precedence; `combine` reads the source only for `Certain` (structured), the `domain_only` gate (domain and headers) and the model bounds. Sensitive classes are the ones the taxonomy marks: the `account` sign-in and security classes (`otp`, `verify_email`, `magic_link`, `password_reset`, `signin_alert`, `security_change`), `finance.statement`, `transaction`, `bill`, `investment` and `tax`, `government.notice` and `health.appointment`. `bento-insight`'s `TopicSet::gated` applies the same alignment rule on its side.

After `combine`, the runner adds one cap of its own: when the sender itself poses as a brand (a display name claim, or a lookalike sender or reply-to domain), every sensitive class, not only `account.*`, is capped at `Possible` with the `impersonation` reason (SECURITY K1). The contract: [crates/classify/docs/README.md](../crates/classify/docs/README.md).

The contract says a vote that rests on forwarded content scores below `Likely` (TAXONOMY gate 3); `classify-rules` keeps such votes in a separate view, at most one vote per class, capped at 500 and marked `forwarded` ([crates/classify-rules/docs/README.md](../crates/classify-rules/docs/README.md)).

#### Errors

`ExtractError` and `ClassifyError` are for table loading (`Unavailable`, `Data(&'static str)`); `ClassifyError::Vote(rule)` comes from `verify_votes`, `EntityError(rule)` from `verify_entities`. `RunError` covers construction (`TooManyExtractors`, `TooManyClassifiers`, `DuplicateId`, `BadId`, `BadVersion`, `Taxonomy`), the embedded lexicon (`Lexicon`) and the checks (`Input`, `Entities`, `Analysis(rule)`); `BrandsError` covers the brands table (`TooLarge`, `Rule`); the facade's `BentoError` names the component and the rule. Every `Display` names rules only, never content. `extract` and `classify` never fail; a broken component loses its output and is named in `Outcome::Partial`.

#### Panic isolation

The runner calls every extractor and classifier under `catch_unwind`; a panic drops that call's output and records `<id>:panic`. Two limits:

- The runner installs no panic hook (that would be global state). The host must install one that prints no payload, or a panic message could carry content.
- On targets built with `panic = "abort"`, such as `wasm32-unknown-unknown` by default, `catch_unwind` isolates nothing: a panic aborts, and isolation there rests on each component's own no-panic guarantee.

### Crates

| Crate (package) | Kind | Status | Job |
| --- | --- | --- | --- |
| `input` (`bento-input`) | library | built | `MessageInput` and its parts (calendar `Invitation` and `ReservationFact` facts since 2026-11-28), `verify`, caps |
| `events` (`bento-events`) | library | built | event proposals from invitations, reservations and plain-text invites behind an all-or-nothing trust gate; zones kept as written; CALENDARS-CONTACTS |
| `text` (`bento-text`) | library | built | per-character folding (NFKC, lowercase) with a map back to the source, tokens, the plain-text check, shape skeletons for explain |
| `lexicon` (`bento-lexicon`) | library | built | concept phrase tables per language (`Values`, `Links`, `Classes` groups), one Aho-Corasick scan, hits per language; the `Markers` group (forward marker lines, reply and forward subject prefixes) with its whole-line and subject-prefix helpers, never scanned; en and ru full, others draft |
| `taxonomy` (`bento-taxonomy`) | library | built | class registry from `data/taxonomy.toml`: ids, numeric codes, families, sensitivity, successors, version and fingerprint, the `bento-insight` mapping |
| `domains` (`bento-domains`) | library | planned (phase 5) | the signed table format, manifest, ed25519 check, lookup by host then registrable domain, sender facts, the mailbox-provider list |
| `brands` (`bento-brands`) | library | built: unsigned table only | the `bento-brands/1` text table (brand id, names, domains) a host loads, the impersonation check and the lookalike rules; embeds no brands. The signed table and its builder do not exist yet |
| `extract` (`bento-extract`) | contract | built | `Extractor`, `Entity` and its types, `Prepared`, `verify_entities`, conformance suite, hostile corpus |
| `extract-unsubscribe` | impl | built | RFC 2369 targets and RFC 8058 one-click eligibility from `ListInfo`; a footer unsubscribe link as a fallback |
| `extract-structured` | impl | built | entities from `StructuredHint` (orders, invoices, parcels, reservations, actions), `Certain` only for an aligned sender |
| `extract-code` | impl | built | at most one one-time code: machine-readable fields, origin-bound line, heuristic (Holtmail `insight-code` ported and extended) |
| `extract-links` | impl | built | at most one security link (verify email, confirm, activate, magic sign-in, password reset, approve and deny sign-in, sign in, pay) and two action links (view order, track, check in, manage booking, wallet save), anchors and plain-text URLs alike; no security link in bulk mail |
| `extract-parcel` | impl | built | tracking numbers with check digits for UPU S10, UPS, USPS, FedEx, DHL Express and Russian Post (Holtmail `insight-parcel`); more carriers planned |
| `extract-refs` | impl | built | order numbers, booking references (`Pnr` or `Generic`), 13-digit e-ticket numbers, invoice numbers |
| `extract-money` | impl | built | amounts with a currency; roles total, due, paid, charge and refund, else unknown. `Balance` waits for a lexicon concept |
| `extract-dates` | impl | built | absolute dates with time and zone as written; roles expiry and due, else unknown. Departure, arrival, check-in, check-out, delivery and event wait for lexicon concepts |
| `classify` (`bento-classify`) | contract | built | `Classifier`, `ClassVote`, `combine`, `verify_votes`, conformance suite |
| `classify-rules` | impl | built | the deterministic classifier (TAXONOMY "How a class is decided") |
| `classify-model` | impl | planned (phase 8) | a small on-device model behind a `Scorer` port; bounded influence |
| `run` (`bento-run`) | library | built | `Analyzer`: verify, prepare, run extractors and classifiers in a fixed order under `catch_unwind`, merge, gates, brands caps, grade, the rules after grading, promo and person rules, `verify_analysis*`, `Analyzer::verify` (a full re-analysis), `analysis_fp`, `explain` |
| `bento` (`bento`) | facade | built | the reference composition: `standard()` (empty brands table) and `standard_with_brands(Arc<Brands>)`, `standard_extractors`, `standard_classifiers`, re-exports for hosts |
| `apps/bento-builder` | binary | planned (phase 5) | builds and signs the domain and brand tables (DATA) |
| `apps/bento-corpus` | binary | built | generates the invented corpus from templates, imports Holtmail's corpus, checks labels and the holdout split (EVALUATION) |
| `apps/bento-eval` | binary | built | runs `standard_with_brands` with the corpus world's brands table over the corpus, prints metrics, enforces the gate, writes the baseline and the golden snapshot |
| `fuzz/` | cargo-fuzz | planned | targets per EVALUATION "Fuzzing" |

Each crate's README: `crates/<dir>/docs/README.md` (for example [run](../crates/run/docs/README.md), [brands](../crates/brands/docs/README.md), [bento](../crates/bento/docs/README.md)) and `apps/<dir>/docs/README.md` ([bento-corpus](../apps/bento-corpus/docs/README.md), [bento-eval](../apps/bento-eval/docs/README.md)).

`wasm32-unknown-unknown` compatibility is required of every library and implementation, so bento could run inside the content worker later if wanted (with the panic limit above). CI checks it only for `bento-run` and the crates it depends on; the implementations and the facade are not checked there.

### Boundary with the insight layer

Both layers live in this repository since the merge of 2026-11-26 (DECISIONS 56). The table below is the agreed target; until the follow-up in PLAN "Replacing insight's extractors" is done, the insight crates marked **move** still run their own code, unchanged.

| In the insight layer | Target |
| --- | --- |
| `insight-view` (`MessageView`, `Arrival`, `SpamSummary`) | **stays** in insight; it also builds `bento_input::MessageInput` |
| `trust` (`TrustState`) | **stays** in insight; its result is passed in as `SenderAuth.trust` |
| `insight` contract (`Extractor`, `Insight`, `InsightKind`, `Signals`, `KindTags`) | **stays** as insight's storage-facing item model; bento entities are mapped onto it |
| `insight-code`, `insight-links`, `insight-parcel` | **replaced** by layer 2 (`extract-code`, `extract-links`, `extract-parcel`); the insight crates stay until the adapter exists |
| `insight-unsubscribe` | **replaced** by `extract-unsubscribe`; the one-click POST stays a host action after the person confirms |
| `insight-structured` | **replaced** by `extract-structured`, because classification needs the same typed facts as evidence |
| new: `insight-bento` | **to add** to the insight layer: one `Extractor` implementation that runs `bento_run::Analyzer` and maps `Entity` to `Insight` (code, action, unsubscribe, parcel, order, reservation, invoice, pass), carrying the grade into `Insight` |
| `insights` runner | **stays**; it runs `insight-bento` like any extractor, keeps fingerprints, storage and stage B |
| `category` contract (`Categorizer`, `MessageKind`, `Topic`, `TopicSet::gated`) | **stays**; kind and topics remain insight's stored axes |
| `category-signals` | **stays** for the header kind (`personal`, `list`, `bulk`, `notification`); its "topics implied by items" part is replaced by the bento mapping |
| `category-domains` | **becomes** layer 2's `domains` (tables and builder, planned); the insight layer gets a `category-bento` categorizer that maps the stored primary and secondary classes to topics with `CategorySource::Content` or `Domain` |
| `people`, `notify`, `summary*`, `model-*` | **stay** |

So the insight layer keeps two contracts and adds two small adapter crates; layer 2 owns everything that reads message text for meaning. Anything an `insight-*` extractor does better than its `extract-*` counterpart is ported into the `extract-*` crate before the `insight-*` crate is removed (QUESTIONS 2).

#### Versioning across the boundary

- **`Analyzer::version()`** names everything an output depends on: `run=<RUN_ALGORITHM>;lexicon=<version>;taxonomy=<version>+<fingerprint>;extract:<id>=<version>;…;classify:<id>=<version>;…`, then `;brands=<version>` when a non-empty brands table is loaded. Each component version holds its algorithm number and the hash of every embedded table. `insight-bento::version()` returns it, so insight's `extract_fp` changes whenever bento's output may change, and insight recomputes stage A at its own pace.
- **`analysis_fp(&Analysis)`** fingerprints one output (its `analyzer` field included). Hosts can use it to see whether a recomputation changed a stored result; the golden snapshot in `apps/bento-eval` pins it per corpus case.
- Class ids are strings stored by insight; numeric codes are for compact on-device storage. Both are append-only (TAXONOMY "Versioning").
- A table update changes `Analyzer::version` (today the brands table; the domain tables when they exist). Because tables also feed classification of stored messages, the host may re-run bento for recent messages only (QUESTIONS 9) rather than the whole archive.

### How the app uses it

- **Server node and devices run the same build** with the same tables, so `Analyzer::verify` on a device reproduces the server's analysis; an analysis of another `Analyzer::version` is refused with `version` and the device analyzes the message itself. The brands table is passed by the host (`standard_with_brands`); signed table downloads verified by the `domains` crate are planned.
- **Lock screen and "copy code".** `bento-insight`'s notify step reads `Entity.grade`: only `Verified` codes may appear in a notification body or as a one-tap copy action (and only with the person's opt-in, NOTIFY), never a `Transaction` code (SECURITY "Transaction codes"); `Plausible` codes appear inside the open message with a "check the sender" hint; `Suspicious` codes are not offered at all and the message shows the impersonation warning.
- **Action buttons.** `Verified` sign-in, verify and reset links may become a button in the message header; `Plausible` show their destination host prominently; `Suspicious` never become a button.
- **Category chips and filters** come from insight's topics, mapped from bento classes.
- **"Why this?"** The app shows reason names from `ClassResult.reasons` and `Entity.evidence`, translated in the UI; no content is in them.

### Performance targets

Targets; nothing measures time yet (the load tests check bounds and determinism, not speed).

| Measure | Target |
| --- | --- |
| full analysis, message under 100 KiB of text | p95 ≤ 2 ms on a 2023 laptop, ≤ 10 ms on a mid-range 2022 phone |
| full analysis at every input cap (hostile corpus) | ≤ 30 ms on a laptop, no allocation over 16 MiB beyond the loaded tables |
| table load (all bundled tables) | ≤ 50 ms on a phone; zero-copy FST over the byte slice where possible |
| resident memory of loaded tables | ≤ 24 MiB on a phone with every language |
| throughput | ≥ 2,000 messages per second per core on a laptop (backfill of 500,000 messages in about 4 minutes on one core) |
| binary size added to the app | ≤ 3 MiB code, plus data per DATA "Size budget" |

## Part 2: insight

This was written as the plan before phase 0. The guarantees still hold; where a sketch below differs from what shipped, the crate docs (`crates/*/docs/README.md`) and [DECISIONS.md](DECISIONS.md) are authoritative. Known differences: `Arrival` carries `reply_to_own` computed by the host instead of a sent-ids probe and owns its `own_addresses` (DECISIONS 10); `Categorizer::categorize` is called directly, without a snapshot (24); `notify::decide` takes the stored `RateState` and returns an `Outcome` (decision plus new state), with `decide_in_place` for hosts that keep the state in memory (38); DKIM alignment via `Authentication-Results` needs every signature of the passing domain to be clean and every signature readable (12); there is no Pellet dependency: the host fills `SpamSummary` from Pellet's verdict (5).

### Data flow

```
raw bytes ──► rinse-mail worker (rinse sandbox walls) ──► Rendered + MessageFacts
                                                          │  verify_rendered, verify_facts (host side)
Pellet verdict ──► host reduces ──► SpamSummary ──────────┤
provider arrival data ──► Arrival ────────────────────────┤
                                                          ▼
                                              insight-view::MessageView
                                                          │
                            ┌─────────── stage A (needs the view) ───────────┐
                            │ insights runner: extractors ──► Items, Signals │
                            └────────────────────────────────────────────────┘
                                                          │ stored by the host
                            ┌─────────── stage B (stored values only) ───────┐
                            │ trust, people, categorizers ──► Derived        │
                            └────────────────────────────────────────────────┘
                                                          │
          Settings, PeopleIndex, PresenceSnapshot, RateState, LocalClock ──► notify ──► Decision
                                                          │
                      (only if allowed) SummaryRequest ──► Summarizer ──► verify_summary ──► Summary
```

Stage A runs once per message and per extractor version, from the view. Stage B and notify run from stored values and can be recomputed when trust lists, people, overrides or settings change, without rendering the message again. Summaries are requested by the host after the decision, only when settings and consent allow, and never feed back into anything above them.

### Crates

| Crate (package) | Kind | Job |
| --- | --- | --- |
| `insight-view` (`bento-insight-view`) | library | `MessageView`, `Arrival`, `SpamSummary`; building the view from `Rendered` + `MessageFacts` with input caps; `Skeleton` for explain output |
| `trust` (`bento-trust`) | library | `TrustState` from `SpamSummary` auth results and trusted `Authentication-Results` facts; alias and relay handling |
| `insight` (`bento-insight`) | contract | `Extractor`, `Insight`, `InsightKind`, provenance and confidence, `Signals` and `KindTags` bit sets with persisted positions, conformance suite, hostile corpus |
| `insight-unsubscribe` | impl | RFC 2369 links and RFC 8058 one-click eligibility from `MessageFacts.list` |
| `insight-code` | impl | one-time codes from document text, keyword tables, promo negatives |
| `insight-links` | impl | action links from the document's links with their position and button-likeness |
| `insight-parcel` | impl | tracking numbers with carrier check digits |
| `insight-structured` | impl | reservations, orders, invoices, parcels, actions and passes from the typed structured facts |
| `insights` (`bento-insights`) | library | the runner: stage A (caps, `catch_unwind`, merge, validate, fingerprints, `explain`) and stage B (`derive`) |
| `category` (`bento-category`) | contract | `Categorizer`, `CategorySnapshot`, `MessageKind`, `Topic`, `TopicSet::gated`, `CategorySource` ranks, suite |
| `category-signals` | impl | kind from header signals, topics implied by items |
| `category-domains` | impl, later | topics by sender domain from signed tables |
| `people` (`bento-people`) | library | grouping cards and correspondents into people, stable ids, splits and joins, `is_automated_local` |
| `contacts` (`bento-contacts`) | library | contact candidates (one person's addresses, with reasons, never across a trust boundary) and signature hints (role, organization), as `bento-people` joins the person accepts; CALENDARS-CONTACTS |
| `notify` (`bento-notify`) | library | the notification policy (NOTIFY.md) |
| `summary` (`bento-summary`) | contract | `Summarizer`, `TextModel`, `SummaryRequest`, `Summary`, `ConsentRecord`, `redact`, `verify_summary`, suite with the injection corpus and test doubles |
| `summary-off` | impl | always `Unavailable`; the default |
| `summary-extractive` | impl | no model: lead sentences, structure and items; deterministic baseline |
| `summary-llm` | impl | a `Summarizer` over any `TextModel`: prompt with spotlighting, chunking within the model's budget, output through `verify_summary` |
| `model-remote` | impl of `TextModel` | one universal scheme for any endpoint the person connects: OpenAI-compatible chat completions or Anthropic-compatible messages, `OwnServer` or `External { provider }` as the person declares, exact URL, model name, credential by vault reference; requests go through the host's `Transport` port. Peleda runs no model of its own |

Platform implementations in `app`: `summary-apple` (Foundation Models), `summary-mlkit` (ML Kit GenAI Summarization), `summary-windows` (Windows AI APIs text summarizer). They implement `Summarizer` directly, because those APIs are task-level, and run this repository's suite.

Composition roots (`app/crates/core`, `rowboat`) build the extractors in a fixed order, the categorizers, the summarizer chain, and pass the ports.

### Inputs

#### What `rinse-mail` provides

`Rendered` carries headers for display (`from`, `to`, `cc`, `reply_to`, `subject`, `date`, `message_id`), the body `Document`, plain `text`, `links` with warnings, `attachments` with risk, `findings`, and, since 2026-11-25, `facts: MessageFacts`: header signals, authentication, list and thread facts, typed structured items, invitation and layout facts, extracted **inside the worker** so that every grammar runs behind the walls, and checked on the host by `verify_facts` inside `verify_rendered`. The HTML sanitizer still drops `application/ld+json` with other scripts from the body; the facts are read before that. The shipped types are documented in [rinse-mail's contract docs](../../rinse/crates/mail/docs/README.md#facts). The original sketch, kept for the record (the shipped `HeaderFacts::signals` is a typed `HeaderSignals` set, not a `u32`; see QUESTIONS 54 for the other differences):

```rust
pub struct MessageFacts {
    pub header: HeaderFacts,
    pub auth: AuthFacts,
    pub list: ListFacts,
    pub thread: ThreadFacts,
    pub structured: Vec<StructuredItem>,  // typed schema.org subset and passes, capped
    pub invitation: Option<InvitationFacts>,
    pub layout: LayoutFacts,
}
pub struct HeaderFacts {
    pub signals: u32,              // Holtmail §4.4 bits: list_id, list_post, list_post_no, unsubscribe,
                                   // unsubscribe_post, precedence_bulk, auto_submitted, auto_replied,
                                   // feedback_id, esp, noreply (append-only positions)
    pub from_fields: u8,           // number of From fields
    pub from_addresses: u8,        // addresses in the first From
    pub sender: Option<MailAddress>,
    pub list_id: Option<String>,   // normalized, capped
}
pub struct AuthFacts {             // grammar only, no verification (Holtmail auth-results)
    pub results: Vec<AuthResult>,  // authserv-id, position, dkim pass entries with header.d / header.i
    pub signatures: Vec<DkimTags>, // d, s, b prefix (8), signed field counts, l present
    pub field_counts: FieldCounts, // from, list-unsubscribe, list-unsubscribe-post
    pub cap_hit: bool,
}
pub struct ListFacts {
    pub unsubscribe: Vec<UnsubscribeTarget>, // https SafeUrl or mailto with checked parts
    pub one_click: bool,                     // List-Unsubscribe-Post: List-Unsubscribe=One-Click
}
pub struct ThreadFacts {
    pub in_reply_to: Option<String>,         // ids normalized, capped
    pub references: Vec<String>,             // at most 32
}
pub struct LayoutFacts {
    pub forward_at: Option<u32>,             // block index of the first inline-forward marker
    pub footer_at: Option<u32>,              // block index of the footer marker
    pub links: Vec<LinkPlacement>,           // per Rendered.links index: button-like, in footer, below forward, aria label
}
```

Every string in the facts follows the display rules of `Headers` (one line, NFC, no bidi, invisible or control characters, capped), every URL is a `SafeUrl`, every list is capped, and `verify_facts` rejects anything else, as `verify_rendered` does. Structured items are a closed typed schema (reservation types, order, invoice, parcel, action, pass), never raw JSON. This was the main cross-repository dependency (QUESTIONS 54); it is now implemented in `rinse-mail` (`rinse_mail::facts`, see its [contract docs](../../rinse/crates/mail/docs/README.md#facts)), with the differences listed in QUESTIONS 54.

#### `MessageView`

```rust
pub struct MessageView<'a> {
    pub rendered: &'a Rendered,
    pub facts: &'a MessageFacts,
    pub spam: &'a SpamSummary,
    pub arrival: &'a Arrival,
}
pub struct SpamSummary {
    pub action: SpamAction,          // Accept, Tag, Greylist, Reject (Pellet's Action), or NotChecked
    pub score_bucket: ScoreBucket,   // coarse, so stage B never depends on score drift
    pub dmarc: Dmarc,                // Pass { domain } | Fail { policy } | None | TempError | NotChecked
    pub dkim_pass_domains: Vec<String>, // registrable domains, capped at 8
    pub arc: Arc,                    // Pass | Fail | None | NotChecked
}
pub struct Arrival {
    pub account: AccountRef,         // opaque id
    pub folder_role: FolderRole,     // Inbox, Archive, Sent, Spam, Other (from the provider)
    pub received_at: i64,            // when the provider or our node received it, never the Date header
    pub fresh: bool,                 // arrived after the account's notification watermark (not backfill)
    pub own_addresses: &'a [String], // the person's addresses for this account, normalized
    pub sent_message_ids: SentIdsProbe, // shipped as `reply_to_own: bool`, see DECISIONS 10
}
```

`SpamSummary` is built by the host from Pellet's `Verdict` (action, score, `DMARC_*`, `DKIM_ALLOW`, `ARC_*` symbols). Pellet symbols carry option strings; only the registrable domains listed above survive, normalized and capped.

### Contracts

#### Extractors (`bento-insight`)

```rust
pub trait Extractor: Send + Sync {
    fn id(&self) -> &'static str;
    fn version(&self) -> String;
    fn extract(&self, view: &MessageView<'_>) -> Vec<Insight>;
    fn explain(&self, view: &MessageView<'_>) -> Vec<Explanation> { Vec::new() }
}
```

Guarantees, as in Holtmail: deterministic, pure, never fails or panics, quiet on personal mail, at most 16 items, identifiers never cut, display text capped, `version` changes whenever output may change (including hashes of embedded tables), `explain` carries only rule names, positions, scores, counts and skeletons. Items keep the Holtmail kinds: `Code`, `Action`, `Unsubscribe`, `Reservation`, `Order`, `Invoice`, `Parcel`, `Pass`. Each has `provenance` (structured, header, text, link), `confidence` (`Certain`, `Likely`, `Possible`), `score`, `forwarded`.

The runner (`insights`) runs extractors in order (unsubscribe, structured, parcel, links, code), merges across extractors (a code equal to an order number is dropped), caps a message at 32 items and 16 KiB, and isolates each call with `catch_unwind` (a panic makes the outcome `Partial`; the panic hook prints no payload).

#### Categorizers (`bento-category`)

Unchanged from Holtmail in substance: `CategoryInput` holds only stored values (signals, item kinds, reservation kinds, structured, forwarded, own, trust, sender address and domain); kinds `Personal`, `List`, `Bulk`, `Notification`; topics with append-only bits; `TopicSet::gated(trust, health)` is the one gate (sensitive topics need `Aligned`); sources ranked override > content > domain > headers, per axis.

#### Trust (`trust`)

```rust
pub enum TrustState { Aligned { domain }, Relayed { provider }, Unverified, Unknown }
```

Decided in order:

1. **Relayed** for a known alias or forwarding service (Holtmail's alias detection reduced to a host-supplied `AliasHint`), never `Aligned`.
2. **Aligned** when the message has exactly one `From` field with one address and either Pellet saw `DMARC_POLICY_ALLOW` for the From domain, or Pellet's DMARC did not fail, Pellet verified a DKIM signature of the From's registrable domain, and a trusted `Authentication-Results` (authserv-id in the account's trusted list) records `dkim=pass` for a domain whose registrable domain equals the From's, at least one `DKIM-Signature` has exactly that `d=`, every signature with that `d=` covers `From` without `l=`, and every signature field was readable (the result does not name the signature that passed).
3. **Unverified** when a check ran and failed or did not align.
4. **Unknown** when nothing could be checked (no Pellet auth, no trusted field).

Pellet's own verification is preferred: on the server node it runs with DNS at delivery time. The `Authentication-Results` facts come from the content worker, which may be compromised, so they never align on their own (DECISIONS 46); a device in standalone mode whose Pellet cannot verify DKIM gets at most `Unverified` from them until the host parses the topmost field itself (QUESTIONS 79).

#### People (`people`)

The Holtmail grouping: cards join by normalized email or E.164 phone (union-find), correspondents without cards become people after two messages or one sent by the person, automated local parts never do, ids are UUIDv8 of BLAKE3 over account scope and the smallest key, manual splits and joins are the only stored state and survive rebuilds. Input: cards and per-address counts from the host; output: people and an index from normalized address to person. `Person.vip` and per-person notification settings are host-stored preferences keyed by person anchor (as overrides are), so they survive regrouping.

#### Notification policy (`notify`)

A pure function:

```rust
pub fn decide(input: &NotifyInput<'_>, rate: &RateState) -> Outcome; // Outcome { decision, rate }
pub fn decide_in_place(input: &NotifyInput<'_>, rate: &mut RateState) -> Decision;
pub struct Decision {
    pub action: NotifyAction,      // Alert { urgency }, Silent, Digest, None
    pub urgency: Urgency,          // Passive, Active, TimeSensitive
    pub defer_ms: u32,             // presence defer window, 0 for immediate
    pub coalesce: Option<CoalesceKey>,
    pub show: ShowPolicy,          // what the notification may display (sender, subject, summary, code)
    pub reasons: ReasonSet,        // bit set of fixed rule names
}
```

The rules are in [NOTIFY.md](NOTIFY.md). `RateState` (token buckets per account and sender, burst windows, thread marks) is a value the host stores and passes back; `decide` returns the new state with the decision, so the function stays pure and replayable.

#### Summaries (`bento-summary`)

```rust
#[async_trait]
pub trait Summarizer: Send + Sync {
    fn descriptor(&self) -> SummarizerDescriptor; // id, version, locality: Device | OwnServer | External { provider }
    async fn summarize(&self, request: SummaryRequest) -> Result<Summary, SummaryError>;
}
#[async_trait]
pub trait TextModel: Send + Sync {
    fn descriptor(&self) -> ModelDescriptor;      // id, version, context tokens, locality, languages
    async fn complete(&self, prompt: Prompt, budget: Budget) -> Result<String, ModelError>;
}
pub struct SummaryRequest {
    pub input: RedactedInput,       // built only by `redact`, never by hand
    pub consent: Option<ConsentRecord>,
    pub style: SummaryStyle,        // OneLine (notification), Short (reader card)
    pub language: Option<LanguageTag>,
}
pub fn redact(view: &MessageView<'_>, items: &Items, policy: &RedactionPolicy) -> RedactedInput;
pub fn verify_summary(input: &RedactedInput, raw: &str, style: SummaryStyle) -> Result<Summary, SummaryError>;
```

- `TextModel` has no tools, no function calling, no network or file access of its own, and no memory across calls.
- `redact` is the only way to make a `RedactedInput` (private constructor): what goes in is fixed per locality in PRIVACY.
- `verify_summary` is run by `summary-llm` and again by every consumer that receives a summary from elsewhere (a summary made on the server node and replicated to a device). It normalizes with `rinse-text`, enforces length and one-line rules, removes links and markup, and rejects the summary when it contains a URL, email address, phone number, code-like token or amount that is not present verbatim in the redacted input, or when it mentions a placeholder (`[code]`, `[link 2]`). See SECURITY, "Summaries".
- Platform summarizers produce a raw string too; the host runs `verify_summary` on it.
- Errors: `Unavailable`, `NotConsented`, `InputTooLarge`, `Refused` (model guardrail), `Rejected(reason)` (failed verification), `Timeout`, `Failed`. None carries content.

#### Ports the host passes in

```rust
#[async_trait]
pub trait Transport: Send + Sync {   // in model-remote
    async fn post(&self, request: HttpRequest) -> Result<HttpResponse, TransportError>;
}
pub struct HttpRequest {
    pub url: String,                      // exactly the configured URL
    pub headers: Vec<(String, String)>,   // none secret
    pub body: Vec<u8>,
    pub credential: Option<Credential>,   // vault reference + Bearer or x-api-key
    pub timeout_ms: u32,
    pub max_response_bytes: u32,
}
```

The host sends only to endpoints the person configured, follows no redirect, attaches the secret from its vault, caps the response and the time, and may route through the node in connected mode. `NonceSource` (per-call randomness for `summary-llm`) is the other port. See `crates/model-remote/docs/README.md`.

### Where it runs

| | Server node (`rowboat`) | Device, connected | Device, standalone |
| --- | --- | --- | --- |
| stage A | at arrival, after content and Pellet | when the message is opened or rendered locally; server results are hints until then | at arrival |
| stage B | after stage A and on setting changes | locally, from local stage A or hints | locally |
| notify | decides for push delivery to phones; presence from Baton signals | decides only for local notifications of the desktop app; never pushes another device | decides for local notifications |
| summaries | own model (local or LAN endpoint), external only with consent | platform model, or the node's replicated summary after `verify_summary` | platform or local model |

Derived values received from another node (insights, categories, summaries) are hints: a device recomputes from the original bytes when it renders the message, and summaries from elsewhere always pass `verify_summary` again (Baton SECURITY, "A lying peer").

### Versioning

- `extract_fp`: the runner version plus every extractor's `version()`; a change recomputes stage A at the host's pace.
- `derive_fp`: categorizer versions, `TAXONOMY_VERSION`, trust list hash, people grouping version; a change recomputes stage B from stored values only.
- `notify` decisions are not stored beyond the delivery record; `POLICY_VERSION` is recorded with each decision for "why was I notified".
- Summaries are stored with the summarizer and model descriptor and the redaction policy version, so a person can delete all summaries from one provider.
- Persisted bit positions (signals, kind tags, topics, reasons) are append-only.

### Performance targets

| Measure | Target |
| --- | --- |
| stage A, message under 100 KiB of text | p95 ≤ 3 ms on a 2023 laptop, ≤ 15 ms on a mid-range phone |
| stage A at every input cap (hostile corpus) | ≤ 40 ms, no allocation over 32 MiB (counting allocator in tests) |
| stage B per message | ≤ 50 µs; ≥ 20,000 messages per second per core |
| `notify::decide` | ≤ 20 µs; a burst of 10,000 arrivals per account decided in ≤ 1 s on one core |
| backfill of 500,000 messages | zero alerts, bounded memory, resumable by the host |
| summary, platform or local model | budgeted by the host; notifications never wait for a summary longer than its defer window |
