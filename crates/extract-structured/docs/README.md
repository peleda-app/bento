# bento-extract-structured

The structured facts extractor of bento (id `structured`). It maps the closed typed schema.org subset that `rinse-mail` read inside its sandbox and the adapter put into `MessageInput::structured` (`StructuredHint`: orders, invoices, parcel deliveries, reservations, potential actions, passes) to entities with `provenance: Structured`. It parses nothing and reads no text. Anyone can write JSON-LD, so an entity is `Certain` only when the sender is DMARC-aligned; from any other sender it is `Likely` and carries the evidence `unaligned_structured` (EXTRACTION "Structured facts"). Scores and parcel carrier names are data in `data/structured.toml`, embedded at build time.

Ported from Holtmail `crates/insight-schemaorg` (MIT OR Apache-2.0, the maintainer's own project: the mapping of types to items, the carrier names table, the slug for unknown carriers, `track_url` always `None`, its fixtures) and from the insight layer's `insight-structured` (decision 49: a structured action is weighed by where its target leads). See "Differences" below.

## Public API

### `StructuredExtractor`

- `StructuredExtractor::embedded() -> Result<Self, ExtractError>`: the embedded table. Fails only if it broke a rule (a test keeps that from shipping).
- `StructuredExtractor::with_table(toml: &str) -> Result<Self, ExtractError>`: another table in the `structured.toml` format, for tests. `ExtractError::Data(rule)` names the broken rule, never table text.

Guarantees, on top of the `Extractor` contract:

- **Only structured facts.** Entities come from `input.structured` and, for actions, from the `Link` the action points at. The subject, blocks and lexicon hits are not read.
- **Nothing from forwarded data.** A hint with `below_forward` gives nothing; an action whose link is `below_forward` gives nothing.
- **Trust decides confidence.**

  | Condition | Confidence | Score | Evidence |
  |---|---|---|---|
  | `SenderAuth::trust` is `Aligned` (and, for a link, none of the rows below) | `Certain` | `certain` (1000) | `structured`, `aligned` |
  | any other trust state (`Relayed`, `Unverified`, `Unknown`) | `Likely` | `likely` (700) | `structured`, `unaligned_structured` |
  | a link in the footer | `Likely` | `likely` | `footer_link` added |
  | a link with any content warning (`punycode`, `mixed_script`, `text_href_mismatch`, `ip_host`, `userinfo`) | `Likely` | `likely` | `link_warning` added |
  | a link whose host is not the aligned domain or under it on a label boundary | `Likely` | `likely` | `foreign_destination` added |
  | a `Confirm` (security) link whose `href` is not `https` | `Likely` | `likely` | `insecure_scheme` added |

  The grade of a `Confirm` link (a security action) is set by the runner from the input, never here; `Likely` 700 can never be `Verified`.
- **Mapping.**

  | Hint | Entities, in this order | Location |
  |---|---|---|
  | `Order { number, total }` | `OrderRef { number }`; `Amount { role: Total }` | `Structured { index }` |
  | `Invoice { number, total, due }` | `InvoiceRef { number }`; `Amount { role: Due }`; `DateTime { role: Due }` | `Structured { index }` |
  | `Parcel { carrier, tracking_number }` | `Tracking { carrier, number, track_url: None }` | `Structured { index }` |
  | `Reservation { kind, reference, start }` | `BookingRef { reference, scheme }`; `DateTime { role }` | `Structured { index }` |
  | `Action { kind, link }` | `Link { action, link, destination }` | `Link { link }` |
  | `Pass` | nothing | |

  Each entity needs its field: an order without a number but with a total gives only the amount. `merchant`, `provider` and `organization` are not carried (the entity types have no field for them).
- **Identifiers** (order, invoice and booking references) are the field as written, trimmed, 1 to 64 characters with at least one letter or digit. A field holding a digit of another script (Arabic-Indic, Devanagari, mathematical) or a compatibility character (circled, superscript, `№`) other than full-width forms and no-break spaces is refused, never repaired (`identifier_refused`). Letters of every script are kept (`ЗК-7731`). A booking reference is uppercased character by character where the uppercase form is one character that folds back to the same form (`qx7k2p` → `QX7K2P`, `ß` stays). Every identifier equals the structured field after the compaction `verify_entities` applies.
- **Tracking numbers** are the field in compact uppercase form: spaces, no-break spaces and hyphens removed, full-width forms read as ASCII, then 4 to 64 ASCII letters and digits, or nothing. No check digit is tested (the sender wrote it, and carriers without a check digit exist). The carrier id is the table's id when the name matches after folding and collapsing every run of non-alphanumeric characters to one space (`U.S. Postal Service` → `usps`, `Почта России` → `russian_post`); otherwise the name's ASCII letters and digits with every other run as one `_`, at most 32 characters (`Contoso Parcels` → `contoso_parcels`); otherwise `unknown` (`UNKNOWN_CARRIER`), also when the carrier is missing. `track_url` is always `None`: a tracking URL is built only from a carrier table template (`extract-parcel`), never from mail.
- **Booking schemes**: `Flight` → `Pnr`, `Lodging` → `Hotel`, `Train` → `Rail`, `RentalCar` → `Car`, `Event` → `Event`, `Bus`, `Food`, `Taxi` → `Generic`. **Start roles**: `Flight`, `Train`, `Bus`, `Taxi` → `Departure`; `Lodging` → `CheckIn`; `Event`, `Food` → `Event`; `RentalCar` → `Unknown` (no pick-up role exists).
- **Dates** are the Unix seconds read in UTC with integer civil-from-days arithmetic (Howard Hinnant's algorithm, `div_euclid` for times before 1970, checked arithmetic), zone `"UTC"` (`ZONE`). A time of exactly 00:00:00 UTC is read as a bare date and reported without a time, so a date-only `paymentDueDate` is never shown as "00:00 UTC"; the cost is that a start at exactly midnight UTC loses its time. Years outside 1000 to 9999 are refused (`date_range`).
- **Amounts** are the given minor units and currency; a negative amount is refused (`amount_negative`).
- **Actions**: `Confirm` → `Confirm`, `Track` → `Track`, `CheckIn` → `CheckIn`, `Save` → `WalletSave`. `View` becomes `ViewOrder` (an order or invoice), `ManageBooking` (a reservation) or `Track` (a parcel) when the message's own (not forwarded) non-action hints imply exactly one of them, else nothing (`view_unmapped`). `Rsvp` gives nothing (`rsvp_unmapped`): there is no RSVP link action. The link must have an `href` and a `host` (`link_unusable`), so `mailto:` and removed links give nothing. A `Confirm` action (the one security action) gives nothing on an image-only link (`link_image_only`, SECURITY K3/K4: image-only anchors are never security entities) or on a link whose visible text holds no letter or digit (`link_unlabelled`), as `extract-links` refuses them; other actions keep such links (an "Add to wallet" image button is honest). The destination repeats the link's `host` and `warnings`; `unwrapped_host`, `opaque_tracker` and `text_host` are left empty because the wrapper and tracker tables belong to `extract-links` (an implementation never depends on another); the content pipeline's `text_href_mismatch` warning covers a link text naming another host.
- **Bounded and unique.** At most 16 entities, in hint order; an entity whose value equals an earlier one is dropped (`duplicate`), so sixteen equal orders give one order number. Every entity is checked with `verify_entities` before it is returned (`unverifiable` otherwise). Work is linear in the number of hints (at most 16) and links.
- `version()` is `<ALGORITHM>+<first 12 hex characters of BLAKE3(structured.toml)>`, for example `2+3f9a0c12d4e5`. The lexicon is not read, so its version is not part of it.

### `explain`

| Rule | Meaning |
|---|---|
| `order`, `invoice`, `parcel`, `reservation`, `action` | a hint of that kind is read (at `Structured { index }`) |
| `forwarded` | the hint is below a forward marker: nothing |
| `pass_ignored` | a pass gives no entity |
| `identifier_refused` | an identifier or tracking number was refused; the skeleton of the field |
| `amount_negative`, `date_range` | an amount or a date was refused |
| `link_unusable`, `link_forwarded` | the action's link has no target or host, or is forwarded |
| `link_image_only`, `link_unlabelled` | a `Confirm` action's link is image-only or has no visible letter or digit |
| `view_unmapped`, `rsvp_unmapped` | the action has no link action |
| `duplicate`, `unverifiable` | an entity was dropped |
| `chosen` | an entity, with its location, score and the skeleton of its identifier |
| `entities_capped`, `log_truncated` | a cap was hit |

Never a value, name, host or URL; a test asserts it.

### Constants

`ID` (`"structured"`), `ALGORITHM` (`2`: security links refused on image-only and unlabelled links, `insecure_scheme`), `UNKNOWN_CARRIER` (`"unknown"`), `ZONE` (`"UTC"`).

## Data file (`data/structured.toml`)

- `format = "bento-structured/1"`.
- `[scores]`: `certain` (at most 1000) and `likely` (1 to `certain - 1`).
- `[carriers]`: at most 64 carrier ids (`[a-z0-9_]{1,32}`, the ids of `extract-parcel`'s `carriers.toml`), each with 1 to 32 names written in folded, single-spaced form (at most 64 characters); no name under two carriers.

Refusals name the rule: `structured_syntax`, `structured_format`, `scores_range`, `carriers_count`, `carrier_id`, `carrier_names_count`, `carrier_name`, `carrier_name_twice`. The embedded carriers are `ups`, `usps`, `fedex`, `dhl_express` and `russian_post`, names ported from Holtmail; CC0.

## Languages

None are read. Carrier names match in any script after folding; the embedded names are English and Russian.

## Limits

- Structured data is only as good as the sender: from an aligned sender it is the sender's own claim, so `Certain` means "the sender said so, authenticated", not "true".
- No check digits on structured tracking numbers; a structured and a text parcel with the same number carry the same carrier id only for the carriers in the table.
- Only the hint types of `bento-input`; nested schema.org objects (an order inside a parcel delivery) arrive only if the adapter flattens them.
- `View` actions need one unambiguous item kind; a message with an order and a reservation gives no view link.

## Differences

- From Holtmail: confidence depends on alignment here (Holtmail made every item `Certain` and left trust to the runner); dates are converted from Unix seconds to UTC (Holtmail kept the written offset, which bento's input no longer carries); an unknown carrier name without ASCII letters gives `unknown` instead of dropping the parcel; `ViewAction` becomes a link only when the items say what it views.
- From the insight layer: the trust state is part of the input, so `Certain` needs alignment for every entity, not only for actions; a target with an IP host or user information is returned with its warning (the runner marks it `Suspicious`) instead of being dropped, as `extract-links` does.

## Tests

- `src/data.rs`: the embedded table parses; carriers by name, by folded name, by slug and `unknown`; slugs are carrier names; every broken-table rule is refused by name; errors carry no table text.
- `src/extract.rs`: UTC conversion against known instants (leap days, 2100, before 1970, the year limits, `i64` extremes) and against day counting for every day of 1970–2100; identifiers keep scripts and refuse look-alike digits and compatibility characters; tracking numbers in compact form; `upper` keeps the folded form; schemes and roles for every kind; label-boundary host matching.
- `tests/conformance.rs`: positives for every hint kind in English and Russian messages, negatives (forwarded hints and links, links without a target, `mailto:`, passes, RSVP, view without context, empty and bad fields), confidence and location, `vuln_unaligned_structured_is_never_certain`, `vuln_forwarded_structured_data_gives_nothing`, `vuln_structured_confirm_to_a_foreign_host_is_not_certain`, `vuln_structured_action_link_with_warnings_is_not_certain`, `vuln_structured_action_in_the_footer_is_not_certain`, `vuln_structured_confirm_on_an_image_only_link_gives_nothing`, `vuln_structured_confirm_on_a_link_without_a_visible_label_gives_nothing`, `vuln_structured_confirm_over_plain_http_is_not_certain` (2026-11-25 adversarial review), `vuln_lookalike_digits_in_structured_identifiers_are_refused`, view mapping, deduplication and the cap, explain without values, the version, and the conformance suite (with its personal-mail and hostile corpora).
- `tests/fixtures.rs`: the Holtmail `insight-schemaorg` fixtures `jsonld-order`, `jsonld-invoice`, `jsonld-parcel-delivery`, `jsonld-actions`, `jsonld-forged-unverified`, `fwd-inline-booking` and `jsonld-flight-graph` recreated as typed facts, with entities, per-entity confidence and evidence.
- `tests/properties.rs` (proptest): random hints, links and trust states never panic, are deterministic, keep the cap, pass `verify_entities` and are never `Certain` without alignment; the hostile corpus gives nothing; every cap at once stays bounded.

Run: `mise exec -- cargo test -p bento-extract-structured -j 4`.
