# bento-classify-rules

The deterministic rules classifier of bento (id `rules`). It implements `bento_classify::Classifier` per [TAXONOMY "How a class is decided (rules classifier)"](../../../docs/TAXONOMY.md): header signals, lexicon concepts weighted by position, extracted entities, typed structured facts and machine-readable codes vote for the classes of `crates/taxonomy/data/taxonomy.toml`. `bento_classify::combine` then picks the primary class and applies the trust gates; this crate never applies a gate itself.

Implementation crate: no I/O, no clock, no randomness, no `unsafe`, no regular expressions, no global state beyond the `OnceLock` holding the parsed embedded rules. Builds for `wasm32-unknown-unknown`. Depends on the contract (`bento-classify`), `bento-extract` (for `Prepared` and `Entity`), `bento-input`, `bento-lexicon`, `bento-taxonomy`, `bento-text`, `serde`, `toml` and `blake3`.

## Public API

| Item | Guarantee |
| --- | --- |
| `RulesClassifier::new(&Lexicon)` | The classifier with the embedded rules, for that lexicon. Fails with `ClassifyError::Unavailable` when the embedded taxonomy does not load, `Data(rule)` when the embedded rules break a rule (a test makes sure they do not). |
| `RulesClassifier::embedded()` | The same for `Lexicon::embedded()`. |
| `RulesClassifier::with_rules(toml, &Lexicon)` | Another rules file in the same format, validated against the embedded taxonomy; for tests and experiments. |
| `Classifier::id()` | `rules`. |
| `Classifier::version()` | `<ALGORITHM>+<12 hex of BLAKE3(rules file)>+<lexicon version>+<taxonomy fingerprint>`. Changes with any edit to the rules, the lexicon or the taxonomy. |
| `Classifier::classify(&Prepared, &[Entity])` | Deterministic, pure, never panics. One vote per firing rule, at most 64 (the strongest, in rule order); every vote passes `verify_votes`, names a current class of the embedded taxonomy, has the rule's source (`structured`, `content` or `headers`; never `domain` or `model`) and the rule name as its first reason. Votes from forwarded content have source `content`, a score at most `forward_cap` (500) and the reasons `[rule, "forwarded"]`. |
| `RulesClassifier::explain(&Prepared, &[Entity]) -> Vec<Fired>` | Every rule that fires, in vote order, before the vote cap: rule name, class, source, score after weighting and cap, the zone whose weight applied, and whether it fired on forwarded content. Names and numbers only. |
| `RulesClassifier::rule_names()` | Every rule name of the loaded file, in file order: the full set of reasons besides `forwarded`. |
| `Fired` | One firing rule, as above. |
| `ID`, `ALGORITHM` (4), `FORWARDED` (`"forwarded"`) | Constants. Algorithm 3 (second corpus tuning round): a forward marker line in the text starts forwarded content when the content pipeline marked none. Algorithm 4: the forward marker lines are the lexicon's `forward_marker` markers with their whole-line rule (QUESTIONS 46), so the frame also takes `>` and the phrases every apostrophe (`message d’origine` was missing from this file's copy). |
| `FORMAT` (`bento-class-rules/2`), `MAX_TEXT_BYTES`, `MAX_RULES`, `MAX_SETS`, `MAX_CONDITIONS`, `MAX_RULE_CONCEPTS`, `MAX_SENDERS`, `MAX_SENDER_BYTES`, `MAX_LEAD_CHARS` | Limits of the rules file (below). Format 2 dropped `forward_markers` and with it `MAX_FORWARD_MARKERS` and `MAX_FORWARD_MARKER_CHARS`. |
| `PROSE_MIN_BLOCKS`, `PROSE_SENTENCE_WORDS`, `PROSE_MIN_WORDS`, `HEADING_EMPHASIS_CHARS` | The shape thresholds of the `prose` fact (`PROSE_MIN_BLOCKS` counts lines with words: a block holding several lines counts each) and of emphasized headings. |

## How a vote is made

1. **Two views.** The message's *own* view holds every block that is not quoted (`BlockRole::Quote`) and not below a forward marker, its links, entities and structured items, its header signals and sender facts. When the message has forwarded content (the `forward_marker` header, a block below a forward marker, or a structured item below one), a second *forwarded* view holds the blocks below the marker and **the subject** (a forwarded message's subject is the forwarded mail's). In the forwarded view header signals and sender facts read as absent, header rules and `person.*` rules do not run, at most one vote per class is kept (the best), its score is capped at `forward_cap`, its source becomes `content` and it carries `forwarded`. **Text markers.** When the content pipeline marked none of these, the first own block (of the first 256) holding a lexicon forward marker line (`Lexicon::is_forward_marker_line`: a `forward_marker` phrase once the spaces, dashes, underscores, equals signs, asterisks, colons, tildes and `>` around it are removed; folded, at most 128 characters; `---------- Forwarded message ---------`, `-----Original Message-----`, `Begin forwarded message:`, `-------- Пересланное сообщение --------`, `> -----Original Message-----`) starts forwarded content: every later block, and every link whose block is later, is forwarded; the marker block itself stays own. The `forwarded` fact then needs own text above the marker block. A marker inside a sentence (`See the original message below`) is no marker. `extract-code`, `extract-links`, `extract-money`, `extract-dates`, `extract-refs` and `extract-parcel` read the same markers and rule from the lexicon.
2. **Zones.** Each concept hit falls into zones: `subject`; `heading` (a block with `BlockRole::Heading`, or an emphasized block of at most 80 folded characters); `lead` (the first `lead_chars` = 1,024 folded characters of the view's body); `body` (any block of the view); `footer` (footer blocks, kept apart). A rule's score is multiplied by the permille weight of the best zone among those it reads: subject 1000, heading 900, lead 800, body 550, footer 400.
3. **Footers** count only for rules of the `marketing` family (validated at load). Entities in footer blocks or footer links are ignored, except `Unsubscribe`.
4. **Entities** count in the view of their location: subject (the forwarded view when the message has forwarded content), block, link, structured item; machine-code and list-header locations are own. Entities in quotes, in footers, or at locations that do not exist are ignored.
5. **The display name is never read.** Nor is any address except the `From` local part, for the `automated_sender` fact.
6. Every rule that passes its conditions fires once per view; `combine` then adds support from other votes of the same class (a quarter each, at most 150) and caps sensitive classes for unaligned senders.

## The rules file: `data/class-rules.toml`

Reviewed text, parsed with `serde` (`deny_unknown_fields` everywhere) and validated at load; its BLAKE3 hash is part of the version.

```toml
format = "bento-class-rules/2"
lead_chars = 1024          # 1..=16384
forward_cap = 500          # 1..=599: forwarded content stays below Likely
automated_senders = ["noreply", "no-reply", "mailer-daemon"]   # From local-part prefixes

[zones]                    # subject > heading > lead > body >= footer > 0, all <= 1000
subject = 1000
heading = 900
lead = 800
body = 550
footer = 400

[[set]]                    # a named condition; may name only sets defined above it
name = "bulk"
all = [{ header = "unsubscribe" }]
any = [{ header = "precedence_bulk" }, { header = "feedback_id" }, { header = "esp" }]

[[rule]]
name = "shipped_text"      # the reason: [a-z0-9_:.]{1,48}, unique
class = "delivery.shipment"
source = "content"         # structured | content | headers
score = 750                # 1..=1000, before the zone weight
concepts = ["shipped", "delivered"]          # any of them; the best zone sets the weight
zones = ["subject", "heading", "lead"]       # optional; default every zone but footer
all = [{ entity = "tracking", min = "likely" }]   # every one must hold
any = []                                          # at least one, when not empty
none = [{ set = "conversational" }]               # none may hold
```

A rule fires when `all` holds, one of `any` holds (if any are listed), none of `none` holds, and, if it has `concepts`, one of them is found in one of its `zones`.

### Conditions

Each condition is an inline table with exactly one of these keys:

| Condition | Holds when |
| --- | --- |
| `{ concept = "otp_keyword", in = ["subject", "lead"] }` | a lexicon concept (any name of `bento_lexicon::Concept` outside the `Markers` group) is found in one of the zones (default: every zone but footer); the `Markers` concepts `forward_marker` and `subject_prefix` are refused at load (`marker_concept`), here and in a rule's `concepts`, since markers are not scanned and such a rule could never fire |
| `{ group = "classes", in = ["subject"] }` | any concept of a lexicon group (`values`, `links`, `classes`) is found in one of the zones |
| `{ entity = "one_time_code", min = "likely", max = "certain", purpose = "transaction" }` | an entity of that kind (`one_time_code`, `link`, `unsubscribe`, `tracking`, `order_ref`, `booking_ref`, `ticket_number`, `invoice_ref`, `amount`, `date_time`) with confidence in `[min, max]` (default `possible`..`certain`); `purpose` only for codes, `action` (a `LinkAction` name such as `password_reset`) only for links, `role` (an `AmountRole` name) only for amounts, `scheme` (a `BookingScheme` name) only for booking references |
| `{ structured = "reservation:flight" }` | a structured item: `any`, `order`, `invoice`, `parcel`, `reservation`, `reservation:<kind>`, `action:<kind>`, `pass`, `pass:<kind>` (serde names of `ReservationKind`, `StructuredAction`, `PassKind`) |
| `{ header = "list_post" }` | a header signal (any `HeaderSignal` name) |
| `{ fact = "prose" }` | a computed fact (below) |
| `{ set = "bulk" }` | a set defined in the file |

Facts: `forwarded` (own view only: the `forward_marker` header, or a block below a forward marker with own text above it), `prose` (at least 2 lines with words, counted over the blocks, so a note written as one block with blank lines counts; one block with at least 5 words, at least 8 words in all, sentence punctuation, no heading block), `legal_footer` (an own footer block holds the lexicon's `footer` concept: `©`, "all rights reserved", unsubscribe phrases), `lookalike_digits` (an own block, at most 256 blocks and 4,096 characters each, holds a run of 4 to 12 letters and digits with at least 3 digits of any script, every other character a letter read as a digit (`З`, `О`, `O`, `l`, `I`, Greek omicron) and at least one character that is not an ASCII digit: the code the extractor refuses under SECURITY K2), `buttons` (a button-like link with a target outside footer and forwarded content), `automated_sender` (the `From` local part starts with a listed prefix, ASCII case ignored), `sender_aligned` (`Trust::Aligned`), `machine_code`, `machine_code_covered` (a machine code covered by an aligned DKIM signature), `calendar`, `pass` (attachments).

### Validation

`parse` refuses, naming the rule only (`ClassifyError::Data`): text over 256 KiB (`too_long`); TOML of another shape or an unknown field (`syntax`); another format tag (`format`); `lead_chars`, `forward_cap` or zone weights out of range (`lead_chars`, `forward_cap`, `zones`); bad, duplicate or too many automated sender prefixes (`automated_senders`); a `forward_markers` key, which format 1 had (`syntax`: the markers are the lexicon's); bad or duplicate set names, sets without `all` or `any`, more than 64 sets (`set_name`, `set_empty`, `too_many_sets`); no rules or more than 512 (`rules`); a rule name that is not a reason, is reserved (`forwarded`, the gate reasons, `obedient_model`) or repeats (`rule_name`); a class the embedded taxonomy does not know, `unknown`, or a retired class (`unknown_class`); a source other than `structured`, `content`, `headers` (`source`); a score of 0 or above 1000 (`score`); an unknown concept (`unknown_concept`), a `Markers` concept (`forward_marker`, `subject_prefix`) in `concepts` or in a `concept` condition of a rule or set (`marker_concept`), more than 8 concepts (`concepts`); an unknown or empty zone list, or `zones` without `concepts` (`zone`); the `footer` zone in a set, or in `concepts`/`all`/`any` of a rule outside the `marketing` family (`footer_zone`; `none` may use it, since a footer hit can only suppress); a condition with zero or several kinds, `in` on a non-lexical condition, entity filters on another kind or out of order (`condition`, `entity`); unknown groups, structured types, headers, facts, or a set not defined above (`group`, `structured`, `header`, `fact`, `set`); more than 16 conditions in a list (`conditions`); a rule without positive evidence (`no_evidence`); a `headers` rule with concepts (`headers_source`); a `structured` rule without a structured item or structural fact (`machine_code`, `machine_code_covered`, `calendar`, `pass`) in `all` (`structured_source`), so only typed facts can reach `Certain`.

### What the shipped rules do

Sets: `bulk` (Holtmail's bulk kind: `unsubscribe` with `precedence_bulk`, `feedback_id`, `esp`, or a `list_id` without `list_post`), `automated` (`auto_submitted`, `noreply`, `esp`, `feedback_id`, or an automated sender), `listish`, `machine`, `discussion` (`list_id` and `list_post`), `organization_footer` (`legal_footer` outside a discussion list, whose footer is the list's), `code_subject` (a code word in the subject of a message without a reply header), `code_message` (a code word in the subject and a code entity), `conversational` (reply header, prose or a person's forward; nothing automated, no buttons, no organization footer, no class concept in the subject, no `code_subject`), `list_conversation` (reply header or prose, nothing automated, no buttons; class words in the subject allowed) and `personal` (conversational without list headers).

| Family | Votes from |
| --- | --- |
| person | `person_reply` (personal + reply, 750), `person_prose` (personal + prose, 650), `person_forwarded` (a forward with no machine header, 700), `person_group` (discussion + list conversation, 800: a person writing to a mailing list, TAXONOMY), `auto_replied` (header, 800), `auto_reply_text` (concept with `auto_submitted`, 800), `auto_reply_subject` (450) |
| account | codes: `otp_code` (Likely code, 850), `otp_code_possible` (450), `otp_machine_covered` (structured, 950), `otp_machine` (700), `otp_lookalike` (a code keyword with `lookalike_digits`, 850: the message asks for a code the extractor refused), `otp_keyword_subject` / `otp_keyword_lead` (550 / 450, not in bulk or conversational mail, not with promo or backup-code words); `transaction_code` (a Likely transaction code also votes `finance.transaction`, 700); links: `reset_link`, `verify_link`, `activate_link`, `confirm_link`, `confirm_action`, `magic_link`, `signin_link` (approve sign-in, 800), `deny_link` (deny sign-in alone, 550: "Secure your account" also closes mail about a changed password); text (subject, heading, lead only, never in bulk or conversational mail): `reset_text` and `verify_text` (also not in a `code_message` or with `lookalike_digits`: a code mail is `account.otp`), `magic_text`, `signin_text`, `security_text`, `backup_codes_text` (backup or recovery codes issued, 750); `welcome_text` (750), `notice_text` |
| commerce | `order_text`, `order_structured` (950), `order_ref_total` (order number plus a total, 600), `order_ref`, `view_order_link`, `receipt_text`, `receipt_structured` (invoice, 850), `invoice_ref`, `refund_text`, `refund_amount`, `subscription_text`, `cart_text` |
| delivery | `shipped_text` (shipped or delivered; not when a pickup phrase is in the subject, a heading or the lead), `parcel_structured`, `track_action`, `tracking_number` (600: a tracking number appears in shipment, pickup and issue mail alike), `track_link`, `delivery_issue_text` (800, beats shipped), `pickup_text` |
| travel | per subtype a concept rule (750) and a reservation rule (950); `boarding_pass`, `check_in_action`, `pnr`, `airline_ticket`, `hotel_booking`, `rail_booking`, `car_booking` |
| events | `event_ticket_text`, `event_structured`, `event_pass`, `event_booking`, `table_text`, `table_structured`, `invitation_text`, `calendar_part`, `rsvp_action` |
| finance | `statement_text`, `transaction_text`, `bill_text`, `pay_link`, `investment_text`, `tax_text` |
| government, health, education, jobs, social, community, service, system | one concept rule per class (`job_application_text` never in bulk mail: a newsletter's "interview with our editor"); `list_discussion` (header, 600) for `community.list` when no person writes; `automated_notice` (header, 350) for `service.notification` only when nothing else names a class; `bounce_text` (850) |
| marketing | `promo_bulk` (sale or promo words with bulk headers, 800), `promo_plain` (550), `promo_footer`, `coupon_pass`, `newsletter_text`, `newsletter_bulk` (header, 400), `newsletter_footer`, `survey_text` |

Every content concept rule outside the person family carries `none = [{ set = "conversational" }]`: a person's own mail that mentions "order" or "code" gives no class but `person.*`. A promotion with an order number in the footer stays `marketing.promotion`: footer entities and footer class words give nothing.

### Names in TAXONOMY

TAXONOMY names some concepts that the lexicon calls otherwise: `otp_keyword` is the same; `reset_keyword` is `password_reset` plus `purpose_reset`; `boarding` is `flight`; `statement_ready` is `statement`; `unsubscribe_footer` is `link_unsubscribe` plus `footer` in the footer zone.

## Limits

Rules text 256 KiB, 512 rules, 64 sets, 16 conditions per list, 8 concepts per rule, 64 automated sender prefixes of at most 32 bytes, `lead_chars` at most 16,384, 64 votes per message. The text forward marker search reads the lines of the own blocks among the first 256 blocks; a line longer than 128 characters is never a marker. Work per message is linear in the lexicon hits (times a logarithm of the block count), blocks, links, structured items and entities.

## Languages

Whatever the lexicon matches: every language of a concept counts the same. Conformance and hard-negative cases are in English and Russian (the lexicon's full languages); German, French and Spanish class phrases are drafts in the lexicon and are not yet measured here.

## Tests

`mise exec -- cargo test -p bento-classify-rules -j 4`:

- `src/tests.rs`: look-alike digit runs (Arabic-Indic, Devanagari, mathematical digits, Cyrillic `З` and `О`) are found and plain codes, years and words are not; the `legal_footer` and `lookalike_digits` facts reach the rules; prose counts lines inside one block; the embedded file loads, its rule names are reasons, the version format; every validation rule above (unknown class, unknown concept, `Markers` concepts in `concepts`, `all`, `none` and sets (`marker_concepts_are_refused`), score above 1000 and 0, unknown fields, closed sources, footer zone only for marketing, one kind per condition, entity filters, sets naming only earlier sets, reserved and duplicate names, evidence required, file-level values) and errors without file text; zone weights (subject, heading, emphasized heading, lead, body) and zone restrictions; quotes give nothing; footers only marketing; forwarded content capped, marked and one vote per class; the forwarded fact needs own text or the marker; text forward markers start forwarded content when nothing is marked (English, Russian, French with the `’` and `ʼ` apostrophes, framed in dashes, asterisks, a colon or `>`; links below them forwarded), only as a whole line, without a person's forward when no own text stands above, and never over the pipeline's own flags; a `forward_markers` key is refused (the marker rules themselves are tested in `bento-lexicon`); no person vote for a forward with machine headers; header and person rules never on forwarded content; code entities by confidence and purpose; entities in footers, quotes and missing places ignored; forwarded entities capped; link actions; order, amount and PNR entities; structured items (own and forwarded); machine codes by coverage; header rules; person rules and the prose shape; the display name is never read; votes bounded and verified; `explain` matches the votes and carries no content; custom files with facts and `structured = "any"`; the automated fallback; every class but `travel.itinerary` and `system.report` has a rule.
- `tests/conformance.rs`: `bento_classify::testing::conformance` with at least three English and three Russian cases for each of the 16 covered families (a test counts them), plus the suite's personal mail, hostile corpus and obedient model.
- `tests/corpus_shapes.rs`: one regression per shape the corpus tuning rounds fixed (2026-11-25), named after it: card payment alerts and a Russian purchase alert with a copyright footer are `finance.transaction`, not personal; a Russian terms update and a password expiry notice are `account.notice`; a changed phone number with a code warning, a changed email with a "Secure your account" button and new backup codes are `account.security_change`; a personal note written as one block and a personal reply with a password word in the subject are `person.direct`; a verify mail from a named sender without a footer is `account.verify_email`; a list post with a class word in the subject is `person.group`; a newsletter mentioning an interview is not `jobs.application`; a verify mail with a look-alike code and a password reset code mail are `account.otp`; Russian pickup and customs mail with a tracking number are `delivery.pickup` and `delivery.issue`; a Russian refund notice, a feedback request, a welcome under a heading and a missed courier call reach their classes; mail without list headers is never `person.group`; (second round) a forwarded code below an unflagged text marker, in English and Russian, is `person.direct`.
- `tests/negatives.rs`: hard negatives (a promotion with an order number in the footer, personal mail mentioning a code and an order in English and Russian, a forwarded receipt, newsletters mentioning passwords, an unaligned bank statement capped at `Possible`, a Possible code alone, a transaction code) and vulnerability regressions (`vuln_forwarded_otp_is_never_likely`, `vuln_display_name_brand_gives_no_class`, `vuln_forward_marker_in_bulk_mail_is_not_personal`, `vuln_footer_class_words_give_no_class`, `vuln_quoted_security_text_gives_no_class`, `vuln_prompt_text_moves_no_gate`, `vuln_structured_data_from_forwarded_content_is_capped`, `vuln_bulk_headers_do_not_make_personal_mail_marketing_without_bulk_content`, `vuln_text_forward_marker_not_flagged_by_the_pipeline`).
- `tests/properties.rs`: proptest over random blocks, roles, flags, links, headers and entities: never panics, deterministic, at most 64 votes, `verify_votes` passes, reasons are rule names, forwarded votes stay below `Likely`, `combine` keeps its bounds under every gate, `explain` carries no content, entity order does not matter; the hostile corpus under the same checks.

## Not yet here

- `system.report` (DMARC reports, cron output, monitoring) and `travel.itinerary` have no lexicon concept and no structural signal, so no rule votes for them yet.
- Domain facts (TAXONOMY rule 6) and "not a known organization domain" in person detection wait for the domain tables; no `domain` votes exist.
- Weights are set by hand on invented fixtures; the corpus gate (EVALUATION) is the first broad measurement and will retune scores.

## Provenance

The header rules follow Holtmail's `category-signals` `header_kind` (bulk = `List-Unsubscribe` with `Precedence`, `Feedback-ID`, an ESP header or `List-Id` without `List-Post`; list = `List-Id` with `List-Post`; notification = `Auto-Submitted`, no-reply or an ESP without unsubscribe; an auto-reply is a person's mail) and its content gate (content decides a class only when the headers say the mail is not personal); the automated sender prefixes are Holtmail's `people::group::AUTOMATED` list, extended with `notification`. Holtmail is the maintainer's own earlier project under MIT OR Apache-2.0. The condition language, zones, forwarded view and rules are new for bento. The forward marker lines are the lexicon's `forward_marker` markers (`crates/lexicon/data/markers.toml`), shared with the extractors since algorithm 4; this file's own copy, once taken from `extract-code`, is gone (QUESTIONS 46).
