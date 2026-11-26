# bento-brands

Brand names and domains for bento, and the impersonation and lookalike checks of [SECURITY](../../../docs/SECURITY.md) K1 and K5. A `Brands` table maps each brand to the names it is written with (per language and script) and the domains it sends from and links to. The runner (`bento-run`) asks it two questions: does this message claim a brand its sender does not belong to (impersonation: every code and security link becomes `Suspicious`, `account.*` classes are capped at `Possible`, and every sensitive class when the sender itself poses as the brand), and is this link's host a lookalike of a brand domain (that link becomes `Suspicious`).

Library crate: no I/O, no clock, no randomness, no global mutable state, no unsafe code; builds for `wasm32-unknown-unknown`. The table arrives as text the host loaded and verified; this crate embeds no brands. Depends on `bento-input`, `bento-text`, `aho-corasick`, `blake3`, `serde`, `thiserror` and `toml`.

## Public API

| Item | Guarantees |
| --- | --- |
| `Brands::parse(&str) -> Result<Brands, BrandsError>` | A checked table in the `bento-brands/1` format (below). Refused, naming the rule only: more than `MAX_TABLE_BYTES` (8 MiB, `TooLarge`); a syntax error or unknown key (`syntax`); another format line (`format`); more than `MAX_BRANDS` (50,000) brands (`too_many_brands`); an id that is not `a-z 0-9 -` of 1 to 64 bytes (`id`) or repeats (`duplicate_id`); no names or more than 32 (`names`); a name over 128 bytes (`name_length`) or with fewer than `MIN_NAME_LETTERS` (4) letters (`short_name`), so short and generic names never flag honest mail; no domains or more than 64 (`domains`); a domain that is not a lowercase A-label domain (`domain`) or repeats within its brand (`duplicate_domain`). |
| `Brands::empty()`, `Default` | The table without brands. Flags nothing; its version is `none`. |
| `Brands::version()` | `none`, or `<ALGORITHM>+<12 hex of BLAKE3 over the table text>`. Changes with any edit to the table or the rules; the runner appends it to `Analyzer::version`. |
| `Brands::len()`, `is_empty()` | The number of brands. |
| `Brands::owned(host)` | `host` is one of a brand's domains or under one. |
| `Brands::lookalike(host)` | `host` imitates a brand domain without being one: no brand owns it, and one of its labels left of the last (at most `MAX_HOST_LABELS`, 16) has a brand label's skeleton, is one edit from a brand label, or holds a brand label as some but not all of its hyphen-separated words. Rules below. |
| `Brands::check(&MessageInput) -> Check` | The impersonation check of one message. Rules below. |
| `Check { impersonation, claimed, rules, truncated }` | `impersonation`: a claim of a brand the sender domain does not belong to, or a lookalike sender or reply-to domain; it is set exactly when `rules` is not empty. `claimed`: a claim channel names a brand of the table, whoever the sender is (the runner makes codes and links of an unverified sender that names a brand `Suspicious`, EXTRACTION "Security grades"). `rules`: `claim_display_name`, `claim_subject`, `claim_heading`, `claim_link_text`, `claim_structured`, `lookalike_sender`, `lookalike_reply_to`, each at most once, in that order. `truncated`: a cap left part of the claim channels unread (more than 32 headings, more than 64 link texts, or more than 16,384 characters in all), so a claim there was not seen; the runner then refuses `Verified` (`claim_cap`). Rule names only, never content. |
| `BrandsError` | `TooLarge`, `Rule(&'static str)`. `Display` names the rule, never table text. |
| Constants | `FORMAT`, `ALGORITHM` (2), `MAX_TABLE_BYTES`, `MAX_BRANDS`, `MAX_NAMES_PER_BRAND`, `MAX_DOMAINS_PER_BRAND`, `MAX_NAME_BYTES`, `MIN_NAME_LETTERS`, `MIN_SKELETON_LABEL` (4), `MIN_LOOKALIKE_LABEL` (5), `MAX_CLAIM_CHARS` (16,384), `MAX_CLAIM_HEADINGS` (32), `MAX_CLAIM_LINKS` (64), `MAX_HOST_LABELS` (16), `MAX_LABEL_WORDS` (8). |

Every query is pure, deterministic, linear in its input with the caps above, and never panics.

## The table format

```toml
format = "bento-brands/1"

[[brand]]
id = "northwind-bank"
names = ["Northwind Bank", "Нортвинд Банк"]
domains = ["northwind-bank.example"]
```

Domains are registrable domains or hosts under them. The label left of the last one is the brand label the lookalike rules compare: there is no public suffix list yet, so a brand on `brand.co.uk` compares `co` (too short to count). The real table (about 20,000 brands from Wikidata, the Name Suggestion Index and curated rows, DATA "Brands") is built and signed by `apps/bento-builder`, which does not exist yet; until then hosts pass `Brands::empty()` or a table of their own. The corpus evaluation uses the invented world's table from `bento_corpus::brands_table`.

## The impersonation check

1. **Sender domain**: the aligned domain when `Trust::Aligned`, else the `From` domain.
2. **Claims**: a brand is claimed when one of its names appears as whole words in a claim channel, read in this order and at most `MAX_CLAIM_CHARS` characters in all (`Check::truncated` when a cap left anything unread): the display name; the subject; headings (`BlockRole::Heading`, not in the footer, not below a forward marker; at most 32); link texts (not in the footer, not below a forward marker, not in a quoted block; at most 64); structured `merchant` (orders), `provider` (invoices and reservations), `carrier` (parcels) and `organization` (passes) names (not below a forward marker). Body paragraphs are not claims; the runner reads a code's own neighbourhood as one (`nearby_claim`, SECURITY K1).
3. **Matching**: text and names are folded (`bento_text::fold_chars`); invisible characters (`bento_text::is_invisible`: joiners, variation selectors, Hangul fillers, format controls) and combining marks are dropped, so they never split a name; Greek and Cyrillic capitals that look like another Latin letter than their lowercase form are read as that letter (`Η` as `h`, `Ν` as `n`, `Μ` as `m`, `Ζ` as `z`, `Υ` as `y`); other confusables are replaced by a prototype (Cyrillic, Greek and Armenian letters that look Latin, such as `о`, `һ`, `ԝ`, `ү`, `օ`, Latin small capitals such as `ɴ` and `ʀ`, `0` as `o`, `1`, `i`, `ı`, `і` as `l`); every run of other characters that are neither letters nor digits becomes one space and every CJK character is a word of its own; names are then found as whole words with one Aho-Corasick automaton. So `N0rthwind Bank`, `NORTHWIND-BANK`, `NORTΗWIND BANK` with a Greek `Η`, `North‍wind Bank` with a zero-width joiner, `ɴᴏʀᴛʜᴡɪɴᴅ ʙᴀɴᴋ` and `Nоrthwind` with a Cyrillic `о` all claim Northwind Bank, while `Northwind` alone does not. Algorithm 2 (second adversarial review, 2026-11-25) added the dropped characters, the capitals, the extra prototypes and `truncated`; before, each of those inputs hid a display-name, subject or nearby claim and let an impersonator's code be `Verified`.
4. **Impersonation** when a claimed name belongs to no brand the sender domain belongs to (the domain is one of the brand's domains, under one, or a parent domain of one; without a public suffix list any parent counts), or the sender domain is missing; a name two brands share is owned by either. Also when the sender domain, the `From` domain or the reply-to domain is a `lookalike`.

## The lookalike rules

For each label of the host left of the last one (`a.b.example` reads `a` and `b`):

- **Skeleton**: hyphens dropped, `0` read as `o`, `1` and `i` as `l`, then `rn` as `m` and `vv` as `w`, left to right. A label whose skeleton (at least 4 characters) equals a brand label's is a lookalike: `northwlnd-bank`, `northwindbank`, `prosevvare`, `re1ecloud`, and the brand label under another suffix (`northwind-bank.test` for `northwind-bank.example`, `northwind-bank.example.attacker.test`).
- **One edit**: a deletion, insertion, substitution or swap away from a brand label of at least 5 characters (symmetric deletion index): `nothwind-bank`.
- **Combined words**: the brand label as some but not all of the label's hyphen-separated words (at most 8): `northwind-bank-secure`, `secure-northwind-bank`, `litware-login`.

A host any brand owns is never a lookalike, so two brands of the table never flag each other.

## Limits

Table 8 MiB, 50,000 brands, 32 names and 64 domains per brand, names of 128 bytes; claims read at most 16,384 characters, 32 headings and 64 link texts per message, and `Check::truncated` reports a message with more; 16 labels and 8 words per label per host. The confusable prototypes are a hand-picked subset, not the full UTS #39 table: a look-alike letter outside it (Cherokee capitals, for instance) still hides a claim.

## Languages

Names are written per language and script in the table; matching is script-agnostic after folding and confusable mapping. CJK names match as runs of single characters.

## Tests

`mise exec -- cargo test -p bento-brands -j 4`

- Unit tests in `src/`: claim folding (case, confusables, punctuation, apostrophes, Russian case, CJK, invisible characters and marks inside a name, capitals read by their own shape), the claim budget and its cut flag, name letter counts, label skeletons, deletions, label boundaries, suffixes, the brand label.
- `tests/brands.rs`: the table parses with a stable version; the empty table flags nothing; every refusal rule, with errors that carry no content; the brand itself and hosts under it are never flagged; unclaimed mail is not impersonation; claims below a forward marker or in a footer link do not count; honest unrelated domains are not lookalikes; a shared name is owned by either brand; the claim cap; and the attacks `vuln_display_name_impersonation`, `vuln_display_name_impersonation_in_russian`, `vuln_confusable_display_name`, `vuln_subject_impersonation`, `vuln_heading_link_text_and_structured_impersonation`, `vuln_lookalike_sender_domains`, `vuln_lookalike_reply_to`.
- `tests/review.rs` (second adversarial review): `vuln_invisible_character_inside_a_brand_name` (zero-width joiner and non-joiner, grapheme joiner, deprecated format controls, Hangul fillers, variation selectors, a combining mark, in the display name and the subject), `vuln_confusable_capitals_and_letters_in_a_brand_name` (Greek `Η` and `Ν` in capitals, Cyrillic `һ`, Latin small capitals), `vuln_claims_past_the_caps_are_reported` (33 headings, 65 link texts, a heading past the character budget), and honest text that stays unclaimed.
- `tests/props.rs` (proptest): parsing, `lookalike` and `check` never panic and are deterministic on arbitrary text; a brand's own domains and hosts under them are never lookalikes; `impersonation` is set exactly when a rule fired; the empty table never fires.

The runner's use of the check (grades and gates) is tested in `bento-run`; its effect over the corpus (`verified_unsafe` 0 on K1 and K5) in `apps/bento-eval`.

## Provenance

Written for bento (SECURITY K1 and K5, DATA "Brands"). The confusable prototypes are a small hand-picked subset in the spirit of Unicode UTS #39 skeletons; Holtmail's `links` crate used the `unicode-security` skeleton for IDN display, which is not ported (bento compares A-labels and folded names). No code is ported.
