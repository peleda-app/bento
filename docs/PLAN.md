# Plan

`bento` is the part of Peleda that understands an email message: what it is, what is in it for the person, and what to do about it. It sits after `rinse-mail` (untrusted bytes to the safe document model and checked facts, inside the sandbox of the open repository `rinse`) and Pellet (spam verdict), and before storage, the UI and push delivery in `app` and `rowboat`, none of which it touches.

It has three layers, each a set of crates in one Cargo workspace (ARCHITECTURE):

1. **The input boundary**: `bento-input::MessageInput`, a small checked value type. Layer 2 reads nothing else and depends on nothing in Peleda.
2. **Classification and extraction**: a versioned taxonomy, the rules classifier, extractors for codes, links, unsubscribe, tracking numbers, references, amounts and dates, security grades and impersonation evidence, signed open-data tables later.
3. **Insight**: trust from authentication results, the insight runner, categories, people, the notification policy and summaries.

The product rule applies in full: **assume a hostile message gets past every filter.** bento therefore reads only validated text and facts, never raises a security grade or grants attention on anything the sender chose freely, treats every model output as untrusted display text, and bounds all work by input size.

## Why one repository

bento and `peleda-insight` began as two repositories: bento for the message itself (language, lexicons, carrier check digits, domain tables, a corpus of thousands of invented messages), insight for the person (settings, people, presence, quiet hours, consent, summaries). They were merged on 2026-11-26 (DECISIONS 56) because the maintainer gave both the same license (then PolyForm Noncommercial 1.0.0, since 2026-11-26 MIT OR Apache-2.0, DECISIONS 64) and one repository keeps the boundary between them an ordinary crate boundary: insight's extractors and categorizers are replaced by layer 2 behind `bento-input` without a release across repositories. The two halves still need different tests (corpus metrics against policy tests) and different data pipelines (open-data builds against none); they keep their own crates, docs sections and gates.

## Goals

### Classification and extraction

1. **A taxonomy** of message classes with stable ids, append-only numeric codes and a version, fine enough for the product (order, receipt, shipment, flight, hotel, OTP, password reset, sign-in alert, statement, promotion, newsletter, social notification, personal, ...), coarse enough to be decided reliably; a published mapping to the insight layer's `MessageKind` and `Topic`.
2. **Classification** that is deterministic, explainable and multilingual: header signals, lexicon evidence, extracted entities, typed structured data and domain tables vote into one primary class and optional secondary classes, each with a confidence and a reason list.
3. **Extraction** of one-time codes, verification and confirmation links, magic sign-in links, password reset links, unsubscribe options, parcel tracking numbers, order numbers, booking references, amounts and dates, each with provenance, evidence and confidence; codes and security links carry a **security grade** (`Verified`, `Plausible`, `Suspicious`) that the host uses to decide what may be shown on a lock screen or offered as one tap.
4. **Brand-impersonation detection** as a by-product of the same tables: a message that claims a brand (display name, lexicon, link texts, structured data) but is not aligned with any of that brand's domains is flagged, and its codes and links are downgraded.
5. **Open-data domain tables**: registrable domain to industry classes, brands, mail service providers (ESPs), consumer mailbox providers, link shorteners and click-tracking hosts, built from sources whose licenses allow redistribution, signed, shipped offline, updated on a schedule.
6. **Multilingual from day one**: English and Russian at full quality in phase 2, then the major EU languages, Turkish and Ukrainian, then Chinese, Japanese and Korean. Holtmail's tables already cover twelve languages and are the starting point.
7. **Small and fast on phones**: rules and tables first; all data for all languages under the size budget of DATA; a message analyzed within the targets of ARCHITECTURE.
8. **Measured**: a large invented corpus with labels, per-class metrics, zero-tolerance security metrics, a regression case for every fixed mistake, fuzzing and load tests (EVALUATION).
9. **Optional small models later**, behind a contract that bounds what they can change (SECURITY "Models").

### Insight

1. **Notification decisions** that the person can trust and predict:
   - per account: on, off, VIP only, rules;
   - VIP people (all their addresses), with escalation only for aligned senders;
   - kinds and topics: newsletters and bulk mail are quiet by default, notifications and personal mail are not;
   - quiet hours with explicit exceptions;
   - presence: while another device of the person is in active use, the phone is not pushed, and a notification read elsewhere is withdrawn;
   - floods coalesce: a burst of thousands of messages never becomes thousands of banners;
   - backfill and resync never notify;
   - every decision carries machine-readable reasons, so the app can show "why was I notified" and tests can assert on them.
2. **Categories**: one kind and a set of topics per message, from header facts and extracted items, gated by trust (sensitive topics need an aligned sender), with the person's overrides winning per axis.
3. **Insights**: one-time codes, action links (verify, sign in, reset, track, check in), parcels with carrier check digits, reservations, orders and invoices from schema.org data, passes, unsubscribe options (RFC 2369, RFC 8058 one-click as a proposal only), each with provenance, confidence and trust-dependent warnings.
4. **People**: contacts and correspondents grouped into people, stable ids, manual splits and joins as the only stored state; VIP and notification preferences attach to people.
5. **Summaries** behind one `Summarizer` contract, with implementations for platform on-device models, a local model in a sandboxed worker, the person's own server, and external APIs only with consent. Off by default. Summaries are always labelled as machine-made and never replace the sender and subject.
6. **Same behavior everywhere**: the same crates, versions and fixtures on the server node and on devices; outputs are reproducible from the same input.
7. **Ported, not reinvented**: the Holtmail `insight*`, `category*`, `auth-results` and `people` designs (deterministic extractors, two-stage derivation, trust states, persisted bit positions, explain without content) are rewritten for the document model.

## Non-goals

- **Parsing.** MIME, HTML, JSON-LD, microdata, `.pkpass`, iCalendar and `Authentication-Results` grammars run inside `rinse-mail`'s worker.
- **Authentication.** DKIM, SPF, DMARC and ARC verification is Pellet's job; trust state (`Aligned`, `Relayed`, ...) is computed by the insight layer's `trust` crate and handed in.
- **Spam and phishing verdicts.** Pellet decides spam. bento reports impersonation evidence and security grades; it does not block or move mail.
- **Following, prefetching or resolving any link.** No HEAD request to unwrap a redirect, no DNS lookup, no favicon fetch. Click-tracking wrappers are unwrapped only when the real target is in the URL itself.
- **Per-message network lookups** of any kind, including domain reputation or category APIs.
- **OCR.** Codes rendered only as images are not read (SECURITY "Codes in images").
- **Learning from the person's mail on any server.** A later on-device adaptation, if any, is a separate design.
- **Storage and versions in a database.** bento returns values with version strings; the host stores them.
- Storage, sync, push delivery, presence transport, UI. Insight returns values; `app`, `rowboat` store, replicate, deliver and display them.
- Following, prefetching or previewing any link. The one-click unsubscribe POST is proposed here and executed by the host after the person confirms.
- Decisions on money read from free text: notify, categories and sums use amounts from structured data only; layer 2's text amounts are display values (QUESTIONS 5).
- Model outputs driving behavior: no LLM decides whether to notify, how to categorize, or what to click, in any phase of this plan.
- Training on the person's mail on any server. A later on-device importance model learns only on the device (phase 9, needs its own design).
- Agentic features (auto-reply, auto-file, actions on the person's behalf). Out of scope.

## Phases

Each phase ends with every conformance suite, attack suite, the corpus gate, fuzz smoke runs and the golden snapshots green, and docs updated.

### Classification and extraction

Status lines are as of 2026-11-25, after implementation waves 1 and 2, two adversarial reviews, three corpus tuning rounds and the fourth round, which acted on the reviews of the third. The conformance suites, the corpus gate and the golden snapshot are green; no fuzz target exists yet, so no phase has had its fuzz smoke run. Nothing is committed or published.

0. **Foundation.** Workspace, CI, `cargo deny`, `cargo vet`, unsafe denied, the conformance harness, `bento-input` with `verify`, the corpus format and generator skeleton (EVALUATION), the golden snapshot tool, the counting allocator for memory caps. License decided (QUESTIONS 1). The boundary with the insight layer agreed (QUESTIONS 2).
   *Status:* done: the workspace, CI (`mise run check`: unsafe check, fmt, clippy, tests, `bento-eval gate`; `cargo deny`; a wasm build of the runner), `unsafe` denied, the conformance harnesses, `bento-input` with `verify`, the corpus format and generator (`apps/bento-corpus`), the golden snapshot (`apps/bento-eval`). Remaining: `cargo vet` and the counting allocator. The license is decided (MIT OR Apache-2.0, QUESTIONS 1) and the boundary is agreed, its follow-up below ("Replacing insight's extractors", QUESTIONS 2).
1. **Taxonomy and lexicon.** `taxonomy` (classes, ids, codes, version, the insight mapping), `lexicon` (folding, script-aware tokenization, Aho-Corasick phrase matching, compiled tables per language), ported Holtmail tables for en and ru first, the other ten languages behind a "draft" flag until reviewed.
   *Status:* done in wave 1: `taxonomy` (taxonomy 1.0, 50 classes and `unknown`, the insight mapping in its rows), `text`, `lexicon` (en and ru full; de, fr, es drafts; pt, it, pl, tr, zh, ja, ko at Holtmail level; nl only for references, weekdays, phones, tracking, unsubscribe and the forward and subject markers; uk empty). The fourth round moved the forward-marker and reply or forward subject-prefix lists, once copied into five readers, into the lexicon's `Markers` group (`bento-lexicon/3`, QUESTIONS 46). Remaining: concepts for date roles, charged and balance amounts, a verify purpose, `system.report` and `travel.itinerary` (QUESTIONS 47); review of the draft languages.
2. **Security extractors, en and ru.** `extract-code` and `extract-links` ported from Holtmail and extended (security grades, the One-Time-Code and OTP-Token header drafts, plain-text links, magic link and reset link kinds), `extract-unsubscribe`. Corpus of at least 2,000 messages in en and ru, 40% hard negatives. Zero-tolerance gates on.
   *Status:* done: `extract-code`, `extract-links`, `extract-unsubscribe` (wave 1); in wave 2 the runner (`run`: grades, merge, gates, `verify_analysis`, `Analyzer::verify`), the reference composition (`bento`), the corpus (2,582 generated en and ru cases, 44.5% hard negatives, 270 adversarial, plus 314 Holtmail cases) and `apps/bento-eval`; every zero-tolerance metric is 0. The third tuning round added subject agreement to links and codes (train grade agreement 237 of 334 security links and 288 of 307 codes) and made `Analyzer::verify` re-analyze the message (run algorithm 5); its review kept reply, quoting and forward-prefixed subjects from lifting a grade and kept footer payment phrases from exempting a code (`extract-links` algorithm 6, `extract-code` algorithm 4). The fourth round kept a subject that breaks a link tie from also lifting the link, and a reply's or forward's subject from breaking one (`extract-links` algorithm 7), kept a subject holding another code from lifting a body code (`extract-code` algorithm 5), and in the runner (run algorithm 6) never grades a security link in bulk mail `Verified`, keeps the most cautious of two readings of one link, and exempts a transaction code from `nearby_claim` only with an amount beside it; no tracked rate moved. Remaining: fuzz targets, an embedded-target fact for open redirects (QUESTIONS 27), unsubscribe target coverage (QUESTIONS 28), draft-language link labels (QUESTIONS 32).
3. **Commerce and travel extractors.** `extract-parcel` (ported carrier table and check digits, more carriers), `extract-refs` (order numbers, booking references, PNRs, ticket numbers, invoice numbers), `extract-money`, `extract-dates`. Structured facts from `rinse-mail` mapped to entities, text extraction as a fallback with lower confidence.
   *Status:* done: `extract-parcel` (wave 1, the ported carriers), `extract-refs`, `extract-money`, `extract-dates`, `extract-structured` (wave 2); the runner drops a text amount or reference equal to a structured one (run algorithm 5, QUESTIONS 5) and a text tracking number equal to a structured one (run algorithm 6). Remaining: the new carriers of EXTRACTION, date roles beyond expiry and due, the balance amount role, relative dates (they need a host-supplied time), non-ASCII order numbers in text.
4. **Rules classifier.** `classify-rules`: header signals, lexicon evidence, entities, structured facts and domain classes into one primary class; the class-to-topic mapping consumed by the insight layer. Per-class gates in the corpus.
   *Status:* done in wave 2 and two corpus tuning rounds: `classify-rules` (algorithm 4) covers 48 of 50 classes; per-class targets hold on the en and ru holdout. Remaining: `system.report` and `travel.itinerary`, domain votes, and corpus for the 22 classes without generated cases and the classes short of 30 cases per language (phase 4 size).
5. **Domain tables.** `domains` (format, lookup, signature check, ported from Holtmail `category-data` and `category-domains`), `brands` (brand to domains, impersonation check), `apps/bento-builder` (Wikidata, curated ESP and mailbox lists, PSL, optional attribution-only sources), the signed release workflow. Tables bundled into the library at a size the phone budget allows.
   *Status:* started: `brands` (the unsigned `bento-brands/1` format, impersonation and lookalike checks) is built and wired into the runner (`Analyzer::with_brands`); `standard()` still runs with the empty table (QUESTIONS 41). Remaining: `domains`, the signed brands table, the mailbox-provider list (QUESTIONS 40), the PSL, `apps/bento-builder` and the signed release workflow.
6. **Languages, wave 2.** de, fr, es, it, pt, pl, nl, tr, uk reviewed by native speakers or careful review of invented corpus messages; corpus grown to at least 1,000 messages per language.
   *Status:* not started. de, fr, es, it, pt, pl and tr are measured only through imported Holtmail cases in train (class accuracy 50–79%), nl and uk not at all; each needs its own corpus of at least 1,000 cases and review.
7. **Languages, wave 3.** zh, ja, ko (no word spaces, full-width digits, local carriers and date forms).
   *Status:* not started beyond Holtmail's zh, ja and ko phrases and CJK dates in `extract-dates` (no CJK times); the imported Holtmail cases give 45–60% class accuracy. CJK needs its own corpus and review.
8. **Optional model scorer.** `classify-model` behind the `bento-classify` contract with bounded influence; a spike comparing a linear model over hashed features with a small quantized encoder, on-device only, judged against the rules baseline on the corpus. Only if it beats the baseline on non-security classes without moving any security metric.
   *Status:* not started; the classify contract already bounds model votes.
9. **Later.** Calendar invitations and event entities (from `rinse-mail`'s invitation facts), bills and due dates, subscription renewals and trials ending, government and tax notices, more carriers, more languages.
   *Status:* calendar invitations and events started 2026-11-28 for v1: `bento-input` carries `Invitation` and `ReservationFact`, `bento-events` gives event proposals behind a trust gate, `bento-contacts` (insight layer) gives contact candidates and signature hints, with `corpus/events/` in the gate and three fuzz targets ([CALENDARS-CONTACTS.md](CALENDARS-CONTACTS.md), DECISIONS 65 to 74, QUESTIONS 80 to 87). Not wired into `rowboat` or `app` yet. The rest is not started.

### Insight

0. **Foundation.** Workspace, CI, `cargo deny`, `cargo vet`, unsafe denied, conformance harness, the invented fixture corpus (ordinary, hostile, injection, oversized), allocation-counting test allocator, golden snapshot tooling. License decided (QUESTIONS). No dependency on `app` yet: a local copy of the `rinse-mail` types behind a path dependency until `rinse-mail` is extracted.
1. **Input.** `insight-view` (`MessageView`, `Arrival`, `SpamSummary`), `trust` (trust states from Pellet's auth symbols and trusted `Authentication-Results` facts), and the agreed `MessageFacts` specification handed to `rinse-mail` (its worker extracts, its `verify` checks, insight only reads). Attack tests: forged `Authentication-Results`, DKIM `l=`, multiple `From`, display-name spoofing.
2. **Extractors.** `bento-insight` contract and the ported extractors: `insight-unsubscribe`, `insight-code`, `insight-links`, `insight-parcel`, `insight-structured` (schema.org and passes from typed facts). The `insights` runner: merge, caps, panic isolation, fingerprints, `explain`. Load: stage A over 100,000 fixture messages within the targets of ARCHITECTURE.
3. **Categories.** `bento-category` contract, `category-signals`, trust gate, per-axis overrides. Later in this phase or after: `category-domains` (signed domain tables, as in Holtmail; needs the data source and license decision).
4. **People.** `people` grouping (cards, correspondents, splits, joins), stable ids, VIP and per-person preferences as inputs to notify.
5. **Notify.** The `notify` policy engine (NOTIFY.md): rules, quiet hours, presence with defer-and-cancel, rate limits and coalescing, backfill guard, reasons. Attack tests for every escalation path; load tests with bursts of 10,000 arrivals per account and 50 accounts.
6. **Summary contract and guard.** `bento-summary` with `Summarizer`, `TextModel`, `SummaryRequest` (already redacted), `verify_summary` (grounding and display checks), `ConsentRecord`. Implementations: `summary-off`, `summary-extractive` (no model: lead sentences and structure, the baseline every model must beat), `summary-llm` (any `TextModel`, spotlighting, chunking, budget). Test doubles: an echo model, an obedient model that follows every instruction in the input, a babbling model. Prompt injection corpus in the suite.
7. **Connected models.** Peleda runs no model of its own. `model-remote` is one universal scheme for any endpoint the person connects: OpenAI-compatible or Anthropic-compatible, on their own server (`OwnServer`: Ollama, llama-server, vLLM or any compatible service they run) or at a provider (`External`). Platform summarizers in `app`: Apple Foundation Models (on-device only), Android ML Kit GenAI, Windows AI APIs, each running this repository's suite.
8. **External endpoints with consent.** The same `model-remote` scheme with `External { provider }`; the consent flow (the core draws the dialog, as for other sensitive actions in `app/docs/ISOLATION.md` wall 9), stricter redaction, per-provider records, revocation. Off by default, never on for sensitive topics without a separate opt-in.
9. **Later.** Digests (a scheduled roll-up of quiet mail), thread summaries, an on-device learned importance score (trains only on the device, only lowers or raises within the bounds the rules allow, never escalates past trust), an LLM categorizer that may only add non-sensitive topics.

#### Status of the insight phases (2026-11-25)

- Phase 0: workspace, `mise run check` (unsafe check, fmt, clippy, tests, release load tests, `wasm32-unknown-unknown` and Windows compile checks), conformance harnesses, invented corpora, golden snapshot. Not done: `cargo vet`, counting allocator (DECISIONS 2). The license is MIT OR Apache-2.0 (DECISIONS 64); CI and `cargo deny` are the repository's since the merge.
- Phase 1: `insight-view`, `trust`; `MessageFacts` shipped in `rinse-mail`.
- Phase 2: contract, five extractors, runner, explain, fingerprints, load over 100,000 messages.
- Phase 3: `bento-category`, `category-signals`; `category-domains` not started.
- Phase 4: `people`.
- Phase 5: `notify` with attack and load tests.
- Phase 6: `bento-summary`, `summary-off`, `summary-extractive`, `summary-llm`, injection corpus and doubles.
- Phase 7 and 8 (this repository's part): `model-remote` with both protocols and both reaches, consent enforced through `check_request`, the summary suite against an obedient fake endpoint. Platform summarizers and the consent dialog are `app`'s.
- Fuzz targets in `fuzz/` (`view_and_extract`, `text_scanners`, `verify_summary`, `notify_decide`); run with `cargo fuzz run --fuzz-dir fuzz <target>` on a nightly toolchain.

## Replacing insight's extractors

The merge (2026-11-26) moved insight's crates in unchanged. ARCHITECTURE "Boundary with the insight layer" is the target; this follow-up reaches it. Until it is done, `insight-code`, `insight-links`, `insight-parcel`, `insight-structured`, `insight-unsubscribe`, `category` and `category-signals` keep running their own code with their own tests, golden snapshot and fuzz targets, and nothing about their behaviour changed in the merge.

1. **Adapter into layer 2.** Add `insight-bento` to the insight layer: build `bento_input::MessageInput` from `MessageView`, the trust state and `SpamSummary` (the input boundary; facts `rinse-mail` does not provide yet are QUESTIONS 3), run `bento_run::Analyzer` and map each `Entity` (code, action, unsubscribe, parcel, order, reservation, invoice, pass) onto `bento_insight::Insight`, carrying the security grade. `insight-bento::version()` returns `Analyzer::version()`, so `extract_fp` changes with every layer 2 change.
2. **Compare before switching.** Run both the old extractors and `insight-bento` over insight's fixture corpus and layer 2's corpus; port anything an `insight-*` extractor does better into the matching `extract-*` crate first, with a regression case written before the change. Security decisions stay at least as strict: no code or link reaches a lock screen or a button that the old path refused.
3. **Switch the runner.** `insights` runs `insight-bento` in place of the five extractors; the golden snapshot of the insight runner is rewritten in the same change with a version bump, and the hostile and oversized corpora keep passing.
4. **Categories.** Add `category-bento`, mapping the stored primary and secondary classes to `Topic`s with `CategorySource::Content` or `Domain` (TAXONOMY "Mapping to the insight layer"); `category-signals` keeps only the header kind. `category-domains` becomes layer 2's `domains` (phase 5 above).
5. **Remove** `insight-code`, `insight-links`, `insight-parcel`, `insight-structured`, `insight-unsubscribe` and the item-implied topics of `category-signals`, with their fuzz coverage moved to layer 2's targets.

## Other follow-ups from the merge

- Fuzz targets for layer 2 (EVALUATION "Fuzzing"): the fuzz workspace holds insight's four targets only.
- CI: the workflow checks out the open sibling `rinse` beside the repository, because the insight layer depends on it by path.
- `cargo deny` and `cargo vet` are not installed on the maintainer's machine; `mise run deny` runs the former when it is.
- `cargo check --target wasm32-unknown-unknown` and `--target aarch64-pc-windows-msvc` now cover the whole workspace, layer 2 included.

## What is reused from Holtmail

Holtmail (`~/Developer/holtmail`) already built most of the deterministic core, with tests and fixtures. Ported, with notices kept (QUESTIONS 15):

| Holtmail | Becomes | Changes |
| --- | --- | --- |
| `insight-code` and `data/code-keywords.toml` (12 languages, hard-negative rules, scoring, origin-bound line) | `extract-code`, `lexicon` concepts | reads `Prepared` instead of `InsightInput`; new negatives; machine-readable headers; purpose and expiry; grades set by the runner |
| `insight-links` and `data/link-actions.toml` | `extract-links` | plain-text links; magic link, approve and deny sign-in, pay, manage booking; destination facts |
| `insight-parcel` and `data/carriers.toml` | `extract-parcel`, `carriers` table | more carriers |
| `insight-unsubscribe` | `extract-unsubscribe` | reads `ListInfo` facts instead of raw headers |
| `insight-schemaorg`, `insight-pass` mapping (not their parsers, which go to `rinse-mail`) | `extract-structured` | typed input only |
| `insight` contract ideas (provenance, confidence, explain without content, caps, conformance and hostile corpus) | `bento-extract` | entities instead of items |
| `category`, `category-signals` rules | `classify-rules` evidence and the insight mapping | finer taxonomy |
| `category-data` (format, manifest), `category-domains` (signature check, keys, reload) | `domains` | FST lookup, more value types |
| `apps/category-builder` (Wikidata, UT1, gates, signing, workflow) | `apps/bento-builder` | brands, mail providers, link hosts |
| `holtmail-links` wrapper unwrapping rules | `extract-links` (`[[wrapper]]` in `data/links.toml`); the planned `link-hosts` table | data instead of code where possible |
| the 364-message precision corpus and labels | the seed of the corpus | converted to `MessageInput` cases |

Not reused: anything that parses MIME, HTML, JSON-LD or archives (`rinse-mail` owns parsing), the server, store and API code, and `people` (stays in the insight layer).

## How work is split across repositories

| Need | Where |
| --- | --- |
| parsing, normalized text, links with warnings, layout (footer, forward markers, button-likeness), typed header facts, schema.org, passes, invitation facts | `rinse-mail` worker and its `verify` (spec in ARCHITECTURE part 2, "What `rinse-mail` provides") |
| DMARC, DKIM, SPF results | Pellet `check-auth`, reduced to `SpamSummary` by the host |
| trust state (`Aligned`, `Relayed`, `Unverified`, `Unknown`) | `bento-trust`, passed to layer 2 as `SenderAuth` |
| building `bento_input::MessageInput` from `Rendered` + `MessageFacts` + trust | the insight layer's adapter (`insight-bento`, planned) |
| classes, entities, security grades, impersonation evidence, domain tables | layer 2 |
| categories as stored values, overrides, notification decisions, lock-screen policy, people, summaries | the insight layer |
| presence of the person's devices, "read elsewhere" | Baton signals in `rowboat`, turned into `PresenceSnapshot` by `rowboat` |
| storing insights, categories, overrides, people overrides, consent records; loading and updating signed table files | `app` and `rowboat` through their storage; bento verifies table bytes |
| push delivery, withdrawal pushes, the encrypted payload | `rowboat` |
| platform models and consent dialogs; UI ("why this category", "copy code", warnings) | `app` |
| the `Transport` for model endpoints, the vault holding endpoint secrets | `app` and `rowboat` |
