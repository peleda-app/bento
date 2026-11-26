# bento-model-remote

Implementation of `bento-summary`'s `TextModel` for any model endpoint the person connects: an OpenAI-compatible or Anthropic-compatible service, on their own server or at an external provider. Peleda ships no model of its own; this one universal scheme covers both cases. Used through `bento-summary-llm` (`LlmSummarizer::new(Arc::new(RemoteModel::new(config, transport)?), nonce, timeout_ms)`).

## Configuration (`RemoteConfig`, stored by the host)

| Field | Rules |
| --- | --- |
| `id` | 1 to 64 printable ASCII characters, no spaces |
| `protocol` | `OpenAiChat` (chat completions: OpenAI, most hosted providers, llama-server, Ollama, vLLM, LM Studio) or `AnthropicMessages` |
| `url` | the exact URL requests go to, nothing appended; `https://`, or `http://` only for `OwnServer`; ASCII only (IDN as punycode), no user info, no fragment, at most 2,048 bytes |
| `model` | the model name sent with every request, 1 to 256 characters, no control characters |
| `credential` | optional `CredentialRef` naming a secret in the host's vault; the secret never enters this crate |
| `context_tokens` | 512 to 2,000,000; `LlmSummarizer` cuts the data to fit |
| `languages` | at most 32 BCP 47 tags the person says the model handles |
| `reach` | `OwnServer` or `External { provider }`, as the person declared when adding the endpoint |
| `max_response_bytes` | 0 for 64 KiB, else 1 KiB to 1 MiB |

`RemoteModel::new` refuses a configuration that breaks a rule (`ConfigError` names the field, never its value).

## Guarantees

- Locality: `OwnServer`, or `External { provider, endpoint: url }`. Consent is checked by the summarizer (`check_request`) against that locality before any call, so an external endpoint is never contacted without a consent record for that account, provider and exact URL; inputs are redacted for the declared reach.
- Requests: one `POST` with a JSON body: OpenAI `messages` with a `system` role (the summarizer's instructions) and one `user` message (the spotlighted data), Anthropic `system` plus one `user` message and `anthropic-version: 2023-06-01`; `temperature` 0, `max_tokens` from the budget, no streaming, no tools. No header holds a secret: `HttpRequest.credential` names it and its scheme (`Bearer` for OpenAI-compatible, `x-api-key` for Anthropic-compatible).
- Responses: only status 2xx bodies within the cap are read, with serde into the few fields used (`choices[0].message.content`, `refusal`, `finish_reason`; `content[].text` of type `text`, `stop_reason`); unknown fields are ignored. `content_filter`, a refusal or `stop_reason: refusal` give `ModelError::Refused`; empty or malformed answers `Failed`; statuses map to `Unavailable` (401, 403, 404, 429, 5xx), `Timeout` (408, 504), `TooLarge` (413), else `Failed`. No error carries the response.
- The text returned is untrusted and goes through `verify_summary` in the summarizer.

## The host's `Transport`

The host implements `Transport::post(HttpRequest) -> HttpResponse`: send to exactly `url`, follow no redirect, only to endpoints the person configured, attach the secret in the given scheme, stop reading at `max_response_bytes`, give up after `timeout_ms`, never log bodies or secrets. In connected mode a device may route through the node; that is the host's choice.

## Tests

`cargo test -p bento-model-remote`: configuration rules, request shapes for both protocols, response mapping, status and transport errors, oversized and deeply nested responses, property tests over arbitrary responses and URLs; `tests/conformance.rs` runs the summary suite through `LlmSummarizer` against a fake endpoint that obeys every injected instruction (both protocols), and checks that an external endpoint without a covering consent is never called.
