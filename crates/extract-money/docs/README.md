# bento-extract-money

The amount extractor of bento (id `money`). It finds amounts of money written with a currency in a message's own text and reports each as `EntityValue::Amount { minor, currency, role }`: the amount in the currency's minor units, the upper-case ISO 4217 code, and the role (total, due, paid, charge, refund) when a lexicon phrase next to it says so. The spec is [EXTRACTION](../../../docs/EXTRACTION.md) "Amounts".

Amounts are **display aids only**: never graded, never used to escalate a notification, never summed. Structured amounts (`extract-structured`) win when both exist; that choice belongs to the runner.

Written for bento. Holtmail had no text amount extractor; its ISO 4217 minor-unit list (`crates/insight-schemaorg/data/currencies.toml`, the maintainer's earlier project, MIT OR Apache-2.0) is the source of the minor units, and its `money` rule of `insight-code` (a currency next to a number is money, not a code) is the idea this crate turns around.

## Public API

### `MoneyExtractor`

- `MoneyExtractor::new(lexicon: &Lexicon) -> Result<Self, ExtractError>`: the embedded tables, for `lexicon`. Run it on `Prepared` inputs built with the same lexicon. Fails only if an embedded table broke a rule (a test keeps that from shipping).
- `MoneyExtractor::embedded() -> Result<Self, ExtractError>`: the same for `Lexicon::embedded()`; `ExtractError::Unavailable` when the embedded lexicon does not compile.
- `MoneyExtractor::with_tables(currencies: &str, context: &str, lexicon: &Lexicon) -> Result<Self, ExtractError>`: other tables in the same formats, for tests. `ExtractError::Data(rule)` names the broken rule, never table or message content.

Guarantees, on top of the `Extractor` contract:

- **Only `EntityValue::Amount`, at most `MAX_ENTITIES` (4)**, highest score first, then subject before body, then text order. At most one entity per amount and currency (the best-scored one, so `Total: $12.50` in the body wins over `$12.50` in the subject). `grade` is never set; every entity passes `verify_entities`.
- **`minor`** is the amount in the currency's minor units (`$12.50` → 1250, `¥1,234` → 1234, `0.500 KWD` → 500), negative only when a minus sign (`-`, `−`, `–`) is written right before the amount or its prefix symbol (`-$5.00`, `$-5.00`, `(-12,00 €)`) after the start of the block, a space, an opening bracket or a colon; a dash after a digit or another amount's symbol is a range, and the amount gives nothing (`10-20 €`, `12€-15€`); **`currency`** is a code of the table.
- **Provenance** `Subject` or `Text`; **location** the range covering the sign, the currency marker and the digits as written.
- **A currency is required**, right next to the digits:
  - a symbol or abbreviation of the table (`$`, `€`, `£`, `¥`, `₽`, `US$`, `C$`, `R$`, `zł`, `Kč`, `грн`, `TL`, …), before or after the digits with at most one space (any space: regular, no-break, thin, narrow no-break); CJK symbols (`円`, `元`, `원`) only right after the digits with no space;
  - an ISO code of the table written in capitals (`EUR 12.50`, `12.50 EUR`, `USD12.50`), whole on its outer side (`USDT 100` gives nothing);
  - a currency word of the lexicon `money` concept that the table maps, after the digits (`20 dollars`, `45 000 рублей`, `300 руб.`).
  - The longest marker wins (`US$` over `$`). A symbol that touches a letter on its outer side (`XC$12`) gives no currency.
  - A marker between two numbers belongs to the closer one, to the one before on a tie (`12 € 3 items` → 12 EUR; `$5 $10` → both).
  - Markers that name different currencies (`€100 USD`) give nothing; a symbol the table says names no currency in the message's language guess (`$` in Spanish) gives nothing. `¥` is CNY when the language guess is Chinese, else JPY.
- **Separators are settled or refused** (number grammar in `src/number.rs`):
  - digits only: an integer without a leading zero;
  - two kinds of separators: the last, a `.` or `,` appearing once, is decimal and followed by exactly the currency's minor-unit digits, the other groups (`1.234,56`, `1,234.56`, `1 234,56`, `1'234.50`);
  - one kind repeated, or a space or apostrophe: digit groups (`1.234.567`, `45 000`, `1'234`);
  - a single `.` or `,` before as many digits as the minor units: a fraction (`12,50`, `12.50`);
  - a single `.` or `,` before three digits (`1,234`, `1.234`), which may be a digit group or a three-digit price (`1,849 €` fuel, `$3.459` gas): a group when the currency has no minor units (`¥1,234`); otherwise only a hint settles it — the decimal separator every other amount of the message shows by its shape (`Subtotal $1,200.00, shipping $1,234`), else the language guess's convention (en, zh, ja, ko `1,234.56`; de, it, pt, nl, tr `1.234,56`; ru, fr, pl, uk `1 234,56`; Spanish has none); amounts that show different decimal separators settle nothing; with no hint the amount gives nothing;
  - digit groups are 3 digits after a first group of 1 to 3 without a leading zero; for INR also Indian groups (`₹1,23,456.00`);
  - at most 13 integer digits and runs of at most 32 characters.
- **Only the message's own text.** Nothing from a block below a forward marker (`below_forward`, or, when nothing is flagged, from the first lexicon forward marker line of the text on, such as `---------- Forwarded message ---------`: `Lexicon::forward_marker_line`, whose frame since algorithm 2 also takes `~`, `–` and `—` and whose phrases also the `ʼ` apostrophe), in the footer (`in_footer`, or after the first lexicon `footer` phrase such as `©` when nothing is flagged), quoted (`BlockRole::Quote`), or inside a URL or markup attribute written in the text.
- **Boundaries.** Nothing touching a letter or digit of a spaced script (`$12k`, `$1.5M`, `v1.2 €`), digits across `.`, `,`, `:`, `/`, `'` or a dash (ranges, times, dates, IP addresses), a dash glued to more text after it (`$12-$15`), a `%`, or a leading `+`, `#`, `№`, `@`, `_`, `=`, `&`, `/`, `\`; nothing right after (within 4 characters of punctuation) an `order_ref`, `invoice_ref`, `booking_ref`, `ticket_ref`, `tracking` or `phone` phrase. CJK text next to an amount is a boundary.
- **Look-alike digits are refused**, not repaired: a digit folded from a mathematical, circled or other compatibility form is no amount; full-width digits and separators are read; digits of other scripts (Arabic-Indic, Devanagari) are never digits here.
- **Role** from the nearest lexicon phrase:

  | Phrase | Role |
  |---|---|
  | `amount_refund` ("refunded", "сумма возврата") | `Refund` |
  | `amount_due` ("amount due", "к оплате") | `Due` |
  | `amount_total` listed under `[roles] paid` ("amount paid", "оплачено") | `Paid` |
  | `amount_total` listed under `[roles] charge` ("total charged") | `Charge` |
  | other `amount_total` ("total", "итого") | `Total` |

  The phrase ends at most `ROLE_BEFORE` (32) folded characters before the amount with no other amount between (in the block before only when nothing but punctuation lies between, as in a table cell `Total:` | `$12.50`), or starts at most `ROLE_AFTER` (24) characters after it in the same block with no other amount between. Nearest wins, before wins a tie, then refund, due, total. With a role: confidence `Likely`, score `SCORE_ROLE` (750); without: `AmountRole::Unknown`, `Possible`, `SCORE_PLAIN` (400). `Balance` is never given (no lexicon concept).
- **Evidence** names: the marker kinds (`symbol`, `iso_code`, `currency_word`), the reading (`plain`, `grouped`, `decimal`, `grouped_decimal`), what settled a single separator (`minor_units`, `convention:message`, `convention:language`), `negative_sign`, and `role:<role>`.
- **Deterministic and bounded.** Equal input, lexicon and tables give equal output. At most `MAX_CANDIDATES` (256) number runs are examined per message, subject first (`candidates_capped`); every rule looks at a bounded window around a run, so time is linear in the input size.
- `version()` is `<ALGORITHM>+<first 12 hex characters of BLAKE3 over both tables with their names>+<lexicon version>`.

### `explain`

One step per number run and decision, each with a rule name, the run's location and a skeleton of the run (`dxddd`, `ddddxdd`); `amount` steps carry the first currency marker as written in the table (`€`, `usd`, `рублей`), `role` steps the lexicon phrase and the distance, `chosen` steps the score. Never an amount or text of the message; the tests assert it over fixtures, random amounts and the hostile corpus.

| Rule | Meaning |
|---|---|
| `no_currency` | no currency marker next to the number |
| `symbol_language` | the symbol names no currency in the message's language |
| `currency_conflict` | markers name different currencies |
| `boundary` | touching a letter or digit, joined digits, `%`, or a reference, phone or query mark |
| `confusable` | a digit folded from a look-alike |
| `forwarded`, `footer`, `quoted`, `in_url` | not the message's own text |
| `negative` | right after a reference or phone phrase |
| `too_long` | a run longer than 32 characters |
| `shape`, `too_long`, `leading_zero`, `grouping`, `fraction`, `mixed_separators`, `ambiguous_separator` | the number grammar refused it |
| `amount` | an amount, with its marker |
| `role` | the role phrase, with its distance |
| `chosen`, `duplicate`, `entities_capped`, `candidates_capped`, `log_truncated` | selection and caps |

### Constants

`ID` (`"money"`), `ALGORITHM` (2: the forward markers come from the lexicon, the union of the five readers' lists and frames), `MAX_ENTITIES` (4), `MAX_CANDIDATES` (256), `SCORE_ROLE` (750), `SCORE_PLAIN` (400).

## Data files

Both CC0, embedded at build time; their hash is part of the version.

### `data/currencies.toml` (`format = "bento-currencies/1"`)

- `[currencies.<CODE>]`: `minor` (0 to 4, from the public ISO 4217 list), `iso` (default true: the code is read in capitals), `symbols` (at most 4 characters, no digits or spaces, unique across the table, not equal to a read ISO code or a mapped word), `words` (lexicon `money` phrases, folded, unique). 52 currencies: the common ones of the lexicon languages plus the Gulf and other three-digit currencies. Codes that are common capitalised words are left out (`ALL`, `CUP`, `TOP`, `PEN`, `COP`, `AMD`) or marked `iso = false` (`TRY`, `PHP`; their symbols `₺`, `TL`, `₱` still work).
- `[[language_symbols]]`: `symbol`, `lang` (a lexicon language code other than `any`), optional `currency`: what the symbol means when the language guess is that language; without `currency` it names none. Embedded: `¥` is CNY in Chinese; `$` names nothing in Spanish (pesos or dollars).
- Refused with `currencies_syntax`, `currencies_format`, `currencies_count`, `currency_code`, `minor_units`, `currency_list`, `symbol`, `symbol_duplicate`, `currency_word`, `word_duplicate`, `language_symbol`.

### `data/context.toml` (`format = "bento-money-context/2"`)

- `[roles]`: `paid` and `charge`, lexicon `amount_total` phrases that give `Paid` or `Charge` instead of `Total` (disjoint lists).
- Refused with `context_syntax` (also for the `[forward]` section format 1 had: forward marker lines are the lexicon's `forward_marker` markers now, QUESTIONS 46), `context_format`, `role_phrase`.

Tests check that every table word is a lexicon `money` phrase, that every lexicon currency word is mapped or listed as naming no currency (`pesos`), and that every role phrase is an `amount_total` phrase.

## Lexicon concepts read

`money` (currency words, non-`any` languages only; symbols and codes are the table's), `amount_total`, `amount_due`, `amount_refund` (roles), `order_ref`, `invoice_ref`, `booking_ref`, `ticket_ref`, `tracking`, `phone` (negatives), `footer` (text footer marker), and the `forward_marker` markers (text forward marker lines). The language guess is the language with strictly more lexicon hits than any other (`Prepared::language_counts`); a tie gives no guess.

## Languages

Number conventions for every lexicon language but Spanish. Roles in en, ru (full) and de, fr, es, pt, it (draft lexicon phrases). Currency words in every language the lexicon has them for. CJK amounts need no spaces (`合計1000円`, `金额１２３元`).

## Limits

- A bare `$` is US dollars (except in Spanish, where it is nothing); a Canadian or Australian sender writing `$` gets USD. `kr`, `Fr.`, `Rs`, `R`, `RM`, `Rp`, `Ft` and `lei` are not read (ambiguous or too short).
- No multipliers (`1,5 млн рублей`, `$12k`, `45 тыс. руб.` give nothing), no fractions of one digit for two-digit currencies (`€12.5`), no `5,- €`, no cents sign `¢`.
- Lowercase ISO codes (`100 eur`) are not read.
- A run of space-grouped digits that does not group cleanly gives nothing as a whole (`8 800 555 35 35 ₽`), even if its tail would.
- Roles come only from the lexicon's three amount concepts; "charged", "balance" and "subtotal" alone give no role.
- Indian grouping only for INR.

## Tests

- `src/number.rs`: every reading and refusal of the number grammar, hints, three-digit currencies, Indian grouping, shown decimals.
- `src/part.rs`: URL and attribute marks.
- `src/tests.rs`: the embedded tables parse; words, unmapped lexicon words and role phrases against the lexicon; every broken-table rule by name; the version; the EXTRACTION examples; prefix and suffix markers of every kind; currency words; CJK symbols; `¥` by language; `$` in Spanish; conflicting markers; shared markers; message and language hints; minor units; every role; a role phrase belongs to the nearest amount only; table-cell labels; confidence and score; locations; negative amounts; hard negatives without and with a currency (versions, phones, order numbers, IP addresses, prices without currency, fractions, times, dates, multipliers, look-alikes, `USDT`, `TRY 30 DAYS`, `PHP 8`, query values); full-width digits; own text only; text forward markers (with the `~`, `—` frames and the `ʼ` apostrophe of algorithm 2) and footer markers; duplicates; the cap and ranking; the candidate cap; explain without amounts.
- `tests/conformance.rs`: English and Russian receipts, invoices, refunds, paid and charged amounts, subject amounts, yen, German and Swiss separators, an ambiguous separator, hard negatives, forwarded, footer and quoted blocks, and the conformance suite with its personal-mail and hostile corpora; personal mail gives exactly one correct amount (`45 000 рублей`).
- `tests/adversarial.rs`: `vuln_lookalike_digits`, `vuln_forwarded_amount`, `vuln_quoted_amount`, `vuln_footer_amount`, `vuln_amount_in_url`, `vuln_phone_as_amount`, `vuln_reference_as_amount`, `vuln_ambiguous_thousands`, `vuln_candidate_flood`, `vuln_explain_leak`.
- `tests/properties.rs` (proptest): random pieces and arbitrary text never panic, are deterministic, keep the cap, pass `verify_entities` and give no duplicate amounts; explain never carries a random amount; the hostile corpus with its canary; every input cap at once.

Run: `mise exec -- cargo test -p bento-extract-money -j 4`.
