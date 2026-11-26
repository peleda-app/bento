# Notification policy

`notify::decide` turns one arrival and the person's settings into a decision. It is pure: settings, people, presence, rate state and local time are inputs, and the new rate state is an output. The host delivers (APNs, FCM, UnifiedPush, local notifications), withdraws and records.

## Input

```rust
pub struct NotifyInput<'a> {
    pub message: MessageNotice<'a>,     // ids, kind, topics, trust, spam action, item kinds, arrival, sender person
    pub settings: &'a NotifySettings,   // per person and per account
    pub people: &'a PersonPrefs,        // VIP and per-person mode for the sender's person, if any
    pub presence: &'a PresenceSnapshot, // the person's other devices
    pub rate: &'a RateState,            // token buckets, last coalesced notices
    pub clock: LocalClock,              // now (Unix ms), local weekday and minute of day, computed by the host
    pub target: Target,                 // which device class this decision is for: Phone, Tablet, Desktop, Watch
}
```

`MessageNotice` holds only stored values from stages A and B, never text. Display text for the notification is chosen later by the host from what `Decision.show` allows.

## Settings

| Setting | Default |
| --- | --- |
| per account mode: `All`, `Important`, `VipOnly`, `Off` | `Important` |
| kinds that alert in `Important` | `Personal`, `Notification`; `List` and `Bulk` silent |
| topics that alert | all non-sensitive topics follow the kind; sensitive topics alert but show no subject on the lock screen |
| VIP people | none |
| per person: `Always`, `Default`, `Never` | `Default` |
| quiet hours: weekly schedule, local time | off |
| quiet hours exceptions | aligned VIP; codes when the person asked for codes to break through |
| codes on the lock screen | hidden ("Code from …"); shown only when the device is unlocked or the person opts in |
| presence suppression | on: 90 s defer while another device is active |
| digest | off (phase 9) |
| rules | none |

Rules are a closed condition language, not scripts: `sender is person P`, `sender domain is D`, `kind is K`, `topic is T`, `has item kind I`, `account is A`, `trust is at least S`, combined with `all` / `any`, and an outcome `Alert(urgency)`, `Silent`, `Never`. Rules are evaluated in order, first match wins, at most 200 rules, each condition list at most 16. A rule can lower attention freely; a rule can raise attention above `Active` only for messages with `Aligned` trust (a rule "sender domain is bank.example → TimeSensitive" does not fire for a forged sender).

## Order of evaluation

First match wins. Each step adds its reason bit.

1. **Not fresh** (`arrival.fresh == false`: backfill, resync, moved between folders, imported) → `None`. Backfill never notifies.
2. **Not in an alerting folder** (Spam, Sent, Archive, Trash, or a folder the person excluded) → `None`.
3. **Own message** (sent by the person, from any of their addresses with aligned trust, or found in Sent) → `None`.
4. **Spam**: Pellet action `Tag` or `Reject` → `None`; `Greylist` never reaches here. Score bucket "suspicious" → at most `Silent`.
5. **Account off** → `None`.
6. **Person `Never`** for the sender's person → `None`. It applies at any trust level: it only lowers attention, so a forged address can at worst silence the forger's own message.
7. **Rules**, first match.
8. **Mode and kind**: `VipOnly` lets through only VIP; `Important` lets through the kinds above; `All` everything not caught earlier. List and bulk become `Silent` (badge only).
9. **VIP** (person flagged VIP and trust `Aligned`) → `Alert(Active)`, `TimeSensitive` if the person enabled it for VIPs. VIP with trust below `Aligned` is treated as an ordinary sender and gets reason `vip_unverified`, which the app may show.
10. **Codes**: a `Code` item with confidence `Certain` or `Likely` → `Alert(Active)`; `TimeSensitive` only with aligned trust and the person's opt-in.
11. **Quiet hours** at `clock`: anything not excepted becomes `Silent` and joins the morning roll-up if digests are on.
12. **Presence** (below) sets `defer_ms`.
13. **Rate and coalescing** (below) may turn the alert into a coalesced one or `Silent`.

`Decision.show` follows from trust and topic: unverified senders show the address domain next to the display name; sensitive topics and codes show no detail on the lock screen; a summary is allowed only if the summary settings, consent and the message's eligibility (PRIVACY) all allow it.

## Presence: not pushing the phone while the desktop is in use

Inputs from `rowboat` (Baton signals between the person's nodes):

```rust
pub struct PresenceSnapshot {
    pub devices: Vec<DevicePresence>,  // at most 16
}
pub struct DevicePresence {
    pub class: Target,
    pub foreground: bool,              // Peleda window visible or app in front
    pub input_age_ms: Option<u32>,     // time since the last user input the OS reports
    pub seen_at_ms: i64,               // when this presence was last refreshed
    pub shown: ShownProbe,             // messages this device has shown or read since
}
```

Rule: if another device of a different class is `foreground` with `input_age_ms ≤ 120,000` and its presence is fresher than 60 s, the decision for a phone gets `defer_ms = 90,000` (setting). The host holds the push for that window and asks `notify::confirm` at the end with the updated presence: if the message was read or shown on the active device, the push is dropped (reason `seen_elsewhere`); otherwise it is delivered. Stale or missing presence never suppresses anything: the failure mode is an extra notification, never a lost one.

When a message is read on any device, the host sends a withdrawal to the others (silent push to remove a delivered notification); `notify` provides `withdraw_targets(message, presence)` so the choice is tested here.

Time-sensitive alerts (aligned VIP with opt-in, codes with opt-in) are deferred at most 10 s.

## Floods and coalescing

- Per account: a token bucket of 6 alerts, refilling 1 per 30 s. Per sender (person or registrable domain): 3 alerts, 1 per 5 minutes.
- Once a bucket is empty, alerts in that scope become one coalesced notice per scope (`CoalesceKey`) that the host updates in place ("12 new messages from example.com") instead of new banners.
- Bursts above 50 fresh arrivals per minute in one account (a provider dumping a folder, a mail bomb) switch that account to coalesced-only for 10 minutes; reason `burst`.
- Aligned VIPs draw from their own per-account bucket (6, 1 per 30 s) and ignore burst mode, so a flood from others never starves them; a forged VIP gets no VIP treatment at all.
- Codes alert at any trust level, so they are not trust-gated and a flood of code-like messages from rotating forged senders is possible. Every code alert draws from a per-sender code bucket (3, 1 per minute) and also from an account-wide bucket: aligned codes from a per-account code bucket (6, 1 per 30 s) and ignore burst mode; unaligned codes from the account's ordinary bucket and are coalesced in burst mode like ordinary alerts. A forged code flood therefore costs the account its ordinary banners for a while but never more banners than ordinary mail could produce, and never touches aligned codes.

## Platforms

`Urgency` maps to APNs `interruption-level` (`passive`, `active`, `time-sensitive`) and to Android notification channels of matching importance; desktop maps it to the OS's notification priority. Focus modes and Do Not Disturb are applied by the OS on top. `TimeSensitive` on iOS needs the Time Sensitive Notifications entitlement. Filtering an alert push on the phone after it arrived needs Apple's notification filtering entitlement; without it the decision must be made on the node before sending, which is why `notify` runs there in connected mode (QUESTIONS).

## Tests

- Unit and property tests per step: monotonicity (a rule or setting that lowers attention never raises it), determinism, no alert for `fresh == false` for any input.
- Attack tests (each a fixture message plus settings): a forged VIP `From` (display name and address of a VIP, no alignment) gets no escalation; a forged bank domain does not fire a TimeSensitive rule; a message dated in the future or the past changes nothing; 10,000 messages from rotating senders and domains produce at most the coalesced notices the buckets allow; a code flood from one domain stays within its bucket; an unaligned code flood from rotating senders stays within the account bucket and is coalesced in burst mode; an aligned code flood from rotating domains stays within the account code bucket; a mail from the person's own address without alignment is not treated as own (and not silenced as own either).
- Presence tests: stale presence never suppresses; read-elsewhere within the window drops; a device that lies about being active can only delay by the defer window.
- Load: 50 accounts, 10,000 arrivals each in one minute (some carrying codes), decisions and rate state under the targets in ARCHITECTURE.
