# Privacy

What leaves where, who sees what, and what the person agrees to.

## Principles

- Insight itself sends nothing anywhere. Every byte that leaves a device or the node does so through a host port (`Transport`) and a decision recorded by the host.
- Most of insight (extractors, categories, people, notify) needs no model and no network at all, and is on by default.
- Summaries are **off by default** on every account. The person turns them on per account and picks where they are made.
- External providers need **explicit consent per account and per provider**, separate from turning summaries on, drawn by the core as a native dialog (not by the webview), recorded and revocable at any time.
- Less is sent the farther it goes: the person's device sees the most, an external provider the least.

## Localities

| Locality | Examples | Who could see the input |
| --- | --- | --- |
| `Device` | Apple Foundation Models (on-device only), Android ML Kit GenAI (Gemini Nano), Windows AI APIs | the device's OS and the model process; nothing leaves the device |
| `OwnServer` | `model-remote` to an endpoint the person declared as their own (Ollama, llama-server, vLLM or another OpenAI- or Anthropic-compatible service on their machine, network or server) | the person's own infrastructure; the hosting provider of their server in the same way it can already see their mail |
| `External` | a commercial API (`model-remote` with a provider profile) | the provider, under its own retention and training terms |

Apple's Private Cloud Compute is not used: `summary-apple` uses the on-device model only and reports `Device` (maintainer, 2026-11-25).

## What each summarizer sees

`redact` builds the only input a summarizer receives. Fields by locality:

| Field | Device | OwnServer | External |
| --- | --- | --- | --- |
| subject | yes | yes | yes |
| sender display name | yes | yes | yes |
| sender address | domain only | domain only | domain only |
| recipients | count only | count only | no |
| body text from the document (paragraphs, headings, list and table text) | yes, up to the model budget | yes, up to the budget | yes, up to a smaller budget (default 2,000 tokens) |
| quoted earlier messages (`Quote` blocks, text below a forward marker) | no | no | no |
| footer (below the footer marker) | no | no | no |
| one-time codes | `[code]` | `[code]` | `[code]` |
| links | `[link N: host]` | `[link N: host]` | `[link N]` (no host) |
| email addresses and phone numbers in the body | kept | kept | `[email]`, `[phone]` |
| extracted items (order number, parcel carrier, reservation dates) | as short typed facts | as short typed facts | type only ("an order", "a flight on 12 May") |
| attachments | names and types | names and types | count only |
| images, alt text | alt text only | alt text only | no |
| raw bytes, HTML, headers beyond the above, other messages, contacts, account identifiers | never | never | never |

## Which messages are eligible

A summary is requested only when all hold:

- summaries are on for the account and the chosen summarizer is available;
- Pellet's action is `Accept` and the score bucket is not suspicious;
- the sender's trust is `Aligned` or `Relayed`, unless the person opted into summaries for unverified senders;
- the message has no sensitive topic (`finance`, `health`, `government`) for `External`, unless the person gave a separate consent for sensitive topics with that provider; `health` is never sent to `External`;
- the message has no `Code` item and no sign-in, reset or verify action for `External` (the redaction would hide the code anyway, but the message's purpose is sensitive);
- the message is not in Spam, Sent or Drafts.

## Consent

```rust
pub struct ConsentRecord {
    pub account: AccountRef,
    pub provider: ProviderId,          // a fixed id from the model-remote profile
    pub endpoint: EndpointRef,         // the exact endpoint the person agreed to
    pub scope: ConsentScope,           // ordinary topics; plus sensitive topics (separate tick); plus unverified senders
    pub disclosure_version: u32,       // the text the person saw
    pub granted_at: i64,
    pub granted_on: DeviceRef,
    pub expires_at: Option<i64>,
}
```

- `model-remote` refuses an `External` call without a record matching provider, endpoint, account and scope (`NotConsented`); the check is in the implementation and in the conformance suite.
- The disclosure text names the provider, what is sent (the table above), that the provider's own terms apply to retention and training, and how to revoke. A change to the text or the redaction policy bumps `disclosure_version` and asks again.
- Consent is granted on a device by the person through the core's native dialog, recorded by the host, replicated to the node as account state. A record created on one device for one account never applies to another account.
- Revoking stops new requests at once and offers to delete stored summaries made by that provider (summaries are stored with their descriptor).
- In connected mode, if external summaries are enabled, they are made by the node (which has the mail) or by the device (which has the message) — the record says which device or node may make the call; the default is the node, so that phones do not send mail to a provider from a mobile network.

## Notifications and the lock screen

- Push payloads are sealed to the device (`push` format); APNs, FCM and UnifiedPush see sizes and timing, not content.
- Codes and messages with sensitive topics show no detail on a locked screen unless the person opts in.
- A summary in a notification is optional, separate from summaries in the reader, and off by default.

## Logs, telemetry, explain

- No content in logs, metrics, traces, errors or panic output: ids, rule names, versions, counts, timings.
- `explain` (for the person's own "why was I notified" and for debugging) prints rule names and reasons, positions and shape skeletons (`DDD-DDD`), never values, hosts, URLs, addresses or text.
- No telemetry about content is sent to Peleda. Aggregate quality metrics for summarizers (rejection rates) stay on the device or node unless the person shares them.

## Retention

Insight stores nothing. Hosts store items, categories and summaries with the message and delete them with it. Summaries are deletable per provider and per account.
