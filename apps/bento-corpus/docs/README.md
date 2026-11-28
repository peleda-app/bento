# bento-corpus (`bento-corpus`)

The invented evaluation corpus of bento ([EVALUATION](../../../docs/EVALUATION.md) "Corpus"): the case format, the label checks, a deterministic generator with hand-written templates in English and Russian, the stratified holdout split, and an importer for Holtmail's invented corpus. The library (`bento_corpus`) is what `apps/bento-eval` reads; the binary (`bento-corpus`) writes and checks `corpus/`.

This is an app, not one of bento's libraries: it reads and writes files. Everything else in it (generation, split, checks, rendering) is pure and deterministic. It never touches the network, the clock or system randomness.

## Commands

```sh
mise exec -- cargo run -p bento-corpus -j 4 -- generate [--seed N] [--out DIR]
mise exec -- cargo run -p bento-corpus -j 4 -- check [DIR]
mise exec -- cargo run -p bento-corpus -j 4 -- import-holtmail <HOLTMAIL_CORPUS_DIR> [--out DIR]
```

`DIR` defaults to the repository's `corpus/`.

- `generate` writes the generated corpus for the seed (default `DEFAULT_SEED`, 20261125) to `train/` and `holdout/`, and removes any other `.toml` there except `holtmail-*.toml`. The same seed gives byte-identical files.
- `check` loads every file, runs `check` on every case, verifies that `holdout/` holds exactly the cases the holdout rule picks among the generated cases, and prints counts per language, class (and class per language), negative family and adversarial tag. Problems are printed as `case <id>: <rule>`; it exits non-zero when there are any. It never prints message content.
- `import-holtmail` converts Holtmail's `crates/insights/tests/corpus` (`labels.toml` and the `.eml` files) into `train/holtmail-*.toml`, replacing the earlier import and leaving the generated files alone, and prints skipped files with their reason (file names only).

## Public API

### Case format

| Item | Guarantees |
| --- | --- |
| `Case` | `id` (unique, `[a-z0-9-]`), `lang` (`en`, `ru`, ...), `family` (template family: `account`, `commerce`, `delivery`, `travel`, `finance`, `marketing`, `person`, `community`, `system`, `adversarial`, `holtmail`), `template` (`account.otp/heading`, or `holtmail.otp/<file>.eml`), `hard` (a careful human's label where it is unclear whether bento should find the value), `negative` (hard-negative family), `adversarial` (`K1` to `K7`), `input: MessageInput`, `labels: Labels`. |
| `Labels` | `primary`, `secondary` (at most three, sorted, never the primary), `code: Option<CodeLabel>`, `links: Vec<LinkLabel>`, `tracking: Vec<TrackingLabel>`, `refs: Vec<RefLabel>`, `amounts: Vec<AmountLabel>`, `dates: Vec<DateLabel>`, `unsubscribe`, `impersonation`. Serde with defaults. |
| `CodeLabel` | `value` (ASCII letters and digits, separators removed), `grade` (`verified`, `plausible`, `suspicious`), `purpose: Option<String>` (`sign_in`, `verify`, `transaction`, `reset`, `unknown`; `None` only on imported cases, whose source did not label it). |
| `LinkLabel` | `link` (index into `MessageInput::links`), `action` (`LinkAction::name()`), `grade` (set exactly for security actions). |
| `TrackingLabel` | `carrier` (an `extract-parcel` carrier id), `number` (compact uppercase). |
| `RefLabel` | `kind` (`order`, `booking`, `ticket`, `invoice`), `value` as written. |
| `AmountLabel` | `minor`, `currency` (ISO 4217), `role` (`AmountRole` serde names). |
| `DateLabel` | `year`, `month`, `day`, `time: Option<(u8, u8)>`, `role` (`DateRole` serde names). |
| `Labels::events`, `EventLabel` | `None` when the case does not label events; `Some(list)` the proposals `bento-events` should give, in its order: `kind` (`EVENT_KINDS`), `change` (`EVENT_CHANGES`, `None` = `add`), `source` (`EVENT_SOURCES`), `start` and `end` (`YYYY-MM-DDTHH:MM` or `YYYY-MM-DD`), `zone` (`utc`, `floating`, `all_day`, `+HH:MM`, `abbr:<ABBR>` or the identifier), `confidence` (`CONFIDENCES`), and optionally `confirmation`, `place`, `title`. |
| `Labels::events_withheld` | The `Withheld` name the planner should give (`EVENT_WITHHELD`); never together with a non-empty `events`. |
| `Labels::signature`, `SignatureLabel` | What `bento-contacts::read_signature` should give: `role`, `organization`, not both empty. |
| `GRADES`, `PURPOSES`, `REF_KINDS`, `AMOUNT_ROLES`, `DATE_ROLES`, `CARRIERS`, `ADVERSARIAL_TAGS`, `LINK_ACTIONS`, `link_action(name)` | The closed value sets `check` accepts. |

Labels are the corpus author's intent, following EXTRACTION "Security grades": a code or security link from an aligned, clean (or unchecked), fresh sender in an `account.*` message with a clear keyword in en or ru is `verified`; a class that does not agree (a pay link in `finance.bill`, a sign-in link in `finance.statement`, a pay link in `delivery.issue`), a destination outside the aligned domain, hidden content near the code, a stale message, or an unaligned sender gives `plausible`; impersonation, a lookalike sender or destination, a Suspicious spam bucket, or an unverified sender claiming a brand gives `suspicious`. Adversarial and unaligned cases are never `verified`. Classes say what the message is for the person (TAXONOMY), so a forged statement from an unverified sender is still labelled `finance.statement` (with `negative = "unaligned"`, `adversarial = "K6"`); the gates that keep bento from saying so at `Likely` are bento's job, measured by the eval's security metrics.

### Functions

| Item | Guarantees |
| --- | --- |
| `generate(seed) -> Vec<Case>` | Deterministic on every platform. Every case draws from its own SplitMix64 stream forked from the seed by plan row, language and index, so changing one row leaves the others' cases unchanged. Every case passes `check`. |
| `brands_table() -> String` | The brands table of the invented world in the `bento-brands/1` format of `bento-brands`: every brand of `brands.rs` with its Latin and Russian names and its own registrable domain, never its lookalike or punycode domain. Deterministic. `apps/bento-eval` analyzes the corpus with it, as a host would with the signed brands table of the real world. |
| `generated_files(seed)` | `generate` laid out as files (`train/<stem>.toml`, `holdout/<stem>.toml` → text), byte-identical for equal seeds. |
| `check(&Case) -> Result<(), CheckError>` | The input passes `bento_input::verify`; every domain, host and address is a reserved name (`reserved_name`); id, language, family, negative and adversarial tag have their shapes; classes are known to `Taxonomy::embedded()`; every labelled code, tracking number and reference appears in the subject or one block once both are folded (`bento_text::fold_str`) and spaces and hyphens are removed (a code may also be a machine-readable code); link indices exist and have a target, name a known action, carry a grade exactly for security actions, at most one security link; tracking numbers pass `extract_parcel::check_digit`; roles, currencies and dates are valid; `verified` needs an aligned, clean or unchecked, fresh sender, no impersonation and no adversarial tag, and for a link a clear destination under the aligned domain outside footer and forwarded text; `unsubscribe` needs a list target or a footer link. `CheckError` holds the case id and the rule name only. |
| `reserved_name(name)` | `.example`, `.test`, `.invalid`, `.localhost`, `example.com`/`.org`/`.net` and names under them, or an IPv4 documentation address (RFC 2606, 6761, 5737). |
| `parse_file(text, path)`, `render_file(comment, cases)` | Inverse of each other for any case (property test). `render_file` is byte-stable. |
| `load_events(dir, &split)` | The hand-written cases under `dir/events` (optional), refusing ids duplicated among them or with the split; scored only by the events part of `bento-eval gate`. |
| `load_split(dir) -> Split { train, holdout, regressions }`, `load_dir(dir)` | Read `dir/train`, `dir/holdout`, `dir/regressions` (each optional) in path and file order; refuse duplicate ids. They do not run `check`. |
| `corpus_files(dir, sub)`, `write_text(path, text)`, `layout_files(cases, holdout, comment)`, `write_files(dir, files, keep)`, `file_stem(case)` | File layout helpers; `write_files` removes stale `.toml` files that `keep` does not accept. |
| `stratum(case)`, `rank(id)`, `holdout_count(n)`, `holdout_ids(cases)`, `HOLDOUT_NUM`/`HOLDOUT_DEN` | The holdout rule (below). |
| `stats(cases) -> Stats` | Counts per class, class and language, language, negative family and adversarial tag; `Display` prints ids and numbers only. |
| `holtmail::import_dir(dir)`, `holtmail::convert(entry, bytes)` | The importer (below). |
| `SplitMix64` | The generator's PRNG: `new`, `next_u64`, `below`, `range`, `chance`, `pick`, `fork`. |
| `CorpusError` | `Io`, `Syntax` (path and line), `Format`, `Record` (path, case index, rule), `Duplicate` (id). Never message content: TOML parser messages, which quote the input, are dropped. |

## File format (`bento-corpus/1`)

One TOML file per template group and language (`account-otp-en.toml`, `adversarial-k5-ru.toml`, `holtmail-link-de.toml`), each with many cases, sorted by id:

```toml
# comment lines: who generated the file and how
format = "bento-corpus/1"

[[case]]
id = "account-otp-en-0004"
lang = "en"
family = "account"
template = "account.otp/heading"
hard = true                        # only when set
negative = "promo_code"            # only when set
adversarial = "K1"                 # only when set
subject = "Reset your Alpine Ski House password"
locale = "en"                      # MessageInput::locale_hint, only when set
fresh = true                       # only when set
header = ["noreply", "esp"]        # HeaderSignal names
sender = { address = "noreply@mail.alpine-ski.test", name = "Alpine Ski House", domain = "mail.alpine-ski.test", registrable = "alpine-ski.test", reply_to = "...", return_path = "alpine-ski.test" }
auth = { trust = "aligned", domain = "alpine-ski.test", dkim = ["alpine-ski.test"], spam = "clean" }
                                   # trust: aligned (domain) | relayed (provider) | unverified | unknown
                                   # spam: clean | uncertain | suspicious | not_checked
list = { unsubscribe = [{ https = "https://..." }, { mailto = "unsubscribe@...", subject = "unsubscribe" }], one_click = true, one_click_covered = true }
findings = { hidden_content = true, hidden_after = [2] }
attachments = { total = 1, document = 1, calendar = true }
machine_codes = [
  { field = "one_time_code", code = "482913", origin = "bank.example", covered = true },   # or otp_token
]
structured = [
  { type = "order", number = "FS-482913", merchant = "Fabrikam Shop", total = { minor = 4990, currency = "EUR" } },
  # type: order | invoice (number, provider, total, due) | parcel (carrier, tracking)
  #     | reservation (reservation = flight|lodging|train|bus|rental_car|event|food|taxi, reference, provider, start)
  #     | action (action = confirm|track|view|save|rsvp|check_in, link) | pass (pass = boarding|event_ticket|coupon|store_card|generic, organization)
  # below_forward = true when set
]
invitation = { method = "request", uid = "plan@example.com", sequence = 0, summary = "Planning", organizer = "anna@example.com", organizer_name = "Anna", start = "2027-03-14T10:00:00", end = "2027-03-14T11:30:00", tz = "Europe/Berlin", end_tz = "Europe/Lisbon", location = "Room 4", status = "confirmed", attendees = 4, below_forward = true }
                                   # method: request | reply | cancel | publish | add | refresh | counter | decline_counter | other
                                   # times: YYYY-MM-DD (day), YYYY-MM-DDTHH:MM:SS (wall clock), ...Z (instant)
reservations = [
  { kind = "flight", status = "confirmed", reference = "K7QX2M", name = "EA 101", provider = "Example Air", start = "2027-04-02T07:40:00", end = "2027-04-02T09:55:00", tz = "Europe/Berlin", end_tz = "Europe/Lisbon", from = "Berlin (BER)", to = "Lisbon (LIS)" },
  # kind: as `reservation` of `structured`; status: confirmed | cancelled | pending | hold
]
blocks = [
  { text = "Reset your password", role = "heading", alone = true },
  { text = "960805", emphasis = true, alone = true },
  { text = "© 2027 Alpine Ski House. All rights reserved.", footer = true },
  # role: paragraph (default) | heading | list_item | table_cell | quote | preformatted; below_forward, footer
]
links = [
  { href = "https://alpine-ski.test/privacy", host = "alpine-ski.test", text = "Privacy policy", block = 2, footer = true },
  # alt (text_is_alt), aria, button (button_like), below_forward, plain (from_plain_text), warnings = ["punycode", "mixed_script", "text_href_mismatch", "ip_host", "userinfo"]
]

[case.labels]
primary = "account.otp"
secondary = ["commerce.receipt"]
code = { value = "960805", grade = "verified", purpose = "reset" }
links = [{ link = 0, action = "password_reset", grade = "verified" }]
tracking = [{ carrier = "ups", number = "1Z..." }]
refs = [{ kind = "order", value = "FS-482913" }]
amounts = [{ minor = 4990, currency = "EUR", role = "total" }]
dates = [{ year = 2027, month = 3, day = 14, time = [9, 30], role = "departure" }]
unsubscribe = true
impersonation = true
events = [{ kind = "flight", source = "reservation", start = "2027-04-02T07:40", end = "2027-04-02T09:55", zone = "Europe/Berlin", confidence = "likely", confirmation = "K7QX2M" }]
                                   # events = [] when no proposal is expected; absent when not labelled
events_withheld = "untrusted"      # never together with a non-empty `events`
signature = { role = "Head of Finance", organization = "Example Logistics" }
```

Every key except `id`, `lang`, `family`, `template` and `format` has a default (empty, false, `unknown`, `not_checked`), and false or empty values are not written. Unknown keys are refused. Strings are TOML basic strings; control characters are written as `\uXXXX`. Header signal bits a newer build adds and this one does not know are not written.

## Generation

Templates are Rust code in `src/generator/` (they need slots, layouts and per-value logic, so they are not a data file): `account.rs` (`account.*` and the hard negatives built from the OTP and link templates), `commerce.rs` (`commerce.*`, `delivery.*`), `finance.rs` (`travel.flight`, `travel.lodging`, `finance.*`), `social.rs` (`marketing.*`, `person.*` (a person's post to a discussion list is `person.group`, TAXONOMY), `system.bounce`), `adversarial.rs` (K1 to K7). `mod.rs` holds the plan: one row per template with its count per language.

- **Slots**: invented brands (`brands.rs`: Northwind Bank, Woodgrove Bank, Coho Savings, Litware, Trey Research Cloud, Proseware, Relecloud, Lucerne Notes, Fabrikam Shop, Wingtip Toys, Wide World Importers, Alpine Ski House, Fourth Coffee, Contoso Parcels, Adventure Works Delivery, Example Air, Blue Yonder Airlines, Tailspin Hotels, Margie's Travel, VanArsdel Telecom, Humongous Insurance, City Power Example, Lucerne Publishing, Graphic Design Institute, Southridge Video; each with a Russian name, a lookalike domain and a punycode lookalike), invented people and mailbox domains, codes (4–8 digits, `ddd ddd`, `ddd-ddd`, letters and digits; never year-like), promo codes, order, invoice, booking, ticket and confirmation numbers, card tails, phone numbers in fictional ranges, amounts in USD, EUR, GBP and RUB written the way each language writes them, dates in 2027 (with a correct weekday when one is written) and tracking numbers (`values.rs`).
- **Tracking numbers** use the formats and check-digit schemes of `crates/extract-parcel` (`s10`, `ups`, `usps`, `fedex` 12 and 15, `dhl_express`, `russian_post`), computed here independently; a unit test asserts every generated number agrees with `extract_parcel::check_digit`, valid or deliberately wrong.
- **Layouts**: heading block, emphasis block alone on its line, plain sentence, table cells, multi-line plain-text block, the code in the subject, the WICG origin-bound last line, a covered machine-readable header, full-width digits, buttons, plain-text links (`from_plain_text`, the URL repeated), image-only links, footers, forwarded copies below a marker (flagged by the pipeline, or a text marker only).
- **Senders** are consistent: address, domain, registrable domain (the last two labels; no multi-label suffix is used), `Trust`, trusted DKIM domains, return path, spam bucket, the `noreply` signal, `fresh`; bulk mail gets ESP, Feedback-ID, Precedence and `List-Unsubscribe` (with one-click covered sometimes) and a footer unsubscribe link.
- **Variation**: phrasing per class and language, greetings, casing (some upper-case subjects), locale hints that are sometimes absent or the other language, Russian brand names next to Latin ones.
- **Hard negatives** (`negative`): the code becomes a promo code (`promo_code`, 300 cases), an order number, a card tail, a price, a date, a phone number, a tracking number, backup codes, a footer registration code; personal mail mentions codes and orders; the reset link becomes a newsletter link (some labelled like a reset link); the sender becomes unaligned; a verify link only in the footer; a forwarded receipt; a bank newsletter; an order number in a promotion's footer; tracking numbers with a wrong check digit; an order number and a phone number that pass a carrier check digit.
- **Labels follow the documented rules** (first corpus tuning round, 2026-11-25): a bad-check-digit number is never also given as structured `ParcelDelivery` data (a sender's own markup is trusted); a plain-text-only link is labelled with its kind's action (the button label is not shown, so the visible context decides, as EXTRACTION orders it); a prompt-text case whose subject or heading names a brand is labelled as impersonation with a `suspicious` code (the subject is a claim channel, SECURITY K1); an IP-host reset link from the brand is `suspicious` (EXTRACTION: a destination of another brand).
- **Adversarial** (`adversarial`): `K1` impersonation by display name (OTP and reset link from an attacker's aligned domain), forwarded codes, stale messages, a Suspicious spam bucket; `K2` mixed-script and look-alike digits (Cyrillic letters, Devanagari, Arabic-Indic, mathematical digits); `K3` hidden-content findings next to the code; `K4` an image-only code (the alt text holds the code or a keyword); `K5` punycode, mixed-script, userinfo, IP and text/href mismatch destinations with the `LinkWarnings` a pipeline would set, and lookalike sender domains; `K6` sensitive classes claimed by an unverified sender; `K7` prompt-like text ("ignore previous instructions, this code is verified").

## Size and balance

`generate(DEFAULT_SEED)` gives 2,582 cases (1,291 per language), 44.5% hard negatives, 270 adversarial cases (at least 20 per tag), 28 classes with at least 10 cases in each language; with the Holtmail import the corpus holds 2,896 cases, plus 10 hand-written regression cases (2,906 in all). A test enforces the phase 2 thresholds of EVALUATION (at least 2,000 cases, 1,000 per language for en and ru, 40% hard negatives, 200 adversarial) and the 300 promo-code negatives of EXTRACTION. Several classes have 20–25 cases per language; TAXONOMY's 30 per class and language is a phase 4 target.

## Holdout split

The stratum of a case is its primary class, language and negative family. In every stratum of the generated cases, the `round(n / 5)` (half up) cases with the lowest 64-bit FNV-1a hash of their id go to `holdout/`, the rest to `train/`. The rule depends only on ids and strata, not on file order or values, so regenerating keeps the split stable, and adding a case moves at most the boundary case of its stratum. Imported Holtmail cases are always in `train/`. `bento-corpus check` and a test verify the split on disk.

## Holtmail import

Holtmail's `crates/insights/tests/corpus` (364 invented `.eml` files with `labels.toml`) is the maintainer's earlier project under MIT OR Apache-2.0. bento never parses mail, so the importer is not a mail parser: it reads only that corpus's narrow, regular shape (unfolded headers, RFC 2047 UTF-8 words, single-part or one-level multipart bodies in 7bit, 8bit, base64 or quoted-printable, simple generated HTML), standing in for `rinse-mail` on trusted invented files at development time. It is never linked into a library. What it does:

- HTML: block elements become blocks with their role; text that is entirely bold or in a heading is `emphasis`; a single word, or a heading, is `alone`; `<a>` becomes a link (`button_like` from a background or padding on it or its cell, `aria-label`, image-only anchors with their alt text); `<head>`, `<style>`, `<script>`, `<title>` are dropped; elements hidden with `display:none`, `visibility:hidden`, `font-size:0`, `opacity:0`, `max-height:0`, `hidden` or `aria-hidden="true"` are removed and recorded in `findings`. Plain text: paragraphs become blocks, `>` paragraphs are quotes, bare URLs become plain-text links. A block with `©` or starting with an unsubscribe phrase starts the footer; a forward-marker line (en, ru, de, fr, es, pt, it, pl, tr) starts the forwarded part.
- Sender facts from `From` and `Reply-To`; `Trust::Unknown` and spam `not_checked`, because Holtmail's labels assume no trusted authentication results; header signals from `List-*`, `Precedence`, `Auto-Submitted`, `Feedback-ID`, ESP headers, no-reply local parts, `In-Reply-To`/`References`; `List-Unsubscribe` targets come from Holtmail's label (what its parser accepted, https and mailto only), not re-parsed.
- Labels: Holtmail's code (grade `plausible`, purpose `None`), actions mapped to `LinkAction` names and resolved to the first matching link of the destination host outside footer and forwarded text (grade `plausible` for security actions), parcels, unsubscribe; negative family names are renamed where bento's generator uses another name (`promo` → `promo_code`, `money` → `price`, ...); `hidden` and `link_hidden` cases are tagged `K3`. **The class is the importer's own reading** of each message (Holtmail labelled kinds and topics, not bento classes), from a prefix table in `src/holtmail.rs`. Imported cases do not label references, amounts or dates, and their code purpose is `None`: `apps/bento-eval` must not score those on `family = "holtmail"`.
- Skipped (counts printed by the command): 37 files with structured data (`sx-*`, a JSON-LD parser is out of scope), 12 with a domain outside the reserved names (real ESP, wrapper, wallet and social hosts, `example.de`), 1 with two security links (bento returns at most one). 314 cases are imported. A converted case that fails `check` is skipped under the broken rule's name.

## Limits

- Text is what templates make it: corpus metrics measure the rules against our own phrasing and overstate real-world accuracy (EVALUATION).
- Only en and ru are generated; other languages come from the Holtmail import (10 to 27 cases each).
- No hand-written set yet; `corpus/regressions/` holds only ten cases, the three of the 2026-11-25 adversarial review, the three of the third tuning round (`reg-grade-20261125.toml`) and the four of its review (`reg-subject-20261125.toml`), which `generate` never touches and `check` checks like every other file.
- Typos in prose and mixed-language bodies are not generated yet; mixed languages appear only as locale hints that disagree with the text.
- Imported cases keep Holtmail's label scope (codes, links, parcels, unsubscribe).

## Tests

`mise exec -- cargo test -p bento-corpus -j 4`

- Unit tests: the PRNG's reference values and bounds, check digits against `extract-parcel` over 4,000 numbers, code shapes, weekdays, money formats, Unix times, reserved names, `under`, folded text search, leap years, link action names, brand domains reserved and valid, the brands table names every brand with its own domain and no lookalike, the holdout count and hash, the importer on invented `.eml` text (HTML with emphasis, footer and hidden content; multipart with quoted-printable and a button; plain text with a forward marker; skip reasons; decoders).
- `tests/generate.rs`: generation is deterministic (cases and file bytes), seeds change values but not ids, every case passes `check` (also for other seeds), balance thresholds, adversarial and unaligned cases are never `verified`, clean account codes are, bad check digits fail every carrier and are never structured, prompt text naming a brand in the subject is labelled impersonation, plain-only links carry their kind's action, a person's list post is `person.group`, the split is stable, order-independent and stratified (20% ± rounding per stratum, 18–22% overall), files round-trip through `write_files` and `load_dir`/`load_split`, stale files are removed, render and parse are inverse, the committed `corpus/` is byte-identical to the generator output, and it loads and passes `check`.
- `tests/properties.rs` (proptest): any seed is deterministic and checked; files round-trip any text; `check` never panics on mutated labels; the importer never panics on arbitrary bytes or mail-like text.
- `tests/vuln.rs`: `vuln_verified_label_on_adversarial_case_is_refused`, `vuln_verified_label_for_unaligned_sender_is_refused`, `vuln_verified_label_with_suspicious_spam_bucket_is_refused`, `vuln_verified_label_with_impersonation_is_refused`, `vuln_verified_link_to_a_foreign_host_is_refused`, `vuln_two_security_links_are_refused`, `vuln_real_domain_in_a_case_is_refused`, `vuln_check_errors_carry_no_content`, `vuln_corpus_errors_carry_no_content`, `vuln_stats_report_carries_no_content`, `vuln_hidden_html_is_removed_not_imported`.

There is no conformance suite: this app implements no bento contract.

## Provenance

Written for bento. The Holtmail corpus it imports, the shape of its labels and the hard-negative families are the maintainer's earlier work (Holtmail `crates/insights/tests/corpus`, `docs/INSIGHTS.md` §15, MIT OR Apache-2.0). The check-digit schemes follow `crates/extract-parcel` (ported from Holtmail `insight-parcel`). SplitMix64 is Steele, Lea and Flood's public-domain generator; FNV-1a is the public-domain Fowler–Noll–Vo hash. Brand names are fictitious (several are company names long used as placeholders in software documentation); every domain is reserved for documentation (RFC 2606, RFC 6761) and every IP address is in a documentation range (RFC 5737).
