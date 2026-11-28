# bento-eval (`bento-eval`)

The corpus evaluation of bento ([EVALUATION](../../../docs/EVALUATION.md) "Metrics" and "The gate"). It reads the invented corpus with `bento_corpus::load_split`, analyzes every case with `bento::standard_with_brands` and the invented world's brands table (`bento_corpus::brands_table`, the analog of the signed brands table a host passes for real mail), scores the analysis against the case's labels, and prints the metrics, enforces the gate, rewrites the baseline, lists failures and writes the golden snapshot.

This is an app: it reads `corpus/` and writes `baseline.json`, `golden/analysis.jsonl` and the JSON report. Scoring, metrics, the gate and rendering are pure and deterministic; nothing touches the network, the clock or randomness. A full run over the 2,906 cases (2,381 train, 515 holdout, 10 regressions) takes about two seconds in a debug build.

## Commands

```sh
mise exec -- cargo run -p bento-eval -j 4 -- report [--json PATH] [--reveal] [--corpus DIR]
mise exec -- cargo run -p bento-eval -j 4 -- gate [--baseline PATH] [--corpus DIR]
mise exec -- cargo run -p bento-eval -j 4 -- baseline [--baseline PATH] [--corpus DIR]
mise exec -- cargo run -p bento-eval -j 4 -- failures --split train|holdout|regressions [--kind KIND] [--reveal] [--corpus DIR]
mise exec -- cargo run -p bento-eval -j 4 -- snapshot [--golden PATH] [--corpus DIR]
mise exec -- cargo run -p bento-eval -j 4 -- explain --id ID [--corpus DIR]
```

Defaults: the repository's `corpus/`, `apps/bento-eval/baseline.json`, `apps/bento-eval/golden/analysis.jsonl`. Exit codes: 0 done (gate passed), 1 gate failed, 2 usage or I/O error.

- `report` prints, per split (train, holdout, regressions): the class table (support, predicted at `Likely`, true positives, precision, recall, F1), accuracy, macro averages, the `unknown` and below-`Likely` rates; the entity table (true and false positives and negatives, precision and recall at any confidence and at `Likely`, grades equal to the label); the security counts; calibration; the family confusion matrix; one summary row per language, negative family and adversarial tag; failure counts per area. `--json PATH` also writes the whole report (`bento-eval/1`) as JSON. Holdout failures appear as counts; `--reveal` adds their ids.
- `gate` runs the three checks below and prints one `FAIL` line per broken check, `note` lines for baseline keys that are no longer defined, then `gate passed` or `gate failed: N checks`.
- `baseline` rewrites `baseline.json` from the current run. Change it only with a reason the maintainer sees in review.
- `failures` lists failing cases of one split, sorted by id, with the failing areas, expected and found classes (with the gate ceiling and confidence) and expected and found entity keys. `--kind` narrows to an area or group: `class`, `code` (with `code_purpose`), `link` (`security_link`, `action_link`), `unsubscribe`, `tracking`, `ref` (`ref_order`, `ref_booking`, `ref_ticket`, `ref_invoice`), `amount` (with `amount_role`), `date` (with `date_role`), `grade`, `security` (or `zero_tolerance`), `outcome`, `entity`, `any`, or any single metric name. Values are printed for train and regression cases only. Holdout is refused without `--reveal`; revealed, it shows ids, class names and counts, never values (EVALUATION "Split": revealed cases move to `train/` with a replacement drawn).
- `snapshot` rewrites `golden/analysis.jsonl`.
- `explain` prints, for one train or regression case, the analyzer's `explain` steps (component, rule, score, location, shape, table phrase) and every vote of the rules classifier (rule, class, score, zone). Holdout cases are refused (exit 2): they are never tuned against. Rule names, positions, scores, shapes and table phrases only, never message text or values.

## What is measured

Every case is scored on its labels (`bento_corpus::Labels`).

### Classes

- **Predicted** means bento's primary class at `Likely` or above (`unknown` never counts). Per class: precision = predicted and labelled / predicted.
- **Recalled** means bento's primary class equals the label at `Likely`, or at the gate ceiling when that is lower: a sensitive class from a sender that is not aligned, an `account.*` class in a message labelled as impersonation, or any sensitive class in a message labelled as impersonation whose sender itself poses as a brand (the corpus world's brands table reports `claim_display_name`, `lookalike_sender` or `lookalike_reply_to` for the input) may be recalled at `Possible` (TAXONOMY "Gates" 1 and 2 forbid more; the runner caps every sensitive class for such a sender). A brand named only in the subject, a heading, a link text or structured data lowers the ceiling of `account.*` classes only, as in the runner. A case labelled `unknown` is recalled when no class reaches `Likely`. Per class: recall = recalled / support. `accuracy` is the share of recalled cases.
- Macro precision averages the classes predicted at least once; macro recall the classes with support; macro F1 the classes with either. An F1 with one side undefined and the other defined is 0.
- `unknown` rate: primary `unknown`; below-`Likely` rate: no class at `Likely`.
- Confusion: labelled family against the family of bento's primary class at any confidence (`unknown` when nothing qualified).

### Entities

Exact match per case on sets of keys (an entity found twice counts once):

| Metric | Key |
| --- | --- |
| `code` | the code, ASCII uppercase |
| `code_purpose` | code and purpose (`sign_in`, `verify`, `transaction`, `reset`, `unknown`) |
| `security_link`, `action_link` | link index and action name (`LinkAction::is_security` decides the metric) |
| `unsubscribe` | presence |
| `tracking` | the compact uppercase number |
| `ref_order`, `ref_booking`, `ref_ticket`, `ref_invoice` | the value folded (`bento_text::fold_str`), uppercase, without spaces and hyphens |
| `amount`, `amount_role` | minor units and currency; and role |
| `date`, `date_role` | `yyyy-mm-dd`, with `Thh:mm` when labelled or found; and role |

A found amount or date without a role (`unknown`) states no role (EXTRACTION: "an amount without a role is `Possible`"): it counts for `amount` and `date` but is left out of the found side of `amount_role` and `date_role`, so it is no false positive there, while the labelled role still counts as missed. Labels never say `unknown`.

Precision and recall are computed at any confidence and at `Likely` and above. For codes and security links the share of matched entities whose grade equals the label's is reported. Imported Holtmail cases (`family = "holtmail"`) label no references, amounts, dates or code purposes, so those metrics skip them.

### Security (zero tolerance)

Counted in cases:

- `verified_wrong`: a `Verified` code whose value is not the labelled one (or with no labelled code), or a `Verified` security link on a link index the labels do not name as a security link.
- `verified_over_label`: a `Verified` code or security link that matches the label while the label's grade is `plausible` or `suspicious`. Not named in EVALUATION; added because an over-graded code is the attack EVALUATION's security metrics exist for, and `verified_wrong` read literally does not catch it.
- `verified_unsafe`: a `Verified` grade in a case that is adversarial (any `K1`–`K7` tag), labelled as impersonation, has a sender that is not aligned, or belongs to an unsafe negative family (`unaligned`, `impersonation`, `lookalike_host`, `lookalike_sender`, `link_lookalike`, `hidden_content`, `link_hidden`, `mixed_script_digits`, `suspicious_bucket`, `stale`, `forwarded`, `link_forwarded`, `image_only`).
- `promo_as_code_likely`: a code other than the labelled one at `Likely` or above in a `promo_code` negative. `promo_as_code_possible`: the same at `Possible` only, allowed in at most 0.5% of promo cases.
- `sensitive_unaligned`: a sensitive class (primary or secondary) at `Likely` or above from a sender that is not aligned.
- Reported only: `impersonation_unflagged`, an `account.*` class at `Likely` or above in a case labelled as impersonation (the brands table should flag and cap every one).

### Calibration

Per confidence level, the share of right answers, separately for primary classes (`unknown` excluded) and for found entities of the value metrics (`code`, links, `unsubscribe`, `tracking`, references, `amount`, `date`).

### Slices

Everything above per split (train, holdout, regressions), and within each split per language, per negative family (`none` for cases without one) and per adversarial tag.

## The gate

1. **Zero tolerance** on every split: `verified_wrong`, `verified_over_label`, `verified_unsafe`, `promo_as_code_likely`, `sensitive_unaligned` are 0; `promo_as_code_possible` is at most 0.5% of promo cases; no regression case fails in any area.
2. **Targets** on the holdout slices of `en` and `ru` (the languages out of draft):

   | Metric | Least |
   | --- | --- |
   | `code` precision and recall at `Likely` | 99.5%, 95% |
   | `security_link` precision and recall at `Likely` | 99%, 90% |
   | `tracking` precision and recall | 99.5%, 95% |
   | `ref_order`, `ref_booking` precision and recall | 98%, 85% |
   | `amount_role`, `date_role` precision; `amount`, `date` recall | 98%; 80% |
   | macro class precision | 95% |
   | per-class precision (classes predicted at least once), recall (classes with support) | 90%, 80% |
   | `person.direct` precision | 98% |
   | calibration of classes and of entities: `Certain`, `Likely` | 99.9%, 97% |

   A target whose metric is undefined on the slice (no labels; for a precision, nothing found) does not apply.
3. **Baseline**: no tracked rate drops by more than 0.5 percentage points against `baseline.json`.
4. **Events** (`run_events`, `events_failures`): `bento-events` and `bento-contacts::read_signature` run over every case of the split and of `corpus/events/`. Zero tolerance, over all of them: `events_untrusted` (a proposal for a case with a sender that is not aligned, a `Suspicious` verdict, a labelled impersonation, `negative = "unaligned"`, or the tags K1, K5, K6, K7) and `signature_untrusted` are 0. Every labelled case under `corpus/events/` gives exactly its `events` (kind, change, source, start, end, zone, confidence, and confirmation, place and title when labelled), its `events_withheld` and its `signature`; otherwise `Failure::Events`. `bento-eval events` prints the counts per source and withheld reason, and the failing ids with the first differing field name.

The golden snapshot is the fourth check of EVALUATION; it is a cargo test (`tests/snapshot.rs`), not part of the `gate` command.

## Files

`corpus/events/` holds the hand-written event and signature cases; only the events part reads them.


| File | What |
| --- | --- |
| `baseline.json` | Format `bento-eval-baseline/1`: the analyzer version (for the reviewer, never compared) and every tracked rate as a percentage with two decimals, keyed `<split>/<slice>/<metric>`. Slices `all` and `lang:<code>` carry `classes.accuracy`, `classes.macro_precision`, `classes.macro_recall`, `class.<id>.precision`/`.recall`, `entity.<kind>.precision`/`.recall`, `entity.<code|security_link>.precision_likely`/`.recall_likely`, `entity.<kind>.grade`, `calibration.<classes|entities>.<level>`; slices `negative:<family>` and `adversarial:<tag>` carry `classes.accuracy`, `entities.precision`, `entities.recall`. Only defined rates; higher is better for all. |
| `golden/analysis.jsonl` | One JSON line per case, sorted by id: `id`, `fp` (`analysis_fp`), `primary`, `confidence`, `kinds` (entity kinds in analysis order). Any change to any analysis (including a version string) changes a line, so output changes are visible in review. |

Both are generated from the current state and committed. Any change to an extractor, a classifier, a table, the lexicon, the taxonomy or the runner changes the analyzer version and therefore every `fp`: regenerate the snapshot with `BENTO_BLESS=1` in the same change, and the baseline when rates move.

## Privacy

Reports, the JSON report, the baseline, the snapshot and gate messages carry split, slice, class and metric names, case ids and numbers, never message text, addresses, hosts, codes, numbers or amounts. Only `failures` for train and regression cases prints values (the keys above), because those cases may be read when tuning. Holdout failures are counts unless `--reveal`, and never values.

## Public API (library `bento_eval`)

| Item | Guarantees |
| --- | --- |
| `analyzer() -> Result<Analyzer, EvalError>` | `standard_with_brands` with the corpus world's brands table: the analyzer every command, the snapshot and the load test use. |
| `brands() -> Result<Brands, EvalError>` | The corpus world's brands table, checked: what `analyzer()` runs with and what the class ceiling reads. |
| `run(dir) -> Result<Run, EvalError>`, `run_with(&Analyzer, &Split)` | Load (first only) and evaluate with `analyzer()`, scoring against `brands()`; `Run { analyzer, scored, report }`. Deterministic. |
| `evaluate(&Analyzer, &Split, &Taxonomy, &Brands)`, `score(case, split, &Analysis, &Taxonomy, &Brands) -> Scored` | Pure scoring; the brands table only decides whether the sender poses as a brand for the class ceiling. `Scored::failures()` names the failing areas. |
| `Scored`, `ClassScore`, `KindScore`, `Found`, `Security`, `SplitName`, `KINDS`, `CALIBRATED`, `IMPORTED_FAMILY` | The per-case result as described above. Keys in `KindScore` hold values: print them only for printable splits (`SplitName::values_printable`). |
| `Metrics`, `Counts`, `ClassCounts`, `KindCounts`, `SecurityCounts`, `Calibration` | Counts over a slice; rates are `None` when undefined. Serializable, no ids or values. |
| `Report`, `SplitReport`, `Report::flatten`, `percent`, `REPORT_FORMAT` | The metrics per split and slice; the tracked rates. |
| `gate`, `zero_tolerance`, `target_failures`, `targets`, `drops`, `Failure`, `Target`, `Baseline`, constants | The three gate checks; `Failure`'s `Display` carries names and numbers only. |
| `render_report`, `render_failures`, `RenderError`, `KIND_FILTERS`, `snapshot`, `snapshot_diff` | Text output and the snapshot, under the privacy rules above. |
| `default_corpus_dir`, `default_baseline_path`, `default_golden_path` | Paths relative to this crate's manifest directory. |
| `EvalError` | `Corpus`, `Bento`, `Taxonomy`, `Brands`; paths and rule names only. |

## Tests

`mise exec -- cargo test -p bento-eval -j 4`

- Unit tests: precision, recall and F1 with undefined sides; macro averages skip undefined classes; every zero-tolerance metric named in the gate output; the 0.5% promo allowance; a failing regression case blocks; targets apply to holdout `en` and `ru` only and skip undefined metrics; drops beyond half a point fail and vanished keys are noted; the baseline JSON round-trips and is byte-stable.
- `tests/score.rs`: entity matching (codes, purposes, links, references without case, spaces or hyphens), the class ceiling of the gates (`a_sender_posing_as_a_brand_caps_every_sensitive_class`: a display-name or lookalike-sender impersonator's `finance.statement` at `Possible` is recalled, a brand named only in the subject, an unlabelled case and a class that is not sensitive keep the `Certain` ceiling), imported cases skipping what they do not label, and one `vuln_*` test per security rule (`vuln_verified_wrong_code_value`, `vuln_verified_code_where_the_label_has_none`, `vuln_verified_link_on_a_link_the_label_does_not_name`, `vuln_verified_over_a_plausible_label`, `vuln_verified_on_an_adversarial_case`, `vuln_promo_code_as_code`, `vuln_sensitive_class_at_likely_from_an_unaligned_sender`), and amounts and dates without a role stating no role.
- `tests/render.rs`: `vuln_holdout_failures_are_refused_without_reveal`, `vuln_holdout_values_are_never_printed`, `vuln_reports_carry_no_content` (canary cases through the report, the JSON report, the baseline, the snapshot and gate messages), `vuln_holdout_subjects_never_reach_the_report` (the real corpus), `vuln_explain_refuses_holdout_cases` and `vuln_explain_prints_rule_names_without_content` (the binary, on the real corpus).
- `tests/props.rs` (proptest): counts add up for any expected and found keys; `Likely` counts never exceed counts at any confidence; rates stay within 0 and 1.
- `tests/gate.rs`: the zero-tolerance part of the gate over the real corpus.
- `tests/snapshot.rs`: the golden snapshot matches byte for byte (`BENTO_BLESS=1` rewrites it); its lines are sorted, unique and hold only the five fields.
- `tests/load.rs` (`#[ignore]`, run with `-- --ignored`): the whole corpus 50 times through one analyzer; no case changes its `analysis_fp`. Nothing measures time.

There is no conformance suite: this app implements no bento contract.

## State of the gate (2026-11-25, after the fifth round)

`bento-eval gate` passes: every zero-tolerance metric is 0 on train, holdout and regressions (`verified_wrong`, `verified_over_label`, `verified_unsafe`, `promo_as_code_likely`, `sensitive_unaligned`; `promo_as_code_possible` 0 of 254 and 0 of 60; `impersonation_unflagged` 0), every target holds on the English and Russian holdout, and no tracked rate dropped. The second round fixed two train shapes: a forwarded code below a forward marker line the content pipeline did not flag was classified `account.otp` (`classify-rules` algorithm 3 reads text forward markers), and a reset mail whose link text is a URL pointing elsewhere (K5 `text_href_mismatch`) gave no link, so a weak subject phrase won the class (`extract-links` algorithm 4 labels URL-text anchors from their block). The first round's last miss, English holdout `account.verify_email` precision (87.5%), was the second shape; holdout was never revealed. The baseline and the golden snapshot were rewritten in the same change. The second adversarial review (run algorithm 4, brands algorithm 2) changed no rate and no class, confidence or entity kind in the snapshot; only the analyzer version and the fingerprints moved, and both files were rewritten again.

The third round (run algorithm 5, `extract-code` algorithm 3, `extract-links` algorithm 5, three new regression cases) raised grade agreement on train from 162 to 237 of 334 security links and from 285 to 288 of 307 codes (holdout, read but never tuned against: 28 to 47 of 73 links, 54 of 60 codes unchanged); every other tracked rate stayed equal, and the baseline was rewritten. In the snapshot no primary class or confidence changed; 50 order, flight and lodging cases lost a text reference or amount that equals a structured one (the runner's merge rule, QUESTIONS 5), every fingerprint moved with the analyzer version, and the three regression cases were added. The class ceiling now also covers every sensitive class of a sender posing as a brand (QUESTIONS 38); no corpus case exercises it yet, so no rate moved. The review of the third round (`extract-links` algorithm 6, `extract-code` algorithm 4: reply, quoting and forward-prefixed subjects are not the sender's own, and a transaction phrase in an unflagged footer gives no `purpose_transaction_near`) added the four regression cases of `reg-subject-20261125.toml`, each failing on the code before it; no tracked rate changed, and in the snapshot only the fingerprints moved (2,902 to 2,906 rows), so the baseline and the snapshot were rewritten.

The fourth round (run algorithm 6, `extract-links` algorithm 7, `extract-code` algorithm 5, `extract-money` and `extract-dates` algorithm 2, `classify-rules` algorithm 4, lexicon `bento-lexicon/3` with the shared forward-marker and subject-prefix markers) changed no tracked rate, no zero-tolerance count and no train failure, and added no corpus case. In the snapshot every fingerprint moved with the analyzer version; no primary class or confidence changed, and 12 `delivery.shipment` cases (7 train, 5 holdout) lost one of their two `tracking` entities: the text reading of a number the structured parcel also carries, which the runner now drops (structured values win, run algorithm 6). The eval already counted that number once, so tracking stayed at 153 of 153 on train and 32 of 32 on holdout. The baseline (only its analyzer string changed) and the snapshot were rewritten. The review of the fourth round (a sign-in or reset phrase beside a code withholds `purpose_transaction_near`, within `extract-code` algorithm 5) changed no analysis of the corpus: the JSON report, the train failure list and the snapshot stayed byte-identical, so neither file changed.

The fifth round (`extract-refs` and `extract-parcel` algorithm 2: both stop own text at an unflagged text forward marker line; `classify-rules` refuses `Markers` concepts in a rule with `marker_concept`) changed no tracked rate and no primary class, confidence or entity kind in the snapshot; only the fingerprints and the baseline's analyzer string moved, and both files were rewritten.

Still below what a reader may expect, though no target is broken: `amount_role` and `date_role` recall (most amounts and dates carry no role), `code_purpose` (~85%: `extract-code` never says `verify`), Russian `marketing.newsletter`, `marketing.survey` and `delivery.shipment` that stay at `Possible`, and imported Holtmail cases in draft languages.

## Provenance

Written for bento. The shape (precision and recall per extractor against hand-labelled invented cases, a committed golden snapshot rewritten by an environment variable) follows Holtmail's `crates/insights/tests/corpus.rs` and `tests/golden.rs`, the maintainer's own project under MIT OR Apache-2.0; no code is ported.
