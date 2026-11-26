# bento-extract-unsubscribe

The unsubscribe extractor of bento (id `unsubscribe`, EXTRACTION "Unsubscribe"). It reports the unsubscribe options of a message: the RFC 2369 `List-Unsubscribe` targets the content pipeline accepted, whether RFC 8058 one-click may be offered, and an unsubscribe link of the footer, as a fallback when the header gives nothing and as a companion when it does. It reads `ListInfo`, the sender's trust and the links of `Prepared`; it never parses a header and never sends anything. The one-click POST is a host action after the person confirms.

## Public API

```rust
pub const ID: &str = "unsubscribe";
pub const ALGORITHM: u32 = 1;
pub const MAX_TOKENS: usize = 64;
pub const MAX_TOKEN_BYTES: usize = 48;

#[derive(Debug, Clone)]
pub struct UnsubscribeExtractor;                      // impl bento_extract::Extractor
impl UnsubscribeExtractor {
    pub fn new(lexicon: &Lexicon) -> Result<Self, ExtractError>;
    pub fn embedded() -> Result<Self, ExtractError>;  // with Lexicon::embedded()
}
```

- `new` checks the embedded URL token table (parsed once, `OnceLock`) and fails only if it broke a rule, with `ExtractError::Data(rule)`. `embedded` also fails with `ExtractError::Unavailable` when the embedded lexicon does not compile.
- `version()` is `<ALGORITHM>+tokens.<12 hex of BLAKE3 over data/tokens.toml>+lexicon.<Lexicon::version()>`; run the extractor on `Prepared` inputs built with the lexicon given to `new`.

### Guarantees

On top of the `Extractor` contract (deterministic, no I/O, never panics, never sets `grade`, output passes `verify_entities`, nothing on personal mail):

- **At most one entity**, an `EntityValue::Unsubscribe { targets, one_click, footer_link }`.
- **Header targets** (`input.list.unsubscribe`, at most `MAX_UNSUBSCRIBE_TARGETS` read): the input's own targets, `https` ones first and then `mailto` ones, each group in header order, exact duplicates dropped. A target the input check would refuse (an `Https` target without the `https://` scheme or with a non-printable byte, a `Mailto` address without exactly one `@` or with `,`, `;`, `?`, `&`, `%`, `<`, `>` or `"`) is dropped too, so `targets` never holds a non-https URL. `UnsubscribeTarget::Mailto` has no body field, so a header target never carries a body.
- **Header entity**: location `ListHeader`, provenance `Header`, confidence `Certain` with score 1000 when `auth.trust` is `Aligned`, else `Likely` with score 800.
- **`one_click`** is true only when all hold: `list.one_click` (`List-Unsubscribe-Post: List-Unsubscribe=One-Click`), `list.one_click_covered` (both fields covered by an aligned DKIM signature without `l=` and no prepended field, decided by `rinse-mail`), `auth.trust` is `Aligned`, and at least one `https` target is kept (RFC 8058 needs an https URI).
- **Footer link** (`footer_link`): the index of a link that is `in_footer`, not `below_forward`, has an `href`, and whose visible text or `aria-label` holds a `link_unsubscribe` lexicon phrase or whose `href` holds a token of `data/tokens.toml` (ASCII case ignored). It is refused when its target is not an `https` URL with a host or a `mailto` URL with exactly one address and no field other than `subject` (never `body`, `cc`, `bcc`, never a percent-encoded field name), when the link carries any content warning (`punycode`, `mixed_script`, `text_href_mismatch`, `ip_host`, `userinfo`), and when only its URL matched while its label names another link action (`link_track`, `link_view_order`, ...). Among the rest the best rank wins (label and URL token, then label only, then URL token only) and, within a rank, the last link in document order.
- **Footer-only entity**: without header targets, a footer link alone gives `targets` empty, `one_click` false, location `Link { link }`, provenance `Link`, confidence `Likely`, score 650 (label and token), 600 (label) or 450 (token only). With header targets the footer link is reported in `footer_link` of the header entity.
- **Nothing** from links outside the footer, from body text, from links below a forward marker, or from a forwarded footer.
- **Evidence** names, from this fixed set: `list_unsubscribe`, `one_click`, `one_click_uncovered`, `one_click_no_https`, `unaligned`, `footer_link`, `footer_label`, `footer_url_token`.
- **`explain`** lists each header target by position (`target:https`, `target:mailto`, `target:duplicate`, `target:refused`), `sender:aligned` or `sender:unaligned`, `one_click:offered`, `one_click:not_declared` or each reason it is withheld (`one_click:uncovered`, `one_click:unaligned`, `one_click:no_https`), each footer link that names unsubscribing (`footer:label` with the lexicon phrase, `footer:url_token` with the table token, then `footer:candidate` with its score or why it was refused: `footer:below_forward`, `footer:no_href`, `footer:other_action_label`, `footer:not_https`, `footer:no_host`, `footer:mailto_fields`, `footer:link_warning`), and the outcome (`outcome:header`, `outcome:footer`, `outcome:none`). Locations are `ListHeader` or `Link { link }`. No target, address, host or text of the message appears in it.

## Data files

`data/tokens.toml` (CC0 1.0): URL substrings that mark a footer link as an unsubscribe or subscription-preference link when its label says nothing. Format tag `bento-unsubscribe-tokens/1`; one table `[url]` with `tokens`, at most `MAX_TOKENS`, each 2 to `MAX_TOKEN_BYTES` bytes of lowercase ASCII letters, digits, `-`, `_`, `.` or `%` (link targets are ASCII, so a non-ASCII word is written percent-encoded), no duplicates, no unknown keys. Matched with one Aho-Corasick pass per link target, leftmost-longest, ASCII case ignored. Its BLAKE3 hash is part of `version()`.

Labels come from the lexicon concept `link_unsubscribe` (`crates/lexicon/data/links.toml`).

## Limits

- At most `MAX_UNSUBSCRIBE_TARGETS` (4) header targets and `MAX_LINKS` (500) links are read; each footer link's text and `aria-label` (at most 800 characters each) are scanned once with the lexicon; work is linear in the input size.
- Header targets are taken as the content pipeline accepted them. Which `List-Unsubscribe` field was read when a message has several, and whether the targets themselves are covered by a signature, is the pipeline's decision; a prepended field reaches bento as `one_click_covered = false`.
- A footer link found only by a URL token is a weak signal (`Likely`, score 450); ESP click trackers that hide the target give no token.
- Footers are taken from `rinse-mail`'s footer marker (`in_footer`); an unsubscribe link above the marker is not used.

## Languages

Footer labels in every language of `link_unsubscribe`: en, ru (full), de, fr, es, pt, it, nl, pl, tr, zh, ja, ko. URL tokens are language-neutral with a few German, French, Spanish and Portuguese words.

## Tests

- `src/tests.rs`: the token table rules and matching, the version string, the `mailto` field rule, header target order and defensive refusals, the full one-click truth table (declared × covered × trust × https), every footer refusal with its explain rule, footer ranking and the last-of-equal rule, `aria-label` labels, the header entity carrying the footer link, explain without content (canary in targets, hrefs, hosts and labels), every link cap at once, personal mail, and proptest that the `mailto` check, the token matcher and the table parser never panic.
- `tests/conformance.rs`: the contract's conformance suite (with its personal mail and hostile corpus) over the cases of the spec: aligned and covered one-click; covered but unaligned, relayed or unknown trust; one-click without coverage; coverage without the declaration; `mailto` only; https before mailto; footer fallback in en, ru and de; footer link with a token only in the URL; "Shop now" in the footer with and without header targets; personal mail; forwarded footer; an unsubscribe link outside the footer; footer `http` and `mailto` with a body; header and footer together; and the Holtmail `insight-links` fixtures `link-newsletter-shop-now` and `link-unsubscribe-not-action` as inputs. A second test asserts every target is an `https` URL and every footer link `https` or a `mailto` without a body.
- `tests/fixtures.rs`: the Holtmail `insight-unsubscribe` fixtures of INSIGHTS §15 rebuilt as the `MessageInput` the pipeline would hand over: `unsub-one-click-covered` (one-click), `unsub-one-click-h-missing-post`, `unsub-one-click-other-selector` and `unsub-prepended-second-field` (not covered: no one-click), `unsub-one-click-unaligned` (unverified sender: no one-click, `Likely`, also when coverage is wrongly reported), `unsub-not-oversigned` (covered: one-click), `unsub-bad-item-stops` (the `mailto` before the unbracketed item only) and `unsub-file-scheme` (the `file:` target never passes `verify`; the `mailto` remains; with nothing else, no entity). It checks the exact entity, confidence, provenance, location and evidence, the explain output, the vulnerability regressions `vuln_prepended_list_unsubscribe_withdraws_one_click` and `vuln_unaligned_signer_never_gets_one_click_even_if_reported_covered`, and runs the conformance suite over them.
- `tests/properties.rs`: proptest over generated inputs (labels, hrefs of every scheme, targets, trust states, footer and forward flags, warnings, canaries): no panic, determinism, at most one entity, `verify_entities` passes for verified input, targets are the input's with https first, one-click only with every condition, footer links only in the footer, above any forward marker, warning-free and never a `mailto` with a body, and no canary or host in explain.

```sh
mise exec -- cargo test -p bento-extract-unsubscribe -j 4
```

## Provenance

Ported from Holtmail `crates/insight-unsubscribe` (the one-click rules of INSIGHTS §7.2 and its §15 fixtures) and the `[skip]` URL tokens of Holtmail `crates/insight-links/data/link-actions.toml`, the maintainer's own earlier project under MIT OR Apache-2.0. Holtmail's RFC 2369 header reader is not ported: bento receives parsed `ListInfo`. New here: the footer link fallback and companion, the `mailto` field rule, the warning and other-action refusals, and confidence by sender alignment.
