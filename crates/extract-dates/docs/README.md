# bento-extract-dates

The date extractor of bento (id `dates`). It finds absolute dates in a message's own text, with the time and the time zone when they are written next to them, and reports each as `EntityValue::DateTime { value, zone, role }`: a `LocalDateTime` (year, month, day, optional hour and minute as written), a zone string only when one is written, and the role (expiry, due) when a lexicon phrase right before it says so. The spec is [EXTRACTION](../../../docs/EXTRACTION.md) "Dates".

There is no clock in bento, so nothing relative is read ("tomorrow", "next Friday", "in 3 days") and no year is guessed: a date without a year gives nothing.

Written for bento. Holtmail had no date extractor; its `year_near_month` and date-shape negatives of `insight-code` (the maintainer's earlier project, MIT OR Apache-2.0) are the shapes this crate reads positively. The forward marker lines are the lexicon's `forward_marker` markers, shared with `extract-code`, `extract-links`, `extract-money` and `classify-rules` (QUESTIONS 46).

## Public API

### `DateExtractor`

- `DateExtractor::new(lexicon: &Lexicon) -> Result<Self, ExtractError>`: the embedded table, for `lexicon`. Run it on `Prepared` inputs built with the same lexicon. Fails only if the embedded table broke a rule (a test keeps that from shipping).
- `DateExtractor::embedded() -> Result<Self, ExtractError>`: the same for `Lexicon::embedded()`; `ExtractError::Unavailable` when the embedded lexicon does not compile.
- `DateExtractor::with_table(toml: &str, lexicon: &Lexicon) -> Result<Self, ExtractError>`: another table in the `dates.toml` format, for tests. `ExtractError::Data(rule)` names the broken rule, never table or message content.

Guarantees, on top of the `Extractor` contract:

- **Only `EntityValue::DateTime`, at most `MAX_ENTITIES` (4)**, highest score first, then subject before body, then text order. At most one entity per date, time and zone (the best-scored one). `grade` is never set; every entity passes `verify_entities`.
- **Valid dates only.** The date exists in the proleptic Gregorian calendar (leap years included) and its year is between `MIN_YEAR` (1900) and `MAX_YEAR` (2199).
- **Provenance** `Subject` or `Text`; **location** the range covering the date and its time and zone as written (from the time when the time is written first).
- **Forms read:**

  | Form | Examples | Order |
  |---|---|---|
  | year first, `-`, `/` or `.`, two-digit month and day | `2027-03-05`, `2027/03/05`, `2027.03.05`, `2027-03-05T14:30Z` | year, month, day |
  | year last with `.` | `05.03.2027`, `5.3.2027` | day, month, year |
  | year last with `/` or `-` | `25/03/2027`, `03/25/2027`, `03-04-2027` | see below |
  | month name of the lexicon, day first | `5 March 2027`, `5th of March, 2027`, `05-Mar-2027`, `5. März 2027`, `1er mars 2027`, `5 de marzo de 2027`, `5 марта 2027 г.`, `5 marca 2027` | |
  | month name, month first | `March 5, 2027`, `Mar. 5 2027`, `March 5th, 2027` | |
  | CJK | `2027年3月5日`, `２０２７年３月５日`, `2027년 3월 5일` | |

- **Numeric order is settled or refused.** A year-last date with `/` or `-` is read, in this order of precedence: in the only order that gives a valid date (`25/03/2027`, `03/25/2027`) or the same date both ways (`05/05/2027`); in the order that agrees with a weekday next to it (`Thursday, 03/04/2027`); in the order every other such date of the message shows by its shape (`12/25/2026 … 03/04/2027`); day first when the language guess writes numeric dates day first only (ru, de, fr, es, it, pt, pl, tr, nl, uk); otherwise it gives nothing (`03/04/2027` in English with no hint, `ambiguous_order`). Dates of the message that show different orders settle nothing.
- **A year is required, and nothing relative.** `5 March`, `05.03`, `03/2027`, `March 2027`, weekdays and times alone give nothing; two-digit years (`05.03.27`) give nothing.
- **Weekday consistency.** A lexicon `weekday` phrase right before the date (across at most three spaces, commas, dots or brackets: `Fri, 5 Mar 2027`, `пятница, 5 марта 2027`) or right after it (across at most three spaces, commas, brackets or dashes: `5 March 2027 (Friday)`) must be the date's weekday; a contradiction drops the date (`weekday_mismatch`). A weekday that fits both readings of an ambiguous date settles nothing.
- **Times only as written.** `14:30`, `9:05`, `14:30:00` (seconds dropped), `2:30 pm`, `2 PM`, `11 a.m.` (`12 a.m.` is 00:00). A time belongs to a date when it starts right after it — after `T`, or past spaces, `,`, dashes, `|`, `@`, `/`, brackets, a weekday and the table's connector words (`at`, `в`, `г.`, `um`, `à`, …) within `TIME_REACH` (24) characters on the same line — or ends right before it across at most three spaces or commas (`14:30, 5 March 2027`). The first time of a range is taken (`14:00–18:00`). Hours above 23, minutes above 59 and `13:30 pm` give no time; the date stays.
- **Zones only as written**, right after the time: `Z` (as `UTC`); a zone name of the table in capitals (`UTC`, `CET`, `MSK`, `EST`, `PT`, …); `UTC` or `GMT` with an offset (`UTC+3`, `GMT-05:00`); an alias (`мск`, `по мск` as `MSK`); after one space or right after an ISO time, a bare offset `+0300` or `+03:00`. Offsets above 14 hours are refused. Lowercase names and unknown abbreviations give no zone. The zone string is ASCII, at most 16 bytes, with `−` written as `-`.
- **Only the message's own text.** Nothing from a block below a forward marker (`below_forward`, or, when nothing is flagged, from the first lexicon forward marker line of the text on: `Lexicon::forward_marker_line`, whose frame since algorithm 2 also takes `~`, `–` and `—` and whose phrases also the `ʼ` apostrophe), in the footer (`in_footer`, or after the first lexicon `footer` phrase when nothing is flagged), quoted (`BlockRole::Quote`), a reply attribution line (a block ending in `wrote:`, `пишет:`, `schrieb:`, …, whose date belongs to the quoted message), or inside a URL or markup attribute written in the text; nothing right after (within 4 characters of punctuation) an `order_ref`, `invoice_ref`, `booking_ref`, `ticket_ref`, `tracking` or `phone` phrase.
- **Boundaries.** A numeric date touching a letter or digit of a spaced script (`v2027.03.05`), a `/`, `\`, `_`, `#`, `№`, `+`, `@`, `=`, `&` or `%`, digits across `.`, `,`, `:`, `'` or a dash (`10.12.2027.1`, `2027-03-05-1234`, `Ratio 2027-03-05:1`), or a dash after a word (`report-2027-03-05`) gives nothing; a dash between two dates is a range and both are read (`05.03.2027–07.03.2027`). A month-name date whose day ends a range (`5–7 March 2027`, `5 - 7 March 2027`) gives nothing; a range of two full dates gives both. Three-digit days, five-digit years and years followed by more digits are no dates.
- **Look-alike digits are refused**, not repaired: a digit folded from a mathematical, circled or other compatibility form gives nothing; full-width digits are read; digits of other scripts are never digits here.
- **Role** from the nearest lexicon phrase ending at most `ROLE_BEFORE` (24) folded characters before the date with no digit between (in the block before only across nothing but punctuation, as in a table cell `Valid until:` | `05.03.2027`):

  | Phrase | Role |
  |---|---|
  | `validity` ("valid until", "expires at", "действителен", "срок действия", "gültig") | `Expiry` |
  | `amount_due` ("please pay", "amount due", "оплатить до", "zahlbar bis") | `Due` |

  Nearest wins, `Expiry` wins a tie. With a role: confidence `Likely`, score `SCORE_ROLE` (700); without: `DateRole::Unknown`, `Possible`, `SCORE_PLAIN` (400). The lexicon has no departure, arrival, check-in, check-out, delivery or event phrases yet, so those roles are never given.
- **Evidence** names: the form (`year_first`, `numeric`, `month_name`, `cjk`), what settled a two-order date (`order:shape`, `order:weekday`, `order:message`, `order:language`), `weekday_match`, `time`, `zone`, `role:<role>`.
- **Deterministic and bounded.** Equal input, lexicon and table give equal output. At most `MAX_CANDIDATES` (256) dates are examined per message, subject first (`candidates_capped`), and at most 4,096 month hits per part; every rule looks at a bounded window, so time is linear in the input size.
- `version()` is `<ALGORITHM>+<first 12 hex characters of BLAKE3(dates.toml)>+<lexicon version>`.

### `explain`

One step per date and decision, each with a rule name, the location and a skeleton of the text (`ddxddxdddd`, `dxAAAAAxdddd`); `role` steps carry the lexicon phrase and the distance, `chosen` steps the score. Never a date, time or text of the message; the tests assert it over fixtures, random dates and the hostile corpus.

| Rule | Meaning |
|---|---|
| `year_first`, `numeric`, `month_name`, `cjk` | a date of that form was found |
| `year_range`, `invalid_date`, `boundary`, `ambiguous_form` | the shape is no date (year out of range, no such day, joined to more text, both month-first and day-first) |
| `confusable` | a digit folded from a look-alike |
| `forwarded`, `footer`, `quoted`, `attribution`, `in_url` | not the message's own text |
| `negative` | right after a reference or phone phrase |
| `weekday_match`, `weekday_mismatch` | a weekday next to it agrees, or contradicts it (dropped) |
| `ambiguous_order` | a year-last date nothing settles (dropped) |
| `time`, `zone` | a time or zone was attached |
| `role` | the role phrase, with its distance |
| `chosen`, `duplicate`, `entities_capped`, `candidates_capped`, `log_truncated` | selection and caps |

### Constants

`ID` (`"dates"`), `ALGORITHM` (2: the forward markers come from the lexicon, the union of the five readers' lists and frames), `MAX_ENTITIES` (4), `MAX_CANDIDATES` (256), `SCORE_ROLE` (700), `SCORE_PLAIN` (400), `MIN_YEAR` (1900), `MAX_YEAR` (2199).

## Data file (`data/dates.toml`)

CC0, embedded at build time; its hash is part of the version. `format = "bento-dates/2"`. Every phrase is written folded.

- `[months.<lang>]`, `[weekdays.<lang>]`: the number of every lexicon `month` and `weekday` phrase (months 1–12, weekdays 1 = Monday to 7 = Sunday), keyed by language. A test checks both directions against the lexicon; the CJK marks `年`, `月`, `년`, `월` are read by the CJK grammar instead.
- `[zones]`: `names` (upper-case ASCII, at most 8 letters), `offsets` (the names that take an offset, `UTC` and `GMT`), `[zones.aliases]` (folded phrase to a zone name).
- `[connectors.<lang>]`: grammar words between a date and its time, at most 16 characters, no digits.
- `[attribution]`: reply attribution endings.
- Refused with `dates_syntax` (also for the `[forward]` section format 1 had: forward marker lines are the lexicon's `forward_marker` markers now), `dates_format`, `month`, `weekday`, `language`, `zone`, `zone_offset`, `zone_alias`, `connector`, `attribution`.

## Lexicon concepts read

`month` (month names and the CJK year mark), `weekday` (consistency, order, time reach), `validity` and `amount_due` (roles), `order_ref`, `invoice_ref`, `booking_ref`, `ticket_ref`, `tracking`, `phone` (negatives), `footer` (text footer marker), and the `forward_marker` markers (text forward marker lines). The language guess is the language with strictly more lexicon hits than any other (`Prepared::language_counts`); a tie gives no guess.

## Languages

Month names in en, ru (full) and de, fr, es, pt, it, pl, tr (draft lexicon phrases); weekdays also in nl, zh, ja, ko; CJK dates in zh, ja, ko. Numeric forms are language-neutral; the language guess only decides the order of year-last `/` and `-` dates. Connectors in en, ru, de, fr, es, pt, it, nl, pl, tr. No Dutch month names (the lexicon has none), no Ukrainian.

## Limits

- No relative dates and no year guessing (`5 March` gives nothing even in a booking for next week); a host-supplied `now` would be needed (EXTRACTION, QUESTIONS).
- Roles: only `Expiry` and `Due`; "due date", "departure", "check-in" and similar labels need lexicon concepts first.
- Two-digit years, `5.3.27`, `14h30`, `14.30 Uhr`, CJK times (`14時30分`) and single-character CJK weekdays (`（金）`) are not read; a time after a CJK weekday in brackets is not attached.
- `locale_hint` is not used for the order of numeric dates (it may be the account's language rather than the sender's).
- Outlook-style quoted headers without a forward marker line (`Sent: Tuesday, March 2, 2027`) are read as dates unless the content pipeline flags them.
- Zone names are read as written and never resolved to offsets (`IST`, `CST` stay ambiguous).

## Tests

- `src/calendar.rs`: leap years, month lengths, validity, known weekdays, and the weekday advancing by one every day from 1900 to 2199.
- `src/part.rs`: URL and attribute marks.
- `src/tests.rs`: the embedded table parses; months and weekdays against the lexicon both ways; every broken-table rule by name; the version; every form (year first, dotted, slashes settled by shape, ambiguous slashes, weekday, other dates and language settling the order, month names day first and month first in nine languages, CJK); a day and a year required; ranges; times and connectors; zones; weekday consistency; roles and table-cell labels; confidence and score; locations; hard negatives (versions, phones, fractions, IP addresses, order numbers, references, files, paths, times without dates, relative words, two-digit years, card expiry, builds); look-alike and full-width digits; own text only; text forward markers (`a_text_forward_marker_line_ends_own_text`: dashes, `>`, `~`, `—` and the `ʼ` apostrophe, no marker inside a sentence, the pipeline's flags first) and footer markers; duplicates; the cap and ranking; the candidate cap; explain without dates.
- `tests/conformance.rs`: English and Russian flights with weekdays, times and zones, invoices with due dates, vouchers and certificates with expiry, ISO times with `Z` and offsets, a slash date in Russian, an ambiguous date, a contradicting weekday, hard negatives, forwarded, footer and quoted blocks, and the conformance suite with its personal-mail and hostile corpora; personal mail gives no dates.
- `tests/adversarial.rs`: `vuln_lookalike_digits`, `vuln_forwarded_date`, `vuln_quoted_date`, `vuln_footer_date`, `vuln_date_in_url`, `vuln_contradicting_weekday`, `vuln_ambiguous_order`, `vuln_reference_as_date`, `vuln_candidate_flood`, `vuln_explain_leak`.
- `tests/properties.rs` (proptest): random pieces and arbitrary text never panic, are deterministic, keep the cap, pass `verify_entities` and stay in the year range; every valid date from 1900 to 2199 written in six forms reads back exactly; the day after a month's last day gives nothing; explain never carries a random date; the hostile corpus with its canary; every input cap at once.

Run: `mise exec -- cargo test -p bento-extract-dates -j 4`.
