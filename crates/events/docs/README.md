# bento-events

Library. Event proposals from mail for the calendar: from the first event of a calendar part (iTIP, read by `rinse-mail`), from typed reservations (schema.org, read by `rinse-mail`) and from the plain text of travel, event, appointment and personal mail. A proposal is a suggestion the host shows; the person accepts, edits or dismisses it. Nothing here writes to a calendar, and no proposal is ever accepted on the person's behalf.

It parses no calendar data: iCalendar grammar runs inside `rinse-mail`'s sandboxed worker (SEC-2), and this crate reads only the checked facts `bento-input` carries (`Invitation`, `ReservationFact`) plus the message's verified text and the layer 2 `Analysis` of it. The only text it reads itself is short: labelled lines (`When:`, `Где:`), clock times, time ranges and zone tokens, all with hand-written linear scanners and caps.

Dependencies: `bento-input`, `bento-extract` (entity values, `Confidence`), `bento-run` (`Analysis`, `verify_analysis_with_brands`), `bento-brands`, `bento-lexicon` and `bento-taxonomy` (the embedded tables the analysis check needs), `bento-text` (folding), `blake3` (table hash and proposal keys), `serde`, `toml` (the phrase table), `thiserror`.

## Public API (stable contract)

Everything below is the contract `rowboat` and `app` build on. A change to any item, or to what a rule gives for some input, raises `ALGORITHM` and is recorded in DECISIONS.

| Item | Guarantees |
| --- | --- |
| `Planner::new() -> Result<Planner, EventsError>` | The planner with the embedded phrase table (`data/events.toml`) and the empty brands table. Fails only if the embedded table broke a rule (`EventsError::Data(rule)`, never content). |
| `Planner::with_brands(Arc<Brands>)` | The same planner with the brands table the host's `Analyzer` uses: impersonation withholds every proposal, a lookalike organizer drops an invitation. Pass the same table to both, or the analysis check withholds (`Withheld::Analysis`). |
| `Planner::version()` | `<ALGORITHM>+<12 hex of BLAKE3(events.toml)>+<brands version>`. Store it beside proposals; re-run when it changes. |
| `Planner::propose(&Context, &MessageInput, &Analysis) -> Proposals` | Pure and deterministic, never panics, linear in the input. `analysis` must be the host's `Analyzer::analyze` of the same input. |
| `Context { message, received }` | `message`: the host's message id, 1 to 128 bytes of printable ASCII, copied into every proposal; `received`: Unix seconds of arrival, used only for `Warning::InPast`. |
| `Proposals { planner, proposals, withheld }` | At most `MAX_PROPOSALS` (8), sorted by `Source` (invitation, reservation, text) then start; one per kind and start; empty whenever `withheld` is set. |
| `Withheld` | `Context`, `Input` (`bento_input::verify` failed), `Analysis` (refused, or `verify_analysis_with_brands` failed), `Untrusted` (trust is not `Aligned`, the aligned domain is not the `From` registrable domain, or there is no `From` address), `Spam` (Pellet `Suspicious`), `Impersonation` (the brands table's check). `name()` gives the snake-case name. |
| `EventProposal` | `kind`, `change`, `title` (one line, 1 to 200 characters), `start`, `end` (never before `start`), `place`, `destination`, `confirmation`, `provider`, `uid`, `sequence`, `organizer` (as written, never evidence), `source`, `message`, `confidence`, `evidence` (rule names), `warnings`, `key` (16 hex). |
| `EventKind` | `meeting`, `flight`, `lodging`, `train`, `bus`, `rental_car`, `taxi`, `event`, `restaurant`, `appointment`. |
| `Change` | `add`; `update` (an invitation with `SEQUENCE` above 0); `cancel` (`METHOD:CANCEL`, `STATUS:CANCELLED` or a cancelled reservation). Updates and cancellations carry the same `key` as the event they change. |
| `EventTime { date, time, zone, utc }` | The local day and hour:minute as written (`time` is `None` for a whole day); `utc` is set only for `Zone::Utc` and `Zone::Offset`. |
| `Zone` | `utc`; `offset { minutes }` (at most ±14:00); `named { id }` (from the calendar data; the host resolves it with its zone database, including daylight-saving gaps and overlaps); `abbreviation { abbr }` (written in text, ambiguous, never resolved); `floating`; `all_day`. |
| `Warning` | `organizer_not_sender`, `forwarded`, `bulk`, `floating_time`, `zone_abbreviation`, `zone_not_iana`, `mixed_zones`, `end_before_start` (the end was dropped), `long_duration` (over 2 days timed, 60 nights for lodging, 31 days all-day), `in_past` (start more than a day before `received`), `tentative`. Sorted, each once. |
| `Confidence` | Re-exported from `bento-extract`. `Certain` only for an invitation whose organizer is under the sender's aligned domain, or a reservation, with no warning; any of `organizer_not_sender`, `forwarded`, `bulk`, `zone_abbreviation`, `end_before_start`, `long_duration`, `in_past` gives `Possible`; any other warning caps at `Likely`; text is never above `Likely`, and without a labelled `When:` line (or with class `unknown`) it is `Possible`. |
| `parse_clock(&str) -> Option<(ClockTime, usize)>` | `H:MM`, `HH:MM`, `.` as separator, optional `:SS`, optional `am`/`pm`/`a.m.`/`p.m.` after at most one space; 12-hour times need an hour of 1 to 12. Reads at most 16 bytes. |
| `parse_zone(&str) -> Option<Zone>` | `Z`, `UTC`, `GMT`, `UTC±H[H][:MM]`, `GMT±…`, `±HHMM`, `±HH:MM` in quarter hours up to ±14:00; the zone abbreviations `bento-extract-dates` reads. Anything else `None`. |
| `ID`, `ALGORITHM`, `MAX_PROPOSALS`, `MAX_TITLE_CHARS`, `MAX_PLACE_CHARS`, `MAX_MESSAGE_ID_BYTES`, `MAX_TIMED_SECS`, `MAX_STAY_NIGHTS`, `MAX_ALL_DAY_DAYS`, `MAX_LINE_CHARS`, `MAX_LINES` | Caps and constants as named. |

## Rules

1. **Trust gate.** Any `Withheld` reason gives no proposal at all. A display name, an organizer, a provider name or text in the message never passes it.
2. **Invitation.** Methods `REQUEST`, `PUBLISH`, `ADD` and `CANCEL` with a `DTSTART` give one `meeting`; `REPLY`, `REFRESH`, `COUNTER`, `DECLINECOUNTER` and unknown methods give nothing (they answer an event, they are not one). The organizer's host must be the aligned domain or under it, else `organizer_not_sender`; an organizer host that is a lookalike of a brand drops the invitation. Title: `SUMMARY`, else the subject without reply and invitation prefixes. Place: `LOCATION`. `DTEND` uses `end_time_zone`, else the start's zone.
3. **Reservations.** Every `ReservationFact` with a start gives one proposal of its kind; trips (flight, train, bus, taxi) put `from` in `place` and `to` in `destination`, others put `from` (else `to`) in `place`. When the input has no `ReservationFact`, the older `StructuredItem::Reservation` with a Unix start gives one (`evidence` adds `structured`). Title: `name`, else `provider`, else the subject.
4. **Text**, only when the input carries no invitation, no `ReservationFact` and no structured reservation at all (an answer such as `REPLY` never falls back to its text), and only for the classes `travel.*` (not `travel.itinerary`), `events.*`, `health.appointment`, `person.direct`, `person.group`, and `unknown` with a labelled `When:` line and a labelled title or place line. The start is a date entity of the analysis with a time (lodging may be a date only), not an expiry, due or delivery date, in the subject or in the message's own text (no quote, footer or forwarded block): the one inside the first labelled `When:` line; else for personal mail the first one in a block with an invitation cue word (`meeting`, `встречу`, `Termin`, ...); else the first one. A dash or range word and a clock time right after it give the end (the next day when the end is earlier). A zone written after the start or after the end must parse with `parse_zone`, or there is no proposal; no zone gives `floating`. A zone extract-dates read that is followed by `+`, `-` or `:` and a digit (`GMT-25`) gives no proposal. The confirmation is the first booking reference of the analysis.
5. **Dedup and order.** One proposal per kind and start; sorted by source and start; capped at 8.
6. **Keys.** `uid` gives the key (BLAKE3 of `uid\n<UID>`); otherwise kind, confirmation and start.

## Limits

- Only the first event of the first calendar part reaches bento (what `rinse-mail` extracts). Recurrence rules, attendees' names and alarms are not read.
- Zone names are not resolved and daylight-saving gaps are not detected here: the host does that with its zone database at display time.
- Text times without a year, relative dates ("tomorrow") and weekday-only dates give nothing (extract-dates reads none of them).
- Labels and cues exist for en, ru, de, fr, es; other languages give text proposals only through cue-free classes.

## Tests

`mise exec -- cargo test -p bento-events -j 4`

- Unit tests: the table (rules, folding), clocks, zones (offsets beyond ±14:00, quarter hours, unknown abbreviations), labelled lines and ranges, zone comparison and instants, names and serde forms.
- `tests/planner.rs`: invitations (certain, update and cancel share a key, answers are not events, calendar services, UTC instants), flights with two zones, all-day stays, pending and cancelled reservations, the older structured reservation, labelled and cue-word text in en and ru, ranges past midnight.
- `tests/attacks.rs`: `vuln_untrusted_senders_never_produce_events`, `vuln_alignment_of_another_domain_is_not_trust`, `vuln_phishing_verdict_withholds_events`, `vuln_lookalike_sender_domain_withholds_events`, `vuln_brand_claimed_by_a_stranger_withholds_events`, `vuln_lookalike_organizer_drops_the_invitation`, `vuln_forged_organizer_is_never_certain`, `vuln_prompt_text_grants_nothing`, `vuln_oversized_calendar_facts_are_refused`, `vuln_malformed_times_are_refused`, `vuln_end_before_start_is_dropped`, `vuln_month_long_meeting_is_flagged`, `vuln_zone_traps` (floating, Windows names, mixed zones, a time in a daylight-saving gap stays unresolved), `vuln_text_offsets_beyond_any_zone_give_nothing`, `vuln_ambiguous_abbreviation_is_not_resolved`, `vuln_forwarded_and_bulk_invitations_are_only_possible`, `vuln_stale_bookings_are_flagged`, `vuln_bad_message_ids_withhold_everything`, `vuln_analysis_of_another_message_is_refused`, `vuln_reservation_flood_is_capped`, `vuln_cancel_without_start_is_ignored`.
- `tests/properties.rs`: random invitations under every trust state are bounded, gated and deterministic; random text never panics and never beats `Likely`.
- Corpus: `corpus/events/` (EVALUATION "Events"), through `bento-eval gate`.
- Fuzz: `events_text` (scanners and the planner over arbitrary text) and `events_facts` (postcard-decoded invitations and reservations), `mise run fuzz -- events_text 60`.

There is no conformance suite: this library implements no contract.
