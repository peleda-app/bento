# corpus

bento's evaluation corpus: invented messages as `bento_input::MessageInput` values with labels, in TOML (format `bento-corpus/1`, documented in [apps/bento-corpus/docs/README.md](../apps/bento-corpus/docs/README.md)). Every message, brand, person, domain, code and number here is invented; every domain is reserved for documentation and testing (`.example`, `.test`, `example.com`, `example.org`, `example.net`). No real mail, ever, not even "anonymized" (EVALUATION "Corpus").

## What is here

| Path | What |
| --- | --- |
| `train/<group>-<lang>.toml` | Generated cases bento may be tuned against: one file per template group and language (`account-otp-en.toml`, `delivery-shipment-ru.toml`, `adversarial-k5-en.toml`, ...). |
| `holdout/<group>-<lang>.toml` | The generated holdout: read only by the corpus gate, never tuned against. |
| `train/holtmail-<prefix>-<lang>.toml` | Cases imported from Holtmail's invented insight corpus (always in `train/`). |
| `events/` | Hand-written event and signature cases (`events-en.toml`, `events-ru.toml`, `events-attacks.toml`, 2026-11-28) with calendar facts and `events`, `events_withheld` and `signature` labels; checked by `bento-corpus check`, scored only by the events part of `bento-eval gate`, never in train, holdout or regressions (EVALUATION "Events"). |
| `regressions/` | Hand-written regression cases `reg-<area>-<yyyymmdd>-<n>` (EVALUATION "Regression policy"), never in holdout and never touched by `generate`. `reg-adversarial-20261125.toml` holds the three cases of the 2026-11-25 adversarial review (K1, K3, K4); `reg-grade-20261125.toml` three honest cases of the third corpus tuning round whose reset link, magic link (ru) or code reaches `Verified` only with an agreeing own subject; `reg-subject-20261125.toml` four cases of the review of that round that were once `Verified` (a forward, a reply and a quoting message whose subject must not lift the grade, and a sign-in code beside another brand with a payment phrase in an unflagged footer, K1); a failure in any of them blocks the gate. |

Counts (seed 20261125): 2,582 generated cases (2,067 train, 515 holdout; 1,291 in English, 1,291 in Russian), 44.5% hard negatives, 270 adversarial cases tagged K1 to K7, 28 classes of taxonomy 1.0; plus 314 imported Holtmail cases in 12 languages and 10 regression cases. `bento-corpus check` prints the full table per class, language, negative family and adversarial tag.

## Regenerating

The generated files are written by `apps/bento-corpus` from its templates and a seed; never edit them by hand.

```sh
mise exec -- cargo run -p bento-corpus -j 4 -- generate            # seed 20261125
mise exec -- cargo run -p bento-corpus -j 4 -- import-holtmail ../../holtmail/crates/insights/tests/corpus
mise exec -- cargo run -p bento-corpus -j 4 -- check
```

The same seed and templates give byte-identical files; a test (`committed_corpus_is_the_generator_output`) fails when the committed files differ from the generator, so a template change and the regenerated corpus land together. `generate` removes stale generated files and keeps `holtmail-*.toml`; `import-holtmail` replaces only `holtmail-*.toml`.

## The holdout rule

Every generated case belongs to a stratum: its primary class, its language and its negative family (`-` for none). In each stratum of `n` cases, the `round(n / 5)` cases (half up) with the lowest 64-bit FNV-1a hash of their id are holdout; the rest are train. The rule depends only on ids and strata, so it is stable across regenerations and independent of file order. `bento-corpus check` verifies that `holdout/` holds exactly these cases. `bento-eval` prints holdout failures in detail only with `--reveal`, and never their values. A revealed case is meant to move to `train/` with a replacement drawn, which this hash rule cannot express yet (EVALUATION "Split", QUESTIONS 49).

## Labels

Labels say what a careful human wants bento to give, following EXTRACTION "Security grades" as intent: a code or security link from an aligned, clean, fresh sender in an `account.*` message is `verified`; adversarial and unaligned cases never are. Templates marked `hard = true` are those where it is unclear whether bento should find the value. Imported Holtmail cases (`family = "holtmail"`) label classes, codes, links, tracking numbers and unsubscribe only; their references, amounts and dates are not labelled and their code purpose is unset.
