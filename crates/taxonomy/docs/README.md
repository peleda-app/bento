# bento-taxonomy

The versioned class registry of bento. It says which classes a message can get, their stable ids and numeric codes, which ones are sensitive, and how each maps onto the insight layer's kind and topics. The specification is [`docs/TAXONOMY.md`](../../../docs/TAXONOMY.md); this crate is its machine-readable form.

Library crate: pure, no I/O, no clock, no randomness. The only global is the `OnceLock` holding the parsed embedded table.

## Public API

| Item | Guarantee |
| --- | --- |
| `TAXONOMY_VERSION: &str = "1.0"` | Equal to `version` in `data/taxonomy.toml` (a test checks it). Consumers store it with every result; it joins `analysis_fp`. |
| `ClassId` | A checked string: `unknown`, or `family.subtype` where each part matches `[a-z]+(_[a-z]+)*`, at most 48 bytes. `new(&str) -> Option<ClassId>` never panics. `unknown()`, `as_str()`, `family()` (the part before the dot, `unknown` for `unknown`), `is_unknown()`. Serialized as a plain string; deserializing a string of the wrong shape fails. A `ClassId` only promises the shape: ids from a newer build keep their value. |
| `ClassDef` | One class: `id`, `code: u16`, `family`, `sensitive`, `definition`, `kind: KindHint`, `topics: Vec<Topic>`, `deprecated: Option<String>`, `successor: Option<ClassId>`. |
| `KindHint` | `Personal`, `List`, `Bulk`, `Notification`; names equal to insight's `MessageKind`. |
| `Topic` | `Purchases`=0, `Travel`=1, `Finance`=2, `Health`=3, `Social`=4, `Jobs`=5, `Events`=6, `Government`=7. `bit()` and `name()` equal insight's (and Holtmail's) `Topic`; persisted, append-only. `is_sensitive()` is true for finance, health and government. |
| `Taxonomy::embedded()` | The built-in table, parsed once; `Err` only if the shipped table is broken (a test makes sure it is not). |
| `Taxonomy::parse(&str)` | Parses and checks a table; deterministic, never panics, refuses text over 1 MiB. |
| `version()` | The table's `major.minor`. |
| `fingerprint()` | 16 hex digits of the BLAKE3 hash of the table text; changes with any edit. For `analysis_fp`. |
| `get(&ClassId)` | The row for that id, retired or not; `None` for ids this table does not know. |
| `by_code(u16)` | The row for that code; `None` if unknown. |
| `resolve(&ClassId)` | The current class: the row itself, or the end of its successor chain (at most 16 hops). `None` for unknown ids. |
| `classes()` | Every row in code order, `unknown` first. |
| `is_sensitive(&ClassId)` | True when the row or any class on its successor chain is sensitive; false for ids this table does not know. |
| `has_family(&str)` | The table has a class of this family. |
| `family_order()` / `FAMILY_ORDER` | The fixed tie-break order of TAXONOMY "How a class is decided", first wins: account, delivery, travel, commerce, finance, events, government, health, jobs, education, social, community, service, system, person, marketing, unknown. |
| `family_rank(&str)` | Position in that order; families not in it rank after all of them. |
| `TaxonomyError` | `Syntax`, `Version`, `Table(rule)`, `Class { index, rule }`. Names the rule and the class position in the file, never text from it. |

## Data file

`data/taxonomy.toml`, reviewed text:

```toml
version = "1.0"

[[class]]
id = "account.otp"
code = 20
family = "account"
sensitive = true
definition = "A one-time code for sign-in, verification or a transaction."
kind = "notification"
topics = []
# deprecated = "1.3"          # only on a retired class
# successor = "account.code"  # only on a retired class, must exist
```

Every class of TAXONOMY "Classes (version 1 proposal)" is present with the table's code, the Sensitive column (account security classes, finance, government and health; `account.welcome` and `account.notice` are not sensitive), the topic column, and the kind hint of TAXONOMY "Mapping to the insight layer" (`person.*` personal; `person.group` and `community.list` list; `marketing.*` and `social.digest` bulk; everything else, `unknown` included, notification).

`parse` refuses: unknown fields at any level, missing fields, unknown kinds or topics, a version that is not `major.minor`, an empty table, a table without `unknown`, ids of the wrong shape, a family that differs from the id's prefix or is not in `FAMILY_ORDER`, codes at or above 1000 (reserved for local experiments, never stored), `code = 0` on anything but `unknown` (and the reverse), duplicate ids or codes, empty or multi-line definitions or ones not ending in a full stop (at most 240 bytes), repeated topics, a sensitive topic (finance, health, government) on a class not marked sensitive, a sensitive, topical or retired `unknown`, a `deprecated` version later than the table's, a successor on a class that is not retired, a successor that is itself, `unknown`, missing, part of a cycle, or more than 16 hops away.

## Versioning

Ids and codes are append-only and never reused or renamed. Minor version: a class added, a definition clarified, a mapping row added. Major version: a class split, merged or redefined. A retired class keeps its row with `deprecated` and, when there is one, `successor`; readers map stored ids through `resolve`. TAXONOMY "Versioning" has the full policy.

## Languages

None: the registry is language-free. Class names for the UI are translated in the app, keyed by id.

## Limits

1 MiB of table text, codes below 1000, ids of at most 48 bytes, definitions of at most 240 bytes, successor chains of at most 16 hops.

## Tests

`cargo test -p bento-taxonomy`: the embedded table equals the TAXONOMY table row by row (code, id, sensitive, topic); ids and codes unique; codes below 1000; ids valid with the family as prefix; sensitive families and topics consistent; kind hints follow the mapping rules; the family order is the documented one and covers every family; version constant matches the data; fingerprint is stable; successor chains resolve, and cycles, long chains, missing or self successors are refused; `parse` refuses duplicates, bad ids, unknown topics, kinds and fields, and every other rule above; errors carry no table text; proptest that `ClassId::new` never panics and accepts exactly the grammar, and that `parse` never panics and is deterministic.

## Not yet here

- Positive examples and hard negatives per class (TAXONOMY design rule 6) belong to the corpus work and are not in the data file yet.
- The insight mapping lives in `data/taxonomy.toml` (`kind`, `topics`) rather than a separate `data/insight-map.toml`, so one reviewed row holds everything about a class.

## Provenance

`Topic` (names, bit positions, `is_sensitive`) and `KindHint` (the names of `MessageKind`) are ported from Holtmail's `category` crate (`crates/category/src/topic.rs`, `kind.rs`), the maintainer's own earlier project under MIT OR Apache-2.0, so that bento and the insight layer agree on stored values. The class registry itself is new.
