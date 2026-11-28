# Calendars and contacts from mail

Peleda v1 promises calendars and contacts. `rowboat`'s Skein already syncs calendars and address books (`pim`, `pim-dav`, `pim-google`) and reads and answers iTIP (`itip`), but nothing turned mail into calendar proposals or put one person's addresses together. This document is the gap analysis of 2026-11-28, what bento now provides for it, and what `rowboat` and `app` call. Decisions are DECISIONS 65 to 74; open points QUESTIONS 80 to 87.

## What calendars and contacts in Peleda need from bento

| Need | Why |
| --- | --- |
| C1. An event proposal from an invitation (iTIP `REQUEST`, `PUBLISH`, `ADD`, `CANCEL`) with title, start and end in their zone, place, organizer, `UID` and `SEQUENCE` | the inbox shows "Add to calendar" / "Update" / "Remove"; Skein's `itip` answers it once the person decides |
| C2. An event proposal from a booking: flight, train, bus, hotel, rental car, restaurant, ticket, with the confirmation code | travel and bookings are the commonest calendar entries that arrive by mail without a calendar part |
| C3. An event proposal from a plain-text invitation or appointment ("When: 14 March 10:00", "встреча 14 марта в 15:00") | personal mail and small senders rarely attach calendar data |
| C4. A confidence grade and reasons, and never an automatic acceptance | the person decides; the UI explains why |
| C5. A trust gate: phishing, lookalike and unauthenticated senders never produce events | an event is an attention and click target (meeting links), an attacker's favourite |
| C6. Time zones kept as written, traps flagged (floating times, unknown zone names, ends before starts, months-long meetings, past dates) | a wrong hour is worse than no proposal |
| C7. A stable key per event so updates and cancellations meet the event they change | `SEQUENCE` updates and `CANCEL` arrive as separate messages |
| P1. A candidate that several addresses are one person, with reasons, never across a trust boundary | address books fill with duplicates; mail is where the second address shows up |
| P2. A role and an organization from a signature, display only | contact cards look empty without them; a signature must never become an identity claim |
| P3. A stable candidate key and the overrides to store on acceptance | dismissals must stick, acceptances must reuse `bento-people`'s only stored state |
| T. Tests: unit, corpus cases through the gate, attack cases, fuzz targets for every new reader | repository rules TEST-1 to TEST-7 |

## What bento had (before 2026-11-28)

| Component | Has | Gap for the needs above |
| --- | --- | --- |
| `bento-input` | `StructuredItem::Reservation { kind, reference, provider, start: Unix }`; `AttachmentSummary::calendar` (a flag only) | no invitation facts at all (C1, C7); reservations without end, name, places, status, zone (C2, C6); a Unix start cannot carry a wall-clock time in a named zone |
| `extract-dates` | absolute dates with time and a written zone or offset, weekday checks, roles `expiry` and `due` only, never relative dates | no departure, check-in or event roles; no end of a range; zone kept as text (C3, C6). Reads `GMT-25` as `GMT` (QUESTIONS 85) |
| `extract-structured` | reservations to booking references and a manage-booking action | nothing about times or places (C2) |
| `extract-refs` | booking references, PNRs, ticket numbers | fine for the confirmation code (C2) |
| `classify-rules` / taxonomy | `travel.*`, `events.ticket`, `events.reservation`, `events.invitation`, `health.appointment`, `person.*` | the classes exist; `travel.itinerary` is not voted (QUESTIONS 47) |
| `insight-structured` | schema.org reservations and passes from `rinse-mail` facts into insight items, with the start | insight-layer only, to be replaced by layer 2 (PLAN "Replacing insight's extractors"); no proposal, no gate beyond trust warnings |
| `people` | cards and correspondents grouped by email or phone, never by name; manual joins and splits as stored state | no suggestion of a join (P1, P3); nothing from signatures (P2) |
| `trust` | `Aligned`, `Relayed`, `Unverified`, `Unknown` from Pellet and trusted `Authentication-Results` | the gate input for C5 and P1, already there |
| `brands` | brand claims and lookalike domains | the impersonation input for C5 and P1, already there |
| corpus | 2,906 invented cases, generated reservations with a Unix start in `travel.flight` and `travel.lodging` | no calendar facts, no event or signature labels (T) |
| `rinse-mail` (sibling) | `InvitationFacts` (the first `VEVENT`: method, UID, sequence, summary, organizer, start, end, `TZID` of the start, location, status, attendee count) and a full schema.org `Reservation` (status, name, provider, start, end, from, to), all verified | everything C1 and C2 need is parsed in the sandbox; only bento's input boundary did not carry it |

## What bento has now

| Need | Where | How |
| --- | --- | --- |
| C1, C7 | `bento-input::Invitation`, `bento-events` | the first event of the calendar part as `rinse-mail` reads it, re-verified; `METHOD` decides add, update or cancel; the key comes from `UID` |
| C2 | `bento-input::ReservationFact`, `bento-events` | every typed reservation with start, end, zones, places, status, reference; the older `StructuredItem::Reservation` still works |
| C3 | `bento-events` | labelled lines (`When:`, `Где:`, `Wann:`), cue words in personal mail, time ranges, zones, over `extract-dates` entities of the message's own text |
| C4 | `EventProposal::{confidence, evidence, warnings}` | `Certain` only for an invitation from the sender's own domain or a reservation with no warning; text never above `Likely`; nothing is ever accepted |
| C5 | `Withheld` | not aligned, `Suspicious`, impersonation, or a broken input or analysis: no proposal at all; lookalike organizers are dropped |
| C6 | `Zone`, `Warning` | `utc`, `offset`, `named` (host resolves), `abbreviation` (never resolved), `floating`, `all_day`; ten warnings |
| P1, P3 | `bento-contacts::candidates` | addresses of the `Own` and `Aligned` tiers only; same name (any order and script, two words or more), local parts written from the name, same domain, reply-to links; never lookalike domains, shared or automated mailboxes, or common names; `joins` are `bento-people` overrides |
| P2 | `bento-contacts::read_signature` | role and organization from aligned personal mail; no line with digits, `@`, `/`, `:`, `+` or `www.`; foreign brands dropped |
| T | unit, property and `vuln_*` tests in both crates, `bento-input` verify tests, 21 cases in `corpus/events/` scored by `bento-eval gate` with two new zero-tolerance metrics over the whole corpus, fuzz targets `events_text`, `events_facts`, `contacts` | |

## What `rowboat` (and `app`) call

Nothing in bento changes when this is wired in. All of it is pure functions over values; the host stores the results.

### 1. Fill the new input fields (the adapter, `insight-bento`, planned)

From `rinse_mail::MessageFacts`, after `verify_rendered`:

| `bento_input` | from `rinse_mail` |
| --- | --- |
| `MessageInput::invitation` | `facts.invitation`: `method` (same variants), `uid`, `sequence`, `summary`, `organizer` → `Organizer { address: organizer.address, name: organizer.name }`, `start`, `end` (`When` has the same three variants and ranges), `time_zone`, `end_time_zone: None` (rinse reads only the start's `TZID`, QUESTIONS 80), `location`, `status`, `attendees`, `below_forward` from the part's position |
| `MessageInput::reservations` | each `facts.structured` `StructuredItem::Reservation(r)`: `kind`, `status`, `reference: r.number`, `name`, `provider`, `start`, `end`, `time_zone: None` and `end_time_zone: None` (schema.org times arrive with offsets or as local times; QUESTIONS 81), `from`, `to`; at most 8 |
| `MessageInput::structured` | unchanged: keep filling `StructuredItem::Reservation` as today, so the analyzer's classes and references stay as they are |

Strings longer than bento's caps are cut by the adapter at a character boundary (rinse allows 255-character identifiers, bento 64 for a reservation reference): `bento_input::verify` refuses the whole input otherwise.

### 2. Per message

```rust
let analysis = analyzer.analyze(&input);                       // already done today
let planner = bento_events::Planner::new()?.with_brands(brands.clone());   // once
let proposals = planner.propose(
    &bento_events::Context { message: message_id, received: Some(received_at_secs) },
    &input,
    &analysis,
);
let signature = bento_contacts::read_signature(&input, &brands);           // Option<SignatureHint>
let reply = reply_to_header.and_then(|r| bento_contacts::reply_link(&input, r));
```

- Store `proposals` with `planner.version()`; re-run when the version changes. Never apply a proposal without the person's action. Group proposals by `key` across messages: a later `update` or `cancel` with the same key replaces the shown proposal or offers removing the accepted event.
- On acceptance, write the event through Skein's PIM providers; for an invitation answer it with Skein's `itip::reply` (the proposal's `uid` and `sequence` identify it).
- Resolve `Zone::Named` with the platform's zone database at display time; show `Zone::Abbreviation` and `Zone::Floating` as written with the warning.
- Store `signature` and `reply` beside the message.

### 3. Per account, periodically or after an import

```rust
let candidates = bento_contacts::candidates(&observations, &replies, &signatures, &already_joined, &brands);
```

- `observations`: one `Observation` per address from the host's message store (aligned and unaligned counts from the stored trust state, `from_me` from sent mail, `on_card` from the address books).
- `already_joined`: pairs of `email:` keys that `bento_people::group` already put in one person.
- Show candidates whose `key` the person has not dismissed (store dismissals with `bento_contacts::version(&brands)`); on acceptance store `candidate.joins` as `PeopleOverride`s and regroup with `bento_people::group`.

## Limits that stay

- One event per calendar part, the first; recurrence, attendees' names and alarms are not read (`rinse-mail` extracts only the first `VEVENT`).
- No relative dates and no dates without a year in text.
- Candidates need two-word names or reply-to links; a person who signs with one name and writes from two unrelated domains is not found.
- The corpus cases are hand-written (21); generated event templates are a follow-up (QUESTIONS 86).
