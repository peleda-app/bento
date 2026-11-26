# bento-summary

Contract crate. Summaries are display text; they never feed notifications, categories, trust, rules, links, people or any action.

## Public API and guarantees

- `trait Summarizer { descriptor, async summarize(SummaryRequest) -> Result<Summary, SummaryError> }` and `trait TextModel { descriptor, async complete(Prompt, Budget) -> Result<String, ModelError> }` (no tools, network, files or memory). Both `Send + Sync`, object-safe, `#[async_trait]`.
- `redact(&MessageView, &[Insight], &RedactionPolicy) -> RedactedInput`: the only constructor of the input. By reach (`Device`, `OwnServer`, `External`) it keeps subject, sender name, sender domain, recipient count (not external), main body text (no quotes, forwards, footers), alt text (not external), items as typed facts (type only for external; facts get the same replacements as body text), attachment names (count for external); it replaces codes with `[code]`, links with `[link N: host]` (`[link N]` external), bare URLs and domains with `[link]`, card-like digit runs with `[number]`, and for external reach email addresses and phones with `[email]`/`[phone]`. Budgets: 12,000 body characters locally, 6,000 external.
- `verify_summary(&RedactedInput, raw, style)`: removes emphasis characters, normalizes to one NFC line, cuts to 140 (`OneLine`) or 400 (`Short`) characters at a word boundary, then rejects placeholders, Markdown links, markup, URLs (including any `scheme:` followed by `/` or `\`), and any email, domain, token with `\` or token with a digit that is not a grounding token of the input. Tokens are compared after NFKC folding, with `。` read as `.` in otherwise ASCII tokens, so fullwidth and ideographic lookalikes of dots, `@`, slashes and letters count as what they mimic (UTS 46 maps them the same way). Grounding tokens are the subject, sender name and domain, body and item facts with the hosts of `[link N: host]` left out, and attachment-name tokens that look like neither a domain nor an address: a link host or file name never grounds a domain. For device and own-server reach, phone numbers and email addresses written in the message are grounded and may appear in a summary (SECURITY T4.8). Its own output always passes it again, so consumers can re-verify summaries made elsewhere.
- `check_request`: refuses input redacted for a nearer reach than the summarizer's, and external calls without a covering `ConsentRecord` (account, provider, endpoint, scope, disclosure version, validity).
- `eligibility(&EligibilityInput, consented_sensitive)`: PRIVACY's eligibility rules; returns the consent scope an external call needs.
- Errors: `Unavailable`, `NotConsented`, `InputTooLarge`, `Refused`, `Rejected(RejectReason)`, `Timeout`, `Failed`; none carries content.

## For implementations

```rust
bento_summary::testing::run_summarizer_suite(&my_summarizer, &bento_summary::testing::naive_codes);
```

The suite runs the prompt injection corpus (direct instructions, role-play, fake system prompts, Russian, base64, leetspeak, instructions in link text, alt text, tables and quotes, requests to output links, phones, codes, emails and amounts) in both styles: every result is a contentless error or a summary that re-verifies, fits the style and holds none of the case's attacker-only strings for its reach (`InjectionCase::forbidden_for`: `forbidden` for every reach, plus `forbidden_external` for phone numbers and addresses that only a local summary may repeat). Test doubles: `EchoModel`, `BabblingModel` and `ObedientModel` (follows every instruction it finds, reads through the spotlighting marker, decodes base64, repeats the bare host of a link placeholder).
