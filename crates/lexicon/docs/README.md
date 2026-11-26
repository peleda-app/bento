# bento-lexicon

Multilingual concept phrases and the linear-time matcher that finds them. Every extractor and the rules classifier read message text through this crate: `Prepared` (in `bento-extract`) scans the subject and the body once and hands the hits to everyone.

A **concept** is a family of phrases with one meaning in every language ("verification code", "код подтверждения", "验证码" are all `otp_keyword`). Concepts belong to one of four **groups**: `Values` (read by the code, reference, amount and date extractors), `Links` (link labels), `Classes` (read by the classifier) and `Markers` (forward marker lines and reply or forward subject prefixes, compared with a whole line or a subject's prefix and never scanned). The phrases live in four reviewed TOML files embedded in the crate.

The `Markers` group is the one reviewed place for the forward marker list with its whole-line rule and for the reply and forward subject prefixes, which `extract-code`, `extract-links`, `extract-money`, `extract-dates` and `classify-rules` once each kept a copy of (QUESTIONS 46): implementations may depend on libraries, never on each other.

## Public API

| Item | Guarantees |
| --- | --- |
| `Lexicon::embedded() -> Result<&'static Lexicon, LexiconError>` | The lexicon built from the embedded tables on first use (a `OnceLock`, the only static); every call returns the same lexicon or the same error. The embedded tables compile; a test enforces it. |
| `Lexicon::compile(&[(file, toml)])` | Deterministic: equal tables give an equal lexicon and version. Refuses unknown concepts and languages, a concept defined twice, a file that is not a table of concepts, phrases that are empty or longer than `MAX_PHRASE_CHARS` after folding, and `Markers` phrases their rule could never match (`MarkerShape`). Never panics. |
| `Lexicon::version()` | The first 12 hex characters of BLAKE3 over the compiler's format tag (`bento-lexicon/3`) and every file's name and text. Changes whenever a phrase, a marker or the matching rules change; every extractor and the classifier put it into their own `version()`, so a change to the forward markers or subject prefixes changes every reader's version. |
| `Lexicon::scan(&[char]) -> Hits` | Every hit in folded text (from `bento_text::fold_chars` or `Folded::fold`). Linear in the text length (one Aho-Corasick pass), at most `MAX_HITS` hits recorded, never panics, equal input gives equal hits. |
| `Lexicon::phrase(id)`, `phrases(concept, lang)`, `languages(concept)` | Table content only: the phrase as written (NFC, folded, without a leading `-`), in table order. Safe for explain output; never message content. |
| `Lexicon::max_phrase_chars()` | The longest scanned pattern, spelling variants included (`Markers` phrases are not scanned and do not count); `Hits` uses it to bound searches. |
| `Lexicon::is_forward_marker_line(line)` | Folded `line`, without its line break, is a forward marker line: at most `MAX_MARKER_LINE_CHARS` characters that, once the frame around them is removed (spaces, `-`, `–`, `—`, `_`, `=`, `*`, `:`, `~`, `>`), are exactly one `forward_marker` phrase or a spelling variant of one. A sentence that only contains a marker phrase never is. Linear in the line length. |
| `Lexicon::forward_marker_line(text)` | The start of the first line of folded `text` (lines end at `\n`) that `is_forward_marker_line`, or `None`. Linear in the text length. |
| `Lexicon::reply_or_forward_subject(subject)` | Folded `subject` starts with a reply or forward prefix: after any bracketed tags of at most `MAX_SUBJECT_TAG_CHARS` characters (`[External]`), a colon within `MAX_SUBJECT_PREFIX_CHARS` characters, and before it, once a counter in brackets or parentheses (`[2]`, `(3)`) and trailing dots are dropped, a `subject_prefix` phrase or a spelling variant of one (`Fwd:`, `RE[2]:`, `Пересл.:`, `[External] FW:`; a full-width colon folds to `:`). Bounded by those caps. |
| `Hits::of`, `any`, `first`, `first_before` | Hits of one concept, sorted by start, then longest first. |
| `Hits::overlapping(concept, a, b)` | Hits of a concept that overlap `[a, b)`, in order. |
| `Hits::nearest(concept, a, b, max)` | The nearest hit within `max` characters with its distance (0 when overlapping); the earliest on ties. |
| `Hits::language_counts()` | Hits per language over every concept, `Any` excluded; input to the language guess. |
| `Hit { start, end, concept, lang, phrase }` | Folded character positions `[start, end)`, `start < end ≤ text length`. |
| `Concept` (`ALL`, `name`, `from_name`, `group`, `index`) | Stable names: they key the data files and appear in explain output. Declaration order is the order of the data files. `Group` is `Values`, `Links`, `Classes` or `Markers`; `Markers` concepts never give a `Hit`. |
| `Lang` (`ALL`, `FULL`, `code`, `from_code`, `is_full`) | `any` plus 14 languages; `FULL` (en, ru) are the languages whose phrases may support a `Verified` grade. |
| `LexiconError` | Names the file, the rule and schema keys (concept, language), never a phrase. `MarkerShape`: a forward marker that starts or ends with a frame character, a subject prefix of 16 or more characters or holding a space, colon, dot, `[` or `(`, or either written with a leading `-`. |
| `MAX_HITS` (65,536), `MAX_PHRASE_CHARS` (64), `MAX_MARKER_LINE_CHARS` (128), `MAX_SUBJECT_PREFIX_CHARS` (16), `MAX_SUBJECT_TAG_CHARS` (64) | Caps. |

## Matching rules

- **Folding.** A phrase is put in NFC and folded exactly like the text: each character NFKC-normalized, then lowercased when that gives one character (`bento_text`). Tables are written in that folded form (a test checks it).
- **Whole words in spaced scripts.** The characters next to a hit must not be letters or digits of a spaced script (`is_word_char`). Punctuation, spaces, separators and CJK characters are boundaries, so `PIN` matches in `PINコード` and `code` does not match in `barcode` or `codes`.
- **Substrings in CJK, kana, Hangul and Thai.** A phrase with one such character matches anywhere (`验证码` in `您的验证码是123456`).
- **Suffix phrases.** A leading `-` also matches at the end of a longer word: `-straße` matches `Musterstraße` and `Straße`, not `Straßenbahn`.
- **Spelling variants.** The compiler adds them, so a table writes one spelling: any apostrophe (`'`, `’`, `ʼ`) matches the other two, `ё` also matches `е`, `ß` also matches `ss`. Write `ё` where it belongs: `е` is never widened to `ё`. A hit on a variant reports the phrase as written.
- **The group rule.** Within a group, a hit inside a strictly longer hit of *another* concept is dropped: `promo code` hides the `code` of `otp_keyword`, `could not be delivered to` (bounce) hides `could not be delivered` (delivery issue), `confirm your email` (verify) hides `confirm`. Hits of one concept never hide each other (`verification code` and `code` are both reported), and hits of different concepts on the same span are all kept. Groups never compete with each other.
- **One hit per table entry.** A phrase listed in several languages of one concept ("code" in en, de, fr) gives one hit per language on the same span; deduplicate by span when only positions matter.
- **Markers are not scanned.** `forward_marker` and `subject_prefix` phrases (with their spelling variants) are kept in sets and compared with a whole line or a subject prefix only (`is_forward_marker_line`, `forward_marker_line`, `reply_or_forward_subject`), so they add no hit, no language count and no load to the `MAX_HITS` cap (one-letter prefixes such as Italian `i` would otherwise hit every word).

## Data files

`data/values.toml`, `data/links.toml`, `data/classes.toml`, `data/markers.toml`, each dedicated to the public domain (CC0 1.0) in its header:

```toml
[concept_name]
any = ["#", "№"]           # language-neutral marks, symbols and codes
en = ["order number", "order #"]
ru = ["номер заказа", "заказ №"]
```

Rules, each enforced by a test:

- sections appear in the order of `Concept::ALL`, each file holds exactly its group;
- every concept has `en` and `ru` phrases, except `not_code`, which is language-neutral and has only `any`;
- every `forward_marker` phrase, framed in dashes or alone, is a forward marker line, and inside a sentence is none; every `subject_prefix` phrase followed by a colon starts a reply or forward subject, and after a word does not;
- every `Classes` concept has 8 to 25 phrases in `en` and in `ru`;
- phrases are NFC, folded (lowercase), trimmed, single-spaced, written with the ASCII apostrophe; a language phrase contains a letter; `any` phrases are short marks (at most 16 characters);
- no phrase appears twice in one concept and language, and none is a spelling variant of another (the compiler adds those);
- a phrase in two concepts of one group needs a listed reason (`SHARED` in `src/tests.rs`), or the pair is an umbrella relation;
- `reference` holds every phrase of `order_ref`, `invoice_ref`, `booking_ref`, `ticket_ref` and `tracking` (`SUPERSETS`), so reading `reference` alone finds every reference prefix;
- in the `Values` group a phrase may hide a phrase of another concept only for a listed pair with a reason (`HIDES`); otherwise the longer phrase is repeated in the concept it would hide. Nothing may hide a `purpose_*` phrase, because a transaction code that loses its purpose could reach a lock screen;
- every scanned phrase is found on its own, and every `Values` concept has a sample sentence per language that is found (`SAMPLES`).

## Concepts

| Concept | Group | Purpose | Languages |
| --- | --- | --- | --- |
| `otp_keyword` | Values | words that announce a one-time code; the code gate | en ru de fr es pt it pl tr zh ja ko |
| `backup_code` | Values | codes that are never one-time codes: backup and recovery code lists, door, entry, intercom and alarm codes (`код от домофона`); such a message gives no code | en ru de fr es pt it pl tr zh ja ko |
| `promo` | Values | promo, coupon, discount, voucher, gift card, referral words | en ru de fr es pt it pl tr zh ja ko |
| `reference` | Values | reference marks and words; umbrella of every reference prefix | any en ru de fr es pt it nl pl tr zh ja ko |
| `month` | Values | month names and abbreviations (`年`/`月` for CJK dates) | en ru de fr es pt it pl tr zh ja ko |
| `weekday` | Values | weekday names and abbreviations | en ru de fr es pt it nl pl tr zh ja ko |
| `money` | Values | currency symbols and ISO codes (`any`), currency words | any en ru de fr es pt it pl tr zh |
| `address` | Values | address words; the postcode negative | any en ru de fr es pt it pl tr zh ja ko |
| `footer` | Values | footer markers in plain text (copyright, unsubscribe, rights reserved) | any en ru de fr es pt it pl tr zh ja ko |
| `not_code` | Values | letter-digit words that are never codes (`code128`, `sha256`) | any |
| `card_tail` | Values | masked card or account tails ("ending in") | en ru de fr es pt it |
| `phone` | Values | phone words | any en ru de fr es pt it nl pl tr zh ja ko |
| `validity` | Values | how long a code is valid | en ru de fr es pt it pl tr zh ja ko |
| `purpose_sign_in` | Values | a code is for signing in | en ru de fr es |
| `purpose_transaction` | Values | a code confirms a payment or transfer | en ru de fr es |
| `purpose_reset` | Values | a code resets a password | en ru de fr es |
| `tracking` | Values | parcel tracking words | en ru de fr es pt it nl pl tr zh ja ko |
| `parcel_negative` | Values | words that make a nearby number something other than a parcel | any en ru de fr es pt it pl tr zh ja ko |
| `order_ref` | Values | order number prefixes | en ru de fr es pt it nl pl tr zh ja ko |
| `booking_ref` | Values | booking reference and PNR prefixes ("confirmation code" is left to `otp_keyword`) | en ru de fr es pt it |
| `invoice_ref` | Values | invoice number prefixes | en ru de fr es pt it nl pl tr zh ja |
| `ticket_ref` | Values | ticket number prefixes | en ru de fr es pt it |
| `amount_total` | Values | total amount words | en ru de fr es pt it |
| `amount_due` | Values | amount due words | en ru de fr es pt it |
| `amount_refund` | Values | refund words next to an amount | en ru de fr es pt it |
| `link_verify` | Links | verify an email address | en ru de fr es pt it pl tr zh ja ko |
| `link_confirm` | Links | confirm | en ru de fr es pt it pl tr zh ja ko |
| `link_activate` | Links | activate an account | en ru de fr es pt it pl tr zh ja ko |
| `link_reset_password` | Links | reset or change a password | en ru de fr es pt it pl tr zh ja ko |
| `link_sign_in` | Links | open the sign-in page | en ru de fr es pt it pl tr zh ja ko |
| `link_magic_link` | Links | sign in with the link itself | en ru de fr es pt it pl tr zh ja ko |
| `link_approve_sign_in` | Links | "yes, it was me" | en ru de fr es |
| `link_deny_sign_in` | Links | "it wasn't me", secure the account | en ru de fr es |
| `link_view_order` | Links | view an order | en ru de fr es pt it pl tr zh ja ko |
| `link_track` | Links | track a parcel | en ru de fr es pt it pl tr zh ja ko |
| `link_check_in` | Links | check in | en ru de fr es pt it pl tr zh ja ko |
| `link_manage_booking` | Links | manage a booking | en ru de fr es pt it |
| `link_pay` | Links | pay | en ru de fr es pt |
| `link_wallet_save` | Links | save to a wallet | en ru de fr es pt it pl tr zh ja ko |
| `link_unsubscribe` | Links | unsubscribe or manage email preferences | en ru de fr es pt it nl pl tr zh ja ko |
| `password_reset` … `auto_reply` (44 concepts) | Classes | subject lines and opening sentences per class, one concept per class of TAXONOMY (`order_placed`, `shipped`, `flight`, `statement`, `bounce`, ...) | en ru de fr es |
| `forward_marker` | Markers | a line that starts forwarded content once its frame is removed (`---------- Forwarded message ---------`, `-----Original Message-----`, `Begin forwarded message:`); read by `extract-code`, `extract-links`, `extract-money`, `extract-dates`, `extract-refs`, `extract-parcel` and `classify-rules` when the content pipeline marked no forwarded content | en ru de fr es pt it nl pl tr zh ja ko |
| `subject_prefix` | Markers | a reply or forward prefix before a subject's colon (`fwd`, `re`, `aw`, `пересл`, `转发`); read by `extract-code` (`subject_keyword`) and `extract-links` (the tie rule and `subject_agrees`) | en ru de fr es pt it nl pl tr zh ja ko |

## Languages

| Language | Status |
| --- | --- |
| `en`, `ru` | full (`Lang::FULL`): every concept, reviewed; may support `Verified` grades |
| `de`, `fr`, `es` | draft: Values, Links and Classes |
| `pt`, `it`, `pl`, `tr`, `zh`, `ja`, `ko` | draft: Values and Links from Holtmail, extended |
| `nl` | draft: reference, weekday, phone, tracking, order and invoice prefixes, unsubscribe, forward markers and subject prefixes |
| `uk` | known to the schema, no phrases yet |
| `any` | marks, symbols, ISO codes and format names that are the same everywhere |

Draft phrases are matched like full ones; extractors decide what a draft-language hit may support.

## Adding a phrase

1. Pick the concept by meaning, not by where the phrase was seen. A phrase common to several classes ("order", "account") never stands alone in `Classes`.
2. Write it folded: lowercase, NFC, ASCII apostrophe, `ё` where it belongs, `ß` where it belongs; prefix `-` for a German-style compound ending.
3. Add it to the right language list in the right file; keep `en` and `ru` complete.
4. Run `mise exec -- cargo test -p bento-lexicon -j 4`. If the phrase sits in another concept of the group, or contains a phrase of another `Values` concept, the tests say which; then repeat the longer phrase in the concept it hides, or add a pair with a reason to `SHARED` or `HIDES` if hiding is the point.
5. For a new language in a `Values` concept, add a sample sentence to `SAMPLES`.
6. Update `EMBEDDED_VERSION` in `src/tests.rs`: the version change is part of review, and every extractor's version follows it.

A forward marker or subject prefix goes to `data/markers.toml` the same way, without a frame character at either end (markers) or a space, colon, dot or bracket (prefixes); it changes the output of every reader, so each reader whose output changes bumps its `ALGORITHM`.

## Notes for readers of the hits

- `reference` is the `reference_prefix` negative of `extract-code`: it holds every specific prefix. `extract-refs` reads the specific concepts (`order_ref`, `booking_ref`, `invoice_ref`, `ticket_ref`), never `reference`.
- `phone` words ("call", "phone") are frequent in honest one-time code prose ("we will never call you"); use them only right before a number.
- `purpose_*` phrases are never hidden by another `Values` concept; `otp_keyword` repeats every purpose phrase that contains a code word ("password reset code", "для подтверждения операции"), so the code gate stays open.
- `amount_total` loses to `amount_due` and `amount_refund` on longer phrases ("total due", "сумма возврата").
- Equal phrases in several languages give several hits on one span; `language_counts` counts each.

## Limits

- `MAX_PHRASE_CHARS` = 64 folded characters per phrase as written; `MAX_HITS` = 65,536 raw hits per scan, after which further hits are ignored (inputs are capped far below that by `bento_input`).
- Matching is exact after folding: no stemming, no fuzzy matching. Inflected forms are listed explicitly (`заказ`, `заказа`, `заказу`).
- Known folding gaps are in `bento-text` (see its README): Turkish dotted capital `İ` does not fold to `i`, and half-width katakana with a separate voiced mark does not compose.

## Tests

`src/tests.rs`, run with `mise exec -- cargo test -p bento-lexicon -j 4`:

- matcher units: whole words, CJK substrings, spaced phrases next to CJK, suffix phrases, spelling variants, NFC, the group rule, groups not competing, refusals, error text without content, version following content, bounded hits on hostile repetition, language counts;
- data rules: every rule of "Data files" above, the embedded version pinned in `EMBEDDED_VERSION`;
- markers (moved here from the five readers' own tests): `every_marker_phrase_matches_its_rule`, `markers_are_never_scanned` (no hits, no language counts, no effect on `max_phrase_chars`), `forward_marker_lines_are_whole_lines_within_their_frame` (every frame character including `~`, `–`, `—` and `>`, the three apostrophes, full-width text, the 128-character cap; sentences, `#`, brackets and trailing dots are no frame), `the_first_forward_marker_line_is_found`, `reply_and_forward_subject_prefixes` (tags, counters, dots, full-width colon, per language; `Refresh:`, `Recovery:`, `rfw:`, `re[x]:` and unclosed or overlong tags are own), `marker_phrases_their_rule_cannot_match_are_refused` (framed markers, prefixes with a colon, space, dot or bracket, too long, a leading `-`; the error names no phrase), `markers_follow_their_table_and_the_version`, and a property test that the marker helpers never panic and return only lines and subjects of their shape;
- Holtmail behaviours on the embedded data: promo code against code, code postal, `プロモーションコード`, `-straße` compounds (and `STRASSE`), CJK substrings, whole words, backup codes, tracking codes, booking codes, purposes next to codes;
- link labels: longest label wins (verify over confirm, deny over approve, wallet over pay, unsubscribe over sign in);
- class phrases: the specific class wins (bounce over delivery issue, delivery issue over delivered, job application over invitation) and sample subjects per language;
- property tests: scanning arbitrary text never panics, is deterministic and returns hits inside the text; a phrase survives surrounding punctuation.

## Provenance

Ported from Holtmail (the maintainer's earlier project, MIT OR Apache-2.0; the data there was already dedicated to CC0):

- `values.toml`: Holtmail `crates/insight-code/data/code-keywords.toml` (`[keywords]` → `otp_keyword`, `[promo]` → `promo`, `[reference]` → `reference` with the marks under `any`, `[months]` → `month`, `[money]` → `money` with symbols and ISO codes under `any`, `[address]` → `address`, `[footer]` → `footer` split per language, `[backup]` → `backup_code`, `[words].never` → `not_code`), and the shared keywords and negatives of `crates/insight-parcel/data/carriers.toml` (`[keywords]` → `tracking`, `[negative]` → `parcel_negative`; carrier brand names stay in the carrier table). Changed: whole-word German street words that the suffix forms already cover are gone (`straße`, `strasse`, `str`, ...), Italian `via` and `corso` are dropped from `address` ("sent via email", "in corso" killed honest codes), spellings the compiler now adds are gone (`счет`, `strasse`); everything else is new (weekdays, card tails, phones, validity, purposes, reference prefixes, amounts).
- `links.toml`: Holtmail `crates/insight-links/data/link-actions.toml` `[labels.*]` (verify, confirm, activate, reset_password, sign_in, magic_link, view_order, track, check_in, wallet_save) and the unsubscribe words of `code-keywords.toml` `[footer]`; approve and deny sign-in, manage booking, pay and unsubscribe are new.
- `classes.toml`: written for bento.
- `markers.toml`: the union of the forward marker and subject prefix lists that `extract-code`, `extract-links`, `extract-money`, `extract-dates` and `classify-rules` each kept (written for bento), with the curly-apostrophe copy (`message d’origine`) left to the compiler's spelling variants.
- The matcher follows Holtmail `insight-code/src/matcher.rs` (whole words, CJK substrings, suffix phrases, longest hit of another list wins), rebuilt on Aho-Corasick; NFC, spelling variants and script-aware word boundaries are new.

Month and weekday names are common words written by us, not copied from CLDR, so the files stay CC0.
