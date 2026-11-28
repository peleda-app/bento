# bento-input

The input of bento: what one message looks like after `rinse-mail` parsed it inside its sandbox and the insight layer added the sender's trust. bento depends on nothing in Peleda; the insight layer's adapter fills a `MessageInput` and bento reads nothing else. Every string in it is display text that was normalized upstream, and `verify` checks the caps and character rules again, so a bug in the adapter cannot widen what bento reads. Every extractor and classifier receives only verified input.

Dependencies: `serde` (the types serialize, for fixtures, the corpus and hints between nodes), `thiserror`, `unicode-normalization` (the NFC check).

## Public API

### `MessageInput` and its parts

| Type | What it holds |
| --- | --- |
| `MessageInput` | `subject` (one line), `blocks` (visible body text in reading order), `links` (every body link in document order), `header` (`HeaderSignals`), `list` (`ListInfo`), `sender` (`Sender`: what the message claims, never evidence), `auth` (`SenderAuth`: what authentication established), `structured` (typed schema.org subset and passes), `machine_codes` (`One-Time-Code` and `OTP-Token` header values), `findings` (what the content pipeline removed), `attachments` (counts), `locale_hint` (lowercase BCP 47), `fresh` (new mail after the account's watermark, not backfill). `Default` is an empty message that verifies. |
| `TextBlock` | `text` (line breaks and tabs are the only control characters), `role` (`BlockRole`: paragraph, heading, list item, table cell, quote, preformatted), `emphasis`, `alone` (the only text on its visual line), `below_forward`, `in_footer`. |
| `Link` | `href` (`http`, `https` or `mailto`, printable ASCII; `None` when the pipeline removed it), `host` (lowercase A-label or IP literal; `None` for `mailto` and removed links), `text` (one line), `text_is_alt` (image-only link, `text` is its alt), `aria_label`, `block`, `button_like`, `in_footer`, `below_forward`, `from_plain_text`, `warnings`. |
| `LinkWarnings` | `punycode`, `mixed_script`, `text_href_mismatch`, `ip_host`, `userinfo`; `is_clear()` when none is set. |
| `ListInfo`, `UnsubscribeTarget` | RFC 2369 targets the pipeline accepted (`Https { url }`, `Mailto { address, subject }`), the RFC 8058 one-click flag and `one_click_covered` (both fields covered by an aligned DKIM signature without `l=`, none prepended). |
| `Sender` | `address`, `display_name` (shown, never evidence), `domain`, `registrable_domain` (PSL), `reply_to_domain`, `return_path_domain`. |
| `SenderAuth`, `Trust`, `SpamBucket` | `Trust::Aligned { domain }` (DMARC pass or a trusted aligned DKIM pass), `Relayed { provider }`, `Unverified`, `Unknown` (default); `aligned_domain()`. Trusted DKIM pass domains. A coarse spam bucket from Pellet (`Clean`, `Uncertain`, `Suspicious`, `NotChecked`). Only this part may raise a security grade. |
| `StructuredHint`, `StructuredItem` | A closed typed subset: `Order`, `Invoice`, `Parcel`, `Reservation` (`ReservationKind`), `Action` (`StructuredAction` pointing at a link index), `Pass` (`PassKind`); `Money { minor, currency }`; `below_forward`. |
| `MachineCode`, `MachineField` | A code from `One-Time-Code` (draft-wells) or `OTP-Token` (draft-goto): the code, its bound origin and whether the field is covered by an aligned DKIM signature. |
| `ContentFindings` | Whether hidden content was removed, and after which blocks (ascending). |
| `AttachmentSummary` | Counts by class (total, executable, archive, document), calendar and pass presence. |
| `Invitation`, `Organizer`, `CalendarMethod`, `EventStatus` | The first event of the first calendar part as `rinse-mail`'s `InvitationFacts` carries it: method, `UID`, `SEQUENCE`, summary, organizer (address and `CN`, never evidence), start and end, the start's zone (`time_zone`) and the end's when it differs (`end_time_zone`), location, status, attendee count, `below_forward`. Serde-defaulted and skipped when absent (`MessageInput::invitation`). |
| `ReservationFact`, `ReservationStatus` | A schema.org reservation with kind, status, reference, name, provider, start, end, their zones, from, to and `below_forward`, at most `MAX_RESERVATIONS` (`MessageInput::reservations`, skipped when empty). `StructuredItem::Reservation` stays as it was. |
| `When`, `CalendarDate`, `LocalDateTime` | `Instant(unix seconds)`, `Local(wall clock)`, `Date(day)` within the years `MIN_YEAR` (1970) to `MAX_YEAR` (2200), as in `rinse-mail`; `is_valid`, `unix_days`, `from_unix_days`, `naive_seconds`, `from_instant`, `days_in_month`. |
| `HeaderSignal`, `HeaderSignals` | A bit set of header signals (`list_id`, `list_post`, `list_post_no`, `unsubscribe`, `unsubscribe_post`, `precedence_bulk`, `auto_submitted`, `auto_replied`, `feedback_id`, `esp`, `noreply`, `forward_marker`, `structured`, `reply`). Bit positions are stored by hosts, append-only, never reused, and match Holtmail's and the insight layer's. Unknown bits survive a serde round trip, so a newer build's value keeps its meaning through an older one. |

### `verify(&MessageInput) -> Result<(), VerifyError>`

Passing means:

- every list is within its cap and every string within its cap;
- every string is NFC; one-line strings (subject, link text, labels, names, identifiers) hold no control character; block texts hold none other than line breaks and tabs;
- no string holds a bidi control, zero-width space, word joiner, byte order mark, soft hyphen, interlinear annotation or tag character;
- every URL is at most 4,096 bytes of printable ASCII with an `http`, `https` or `mailto` scheme, and unsubscribe URLs are `https`;
- every domain is a lowercase A-label name (`is_valid_domain`); link hosts may also be IP literals; addresses have a non-empty local part, no whitespace and a valid host;
- a link's `host`, when set, is the host of its `href` as `href_host` reads it (scheme `http` or `https`, user information, port, one trailing dot and letter case ignored, percent escapes not decoded); an adapter whose URL parser finds another host sets `host` to `None`, which makes the link inert for security purposes;
- `Sender::domain`, when set with an address, is the address's domain;
- every index (`links.block`, `structured.action.link`, `findings.hidden_after`) points into its list, and `hidden_after` is strictly ascending;
- machine codes are 1 to 64 ASCII letters, digits, `-` or `_`; currencies are three uppercase letters; the locale hint is lowercase letters, digits and `-`;
- an invitation's `UID` is 1 to 255 bytes of printable ASCII, its summary, location and organizer name are one line of at most 800 characters, its organizer address is an address; every `When` is valid; every zone passes `is_zone_identifier` (1 to 64 bytes of ASCII letters, digits, `/`, `_`, `-`, `+`, `.`, `:` and inner single spaces, so Windows zone names pass); at most 8 reservations, whose reference is an identifier and whose names and places are names.

`verify` is pure and linear in the input size, and never panics. `VerifyError` names the field and the rule (`TooMany`, `TooLong`, `Character`, `NotNfc`, `Url`, `Domain`, `Index`, `Format`), never content.

`is_valid_domain(name)`: at least two labels of `[a-z0-9-]{1,63}` without a leading or trailing hyphen, at most 253 bytes, no trailing dot, a last label that is not all digits.

### Caps

| Constant | Value |
| --- | --- |
| `MAX_SUBJECT_CHARS` | 1,000 |
| `MAX_BLOCKS` | 2,048 |
| `MAX_TEXT_BYTES` (all blocks) | 256 KiB |
| `MAX_BLOCK_BYTES` | 64 KiB |
| `MAX_LINKS` | 500 |
| `MAX_URL_BYTES` | 4,096 |
| `MAX_LABEL_CHARS` (link text, aria-label, display name) | 800 |
| `MAX_DOMAIN_BYTES` | 253 |
| `MAX_ADDRESS_BYTES` | 320 |
| `MAX_DKIM_DOMAINS` | 8 |
| `MAX_UNSUBSCRIBE_TARGETS` | 4 |
| `MAX_STRUCTURED` | 16 |
| `MAX_MACHINE_CODES` | 2 |
| `MAX_RESERVATIONS` | 8 |
| `MAX_ZONE_BYTES` | 64 |
| `MAX_UID_BYTES` | 255 |
| `MAX_IDENTIFIER_CHARS` | 64 |
| `MAX_NAME_CHARS` | 200 |
| `MAX_HIDDEN_MARKS` | 64 |
| `MAX_LANGUAGE_TAG_BYTES` | 35 |

## What `verify` does not check

These are left to the adapter and documented here so readers do not rely on them:

- that `registrable_domain` belongs to `domain`;
- that `Trust::Aligned { domain }` matches the sender (trust is the host's computation);
- money amounts, reservation times and invoice due dates (any `i64` passes);
- per-block character counts beyond the byte caps.

## Tests

Unit tests in `src/verify.rs` and `src/signals.rs` (`mise exec -- cargo test -p bento-input -j 4`): a normal message and the default verify; bidi and invisible characters are refused in the subject and in blocks; line breaks only in blocks; non-NFC text is refused; bad URLs, hosts and domains are refused and IP literals accepted as link hosts; dangling and unordered indices are refused; caps are enforced; the domain rule; errors carry no content; header signal bits are unique, names round-trip and unknown bits survive serde. A property test feeds arbitrary subjects, block texts and URLs to `verify` and checks it never panics.

## Provenance

Written for bento. The header signal bit positions are Holtmail's (`docs/INSIGHTS.md` §4.4) and the insight layer's, kept identical on purpose.
