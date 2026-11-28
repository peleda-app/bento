# Agent guide

Read [docs/RULES.md](docs/RULES.md) first: the rules of every repository of the workspace, synced from dojo. Then [docs/PLAN.md](docs/PLAN.md) and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), then [docs/SECURITY.md](docs/SECURITY.md) before touching anything that grades a code or a link as safe to show or grants a message attention, and [docs/PRIVACY.md](docs/PRIVACY.md) before touching summaries or anything that sends text to a model. [docs/TAXONOMY.md](docs/TAXONOMY.md), [docs/EXTRACTION.md](docs/EXTRACTION.md), [docs/DATA.md](docs/DATA.md) and [docs/NOTIFY.md](docs/NOTIFY.md) are the specifications; [docs/EVALUATION.md](docs/EVALUATION.md) says how every change to classification and extraction is measured; [docs/MODELS.md](docs/MODELS.md) is the research on language models; [docs/INTEGRATION.md](docs/INTEGRATION.md) is what the hosts provide. [docs/DECISIONS.md](docs/DECISIONS.md) records what was decided and why; [docs/QUESTIONS.md](docs/QUESTIONS.md) lists what the maintainer still has to decide.

bento is the one repository for understanding mail. Given a message `rinse-mail` has turned into the safe document model and checked facts, and Pellet's verdict, it says what the message is, extracts what the person needs from it with security grades, and decides what to do about it: trust, notifications, categories, people, summaries. It never parses raw message bytes, never runs a language model of its own and has no I/O of its own. Its users are `app` and `rowboat`, which compose it, store its outputs and deliver notifications.

Status: classification and extraction (two contracts, `input`, `text`, `lexicon`, `taxonomy`, `brands`, `run`, eight extractors, the rules classifier, the `bento` facade, the corpus apps) pass the corpus gate; the insight layer (insight phases 0 to 8 of PLAN, as libraries) is built; calendars and contacts from mail (`events`, `contacts`, calendar facts in `input`, `corpus/events/`, three fuzz targets; [docs/CALENDARS-CONTACTS.md](docs/CALENDARS-CONTACTS.md)) are built and not wired into any host yet; the `domains` crate, the signed tables, `apps/bento-builder`, fuzz targets for layer 2's analyzer and extractors and the replacement of insight's extractors by layer 2 (PLAN "Replacing insight's extractors") are not; nothing is published. Run `mise run check` before considering a change done; while iterating, run `mise run check-fast` (`cargo fmt`, clippy over the workspace with all features, and `cargo nextest run` for the workspace packages changed against `HEAD`, or `CHECK_FAST_BASE`, and their dependents; no fuzz workspace, doctests, release load tests, platform checks, corpus gate or dojo) and the full check once at the end. The full check runs the tests through `cargo nextest run --workspace --all-features` (`.config/nextest.toml`: no retries, slow tests reported after 60 s and killed after 5 minutes) plus `cargo test --workspace --all-features --doc`. Builds go through `sccache` from mise (`RUSTC_WRAPPER`, a local cache capped at 30 GB, `CARGO_INCREMENTAL=0`; not in CI, where `CI` is set); dependencies build without debug info. License: MIT OR Apache-2.0; contributions are signed off with the DCO.

## Layers

```
rinse-mail ──► Rendered + MessageFacts ──► 1. input boundary ──► 2. classification and extraction ──► 3. insight
               (sandboxed worker)            bento-insight-view       bento-run Analyzer:                 trust, notify,
                                             ──► bento-input           extract-*, classify-rules           people, summaries,
                                             (MessageInput, verify)    ──► Analysis                        categories, runner
```

1. **Input boundary.** `bento-input` is layer 2's only input: a small checked value type, re-verified by `bento_input::verify`. Layer 2 (`input`, `text`, `lexicon`, `taxonomy`, `brands`, `extract*`, `classify*`, `run`, `bento`, the apps) depends on nothing in Peleda: never on `rinse` and never on an insight crate.
2. **Classification and extraction.** Deterministic rules, multilingual lexicons and (later) signed offline domain tables give classes, entities and security grades.
3. **Insight.** `insight-view` builds `MessageView` from `rinse-mail`'s `Rendered` and `MessageFacts`; `trust`, the `insights` runner with insight's own extractors (to be replaced by layer 2), `category`, `people`, `notify`, `summary*` and `model-remote` turn it into what the person sees and hears. Only this layer depends on `rinse` (open, by path `../rinse`).

## Layout

- `crates/*`: contracts, implementations and libraries of all three layers
- `apps/bento-corpus`, `apps/bento-eval`: the corpus tools, the only binaries
- `corpus/`: the invented evaluation corpus (train, holdout, regressions, events)
- `fuzz/`: fuzz targets (insight's four, `events_text`, `events_facts`, `contacts`), own workspace and nightly
- `docs/`: project-wide docs; every crate and app also has its own `docs/README.md`

Crate directories drop the prefix, package names keep it: `crates/extract-code` is `bento-extract-code`, `crates/insight-view` is `bento-insight-view`, the facade `crates/bento` is `bento`.

## Rules for this repository

- **Never parses raw message bytes.** Input is checked text, links and typed facts. The only parsers are `model-remote` reading capped JSON responses of the person's model endpoint (its text then goes through `verify_summary`) and the dev-time reader of Holtmail's invented `.eml` files in `apps/bento-corpus`, which no library links.
- **Precision over recall for security.** A code, a sign-in link or a reset link is `Verified` only when every rule in EXTRACTION "Security grades" holds; only `Verified` codes may reach a lock screen or a one-tap copy, and never a transaction code.
- **Trust before privilege.** Grades, VIP, time-sensitive alerts, quiet-hours breakthrough and one-click unsubscribe need an aligned sender (`SenderAuth`, `TrustState`); a display name, `From` alone, brand words or facts only the content worker vouches for grant nothing.
- **Model output never steers.** Summaries are display text; no model decides whether to notify, how to categorize, what to click, or produces a code, a link or a grade. External endpoints are off by default and need consent per account, provider and URL.
- **Every decision is versioned.** Embedded data files are hashed into their component's `version()`; any output change of layer 2 changes the golden snapshot (`apps/bento-eval/golden`) and the insight runner's golden snapshot, which are rewritten in the same change with a version bump.
- **The corpus gate holds.** A change to classification or extraction keeps `bento-eval gate` green; holdout cases are never tuned against; labels change only in their own reviewed change.
- **Fixtures are invented**, on `example.com`, `example.org`, `example.net` and the reserved `.example` and `.test` names, with invented brands and people.
