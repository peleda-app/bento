# bento-insight-unsubscribe

Implementation of the `bento-insight` contract (id `unsubscribe`, version `2`). Reads the `List-Unsubscribe` and `List-Unsubscribe-Post` facts that `rinse-mail` parsed and checked inside its worker; parses no header itself.

## Output

At most one `Unsubscribe` item, provenance `Header`, confidence `Certain`:

- `https`: the first `https` target; `mailto`: the first `mailto` target whose address has exactly one `@` and none of `<>()[],;:"\?&=%#/` (so rebuilding the `mailto:` URL cannot add header fields), subject and body as display text;
- `one_click`: the facts declare RFC 8058 one-click, the header has exactly one `List-Unsubscribe` and exactly one `List-Unsubscribe-Post` field, and an `https` target exists;
- `one_click_signed` and `signed_by`: additionally the single `From` address has a registrable domain, the spam filter itself verified a DKIM signature of that registrable domain on the raw message (`SpamSummary::dkim_pass_domains`; the `DKIM-Signature` facts come from the content worker unverified, so they can only take one-click away, never grant it), at least one `DKIM-Signature` has a `d=` within that registrable domain, every such signature has no `l=` and lists `list-unsubscribe` and `list-unsubscribe-post` in `h=` at least as often as the fields occur (oversigned, so no field can be added after signing), and every `DKIM-Signature` field of the header was readable (no cap hit). `signed_by` is that registrable domain. The facts do not say which signature verified, so a forged signature of a foreign domain grants nothing, and a forged one of the sender's own domain can only take one-click away;
- `list_id` when it is an identifier.

One-click is a proposal. The host runs the POST only after the person confirms, only when `kind.one_click_unlocked(trust.aligned_domain())` holds (`signed_by` equals the aligned domain), and checks the address it connects to.

## Limits

None beyond the facts' own caps (at most four targets). No configuration.

```sh
mise exec -- cargo test -p bento-insight-unsubscribe
```
