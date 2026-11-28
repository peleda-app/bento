# bento-contacts

Library of the insight layer. Contact candidates from mail: a proposal that several addresses belong to one person (`anna@example.com` and `a.petrova@example.org`), each with the reasons that support it, and a role and organization suggested by personal mail's signature block. A candidate is a suggestion: when the person accepts it, the host stores `Candidate::joins` as `bento-people` overrides (`PeopleOverride::Join`); when they dismiss it, the host stores `Candidate::key` with `version()`. Nothing is merged here.

Dependencies: `bento-people` (keys, overrides, automated local parts), `bento-insight-view` (address normalization, the registrable domain from the PSL), `bento-input`, `bento-brands`, `bento-extract` (`Confidence`), `bento-text` (folding), `blake3` (candidate keys), `serde`.

## Public API (stable contract)

| Item | Guarantees |
| --- | --- |
| `Observation { address, names, aligned, unaligned, from_me, on_card }` | What the host aggregated for one address over the person's mail: display names with counts (at most 8 read), messages from it that were `Aligned` with its own registrable domain, messages with any other trust state, messages the person sent to it, whether it is on one of the person's cards. |
| `tier(&Observation) -> Tier` | `Untrusted` when any message from it was not aligned, or none was and the person never vouched for it; `Own` with a card or a message the person sent (and no unaligned message); `Aligned` otherwise with at least one aligned message. **Only `Own` and `Aligned` addresses ever join.** |
| `reply_link(&MessageInput, reply_to) -> Option<ReplyLink>` | The `From` → `Reply-To` link of one message, only when the input passes `verify`, the sender is aligned with its own registrable domain, the verdict is not `Suspicious`, no bulk, list, mail-service, no-reply, unsubscribe or automatic signal is set, `reply_to` is another valid address whose registrable domain equals `Sender::reply_to_domain`, and neither address is automated or a shared mailbox. |
| `read_signature(&MessageInput, &Brands) -> Option<SignatureHint>` | A role and an organization, nothing more, from the signature block of aligned personal mail (same gate as `reply_link`). Lines with digits, `@`, `/`, `:`, `+` or `www.` are never read, so no phone number, address or link comes out; an organization naming a brand the sender's domain does not belong to is dropped. Each value is one line of at most `MAX_HINT_CHARS` (100) characters. |
| `candidates(observations, replies, signatures, known, &Brands) -> Vec<Candidate>` | Deterministic whatever the input order; never panics; inputs beyond the caps are ignored. |
| `Candidate { addresses, names, links, confidence, role, organization, joins, key }` | 2 to `MAX_CANDIDATE_ADDRESSES` (8) normalized addresses, sorted; display names most frequent first; the links of a spanning tree with their reasons; the lowest link confidence, never `Certain`; the most frequent role and organization of the addresses' signature hints (display only, never evidence); one `Join` per link on `email:` keys; `key`: 16 hex of BLAKE3 over the sorted addresses. |
| `Link { a, b, reasons, confidence }` | `reasons` in `Reason` order: `same_name` (a display name of at least two words, compared in any order, case and script: `Анна Петрова` = `Petrova Anna`), `local_parts_match_name` (each local part is written from that name: `anna`, `a.petrova`, `apetrova`), `same_domain`, `reply_to`. `Likely` for a reply-to link with a shared name, or a shared name with matching local parts under one registrable domain; `Possible` for a shared name or a reply-to link alone. |
| `is_shared_local(local)` | `info`, `support`, `sales`, `team`, `hello`, `office`, `admin`, `contact`, `help`, `billing`, ... (ignoring case and a `+tag`): shared mailboxes never join. |
| `version(&Brands)` | `<ALGORITHM>+<brands version>`; store it with dismissals so a rule change may offer them again. |
| `Tier`, `Reason`, `ReplyLink`, `SignedHint`, `SignatureHint`, `NameCount`, `Confidence` | As above; `Reason::name()` gives the snake-case name. |
| `ALGORITHM`, `MAX_OBSERVATIONS` (100,000), `MAX_NAMES` (8), `MAX_REPLY_LINKS` (100,000), `MAX_SIGNATURES` (100,000), `MAX_NAME_GROUP` (4), `MAX_CANDIDATE_ADDRESSES` (8), `MAX_CANDIDATES` (10,000), `MAX_HINT_CHARS`, `MAX_SIGNATURE_LINES` (8), `MAX_SCAN_LINES` (80) | Caps. |

## Rules

1. **Never across a trust boundary.** An address takes part only when it normalizes, has a registrable domain, is neither automated (`noreply`, `bounce`, ...) nor shared, and its tier is `Own` or `Aligned`. One unaligned message from an address puts it outside for good (until the host's counts change).
2. **A name alone is weak, a single word is nothing.** Names with digits, `@` or more than four words are not names. A name shared by more than `MAX_NAME_GROUP` taking-part addresses is too common to join on.
3. **Lookalike domains never join**: two different registrable domains with the same confusable skeleton (`rn`→`m`, `1`/`i`→`l`, `0`→`o`, `vv`→`w`, hyphens and dots dropped), one edit or one transposition apart, one skeleton containing the other, or either a lookalike of a brand of the brands table.
4. **Signatures never join.** A signature hint rides along on a candidate the other rules made.
5. **Bounded clusters.** Links join candidates by union-find in address order; a candidate stops at 8 addresses. Pairs the host already joined (`known`, as `email:` key pairs) are not offered again.

## What the host does

1. For every new message from an aligned sender, call `read_signature` and, when a `Reply-To` header is present, `reply_link`; store the results with the message.
2. Keep per-address counts (`Observation`): aligned and unaligned messages from the trust state bento's insight layer computed, `from_me` from sent mail, `on_card` from the address books.
3. Periodically (or after an import) call `candidates` with the current `People` grouping's joined pairs as `known`, show new candidates (skipping dismissed `key`s), and on acceptance store `joins` through `bento-people`'s overrides.

## Tests

`mise exec -- cargo test -p bento-contacts -j 4`

- Unit tests: tiers, cross-script candidates, likely same-domain candidates, order independence, shared names, lookalike domains, name keys and transliteration, local-part matching.
- `tests/attacks.rs`: `vuln_display_name_from_an_unverified_sender_never_merges`, `vuln_one_unaligned_message_puts_an_address_outside`, `vuln_lookalike_domains_never_merge`, `vuln_brand_lookalike_never_merges`, `vuln_common_names_do_not_join`, `vuln_single_word_names_do_not_join`, `vuln_shared_and_automated_mailboxes_never_join`, `vuln_prompt_style_names_do_not_join`, `vuln_reply_to_links_need_an_aligned_personal_message`, `vuln_reply_to_into_an_untrusted_address_never_merges`, `vuln_chains_are_capped`, `vuln_signatures_never_join_addresses`, `vuln_already_joined_pairs_are_not_offered_again`, `vuln_oversized_inputs_are_bounded`.
- `tests/signature.rs`: separate and one-line roles and organizations, Russian, nothing without a sign-off or a role, `vuln_contact_details_are_never_read`, `vuln_untrusted_or_bulk_mail_gives_no_hint`, `vuln_quoted_and_forwarded_signatures_are_not_the_sender_s`, `vuln_foreign_brand_as_organization_is_dropped`, `vuln_prompt_style_signature_stays_display_text`, and a property test that no hint carries `@` or digits.
- Corpus: signature labels and the `signature_untrusted` zero-tolerance metric in `bento-eval gate`.
- Fuzz: `contacts` (signature reader, reply links and candidates over arbitrary text).

There is no conformance suite: this library implements no contract.
