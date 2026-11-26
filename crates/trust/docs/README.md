# bento-trust

Library. How far the sender of a message is verified, from the spam filter's verdict and from `Authentication-Results` fields written by a server the account trusts. Pure, deterministic, no I/O.

## Public API and guarantees

- `TrustState { Aligned { domain }, Relayed { provider }, Unverified, Unknown }` and its `TrustLevel` order for "trust is at least": `Unverified < Unknown < Relayed < Aligned` (a failed check ranks below no check).
- `TrustPolicy::new(ids, top_fields)`: the account's trusted authserv-ids (lowercase, at most 16) and how many `Authentication-Results` fields from the top of the header are read (at least 1, default use 1: only the field the provider's own server added).
- `TrustEvidence::of(&MessageView)`: what stage A stores (single From address, whether there were several, the spam summary, the authentication grammar), so stage B can recompute trust when lists change.
- `assess(&TrustEvidence, &TrustPolicy, Option<&AliasHint>)`, decided in order:
  1. alias hint: `Relayed` when the relay signed, else `Unverified`;
  2. no single `From` mailbox (several fields, several mailboxes, or none): `Unverified` when anything was checked or there were several, else `Unknown`;
  3. `Aligned { domain }` (the From's registrable domain) when the spam filter's DMARC passed for that registrable domain, or the spam filter's DMARC did not fail, the filter itself verified a DKIM signature of that registrable domain (`dkim_pass_domains`) and a trusted `Authentication-Results` records `dkim=pass` for a domain with the same registrable domain the message carries at least one `DKIM-Signature` with exactly that `d=`, every signature with that `d=` lists `from` in `h=` and has no `l=`, and every `DKIM-Signature` field of the header was readable (`signatures.len() == field_counts.dkim_signature`, no cap hit). `AuthMethodResult` carries no `header.b`, so the pass cannot be tied to one signature: a second, forged signature without `l=` must not stand in for the one that passed;
  4. `Unverified` when any check ran (DMARC evaluated, a DKIM pass, a trusted field);
  5. `Unknown`.
- `is_own(evidence, trust, is_own_address)`: own only with alignment. A message from the person's address that does not align is neither own nor silenced as own.

Display names never count. Forged `Authentication-Results` from untrusted servers, or trusted ids below the top fields, are ignored. `AuthFacts` come from the content worker, and the host checks only their grammar: a compromised worker can invent a trusted field and a matching signature. They therefore only narrow what the spam filter verified on the raw bytes and never grant `Aligned` alone; without the spam filter, `Authentication-Results` give at most `Unverified`. A lookalike domain aligns only with itself.

## Tests

Attack tests for a lying content worker (forged trusted `Authentication-Results` and signature over a Pellet DMARC failure, without a filter DKIM pass, without the filter), forged `Authentication-Results`, trusted ids below the top, `l=` (alone and next to a forged second signature without `l=`), unreadable signatures, mismatched signing domains, multiple `From` fields and mailboxes, display-name spoofing and lookalike domains, plus a property test that nothing without a single `From` ever aligns.

```sh
mise exec -- cargo test -p bento-trust
```
