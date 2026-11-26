# bento-insight-view

Library. The input every part of `bento-insight` reads: a `MessageView` over a message that `rinse-mail` rendered and the host checked with `verify_rendered`, plus the host's `SpamSummary` of the spam verdict and the provider's `Arrival` data. No I/O, no global state.

## Public API and guarantees

- `MessageView::new(&Rendered, &SpamSummary, &Arrival)` never fails and never panics, whatever the input. It walks the body once in depth-first pre-order (the numbering of `LayoutFacts`: every `Block`, containers before their children; list items and table cells are not counted) and applies the caps of `caps`:
  - `MAX_TEXT_BYTES` (256 KiB) of segment text, cut on a character boundary;
  - `MAX_BLOCKS` (5,000) blocks walked;
  - `MAX_LINKS` (500) links of `Rendered::links`;
  - `MAX_INLINE_DEPTH` (32) nested inline runs;
  - `MAX_SUBJECT_CHARS` (1,000) subject characters.
  `truncation()` says which cap was hit.
- `segments()`: one `Segment` per non-empty paragraph, heading, preformatted block or image alt text, with its block index, `quoted` (inside a quote), `in_table`, `forwarded` (after the block of `forward_at`), `footer` (at or after `footer_at`), `emphasis` (heading, or every text run bold or code) and `LinkSpan`s pointing into `Rendered::links`.
- `links()`: `ViewLink { index, info, placement }`; placement is the default when the facts have none for that index.
- `sender()`: present only when the header has exactly one `From` field with exactly one mailbox (`headers.from.len() == 1`, `facts.header.from_fields == 1`, `facts.header.from_addresses == 1`). The display name grants nothing.
- `SpamSummary::new` reduces domains to registrable domains, sorted, unique, at most 8. `SpamSummary::not_checked()` for messages no filter saw.
- `Arrival::new` normalizes the person's own addresses. `fresh` and `received_at_ms` come from the provider and the node, never from the message. `reply_to_own` is computed by the host from its sent mail.
- `normalize_address`, `registrable_domain` (public suffix list compiled into the `psl` crate; `PSL_VERSION` belongs in every fingerprint that depends on it).
- `Skeleton::of(value)`: the only way to put the shape of message text into logs and `explain` output; it never holds a letter or digit of the input.

## Testing

`testing` feature: `MessageBuilder` builds invented messages (`example.com`, `example.org`) with consistent facts: block indices, link placements, field counts, signals, authentication fields, structured items.

```sh
mise exec -- cargo test -p bento-insight-view --all-features
```
