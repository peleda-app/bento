# bento-extract-parcel

The parcel tracking extractor of bento (id `parcel`). It finds the tracking numbers of UPU S10 items, UPS, USPS, FedEx, DHL Express and Russian Post in a message's own body text and reports each as `EntityValue::Tracking { carrier, number, track_url }`. A number is reported only when it fits a carrier pattern exactly, its check digit is right, and there is evidence for it: a tracking phrase or a carrier word next to it, a link labelled for tracking whose target holds it, or a DMARC-aligned sender on the carrier's domain. The shared multilingual tracking and negative words come from the lexicon (`bento-lexicon`); patterns, carrier words, sender domains, scores and tracking URL templates are data in `data/carriers.toml`, embedded at build time. The spec is [EXTRACTION](../../../docs/EXTRACTION.md) "Parcel tracking".

Ported from Holtmail `crates/insight-parcel` (MIT OR Apache-2.0, the maintainer's own project): the check-digit schemes, the carrier table, the grouping, boundary, negative, evidence and ambiguity rules, and the tests and fixtures. See "Differences from Holtmail" below.

## Public API

### `ParcelExtractor`

- `ParcelExtractor::new(lexicon: &Lexicon) -> Result<Self, ExtractError>`: the embedded table, for `lexicon`. Run it on `Prepared` inputs built with the same lexicon. Fails only if the embedded table broke a rule (a test keeps that from shipping).
- `ParcelExtractor::embedded() -> Result<Self, ExtractError>`: the same for `Lexicon::embedded()`; `ExtractError::Unavailable` when the embedded lexicon does not compile.
- `ParcelExtractor::with_table(toml: &str, lexicon: &Lexicon) -> Result<Self, ExtractError>`: another table in the `carriers.toml` format, for tests with invented sender domains and carriers. `ExtractError::Data(rule)` names the broken rule, never table or message content.

Guarantees, on top of the `Extractor` contract:

- **Only `EntityValue::Tracking`, at most `MAX_ENTITIES` (4)**, highest score first, then in text order. At most one entity per carrier and number. `number` is the compact uppercase form (at most 32 characters). Provenance `Text`; location the `Location::Block` range covering the number as written, spaces inside a grouping included, so `verify_entities` holds (every entity is checked with it before it is returned). `grade` is never set.
- **Only the message's own body text.**
  - The subject is not read.
  - Nothing from a block below a forward marker (`below_forward`), in the footer (`in_footer`) or quoted (`BlockRole::Quote`), and nothing from inside a URL or markup attribute written in the text (`https://`, `http://`, `www.`, `mailto:`, `href=`, `src=`, `style=`).
  - When the content pipeline flagged no block as forwarded, the first forward marker line of the text (`Lexicon::is_forward_marker_line`: a whole line that is one of the lexicon's `forward_marker` phrases inside its frame, such as `-----Original Message-----` or `-------- Пересланное сообщение --------`; a sentence that mentions the original message is none) ends own text the same way (algorithm 2): a number at or after it is `forwarded`, and tracking phrases, carrier words and negatives at or after it are not read. The pipeline's flags win: when it flagged any block, the text marker is not read.
  - Links are evidence only, never the source of a number; links below a forward marker (flagged on the link, in a flagged block, or in the block of an unflagged text marker line or a later block, as in `extract-links`) or in the footer are not read.
- **Exact shapes.**
  - A number is a run of up to `max_group_words` (8) words of ASCII letters and digits in the NFKC text, joined by single spaces (a no-break space folds to a space), read in uppercase: `1Z 999 AA1 01 2345 6784` reads `1Z999AA10123456784`, `ra 123 456 785 ru` reads `RA123456785RU`. It must fit a carrier pattern exactly.
  - Full-width forms are read as ASCII (`４７３８…`). A number with a character folded from a look-alike (mathematical or circled digits, other compatibility forms) is refused, not repaired (`confusable`).
  - A number that is part of a longer run is no candidate (`boundary`): another group with a digit joined to it by one space before or after (so `55 1234567891` and `1234 7985 3018 4721` give nothing), digits across `-`, `/`, `.`, `,`, `+`, `‐`, `‒`, `–` or `−`, a leading `+`, a bracket right before it, or a letter or digit of a spaced script touching it (`ЖRA…`). CJK, kana and Hangul next to a number are a boundary (`运单号EE582039171CN` works). This keeps card numbers, IBANs, phone numbers and dates out.
- **Check digit required.** Every scheme has one, and a number whose check digit is wrong gives nothing.
- **Evidence required.** Scores come from `[scores]`:

  | Evidence | Score | Confidence |
  |---|---|---|
  | a `tracking` phrase or a carrier word within `keyword_window` (64) folded characters before or after the number, or a matching link | `keyword` 850 | Likely |
  | an aligned sender on one of the carrier's domains | `host` 900 | Likely |
  | both | `keyword_and_host` 950 | Likely |
  | neither | nothing | |

  - Phrases and words in a block below a forward marker, or at or after an unflagged text forward marker line, do not count; they may sit in another block of the message's own text.
  - Carrier words (`keywords` in the table) match as whole words in the folded body, without a boundary next to CJK text.
  - A matching link is one outside the footer and forwarded content whose target holds the number (ASCII case ignored) and whose text or `aria-label` holds a `link_track` or `tracking` phrase or a word of the same carrier.
  - The sender counts when the `From` domain (`sender.domain`) is equal to or under one of the carrier's `hosts` on a label boundary (`parcels.example.com` matches `eu.parcels.example.com`, never `otherparcels.example.com`) **and** the host's `Trust::Aligned` domain covers that `From` domain. A `From` alone, a relayed or unverified sender, is no evidence.
  - Confidence is `Likely` at `likely` (700) or more, else `Possible`. With the embedded scores every entity is `Likely`.
- **Negatives win when closer.** A phrase of `parcel_negative`, `phone`, `order_ref` or `invoice_ref` that ends within `negative_window` (24) folded characters before the number drops it (`negative`), unless a tracking phrase or carrier word before the number is at most as far away. `Your order shipped. Tracking: 798530184721` keeps the number; `Order number 798530184721, tracking follows` does not.
- **Unambiguous.** When one number at one place fits several carriers, the carrier with an aligned sender domain wins, else the one with its own word nearby; a tie gives nothing (`ambiguous`). The embedded carriers' patterns do not overlap, so this applies only to other tables.
- **`track_url` only from the table.** It is the carrier's https template with the number in place of `{number}`, so its host never comes from mail. S10 numbers pick the template by their two-letter country suffix; a country without a template, or a carrier without one, gives `None`.
- **Deterministic and bounded.** Equal input, lexicon and table give equal output. At most `MAX_CANDIDATES` (64) shape-matching candidates are examined per message (`candidates_capped`); keyword search looks only at a window around each, and link targets are scanned once each with one Aho-Corasick automaton over the pending numbers. Time is linear in the input size.
- `version()` is `<ALGORITHM>+<first 12 hex characters of BLAKE3(carriers.toml)>+<lexicon version>`, for example `2+3f9a0c12d4e5+8b1e…`.

### `explain`

One step per candidate and decision. Each step has a rule name, the candidate's location (or `Location::Link` for `link`), a skeleton of the compact number (`AAdddddddddAA`), and for `keyword`, `negative` and `link` the phrase as written in the lexicon or the table. Never a number, host, URL or message text; the tests assert it over every fixture and the hostile corpus.

| Rule | Meaning |
|---|---|
| `pattern` | a candidate fits a carrier pattern |
| `boundary` | dropped: part of a longer run, or touching a joining mark, a `+`, a bracket or a letter |
| `confusable` | dropped: holds a character folded from a look-alike |
| `check_digit` | score 1 when the check digit holds, 0 when it does not (dropped) |
| `forwarded`, `footer`, `quoted`, `in_url` | dropped: not the message's own text (`forwarded`: in a flagged block or at or after a text forward marker line) |
| `negative` | dropped: an order, invoice, account, card or phone phrase is closer |
| `keyword` | the nearest tracking phrase or carrier word; the score is its distance |
| `link` | a link whose target holds the number and whose label vouches for it |
| `host_hint` | the aligned sender is on the carrier's domain |
| `no_evidence` | dropped: no phrase, link or sender evidence |
| `ambiguous` | dropped: several carriers, none with stronger evidence; the score is their count |
| `duplicate` | dropped: the same carrier and number was already chosen |
| `chosen` | an entity, with its score |
| `candidates_capped`, `entities_capped`, `log_truncated` | a cap was hit |

### `check_digit(scheme: &str, number: &str) -> Option<bool>`

The check-digit test, public for property tests. `number` is the compact uppercase form. `None` for an unknown scheme or a number without the scheme's shape, else whether the check digit matches. Pure and never panics.

| Scheme | Shape | Check | Invented valid example |
|---|---|---|---|
| `s10` (UPU S10) | 2 letters, 8 digits, check digit, 2-letter country | weights 8,6,4,2,3,5,9,7 over the 8 digits; `11 - sum % 11`, where 10 gives 0 and 11 gives 5 | `RA123456785RU` |
| `ups` | `1Z`, 15 letters or digits, check digit | letters become `(code - 63) % 10`; weights 1,2,1,2… from the left; `(10 - sum % 10) % 10` | `1Z4E8752A038192654` |
| `usps` (IMpb) | 20–22 digits | weights 3,1,3… from the right of the body; `(10 - sum % 10) % 10` | `9400111899223197428497` |
| `fedex` | 12 digits | weights 3,1,7,3,1,7… from the left over the first 11; `sum % 11 % 10` | `798530184721` |
| `fedex` (Ground) | 15 digits | weights 3,1,3… from the right of the body; `(10 - sum % 10) % 10` | `612900348571028` |
| `dhl_express` | 10 digits | the first 9 digits as a number, `% 7` | `4738291051` |
| `russian_post` | 14 digits | weights 3,1,3… from the left over the first 13; `(10 - sum % 10) % 10` | `14102081078442` |

Single-digit changes a scheme cannot catch (the property tests assert every other change is refused):

- `s10`: two remainders map to check digit 5 (`11 - 0` and `11 - 6`), so a change that moves the sum between them passes.
- `ups`: a digit on a weight-2 position changed by 5.
- `fedex` 12 digits: two remainders map to check digit 0 (0 and 10).
- `dhl_express`: a digit changed by 7.
- The 3/1 schemes (`usps`, `fedex` 15, `russian_post`) catch every single changed digit.

### Constants

`ID` (`"parcel"`), `ALGORITHM` (`2`, raised whenever a rule changes the output; 2: an unflagged forward marker line of the text ends own text), `MAX_ENTITIES` (4), `MAX_CANDIDATES` (64).

## Data file (`data/carriers.toml`)

- `format = "bento-carriers/1"`.
- `[scores]`: `keyword`, `host`, `keyword_and_host`, `likely`; each at most 999.
- `[context]`: `keyword_window` and `negative_window` (1–256 folded characters), `max_group_words` (1–16).
- `[carriers.<id>]`, at most 64 carriers; the id is `[a-z0-9_]{1,32}` and becomes `EntityValue::Tracking::carrier`:
  - `check`: one of the schemes above;
  - `patterns`: 1–8 patterns of at most 32 characters, `A` a letter, `D` a digit, `X` either, any other uppercase letter or digit literal;
  - `keywords`: the carrier's own words (brand names, product words), at most 32, each 1–64 folded characters;
  - `hosts`: sender domains, lowercase A-label names, at most 32;
  - `track_url`: an https template with exactly one `{number}` after a valid host, printable ASCII, at most 512 bytes; S10 has `[carriers.s10.track_urls]` keyed by two-letter country (`RU`, `US`, `DE`, `CN`, `GB`) instead. A carrier has one or the other, never both.

A table that breaks any rule is refused with the rule's name (`carriers_syntax`, `carriers_format`, `scores_range`, `keyword_window`, `negative_window`, `max_group_words`, `carriers_count`, `carrier_id`, `check_scheme`, `patterns_count`, `pattern_length`, `pattern_shape`, `carrier_words_count`, `keyword_length`, `host_hint`, `track_url_both`, `track_url_template`, `track_urls_key`).

The embedded carriers are `s10`, `ups`, `usps`, `fedex`, `dhl_express` and `russian_post`. Their patterns, schemes, brand words, sender domains and tracking URL templates are public facts from the carriers' sites, ported from Holtmail; the templates have not been checked against live tracking pages. The table is CC0.

## Lexicon concepts read

- `tracking`: the shared tracking phrases (en, ru, de, fr, es, pt, it, nl, pl, tr, zh, ja, ko).
- `parcel_negative`, `phone`, `order_ref`, `invoice_ref`: negatives before a number.
- `link_track`, `tracking`: link labels.
- `forward_marker`, through `Lexicon::forward_marker_line` (never scanned).

## Languages

Tracking phrases and negatives in every lexicon language that has them (en, ru, de, fr, es, pt, it, nl, pl, tr, zh, ja, ko); carrier words in English, German and Russian. Full-width digits and letters are read; CJK text needs no spaces around a number.

## Limits

- Only the six carriers above; new carriers (EXTRACTION phase 3) need a published check-digit or format rule. A carrier without a check digit cannot be expressed in this table yet.
- Host hints compare the `From` domain only, and only under an aligned domain.
- At most 64 candidates per message; a message with more examines the first 64 in text order.

## Differences from Holtmail

- The shared `[keywords]` and `[negative]` lists moved to the lexicon (`tracking`, `parcel_negative`); this table keeps only carrier data. Holtmail's unused `no_check_digit` score is gone.
- Negatives also include the lexicon's `phone`, `order_ref` and `invoice_ref` phrases: the lexicon's group rule hides a `parcel_negative` word inside a longer phrase of those concepts (`номер телефона`), and they cover inflections `parcel_negative` lacks (`номер вашего заказа`).
- Link evidence accepts `link_track` phrases besides `tracking` phrases and carrier words.
- A host hint needs `Trust::Aligned` covering the `From` domain; Holtmail used the bare `From` and listed the forgery as a known limit.
- New refusals from bento's common defenses: quoted blocks, numbers inside URLs written in the text, look-alike characters, letters of other spaced scripts touching the number, and text below an unflagged forward marker line; dashes besides `-` join digit runs.
- `russian_post` gained the case forms `почтой россии` and `почты россии`.
- Provenance `Text` and block locations instead of Holtmail's part and offset.

## Tests

- `src/check.rs`: a valid and an off-by-one number for every scheme, the S10 special remainders, wrong shapes and unknown schemes.
- `src/data.rs`: the embedded table parses, templates build https URLs, patterns fit exactly, every broken-table rule is refused by name, errors carry no table text.
- `src/extract/tests.rs`: groupings and no-break spaces, locations, longer runs and boundaries, look-alike and full-width digits, bad check digits, keyword distance at and past the window, carrier words, forwarded keywords, `a_text_forward_marker_line_ends_own_text` (tracking numbers below an unflagged `-----Original Message-----` or Russian marker line in en and ru, a marker inside a block, a tracking phrase and a link below the marker giving no evidence, a sentence that is no marker, the pipeline's flag winning), negatives (including `order_ref` and `phone` phrases), forwarded, footer, quoted and URL text, link evidence, the 4-entity cap and ranking, deduplication, host hints with and without alignment, ambiguity, explain without values, the candidate cap.
- `tests/check_digits.rs` (proptest): exactly one check digit completes a random body for every scheme; a single changed digit is refused wherever the published scheme guarantees it; the 3/1 schemes catch every change; `check_digit` never panics.
- `tests/fixtures.rs`: the eleven Holtmail fixtures of INSIGHTS §15 recreated by hand as `MessageInput`s (`parcel-s10-valid`, `parcel-s10-bad-check`, `parcel-ups-valid`, `parcel-usps-valid`, `parcel-fedex-12-valid`, `parcel-fedex-15-valid`, `parcel-dhl-express-valid`, `parcel-russian-post-valid`, `parcel-no-context`, `parcel-phone-number`, `parcel-forwarded`) with Holtmail's outcomes, plus `parcel-russian-track-number`, `parcel-card-number-near-card`, `parcel-iban` and `parcel-order-number`; locations, evidence, explanations without values, and the conformance suite.
- `tests/conformance.rs`: positives for every carrier and many languages, hard negatives (bad check digit, no keyword, order and invoice numbers, phones, IBAN, cards, dates, digit runs, URLs, footer, forwarded, href only, subject only), host hints on a label boundary with an invented table, alignment required, ambiguity, `Possible` from lower scores, the version format, and the conformance suite (with its personal-mail and hostile corpora) over all of them.
- `tests/properties.rs` (proptest): random pieces and arbitrary text never panic, are deterministic, keep the cap and pass `verify_entities`; the hostile corpus; every input cap at once.

Run: `mise exec -- cargo test -p bento-extract-parcel -j 4`.
