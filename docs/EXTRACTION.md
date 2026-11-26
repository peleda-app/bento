# Extraction

What bento pulls out of a message, how, and how each extractor avoids false positives. The starting point for codes, links, parcels and unsubscribe is Holtmail (`insight-code`, `insight-links`, `insight-parcel`, `insight-unsubscribe`, `insight-schemaorg`; design in Holtmail `docs/INSIGHTS.md` §7), whose rules, tables and fixtures are ported and extended here. This document states the rules; each extractor's README holds its tables, weights and limits.

## Entities

From `crates/extract/src/entity.rs` ([crates/extract/docs/README.md](../crates/extract/docs/README.md)):

```rust
pub enum EntityValue {
    OneTimeCode { code: String, purpose: CodePurpose, origin: Option<String>, expires_in_secs: Option<u32> },
    Link { action: LinkAction, link: u32, destination: Destination },
    Unsubscribe { targets: Vec<UnsubscribeTarget>, one_click: bool, footer_link: Option<u32> },
    Tracking { carrier: String, number: String, track_url: Option<String> },
    OrderRef { number: String },
    BookingRef { reference: String, scheme: BookingScheme },   // Pnr, Hotel, Rail, Car, Event, Generic
    TicketNumber { number: String },                             // 13-digit airline e-ticket
    InvoiceRef { number: String },
    Amount { minor: i64, currency: String, role: AmountRole },  // Total, Due, Paid, Refund, Charge, Balance, Unknown
    DateTime { value: LocalDateTime, zone: Option<String>, role: DateRole }, // Departure, Arrival, CheckIn, CheckOut, Delivery, Due, Expiry, Event, Unknown
}
pub enum CodePurpose { SignIn, Verify, Transaction, Reset, Unknown }
pub enum LinkAction { VerifyEmail, Confirm, Activate, MagicSignIn, PasswordReset, ApproveSignIn, DenySignIn, SignIn, Pay,
                      ViewOrder, Track, CheckIn, ManageBooking, WalletSave }
pub struct Destination { host: Option<String>, unwrapped_host: Option<String>, opaque_tracker: bool,
                         text_host: Option<String>, warnings: LinkWarnings }
```

Security entities are `OneTimeCode` and a `Link` whose action `is_security` (`VerifyEmail`, `Confirm`, `Activate`, `MagicSignIn`, `PasswordReset`, `ApproveSignIn`, `DenySignIn`, `SignIn`, `Pay`). They are the only ones with a `grade`. Not every variant is produced yet: `CodePurpose::Verify` never is, and the roles and schemes each extractor gives are listed in its section below.

## Common defenses (every extractor)

- **Own content only.** Nothing below an inline-forward marker (the pipeline's flag; when it flagged nothing, `extract-code`, `extract-links`, `extract-money`, `extract-dates`, `extract-refs`, `extract-parcel` and `classify-rules` also stop at a forward marker line of the text such as `-----Original Message-----`: a whole line that is one of the lexicon's `forward_marker` phrases once its frame of spaces, dashes, underscores, equals signs, asterisks, colons, tildes and `>` is removed, one list and one rule for all seven, [crates/lexicon/docs/README.md](../crates/lexicon/docs/README.md); `extract-structured` reads typed structured items, each with its own `below_forward` flag, and no text), nothing at or after the footer marker (except unsubscribe), nothing from quoted blocks, nothing only inside a URL or markup attribute written in the text (Holtmail rules `forwarded`, `footer`, `in_url`).
- **Visible text only.** `rinse-mail` already drops hidden content (`display:none`, zero-size, same-color text, `aria-hidden`, templates); bento never sees it. Image alternative text (`text_is_alt`) is never a source of security entities.
- **Folding with an offset map.** Matching runs on text folded character by character (NFKC, lowercase, full-width digits to ASCII); values are reported at their location in the original text and must fold to the same thing (`verify_entities`).
- **Script-aware boundaries.** A candidate must not touch a letter or digit of a spaced script, so `验证码是123456` works and `abc123456def` does not; a CJK, kana or Hangul character is a token of its own.
- **Confusable digits are refused, not repaired.** A run that mixes ASCII digits with look-alikes (Arabic-Indic, Devanagari, mathematical, superscript, circled digits, Cyrillic `З`, `O` for `0`, `l` for `1`) is no candidate. Full-width digits are the one mapping allowed, because CJK mail uses them honestly.
- **Ambiguity gives nothing.** When two values are equally good, none is returned.
- **Caps.** Input caps come from `bento_input::verify` (256 KiB of body text, 2,048 blocks, 500 links); each extractor caps its candidates and gives nothing beyond; a value touching a cut or crossing a block is dropped.

## One-time codes (`extract-code`)

At most one `OneTimeCode`. Sources in order, the first that answers wins ([crates/extract-code/docs/README.md](../crates/extract-code/docs/README.md)):

1. **Machine-readable field.** An `OTP-Token` header ([draft-goto-otp-token-01](https://www.ietf.org/archive/id/draft-goto-otp-token-01.html)) or a `One-Time-Code` header ([draft-wells-origin-bound-one-time-codes-00](https://www.ietf.org/archive/id/draft-wells-origin-bound-one-time-codes-00.html)) parsed by `rinse-mail` into `MachineCode { code, origin, covered }`. A field covered by an aligned DKIM signature is `Certain` with the field's origin; whether that origin matches the aligned domain is a grade condition. An uncovered field is `Likely` (650) and stands only when the origin-bound line and the heuristic give no code or the same code; a contradiction gives no code at all (`machine:text_conflict`), because any relay can add an unsigned header. Usable fields that disagree give no code (`machine:conflict`). Both drafts are unstable; the parser accepts only the strict common subset.
2. **Origin-bound last line.** The WICG format ([Origin-bound one-time codes delivered via SMS](https://wicg.github.io/sms-one-time-codes)) used in mail: the last non-empty line `@host #code` of the last own block, above any forward marker. `Certain`, provenance `OriginBound`, origin `host`.
3. **Heuristic** (Holtmail `insight-code` §7.1, extended):
   - **Gates**: `List-Id` without `Auto-Submitted` gives nothing; a bulk header (`Precedence: bulk`, `list` or `junk`, `Feedback-ID`, or a mail service provider header with `List-Unsubscribe`) with no `otp_keyword` in the subject gives nothing, and with one only digit shapes are read; a backup or recovery code phrase (door and intercom codes included) gives nothing; an `otp_keyword` phrase must sit in the subject or the first 4,096 characters of own body text.
   - **Candidates**: 4–8 digits; `ddd ddd` and `ddd-ddd`; 6–8 letters and digits with both present. Runs touching letters, joiners, combining marks or digit look-alikes, or holding look-alike digits, are refused; every such refusal but an ordinary letter next to the run caps the message's code at `Possible` (`lookalike_present`).
   - **Hard negatives** (score 0, each a named rule): `forwarded`, `quoted`, `footer`, `in_url`, `not_code`, `hex_color`, `masked_number` (card and account tails), `time_shape`, `date_shape`, `version_shape`, `year_near_month`, `money`, `percent`, `quantity`, `phone`, `grouped_digits`, `postcode`, `reference_prefix` (unless a code keyword sits between), `promo_keyword` (a promo phrase as close as the code keyword), `sale_context` (a sale or shopping phrase in the same sentence). Tracking numbers are longer than any candidate; barcode words are reference words.
   - **Score** as Holtmail (keyword distance, subject echo, emphasis, alone on its line, early position; letters-and-digits and year-like values lose points). `Likely` from 600, else `Possible`, never `Certain`. Output only the best value when it beats the next by 150 or more; three or more same-shape values are a list and give nothing; a subject holding a promo or sale phrase gives nothing. Once a value is chosen and scores at least 600, it gains 50 (`subject_keyword`, algorithm 3) when the message's own subject (nothing in the message forwarded, no reply, which is the `reply` header signal or a quoted block, and no reply or forward prefix of the lexicon's `subject_prefix` markers such as `Fwd:`, `Re:` or `Пересл.:` before the subject; algorithm 4) holds an `otp_keyword` phrase, no positive code candidate and no candidate of the chosen value, even one a hard negative zeroed (algorithm 5: a subject that shows another code, even one that lost, disagrees with the chosen value, and the value itself in the subject already earned `subject`; another value a hard negative zeroed, such as `order 4821`, still allows the bonus); added after the choice, this never changes which value is chosen or whether one is, and never lifts a `Possible` code to `Likely`. The planned `+100` for a known identity, bank or service sender needs the domain tables.
4. **Purpose**: `Transaction` when a transaction phrase ("to confirm the payment of", "для подтверждения операции") is within 120 characters of the code (for a code in the subject, anywhere in the subject) or anywhere in the other part of the message, the safe direction; else the nearest `reset` or `sign_in` phrase; else `Unknown`. When the transaction phrase that decided lies within those 120 characters and outside the footer (also one a text footer marker starts, which the purpose lookup otherwise reads; algorithm 4), the code also carries the evidence `purpose_transaction_near` (algorithm 3), which the runner's `nearby_claim` exemption needs ("Security grades"); a phrase only in the other part gives `Transaction` without it. A `purpose_sign_in` or `purpose_reset` phrase of the message's own text beside the code (within 120 characters, in its block or the block right before or after it, in the subject for a code in the body, anywhere in the body for a code in the subject) also withholds the evidence (algorithm 5): such a code is a sign-in or reset code that mentions a payment. `Verify` is not produced. The code carries no amount or merchant; `extract-money` reports amounts separately (SECURITY "Transaction codes").
5. **Expiry**: "valid for 10 minutes", "действителен 5 минут" → `expires_in_secs`; informational only.

Promo codes are the main look-alike. Beyond the extractor's promo rules, the runner drops every code that is not `Certain` when the primary class is `marketing.*` ("What the runner does with entities"). The corpus holds at least 300 promo-code negatives (en and ru).

## Links (`extract-links`)

Holtmail `insight-links` scored HTML anchors only. bento reads every `Link`, including URLs `rinse-mail` found in plain text, and returns at most one security link and two action links, each `Likely` with a score of at least 600 ([crates/extract-links/docs/README.md](../crates/extract-links/docs/README.md)).

- **Action**: a wallet save URL prefix, else the label of the link text, else the context label of a plain-text URL, else the `aria-label`, else a URL path token. Labels are the lexicon's `Links` concepts: verify, confirm, activate, password reset, sign in, magic link ("sign in with this link", "войти по ссылке", "one-tap sign-in"), approve and deny sign-in ("Yes, it was me", "Это не я"), pay, view order, track, check in, manage booking, wallet save.
- **Plain-text URLs** never label themselves (`/login` would read as "login"). They take a context label from the text before them on their line or in their block, else from the end of the previous own block, plus `standalone` when they end their line alone or after a colon.
- **Anchors whose visible text is a URL** (algorithm 4) and that label nothing themselves are read like plain-text URLs: context label from their block, and `standalone` unless the anchor is button-like. A "Reset password" paragraph with an anchor reading `https://bank.example/reset` that points elsewhere gives a `PasswordReset` link carrying `text_host` and the `text_href_mismatch` warning, which the runner grades `Suspicious` (`text_host_site`).
- **Never an action**: `mailto:`; a removed href; a link without a host; an href whose host differs from `Link::host`; links in quoted blocks or below a forward marker (also an unflagged text marker); unsubscribe, preference and privacy tokens (also inside wrapped URLs) and unsubscribe labels; footer links and social or messenger hosts (scored, never returned); an image-only anchor or one with no visible letter or digit for a security action; an `aria-label` that names a security action the visible label contradicts.
- **No security link in bulk mail** (algorithm 3): when the message carries `List-Unsubscribe` together with `Precedence: bulk` (or `list`, `junk`), `Feedback-ID`, a mail service provider header, or a `List-Id` without `List-Post`, no security link is returned; action links still are. `List-Unsubscribe` alone keeps the link.
- **Security link choice**: the highest score among security actions; equal top scores of the same action keep the earliest; of different actions (sign in and reset), the earliest only if the message's own subject (the test of "Subject agreement" below; algorithm 7) holds the class concept that agrees with it, else none: a forward's or a reply's subject is another correspondent's and breaks no tie.
- **Subject agreement** (algorithm 5): the chosen security link gains 50 (`subject_agrees`) when the message's own subject (nothing in the message forwarded, no reply, which is the `reply` header signal or a quoted block, and no reply or forward prefix of the lexicon's `subject_prefix` markers such as `Fwd:`, `Re:` or `Пересл.:` before the subject; algorithm 6) holds the class concept the tie rule pairs with its action, unless that subject already broke a tie (algorithm 7: one reading of the subject never both chooses the link and lifts it): `password_reset` for a reset; `magic_link` or `signin_alert` for sign-in, magic sign-in, approve and deny sign-in; `verify_email` for verify, confirm and activate; nothing for pay. It is added after the choice, so it never returns a link that scored below 600 and never changes which link is chosen. A button whose own label and URL token agree scores 750 (`label` 400, `button_like` 150, `path_token` 150, `first` 50) and reaches the 800 that `Verified` asks for only with an agreeing subject; a plain-text URL read from its context (650) or a button without a URL token (600) stays below it.
- **Destination facts** (`Destination`): `host` (the link's host); `unwrapped_host`, the target host when the href is a wrapper of the closed list in `data/links.toml` (at most 4 deep, fail closed on repeated target parameters or a target that is not a valid domain); `opaque_tracker` when the host or unwrapped host is a known ESP click-tracking host; `text_host` when the visible text reads as a host (also when it equals the host); the pipeline's `warnings`. The relation to the aligned domain, the registrable domain and lookalike checks are the runner's.

**Structured actions** (`extract-structured`): a schema.org `ConfirmAction`, the one security action, gives nothing on an image-only link or a link without a visible letter or digit; on a link that is not `https` it is at most `Likely` with the evidence `insecure_scheme`. Other actions keep such links.

## What the runner does with entities

The runner ([crates/run/docs/README.md](../crates/run/docs/README.md)) checks, merges and filters entities before and after grading:

1. **Output checks per extractor call.** All entities of one call are dropped, and `<id>:<rule>` recorded in `Outcome::Partial`, when the call panicked, returned more than 16, set a grade, named another extractor, failed `verify_entities`, or broke one of these rules:
   - **Code provenance and location** (`provenance`): `MachineHeader` sits at a machine field and names that field's origin or none; `OriginBound` sits in a block right after `#`, preceded on its line by `@origin`, and names that origin; `Text` sits in a block; `Subject` in the subject. Nothing else: no structured item carries a code, so a reference can never be shown as a code.
   - **Code text** (`code_text`): a code in a block or the subject is the text there as written: letter case kept, only full-width letters and digits read as ASCII, spaces and hyphens dropped.
   - **Destination** (`destination`): a link's `unwrapped_host` and `text_host`, when set, are valid domains.
2. **Merge.** Exact duplicates (equal value and location) are kept once, the first in extractor order, before grading, so of two extractors that read one link with the same action and destination facts only the first one's confidence and score are graded; two extractors that report one link with another action or different destination facts both stay until the rules after grading (step 5). At most one code stays: the highest confidence, then score, then the earliest location. When codes with different values (ASCII case ignored) tie for the top, **no code** stays and `run:code_conflict` is recorded. Entities are ordered by kind, score and location and cut at 32; codes and security links come first.
3. **Magic sign-in** (QUESTIONS 33). When the primary class is `account.magic_link`, a `SignIn` link becomes `MagicSignIn` (the lexicon reads "Sign in" and "Войти" as plain sign-in). Both are security actions with the same grade rules.
4. **Grade** every code and security link ("Security grades").
5. **Rules after grading.** Of two security links on the same input link (a structured `ConfirmAction` and `extract-links`' reading of the same anchor), only the one with the lowest grade stays (`Suspicious` below `Plausible` below `Verified`); of equal grades the one with the most cautious destination facts, then the first in the analysis order (the higher score, then the earlier extractor). Of two action links with the same action on the same link, the one with the most cautious destination facts stays, then the first in that order (run algorithm 6): a reading that carries a `text_host`, an `unwrapped_host`, an `opaque_tracker` or a warning beats one without, and more of them beat fewer, so `extract-structured`'s reading never replaces `extract-links`' reading of a link whose text names another site. **Structured values win** (QUESTIONS 5): an amount from the text or the subject whose currency and minor units equal a structured amount's is dropped, so is a reference from the text or the subject whose kind and normalised value (folded, spaces and hyphens dropped) equal a structured reference's, and so is a tracking number from the text or the subject whose normalised number (case ignored, spaces and hyphens dropped) equals a structured one's (run algorithm 6); roles, booking schemes and carriers are not compared, and a dropped tracking number's `track_url` goes with it (a structured parcel carries none). Classifiers still saw both.
6. **Promo rule** (promo codes in marketing mail). When the primary class is `marketing.*`, every code that is not `Certain` is dropped, whatever the subject says.
7. **Person rule** (QUESTIONS 31, read more strictly). When the primary class is `person.*`, every code and every order, booking, ticket and invoice reference that is not `Certain` is dropped, for every sender: a door code or an order number a friend mentions is not a notification's value. Dates and amounts stay.

## Security grades

Set by the runner for `OneTimeCode` and security `Link`s, from the input, the entity, the resolved classes and the brands table. **All** conditions must hold for `Verified`; the name is what `explain` reports as `not_verified:<name>`:

| Condition | Code | Link |
| --- | --- | --- |
| `SenderAuth.trust` is `Aligned { domain: d }` (`aligned`) | ✓ | ✓ |
| spam bucket `Clean` or `NotChecked` (`spam_bucket`) | ✓ | ✓ |
| no impersonation found by the brands table (`impersonation`) | ✓ | ✓ |
| the brands table read every claim channel: no more than 32 headings, 64 link texts and 16,384 characters, and for a code the text next to it in full (`claim_cap`) | ✓ | ✓ |
| confidence `Certain`, or `Likely` with score ≥ 800 (`confidence`) | ✓ | ✓ |
| the primary or a secondary class is `account.*`; a `Transaction` code also accepts `finance.transaction` (`class`) | ✓ | ✓ |
| the message is fresh (`fresh`) | ✓ | ✓ |
| the location (block; link and its block; structured item) is not below a forward marker, not in the footer, not quoted (`location`) | ✓ | ✓ |
| the origin, if any, is `d` or under it; the input decides it whatever the entity says: a machine field's own origin, or the host of an `@host #` line right before the code (`origin`) | ✓ | |
| no hidden content removed right before or after the code's block, no `hidden_content_near_code` evidence (`hidden_content`) | ✓ | |
| no `lookalike_present` evidence (`lookalike`) | ✓ | |
| a `Text` or `Subject` code needs a full primary language, en or ru (`language`) | ✓ | |
| a `MachineHeader` code needs its field covered by an aligned signature (`machine_uncovered`) | ✓ | |
| the effective host (unwrapped host, else host) is `d` or under it, or `d` and the host are both under the sender's registrable domain (`destination`) | | ✓ |
| the input link's href is `https` (`scheme`) | | ✓ |
| the input link is not image-only (`image_only`) and its visible text holds a letter or digit (`label`) | | ✓ |
| no warning (`punycode`, `mixed_script`, `text_href_mismatch`, `ip_host`, `userinfo`) on the destination or the link, counting those the input shows whatever the pipeline set: an `xn--` label in the host or unwrapped host, an IP-literal host, user information in the href (`warnings`) | | ✓ |
| not an opaque click tracker (`opaque_tracker`) | | ✓ |
| neither the host nor the effective host is a lookalike of a brand domain (`lookalike_destination`) | | ✓ |
| no `text_host`, or one that is `d` or under it, counting the host the input link's visible text reads as whatever the extractor reported (`text_host`) | | ✓ |
| the message is not bulk mail: `List-Unsubscribe` together with `Precedence: bulk` (or `list`, `junk`), `Feedback-ID`, a mail service provider header, or `List-Id` without `List-Post`, the condition under which `extract-links` returns no security link (`bulk`) | | ✓ |

`Suspicious` when **any** trigger fires, and a trigger always wins over `Verified`:

- spam bucket `Suspicious` (`spam_suspicious`);
- impersonation (`impersonation`, SECURITY K1);
- `Trust::Unverified` with a brand claimed: a claim channel names a brand of the table, the sender's own included (`unverified_claim`);
- for links: a lookalike host or effective host (`lookalike_destination`); a `punycode`, `mixed_script`, `ip_host` or `userinfo` warning, set by the pipeline or shown by the input (each by name); a `text_host`, reported or read from the input link's visible text, naming another site than the effective host (`text_host_site`); an effective host outside the aligned domain, not an opaque tracker, in mail from an aligned sender whose primary class is `account.*` (`foreign_destination`);
- for codes: `Trust::Unverified` with an `account.*` primary class and an origin outside the sender's registrable domain (`unverified_origin`); for a code from an aligned sender, unless it is a `Transaction` code whose transaction phrase stands next to it (evidence `purpose_transaction_near`) with an `Amount` of the analysis in its own block or the own block right before or after it (for a code in the subject, in the subject; a code from a machine-readable field is never exempt), a brand the aligned domain does not belong to named within 1,024 characters on each side of the code in its block, in the last 1,024 characters of the block before or in the first 1,024 of the block after, or, for a code from a machine-readable field or the subject, in any own block (`nearby_claim`, SECURITY K1).

Everything else is `Plausible`. Interpretations, each tested in `run`:

- `NotChecked` counts as clean: the host computed alignment, which stands for "trusted provider auth" (a maintainer question).
- Two hosts are the "same site" for `text_host_site` when one is under the other, or both are under the aligned domain or the sender's registrable domain (no public suffix list yet).
- Opaque trackers stay `Plausible` and never trigger `foreign_destination`.
- Class triggers read the primary class only; the `Verified` class condition accepts any secondary.
- Not yet: a link into the same brand's domain set but outside the aligned domain is never `Verified`, no brand's IDN or declared tracking host is exempt, and the destination brand is not compared with the claimed brand beyond the triggers above.

The grade is recomputed from the input, the classes, the analysis's amounts and the brands table by `verify_analysis_with_brands`. What only the extractor or classifier knows (confidence, evidence, purpose, an amount's value, `unwrapped_host`, `opaque_tracker`, `text_host` beyond the host the visible text reads as, the classes) is checked by `Analyzer::verify`, which re-analyzes the input and accepts only an equal analysis (ARCHITECTURE "Checking an analysis").

## Unsubscribe (`extract-unsubscribe`)

Holtmail `insight-unsubscribe` rules: RFC 2369 `List-Unsubscribe` targets the pipeline accepted (https and checked `mailto:` only), `Certain` from an aligned sender and `Likely` otherwise, and RFC 8058 one-click, which needs the `List-Unsubscribe-Post: List-Unsubscribe=One-Click` field, DKIM coverage of both fields by an aligned signature (a `rinse-mail` fact), an aligned sender and an https target. A footer link labelled unsubscribe (or carrying an unsubscribe URL token) is a fallback, `Likely` at most, refused with any link warning. The one-click POST is never sent by bento; the host sends it after the person confirms ([crates/extract-unsubscribe/docs/README.md](../crates/extract-unsubscribe/docs/README.md)).

## Parcel tracking (`extract-parcel`)

Holtmail `insight-parcel` ported: UPU S10 (with the mod-11 check), UPS (1Z with mod-10), USPS (IMpb and S10), FedEx 12 and 15 digits, DHL Express, Russian Post (14-digit with check), each needing its check digit plus evidence: a tracking phrase or carrier word within 64 characters, a matching tracking link, or a sender on the carrier's domain that is also DMARC-aligned. Tracking URLs only from the table's templates, never from mail. More carriers (DPD, GLS, PostNL, Royal Mail, CDEK, Japan Post and others) are planned, each only with a published check-digit or format rule ([crates/extract-parcel/docs/README.md](../crates/extract-parcel/docs/README.md)).

## References (`extract-refs`)

A value counts only right after a phrase of `order_ref`, `booking_ref`, `ticket_ref` or `invoice_ref` (never the umbrella `reference`), within the first 3 tokens; other punctuation ends the search ([crates/extract-refs/docs/README.md](../crates/extract-refs/docs/README.md)).

- **Order and invoice numbers**: 4–24 ASCII capitals, digits and inner hyphens with at least one digit; `OrderRef`, `InvoiceRef`.
- **Booking references**: a value of exactly 6 characters from `A-Z` and `2-9` with a letter is an airline record locator (`Pnr`), unless it is a stop word of the table; any other value of the order shape is `Generic` (the scheme names the shape, not the industry). A booking value equal to the value after a code keyword is the code (`otp_echo`). `Hotel`, `Rail`, `Car` and `Event` come only from structured data.
- **Ticket numbers**: 13-digit airline e-ticket numbers, written whole, `ddd-dddddddddd` or `ddd dddddddddd` (plausibility only, no public check digit). Event ticket numbers are not read: a structured pass gives no entity.
- **Hard negatives**: a phone, tracking, promo, card-tail, code, money or date phrase between prefix and value, a nearer prefix, digits continuing across punctuation, look-alike characters.
- **Confidence**: `Likely` (750) in the prefix's own block or the subject; `Possible` (450) from the first tokens of the next own block when the prefix ends its block (two cells of a table row); never `Certain` from text. Draft-language prefixes score 50 lower.
- At most 4 distinct values per kind. References are never graded and never shown on a lock screen by bento's own rules; they are display and search aids.

## Amounts (`extract-money`)

Display only: never used for grades, notify escalation or sums. When structured data and the text give the same amount (currency and minor units), the runner drops the text one after grading: structured amounts win (QUESTIONS 5, "What the runner does with entities") ([crates/extract-money/docs/README.md](../crates/extract-money/docs/README.md)).

- **A currency is required** next to the digits: a symbol of the table, an ISO code in capitals, or a lexicon currency word after the number. Conflicting markers give nothing. `¥` is CNY when the language guess is Chinese, else JPY; `$` names nothing in Spanish and USD elsewhere.
- **Separators are settled in this order**: by the shape of the number (two kinds of separators, a repeated one, a single one before as many digits as the currency's minor units); a single `.` or `,` before three digits groups digits when the currency has no minor units (`¥1,234`); else by the decimal separator every other amount of the message shows; else by the language guess's convention (no convention for Spanish). If nothing settles it, the amount gives nothing (`1,234 €`, `$3.459`).
- **Subject amounts** are read too and deduplicated against the body per amount and currency, keeping the higher score.
- **Signs**: a minus sign written right before an amount gives a negative `minor` (a refund line such as `-$5.00`); a dash between numbers is a range and gives nothing.
- **Roles produced**, from the nearest phrase within 32 characters before or 24 after with no other amount between: `Refund` (`amount_refund`), `Due` (`amount_due`), `Paid` and `Charge` (reviewed sub-lists of `amount_total` phrases), `Total` (other `amount_total`). A role gives `Likely`; an amount without a role is `Possible` with the role `Unknown`. `Balance` is never given until the lexicon has a concept for it.
- At most 4 amounts. Look-alike digits, multipliers (`$12k`, `1,5 млн`) and lowercase ISO codes give nothing.

## Dates (`extract-dates`)

([crates/extract-dates/docs/README.md](../crates/extract-dates/docs/README.md))

- **Absolute dates only**: year first (`2027-03-05`), day-first dotted (`05.03.2027`), slash or dash dates, month names in en, ru, de, fr, es, pt, it, pl and tr, CJK dates. A year is always required; nothing relative is read and no year is guessed, since bento has no clock (`5 March` and "tomorrow" give nothing).
- **Ambiguous numeric dates** (`03/04/2027`) are settled by shape, then by a weekday next to them, then by the order every other such date of the message shows, then by a language that writes numeric dates day first only; otherwise they give nothing. A weekday next to a date must agree with it, or the date is dropped.
- **Times and zones only when written**: 24-hour and am/pm times next to the date; `Z`, zone names of the table in capitals, `UTC`/`GMT` offsets, `мск`, bare offsets (`+03:00`) after a space or an ISO time. Without a written zone the zone is `None`.
- **Roles produced**: `Expiry` (`validity` phrases) and `Due` (`amount_due` phrases) from the nearest phrase within 24 characters before; with a role `Likely`, else `Unknown` and `Possible`. Departure, arrival, check-in, check-out, delivery and event wait for lexicon concepts (structured reservations give `Departure`, `CheckIn` and `Event`).
- At most 4 dates; reply attribution lines are not own text.

## Structured facts (`extract-structured`)

`rinse-mail` hands over a closed typed schema.org subset (orders, invoices, parcel deliveries, reservations, actions) and passes. bento maps them to entities with `provenance: Structured`. As Holtmail decided: structured data from an unaligned sender is `Likely` at best and carries `unaligned_structured`, because anyone can write JSON-LD. A structured link is `Certain` only when the sender is aligned, the link is not in the footer, carries no warning and leads under the aligned domain, and, for `Confirm`, is `https`. Structured actions become security links only through the grade rules above. Forwarded hints give nothing; `track_url` is always `None` ([crates/extract-structured/docs/README.md](../crates/extract-structured/docs/README.md)).

## Explain

`explain` lists rule names, positions (block and character ranges), scores, table phrases and skeletons (`dddddd`, `AAAddd`) per candidate, never values, hosts or text, as in Holtmail. The runner adds its own steps under `run` (`refused`, `impersonation`, `failed`, classes, `magic_sign_in`, `grade:<grade>` with `not_verified:<condition>` and `suspicious:<trigger>`, `same_link_dropped`, `text_duplicate_dropped`, `promo_code_dropped`, `person_value_dropped`). The app uses it for "why was this recognized as a code"; tests assert it carries no canary.
