# Integration

What the composition roots (`app`, `rowboat`) and the neighbouring repositories provide so that the insight layer of bento works. Insight has no I/O: everything below arrives as plain values or through the two ports (`Transport` in `model-remote`, `NonceSource` in `summary-llm`).

## For `app` and `rowboat`

### Inputs per message

| Input | From | Notes |
| --- | --- | --- |
| `Rendered` with `facts: MessageFacts` | `rinse-mail` | **Schema decided (2026-11-25): the one shipped in `rinse-mail` (`crates/mail/src/facts.rs`) as is.** `verify_rendered` (which runs `verify_facts`) on the host before use, whatever produced it |
| `SpamSummary` | the host, from Pellet's `Verdict` | action, coarse score bucket, DMARC result with the From domain, DKIM pass domains (registrable, at most 8), ARC; option strings of other symbols are dropped |
| `Arrival` | the host | account ref, folder role from the provider, `received_at_ms` from the provider or node (never `Date`), `fresh` (after the account's notification watermark, false for backfill, resync, moves, imports), own addresses, `reply_to_own` |
| `TrustPolicy` | account settings | trusted authserv-ids of the account's provider |

### Stored by the host

Stage A items and signals, stage B derived values (with `extract_fp` / `derive_fp` to know what to recompute), category overrides, people overrides and per-person preferences (VIP, mode), notification settings and rules, `RateState` (per account is fine), consent records, model endpoint configurations (`RemoteConfig`), summaries with their descriptor. Insight stores nothing.

### Notifications

- In connected mode the node runs `notify::decide` for phones, tablets and watches and delivers through APNs, FCM, UnifiedPush; a device decides only for its own local notifications.
- `Decision.defer_ms > 0`: hold the push, then call `notify::confirm` with fresh presence; drop if it says so.
- When a message is read anywhere, send withdrawals to `notify::withdraw_targets(read_on, presence)`.
- Map `Urgency` to APNs `interruption-level` and Android channels; `Decision.show` limits what the notification text may contain; `Decision.reasons` feeds "why was I notified".

### Summaries

- Off by default per account (`EligibilityInput.enabled = false` until the person turns them on); senders that are not aligned or relayed only with a separate opt-in (`unverified_opt_in = false` by default). The host builds the summarizer chain from what the person turned on: platform summarizer on the device (`summary-apple` on-device only, `summary-mlkit`, `summary-windows`, in `app`), or `LlmSummarizer` over `RemoteModel` for an endpoint the person connected, falling back to `summary-extractive`.
- Adding an endpoint (settings screen): protocol (OpenAI-compatible or Anthropic-compatible), URL, model name, API key (stored in the vault, the config keeps only a `CredentialRef`), context size, languages, and "this is my own server" or "this is an external service". External needs `https` and a provider name, and turns on the consent requirement.
- Consent for an external endpoint: a native dialog drawn by the core (not the webview), naming the provider, the URL, what is sent (PRIVACY table) and how to revoke; on yes, store a `ConsentRecord` for that account, provider and exact URL, and pass it in `SummaryRequest.consent`. Without it the summarizer returns `NotConsented` and the endpoint is never contacted.
- Implement `model_remote::Transport`: send only to the configured URL, no redirects, attach the secret from the vault (`Bearer` or `x-api-key` as the request says), cap response size and time, never log bodies or keys. In connected mode a device may route through its node.
- Implement `summary_llm::NonceSource` from the OS random source.
- A summary received from another node is passed through `verify_summary` again before display.
- Apple Private Cloud Compute is not used.

### Calendars and contacts

The adapter fills `MessageInput::invitation` and `MessageInput::reservations` from `MessageFacts`; the host then calls `bento_events::Planner::propose`, `bento_contacts::read_signature` and `reply_link` per message and `bento_contacts::candidates` per account. The field mapping, the calls and what to store are in [CALENDARS-CONTACTS.md](CALENDARS-CONTACTS.md) "What `rowboat` (and `app`) call".

## For Baton (request to the Baton session)

Baton already plans presence as a signal ("open on the desktop, do not push to the phone", `baton-signal`). For the notification policy (`bento-notify`) it needs to carry the following. Text to hand over:

> **Presence and shown marks for Peleda's notification policy.**
>
> 1. **Presence as an expiring value per node**, group-scoped (sealed under the group signal key), published by each node while it is active and refreshed at least every 30 s; it expires 60 s after the last refresh. Fields: `foreground: bool` (the application's window is visible or in front), `input_age_ms: Option<u32>` (time since the last user input the OS reports, if the platform allows reading it), `refreshed_at_ms: i64`. The node's class (phone, tablet, desktop, watch, server) comes from its node certificate or `NodeProfile`, not from the payload, so a node cannot claim to be a desktop.
> 2. **A snapshot read**: "the current unexpired presence values of every node of my group, with their node id and class", at most 16, without waiting for the network (last known values; stale ones dropped by expiry).
> 3. **Application-defined short-lived signals** (topic plus small payload, at most a few KiB, expiring), so the application can publish "messages shown on this node" marks (opaque message refs) under a topic of its own, e.g. `peleda.shown`. Baton does not need to understand them. Read state itself travels in the journal, not in signals.
> 4. **Guarantees and limits as for every signal**: best-effort, a hint, never a fact; Peleda treats missing or stale presence as "nobody is active" (an extra notification, never a lost one), and a lying member can at most delay a push by the defer window.
> 5. A test hook (in-memory `signal-local`) so `rowboat` can test the presence-to-`PresenceSnapshot` mapping without a network.

`rowboat` maps these into `bento_notify::PresenceSnapshot { devices: [DevicePresence { class, foreground, input_age_ms, seen_at_ms, shown }] }`.

## For `rinse-mail`

Nothing new is required for the current phases. Wanted for calendars: the `TZID` of `DTEND` and a flag for `RRULE` in `InvitationFacts` (QUESTIONS 80). Open improvements, recorded in QUESTIONS 78 and 79: `header.b` in `AuthMethodResult`, and a host-side parse of the provider's topmost `Authentication-Results` for standalone devices without DNS.
