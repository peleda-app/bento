# bento-extract-refs

The reference extractor of bento (id `refs`). It finds order numbers, booking references (airline record locators and other booking numbers), 13-digit e-ticket numbers and invoice numbers written after their prefixes in a message's own text and subject, and reports them as `OrderRef`, `BookingRef`, `TicketNumber` and `InvoiceRef`. A value counts only right after a phrase of the lexicon concepts `order_ref`, `booking_ref`, `ticket_ref` or `invoice_ref` (never the umbrella `reference`), must have its kind's shape, and must not be a phone number, date, amount, tracking number, promo code, card tail or one-time code. References are display and search aids: never graded, never `Certain` from text (EXTRACTION "References"). Weights, limits and the record locator stop words are data in `data/refs.toml`, embedded at build time.

Written for bento. The prefix-then-value scheme follows the `reference_prefix` negative of Holtmail's `insight-code` (the maintainer's own project, MIT OR Apache-2.0); the boundary, URL and look-alike rules follow `extract-parcel`, itself ported from Holtmail `insight-parcel`.

## Public API

### `RefsExtractor`

- `RefsExtractor::new(lexicon: &Lexicon) -> Result<Self, ExtractError>`: the embedded table, for `lexicon`. Run it on `Prepared` inputs built with the same lexicon. Fails only if the embedded table broke a rule (a test keeps that from shipping).
- `RefsExtractor::embedded() -> Result<Self, ExtractError>`: the same for `Lexicon::embedded()`; `ExtractError::Unavailable` when the embedded lexicon does not compile.
- `RefsExtractor::with_table(toml: &str, lexicon: &Lexicon) -> Result<Self, ExtractError>`: another table in the `refs.toml` format, for tests. `ExtractError::Data(rule)` names the broken rule, never table or message content.

Guarantees, on top of the `Extractor` contract:

- **Only references.** `OrderRef { number }` (as written, hyphens kept, full-width forms read as ASCII), `BookingRef { reference, scheme }` (`Pnr` or `Generic`), `TicketNumber { number }` (the 13 digits) and `InvoiceRef { number }` (as written). Output order: the kinds in that order; within a kind, highest score first, then subject before body, then text order. At most `max_per_kind` (4, never more than `MAX_PER_KIND`) distinct values per kind, so at most 16 entities.
- **Location.** Provenance `Text` with the `Location::Block` range of the value as written, or `Subject` with the `Location::Subject` range; a spaced e-ticket number (`555 2345678901`) is covered whole. Every entity is checked with `verify_entities` before it is returned.
- **Prefix first.**
  - A prefix is a hit of `order_ref`, `booking_ref`, `ticket_ref` or `invoice_ref` (hits of one phrase in several languages on one span count once).
  - The value is one of the first `window_tokens` (3) tokens after the prefix, the value itself included: ordinary words (`is`, `lautet`, `вашего`) and CJK characters (`は`, `是`) count as tokens; gaps do not: whitespace, `:`, `#`, `№`, `°`, `.`, `=`, brackets, quotes, `–`, `—` and a `-` followed by a space. The first value-like word (one holding a digit of any script, or at least 4 ASCII capitals, digits and hyphens) is the candidate, accepted or refused; nothing after it is tried.
  - Any other punctuation ends the search (`,`, `/`, `?`, `!`, `+`, `€`, `$`): `Order number, 48213907` and `Order #: €45` give nothing.
  - A prefix that ends its block with no token after it may take the value from the first tokens of the next block, when that block is the message's own text: the two cells of a table row (`Booking reference` | `QX7T2B`). Such a value scores `next_block` (450, `Possible`).
- **Only the message's own text.** Prefixes in blocks below a forward marker, in the footer or quoted are not read, nor values in such a next block; a prefix or value inside a URL or markup attribute written in the text (`https://`, `www.`, `href=`, ...) is not read (`in_url`). When the content pipeline flagged no block as forwarded, the first forward marker line of the text (`Lexicon::is_forward_marker_line`: a whole line that is one of the lexicon's `forward_marker` phrases inside its frame, such as `-----Original Message-----` or `-------- Пересланное сообщение --------`; a sentence that mentions the original message is none) ends own text the same way (algorithm 2): a prefix at or after it is `forwarded`, reading after a prefix stops at it, a next-block value at or after it is not taken, and one-time code keywords at or after it are not read for `otp_echo`. The pipeline's flags win: when it flagged any block, the text marker is not read.
- **Shapes**, on the NFKC form of the value:

  | Kind | Shape |
  |---|---|
  | `OrderRef`, `InvoiceRef` | 4 to 24 (`min_chars`, `max_chars`) ASCII capitals, digits and inner hyphens, at least one digit |
  | `BookingRef` scheme `Pnr` | exactly 6 characters of `A-Z` and `2-9`, at least one letter (the airline record locator alphabet, without `0` and `1`), not a stop word |
  | `BookingRef` scheme `Generic` | any other value of the order shape (`84736291`, `HB-1182-77`) |
  | `TicketNumber` | 13 digits written whole, as `ddd-dddddddddd` or as `ddd dddddddddd`; airline prefix not `000`. No public check digit exists, so this is plausibility only |

  Lowercase letters, letters of other scripts, digits of other scripts (`٤٨٢١`) and characters folded from look-alikes (mathematical digits) are refused, not repaired: `Folded::is_plain` must hold over the value (only ASCII and full-width forms). A record locator spelled with Cyrillic letters that look Latin never becomes a value, because those letters are not ASCII.
- **Hard negatives**, each a named rule:

  | Rule | Refuses |
  |---|---|
  | `phone` | a `phone` phrase between prefix and value (`Order number or phone: 5550100123`), or a `+` right before the value |
  | `tracking`, `promo`, `card_tail`, `otp_keyword`, `negative` | a phrase of `tracking`, `promo`, `card_tail`, `otp_keyword` or `parcel_negative` between prefix and value |
  | `amount` | a `money`, `amount_total`, `amount_due` or `amount_refund` phrase between, or a currency within 2 characters of the value (`Order number 4500 EUR`) |
  | `date` | a `month` or `weekday` phrase between; a date shape with hyphens (`2027-03-14`, `14-03-2027`, `2027-03`); a number of at most 4 digits within 3 characters of a month or weekday (`2027 March`) |
  | `nearer_reference` | another prefix between: the nearer prefix owns the value |
  | `boundary` | digits continuing across `.`, `,`, `/`, `:`, `+` or a hyphen before or after the value (`45.00`, `14.03.2027`, `12:30`, `1234/5678`) |
  | `grouped` | an all-digit value followed by one space and another digit group (`1234 5678`): the number goes on |
  | `shape`, `length`, `ticket_shape` | the value does not have its kind's shape |
  | `stop_word` | a record locator shape that is a stop word of the table (`PLEASE`, `NUMMER`) |
  | `otp_echo` | a booking value equal (hyphens ignored, ASCII case ignored) to the first value within the window after an `otp_keyword` phrase of the message's own text or subject: the value is the code |
  | `confusable` | look-alike characters in the value |

- **Decided cases.**
  - A tracking-shaped value right after an order prefix (`Order number: 1Z999AA10123456784`) is the order number: the sender called it one, and `extract-parcel` drops it through its `order_ref` negative, so the two extractors never both claim it. Only a `tracking` phrase between prefix and value refuses it.
  - "Confirmation code" is an `otp_keyword` phrase, so `Your confirmation code is QX7T2B` gives no booking reference (lexicon decision).
  - A support ticket number (`Your ticket number is 48213`) is refused by the e-ticket shape.
  - Values are read whatever the sender's trust: references are not security entities.
- **Scores and confidence.** `same_block` (750) for a value in the prefix's own block, `subject` (750) in the subject, `next_block` (450) in the next block; `draft_language` (−50) when every hit of the prefix span is in a draft language (de, fr, es, pt, it, nl, pl, tr, zh, ja, ko); `letters_only` (−100) for a record locator without a digit. `Likely` from `likely` (600) up, else `Possible`; never `Certain`. Evidence: the prefix concept (`order_ref`, ...), the place (`same_block`, `next_block`, `subject`), the shape (`reference_shape`, `pnr_shape`, `ticket_shape`), and `draft_language`, `letters_only` when they apply.
- **One entity per value.** Equal values of one kind (hyphens and spaces ignored, ASCII case ignored) give one entity: the best score, then the subject, then the earliest. Distinct values each come from their own prefix; beyond the per-kind cap the lower ones are dropped (`kind_capped`).
- **Bounded.** At most `MAX_ANCHORS` (500) prefixes per message, subject and body together (`anchors_capped`); at most 500 one-time code keywords are read for `otp_echo`, and only when a booking value needs it. Reading after a prefix stops at the window, the block end, the text forward marker line or the first stop character; the marker search is one pass over the body. Linear in the input size.
- `version()` is `<ALGORITHM>+<first 12 hex characters of BLAKE3(refs.toml)>+<lexicon version>`.

### `explain`

| Rule | Meaning |
|---|---|
| `anchor` | a prefix, with its location and the lexicon phrase |
| `forwarded`, `footer`, `quoted`, `in_url` | the prefix is not read (`forwarded`: in a flagged block or at or after a text forward marker line) |
| `window`, `punctuation`, `end` | no value: the window ran out, a stop character came first, or the block (and the next block) or own text ended |
| the rules of the hard negative table, `unlocatable`, `unverifiable` | a value was refused; its location and skeleton (`AAdAdA`) |
| `duplicate`, `kind_capped` | a value was dropped |
| `chosen` | an entity, with its location, score and skeleton |
| `anchors_capped`, `log_truncated` | a cap was hit |

Never a value or text of the message; tests assert it over fixtures and the hostile corpus.

### Constants

`ID` (`"refs"`), `ALGORITHM` (`2`: an unflagged forward marker line of the text ends own text), `MAX_PER_KIND` (4), `MAX_ANCHORS` (500).

## Data file (`data/refs.toml`)

- `format = "bento-refs/1"`.
- `[weights]`: `same_block`, `subject`, `next_block`, `likely` (1 to 999); `draft_language`, `letters_only` (−500 to 0).
- `[limits]`: `window_tokens` (1 to 8), `min_chars` and `max_chars` (1 ≤ min ≤ max ≤ 64), `max_per_kind` (1 to 4).
- `[stop]`: per lexicon language code (not `any`), at most 512 words, each of the record locator shape (6 of `A-Z`, `2-9`, a letter), none twice in a list. Every list applies to every message: a real record locator that spells a common word of any listed language is refused, which costs a display aid, never safety. Embedded lists: English (68 words), Russian (Latin words common in Russian travel mail: `ONLINE`, `ECONOM`, ...), German, French, Spanish. Written by hand for bento, CC0.

Refusals name the rule: `refs_syntax`, `refs_format`, `weights_range`, `window_tokens`, `value_chars`, `max_per_kind`, `stop_language`, `stop_count`, `stop_word_shape`, `stop_word_twice`.

## Lexicon concepts read

- Prefixes: `order_ref`, `booking_ref`, `ticket_ref`, `invoice_ref`.
- Negatives: `phone`, `tracking`, `otp_keyword`, `promo`, `card_tail`, `money`, `amount_total`, `amount_due`, `amount_refund`, `month`, `weekday`, `parcel_negative`.
- Markers: `forward_marker`, through `Lexicon::forward_marker_line` (never scanned).

## Languages

Prefixes in every language the lexicon has them: orders in en, ru, de, fr, es, pt, it, nl, pl, tr, zh, ja, ko; invoices in en, ru, de, fr, es, pt, it, nl, pl, tr, zh, ja; bookings and tickets in en, ru, de, fr, es, pt, it. en and ru are full; the others are drafts and score 50 lower. CJK text needs no spaces around a value; full-width digits and letters are read as ASCII.

## Limits

- Values are ASCII: an order number with Cyrillic letters (`ЗК-7731`) is not read from text (structured data keeps it, see `extract-structured`).
- Hotel, rail and car booking numbers get the scheme `Generic` (or `Pnr` when they have the record locator shape); the scheme says the shape, not the industry.
- A prefix whose value sits more than 3 tokens away, after a comma or in a later block than the next one gives nothing.
- `otp_echo` compares with the first value after each code keyword; a code written in groups (`482 913`) is not compared.
- Event and other ticket numbers come only from structured data.

## Tests

- `src/scan.rs`: gaps, tokens and the window, stop characters, value-like words, inner hyphens, joined digits, digit groups, hyphenated dates, URL marks.
- `src/data.rs`: the embedded table parses and holds the stop words, the record locator shape, every broken-table rule refused by name, errors without table text.
- `src/tests.rs`: one test per rule and kind: prefixes in many languages, invoices, record locators and generic bookings, e-tickets whole, hyphenated and spaced (and their location), confidence, location and evidence, draft and letters-only scores, subject values, next-block values, the window, stop words, `vuln_one_time_code_echoed_as_a_booking_reference`, `vuln_phone_number_after_an_order_prefix`, `vuln_date_after_a_booking_prefix`, `vuln_price_after_an_order_prefix`, `vuln_promo_code_after_an_order_prefix`, `vuln_tracking_number_between_prefix_and_value`, `vuln_card_tail_after_an_invoice_prefix`, `vuln_lookalike_digits_are_refused`, the decided tracking-shaped order number, the nearer prefix, grouped and joined digits, shapes and lengths, own text only, `a_text_forward_marker_line_ends_own_text` (order numbers below an unflagged `-----Original Message-----` or Russian marker line in en and ru, a marker inside a block, no value or next-block value past the marker, a forwarded code that is no `otp_echo`, a sentence that is no marker, the pipeline's flag winning), deduplication and the per-kind cap, kind order, personal mail, explain without values.
- `tests/conformance.rs`: positives for every kind in en and ru and in every other language with prefixes, hard negatives (phones, dates, prices, promo codes, tracking numbers, card tails, support tickets, stop words, the window, punctuation, look-alikes, URLs, the umbrella `reference` alone, "confirmation code", a bare "order", one-time code echoes, quoted, forwarded and footer blocks), never `Certain`, table changes (score, window, cap), the version, and the conformance suite with its personal-mail and hostile corpora.
- `tests/fixtures.rs`: hand-written messages (an English itinerary in table cells, a Russian itinerary, shop orders in en and ru, a German invoice, a French hotel, a Spanish train, a helpdesk ticket, a one-time code message, a newsletter with a promo code, a shipping notice, a forwarded booking, a quoted reply) with values, confidence and locations.
- `tests/properties.rs` (proptest): random pieces and arbitrary text in the subject and blocks with random block flags never panic, are deterministic, keep the caps, pass `verify_entities` and are never `Certain`; the hostile corpus with no content in explain; every cap at once with the anchor cap reached; distinct values up to the kind cap.

Run: `mise exec -- cargo test -p bento-extract-refs -j 4`.
