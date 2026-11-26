# bento-notify

Library. The notification policy of `docs/NOTIFY.md` as a pure function.

## Public API and guarantees

- `decide(&NotifyInput, &RateState) -> Outcome { decision, rate }` and `decide_in_place(&NotifyInput, &mut RateState) -> Decision` (same result; for hosts keeping the state in memory). No clock, randomness or I/O; equal input gives equal output.
- `NotifyInput { message: &MessageNotice, settings, person: &PersonPrefs, presence, clock: LocalClock, target }`. `MessageNotice` holds stored values only (ids, folder, freshness, own, spam, kind, gated topics, trust level, item kinds, code confidence, sender person and domain, summary eligibility).
- Order: not fresh → none; excluded or Spam/Sent/Drafts/Archive/Trash folder → none; own → none (an own address without alignment is neither own nor silenced, reason `own_unverified`); spam tag/reject/greylist → none; account off → none; person never → none (any trust); rules (first match; a `TimeSensitive` rule never fires for an unaligned sender, reason `rule_unverified`); mode and kind (`Important`: lists and bulk silent; `All`: everything; `VipOnly`: only aligned VIPs); person always (aligned only); aligned VIP → alert, time-sensitive if opted in, breaks quiet hours; codes (`Likely`+) → alert, time-sensitive and quiet-hours breakthrough only aligned and opted in; suspicious score → at most silent; quiet hours → silent or digest; thread coalescing (alerts within 2 minutes in one thread update in place); burst mode (more than 50 fresh arrivals per minute: coalesced-only for 10 minutes, aligned VIPs and aligned codes exempt); token buckets (account 6, 1/30 s; sender 3, 1/5 min; VIP 6, 1/30 s per account; codes 3, 1/min per sender plus, for aligned codes, the account code bucket `account_code` 6, 1/30 s, and for unaligned codes the account bucket, so rotating forged senders cannot multiply code alerts) with sender keys split by alignment so a forger never drains a real sender's bucket; presence (another class in front, input within 120 s, presence at most 60 s old and not from the future → defer 90 s, 10 s for time-sensitive; desktops never defer).
- `ShowPolicy`: domain next to the name for unaligned senders, contact name only when aligned, no lock-screen subject for sensitive topics or codes, codes on the lock screen only aligned and opted in, summaries only when enabled for notifications and eligible.
- `confirm(decision, message, presence)`: drops a held push only when some device showed or read the message (`seen_elsewhere`); stale or missing presence never drops anything. `withdraw_targets(read_on, presence)`.
- `ReasonSet` (persisted bits, append-only) and `POLICY_VERSION` with every decision.
- `RateState`: bounded (256 accounts, 4,096 senders, 1,024 threads; least recently used quarter evicted), serializable as lists; deserializing an oversized stored state keeps only the most recently used entries up to the bounds; a state stored before the account code bucket existed loads with that bucket full; time going backwards never refills.

## Tests

Unit and property tests for every step (determinism, backfill never alerts, no escalation without alignment, rules and settings that lower attention never raise it), attack tests (forged VIP, forged bank with a time-sensitive rule, rotating-sender floods, code floods from one domain and from rotating forged or aligned senders, oversized stored state, forged sender draining a real bucket, lying and stale presence, dates in the past and future), and `tests/load.rs`: 50 accounts × 10,000 arrivals in one minute, every eleventh carrying a code (release builds).

```sh
mise exec -- cargo test -p bento-notify
mise exec -- cargo test --release -p bento-notify --test load -- --nocapture
```
