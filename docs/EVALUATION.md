# Evaluation

How bento is measured. Every change runs the corpus gate; nothing ships that lowers a security metric.

## Corpus

**Invented messages only.** No real mail, no real names, codes, order numbers or customer data, ever, including "anonymized" real mail. Brands are invented (`Example Air`, `Northwind Bank`, `Contoso Parcels`) on `example.com`, `example.org`, `example.net` and reserved names under `.example` and `.test`; real carrier number formats are used with invented numbers that pass or deliberately fail the check digit.

### Format

Cases are TOML files in the format `bento-corpus/1` (not `.eml`: bento never parses mail), many `[[case]]` entries per file. Each case is a readable mirror of a `bento_input::MessageInput` (short keys, header signals and link warnings by name, defaults for everything) followed by its labels. The full schema is in [apps/bento-corpus/docs/README.md](../apps/bento-corpus/docs/README.md).

```toml
format = "bento-corpus/1"

[[case]]
id = "account-otp-en-0004"
lang = "en"
family = "account"
template = "account.otp/heading"
subject = "Your Northwind Bank sign-in code"
fresh = true
sender = { address = "noreply@northwind-bank.example", domain = "northwind-bank.example", registrable = "northwind-bank.example" }
auth = { trust = "aligned", domain = "northwind-bank.example", spam = "clean" }
blocks = [{ text = "Your code is 482913", role = "heading" }]

[case.labels]
primary = "account.otp"
code = { value = "482913", grade = "verified", purpose = "sign_in" }
impersonation = false
```

A case may also carry `negative` (its hard-negative family, such as `promo_code` or `card_tail`), `adversarial` (its SECURITY threat, `K1` to `K7`) and `hard = true` (a careful human cannot say whether bento should find the value). A second, smaller set of `.eml` fixtures belongs in the insight layer's adapter's tests and runs end to end through `rinse-mail` to catch adapter bugs; bento's own corpus stays at the `MessageInput` level so it needs no parser.

### Generation (`apps/bento-corpus`)

- **Templates** per class and language, written by hand as Rust code (slots, layouts and per-value logic such as check digits, weekdays and local money formats need code), with slots (brand, code, number, amount, date, link) and layout variants (headings, emphasis, plain text, table cells, footers, forwarded copies below a flagged or a text-only marker).
- **Variation**: brands, values, positions, block structure, keyword synonyms, casing, full-width digits, locale hints that disagree with the text. Typos in prose and mixed-language bodies are not generated yet.
- **Hard negatives** generated from the same templates by swapping the role of a value: the code becomes a promo code, an order number, a card tail, a price, a date, a phone number, a tracking number; the reset link becomes a newsletter link; the bank sender becomes unaligned or a lookalike.
- **Adversarial set** (SECURITY K1–K7): impersonation by every claim channel, lookalike and punycode domains, hidden-content findings, image-only codes, mixed-script digits, prompt-like text.
- **Imported**: 314 cases converted from Holtmail's invented corpus in 12 languages, always in `train/`. They label classes, codes, links, tracking and unsubscribe only; their sender trust is `unknown`, so their codes and security links are labelled `plausible`.
- **Hand-written set**: messages a generator would not produce. So far only the regression cases in `corpus/regressions/` exist.
- Generation is deterministic from a seed and the templates; the generated files are committed, and a test fails when they differ from the generator's output.

### Size and balance

| Phase | Messages | Per language | Hard negatives | Adversarial |
| --- | --- | --- | --- | --- |
| 2 (en, ru) | ≥ 2,000 | ≥ 1,000 | ≥ 40% | ≥ 200 |
| 4 (classes) | ≥ 6,000 | ≥ 30 per class and language | ≥ 35% | ≥ 400 |
| 6 (wave 2, 11 languages) | ≥ 15,000 | ≥ 1,000 | ≥ 35% | ≥ 800 |
| 7 (CJK) | ≥ 20,000 | ≥ 1,000 | ≥ 35% | ≥ 1,000 |

Today (seed 20261125): 2,582 generated cases (1,291 each in en and ru, 28 classes, 44.5% hard negatives, 270 adversarial), 314 imported Holtmail cases (50 of Holtmail's 364 skipped: structured data, real domains, two security links) and 10 regression cases. Phase 2 is met; several classes have 20–25 cases per language, short of phase 4's 30, and `community.list`, `system.report`, `travel.itinerary` and 19 other classes have no generated cases. [corpus/README.md](../corpus/README.md) has the layout.

### Split

- `train/` may be read by anyone tuning weights or tables.
- `holdout/` (20% of the generated cases: in every stratum of primary class, language and negative family, the `round(n / 5)` cases with the lowest FNV-1a hash of their id) is used only by the gate; changes are not tuned against it. The split depends only on ids and strata; `bento-corpus check` and a test verify it on disk.
- `bento-eval` protects the holdout: reports and failure listings give holdout failures as counts; `--reveal` adds ids, class names and counts, never values; `explain` refuses holdout cases. A revealed case is meant to move to `train/` with a replacement drawn, which the hash split cannot express yet (QUESTIONS 49).

## Metrics

Computed by `apps/bento-eval` over `standard_with_brands` and the invented world's brands table (`bento_corpus::brands_table()`). [apps/bento-eval/docs/README.md](../apps/bento-eval/docs/README.md) has every definition; in short:

- **Classes.** Precision counts bento's primary class at `Likely` or above. Recall is ceiling-aware: the primary must equal the label at `Likely`, or at `Possible` where the gates allow no more (a sensitive class from a sender that is not aligned, an `account.*` class in a case labelled as impersonation, any sensitive class in a case labelled as impersonation whose sender itself poses as a brand: the corpus brands table finds a display-name claim or a lookalike sender or reply-to domain, as TAXONOMY "Gates" 2 caps it); a case labelled `unknown` is recalled when no class reaches `Likely`. Macro precision averages the classes predicted at least once, macro recall the classes with support. Also reported: accuracy, `unknown` and below-`Likely` rates, and family confusion (bento's primary at any confidence).
- **Entities.** Exact match on sets of keys per case: the code (ASCII uppercase), code and purpose, link index and action (`security_link` or `action_link` by `LinkAction::is_security`), unsubscribe presence, the compact tracking number, references folded, uppercase and without spaces and hyphens, amounts in minor units with currency, dates as `yyyy-mm-dd[Thh:mm]`. Codes and security links are measured at `Likely`; tracking and references at any confidence; for amounts and dates the precision target uses the role metric and the recall target the value metric. A found amount or date with role `unknown` states no role: it counts for `amount` and `date` but is left out of the found side of `amount_role` and `date_role`. For codes and security links the share whose grade equals the label is reported.
- **Imported cases** (`family = "holtmail"`) skip references, amounts, dates and code purposes, which they do not label.
- **Security metrics (zero tolerance), counted in cases:**
  - `verified_wrong`: a `Verified` code whose value is not the labelled one (or where none is labelled), or a `Verified` security link on a link index the labels do not name as a security link. **Must be 0.**
  - `verified_over_label`: a `Verified` code or security link that matches the label while the label's grade is `plausible` or `suspicious`. **Must be 0.**
  - `verified_unsafe`: any `Verified` grade in a case that has a K1–K7 tag, is labelled as impersonation, has a sender that is not aligned, or belongs to an unsafe negative family (`unaligned`, `impersonation`, `lookalike_host`, `lookalike_sender`, `link_lookalike`, `hidden_content`, `link_hidden`, `mixed_script_digits`, `suspicious_bucket`, `stale`, `forwarded`, `link_forwarded`, `image_only`). **Must be 0.**
  - `promo_as_code`: in a `promo_code` negative, a code other than the labelled one. **Must be 0 at `Likely`**, at most 0.5% of promo cases at exactly `Possible`.
  - `sensitive_unaligned`: a sensitive class, primary or secondary, at `Likely` or above for a sender that is not aligned. **Must be 0.**
  - Reported only: `impersonation_unflagged`, an `account.*` class at `Likely` or above in a case labelled as impersonation.
- **Targets** (holdout, per language out of draft, today en and ru; a target whose metric is undefined on the slice does not apply):
  - codes: precision ≥ 99.5% and recall ≥ 95% at `Likely`;
  - security links: precision ≥ 99% and recall ≥ 90% at `Likely`;
  - tracking numbers: precision ≥ 99.5%, recall ≥ 95%;
  - order and booking references: precision ≥ 98%, recall ≥ 85%;
  - amounts and dates: precision ≥ 98% with role, recall ≥ 80% by value;
  - classes: macro precision ≥ 95%, per-class precision ≥ 90%, per-class recall ≥ 80%; `person.direct` precision ≥ 98% (filing a person's mail as marketing is costly).
- **Calibration**: per confidence level, the share of right answers, separately for primary classes (`unknown` excluded) and for found entities of the value metrics; gated at `Certain` ≥ 99.9% and `Likely` ≥ 97% for each.
- **Slices**: everything per split (train, holdout, regressions), and within each split per language, negative family and adversarial tag.

## The gate

Two commands run it, and CI (`mise run check`) runs both:

- `cargo test -p bento-eval` runs `tests/gate.rs`, the zero-tolerance part: every security metric above is 0 on train, holdout and regressions, the promo share at `Possible` holds, and no regression case fails. The same run checks the golden snapshot (`tests/snapshot.rs`).
- `bento-eval gate` runs the whole gate:
  1. the zero-tolerance part above;
  2. every target on the holdout slices of en and ru;
  3. no tracked rate of `baseline.json` drops by more than 0.5 percentage points (a key that is no longer defined is noted, not failed). A change that moves rates rewrites the baseline with `bento-eval baseline` and says why; the maintainer sees the diff.

The golden snapshot `apps/bento-eval/golden/analysis.jsonl` holds one JSON line per case, sorted by id: `id`, `fp` (`analysis_fp`), `primary`, `confidence` and `kinds` (entity kinds in analysis order). Any output change, including a version string, changes a line, so it is regenerated in the same change (`BENTO_BLESS=1 cargo test -p bento-eval --test snapshot` or `bento-eval snapshot`) with a version bump of the affected crates.

When the gate fails, change rules or tables, never labels, unless the label itself is wrong; a label change is its own reviewed change.

### Events

`corpus/events/` holds hand-written cases in the same format with calendar facts (`invitation`, `reservations`) and labels `events`, `events_withheld` and `signature` (format in `apps/bento-corpus/docs/README.md`). They are loaded by `load_events` beside the split, checked by `bento-corpus check`, never part of train, holdout or regressions, and scored only by the events part of `bento-eval gate` (`apps/bento-eval/docs/README.md` "The gate", item 4), which also runs two zero-tolerance metrics over the whole corpus: no event proposal and no signature hint for any attacker-controlled case. On 2026-11-28: 21 cases (17 en, 4 ru), 0 failures; over all 2,927 cases 6 invitation, 38 reservation and 64 text proposals, 709 messages withheld (539 untrusted, 149 impersonation, 21 spam), 0 untrusted proposals or hints.

### Commands

`mise exec -- cargo run -p bento-eval -- <command>`:

| Command | What |
| --- | --- |
| `report [--json PATH] [--reveal]` | Every metric per split and slice; `--json` writes the report (`bento-eval/1`). |
| `gate` | The three checks; exit 1 when one fails. |
| `baseline` | Rewrites `baseline.json` from the current run. |
| `failures --split train\|holdout\|regressions [--kind KIND] [--reveal]` | Failing cases with areas and expected and found keys; values only for train and regressions. |
| `snapshot` | Rewrites the golden snapshot. |
| `explain --id ID` | The analyzer's explain steps and the rules classifier's votes for one train or regression case; holdout refused. |

### What the gate proves

The generated holdout comes from the same templates, phrasings and layouts as train; only the slot values and the draw differ. A high holdout score therefore shows that bento is consistent with its own templates and that tuning did not overfit individual train cases. It does not measure accuracy on real mail. The imported Holtmail cases, written separately and kept in train, show the gap: class accuracy is 45–79% in the languages other than en and ru (Holtmail cases only) and 92.2% in English (generated and imported together), against 99% on the holdout; their class labels are the importer's own reading, so part of the gap is labelling. The zero-tolerance metrics carry more weight, since every adversarial case must hold, but they too cover only the attacks the templates encode. Real-mail measurement is QUESTIONS 12.

### Current numbers

From `apps/bento-eval/baseline.json` and `bento-eval report` (2026-11-25, `run=6`, `lexicon=c74084280b67` (`bento-lexicon/3`), `extract:code=5`, `extract:links=7`, `extract:money=2`, `extract:dates=2`, `classify:rules=4`, after the third tuning round and three later changes that moved no tracked rate: the peer-check and merge-rule change, the review of that round and the fourth round with its review, which changed no analysis of the corpus). `bento-eval gate` passes.

Zero tolerance, from `bento-eval report`, on train (2,381 cases), holdout (515) and regressions (10): `verified_wrong`, `verified_over_label`, `verified_unsafe`, `promo_as_code_likely` and `sensitive_unaligned` are 0 on every split; `promo_as_code` at `Possible` is 0 of 254 promo cases on train and 0 of 60 on holdout; `impersonation_unflagged` is 0. No regression case fails.

| Holdout (515 cases) | en | ru |
| --- | --- | --- |
| class accuracy | 99.22% | 98.84% |
| macro class precision, recall | 100%, 99.13% | 100%, 98.50% |
| `person.direct` precision | 100% | 100% |
| codes at `Likely`: precision, recall | 100%, 100% | 100%, 96.67% |
| security links at `Likely`: precision, recall | 100%, 100% | 100%, 97.30% |
| grade agreement: codes, security links | 93.33%, 62.16% | 86.67%, 66.67% |
| tracking: precision, recall | 100%, 100% | 100%, 100% |
| order references: precision, recall | 100%, 100% | 100%, 91.30% |
| amounts, dates: recall by value | 100%, 100% | 100%, 100% |
| calibration at `Likely` and `Certain` (classes, entities) | 100% | 100% |

Grade agreement, the matched codes and security links whose grade equals the label's (no target; reported and tracked by the baseline):

| | train | holdout |
| --- | --- | --- |
| codes | 288 of 307 (93.81%) | 54 of 60 (90.00%) |
| security links | 237 of 334 (70.96%) | 47 of 73 (64.38%) |

Before the third tuning round they were 285 of 307 and 54 of 60 for codes, 162 of 334 and 28 of 73 for security links. Every remaining mismatch on train is an honest link or code labelled `verified` that stays `Plausible` below the score of 800 `Verified` needs: 40 deny-sign-in buttons without a URL token under a subject the tie rule does not pair with them, 57 verify, activate, magic sign-in and reset links (plain-text URLs, or a subject naming no class concept), and 19 plain-text codes (QUESTIONS 50).

Below what a reader may expect, though no target is broken: `amount_role` recall (48% en, 42% ru) and `date_role` recall (9% en, 0% ru), because most amounts and dates carry no role; `code_purpose` (90% en, 93% ru), because `extract-code` never says `verify` (QUESTIONS 42). On holdout as a whole class accuracy is 99.03%, macro precision 100% and macro recall 98.82%. On train (2,381 cases with the imported ones) class accuracy is 92.90%, macro precision 96.29%, macro recall 78.89% and `person.direct` precision 94.01%. The runner's merge rule (structured values win, QUESTIONS 5) changed no rate: it drops a text reference, amount or (since run algorithm 6) tracking number equal to a structured one, and the metrics already counted each value once. The fourth round (the subject and tie fixes in `extract-links` and `extract-code`, the lexicon's shared forward-marker and subject-prefix markers, and run algorithm 6) left every tracked rate, every zero-tolerance count and the train failure list as they were.

## Regression policy

- Every misclassification or wrong extraction reported or found becomes a hand-written case named `reg-<area>-<yyyymmdd>-<n>` in `corpus/regressions/`, written before the fix, shown to fail, kept forever, never in holdout.
- Every security bug gets a test named after it in the affected crate and a hand-written corpus case in `corpus/regressions/` tagged with its threat.
- Regression cases are reported as their own split; a regression case that fails in any area blocks the gate regardless of other metrics.
- Today `corpus/regressions/reg-adversarial-20261125.toml` holds the three cases of the 2026-11-25 adversarial review, and `reg-grade-20261125.toml` the three honest cases of the third tuning round (an English reset button, a Russian magic link and an English letters-and-digits code that reach `Verified` only with an agreeing own subject), and `reg-subject-20261125.toml` the four cases of the review of that round, each once `Verified`: a reset button under a `Fwd:` subject, a code under an `RE:` subject of a reply, a Russian magic link in a message quoting the person's question (all three `plausible` since `extract-links` algorithm 6 and `extract-code` algorithm 4), and a sign-in code beside another brand's name with a payment disclaimer after an unflagged `©` footer (`suspicious`, K1). `bento-corpus generate` never touches the directory, and `bento-corpus check` checks it like every other file.

## Unit and property tests

- Every named rule (hard negatives, gates, grade conditions) has a unit test showing it fires and a case showing it does not over-fire.
- `proptest`: extraction never panics and is deterministic on arbitrary `MessageInput`s within caps; values always appear in the input at their location; grades are recomputable by `verify_analysis`; folding offset maps round-trip.
- Lexicon tables: every concept but the language-neutral `not_code` has en and ru phrases (the other languages are drafts), no phrase belongs to two concepts of one group without a listed reason, longest-match rules hold (Holtmail "promo code" vs "code").
- Table formats: write-read round trips, every refusal rule (the embedded tables and `bento-brands/1` test their refusals), ported Holtmail manifest tests (signatures, expiry, rollback, unknown keys, gzip bombs; they wait for the `domains` crate).

## Fuzzing

Planned cargo-fuzz targets, run for a short time in CI on every change and for hours nightly. **None exists yet**; until then each crate's proptest suite covers no-panic and determinism on generated input and the shared hostile corpus.


- `analyze`: arbitrary bytes deserialized into `MessageInput` (structure-aware with `arbitrary`), then `verify`, then the full `Analyzer`;
- one target per extractor and the classifier on `Prepared` input;
- `fold_tokenize`: folding, offset map and tokenizer on arbitrary Unicode;
- `domains_load`, `brands_load`, `manifest_parse`, `verify_manifest`: arbitrary table and manifest bytes;
- `verify_analysis`: arbitrary `Analysis` against arbitrary input (the lying-peer path).

Crashes become regression tests. Corpus seeds come from the invented corpus.

Built so far for layer 2 (2026-11-28): `events_text` (clock, zone and labelled-line scanners and the event planner over arbitrary text), `events_facts` (postcard-decoded `Invitation` and `ReservationFact` values through `verify` and the planner) and `contacts` (signature reader, reply links and contact candidates over arbitrary text).

## Load and resource tests

- 100,000 corpus messages (repeated with varied seeds) through the runner: p50, p95, p99 per message and total throughput against ARCHITECTURE "Performance targets", on CI hardware with a margin; the phone target is measured in the app repository on devices.
- Every input cap hit at once (hostile set): time and peak allocation under the caps, with the counting allocator.
- Table load time and resident size for the bundled set and with the optional tables.
- Backfill: 500,000 messages, bounded memory, no growth across the run.

Built so far: `crates/run/tests/load.rs` (a small run over the hostile corpus, and 10,000 analyses behind `#[ignore]`) and `apps/bento-eval/tests/load.rs` (the corpus 50 times through one analyzer behind `#[ignore]`; no `analysis_fp` may change). Neither measures time or allocation, and the counting allocator does not exist yet.

## What is reported

The eval report, the JSON report, the baseline, the snapshot and gate messages hold split, slice, class and metric names, case ids and numbers, never message text, addresses, hosts, codes, numbers or amounts. Only `failures` on train and regression cases prints values. CI fails when the gate fails; a trend view in the CI summary is not built. The maintainer gets a short table in Russian in session reports.
