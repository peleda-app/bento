# bento-insight-structured

Implementation of the `bento-insight` contract (id `structured`, version `2`). Maps the typed structured facts `rinse-mail` read inside its worker (schema.org reservations, orders, invoices, parcel deliveries, actions; Wallet passes) to items. Parses nothing.

- Items are `Certain` with provenance `Structured`: the structure is certain, the truth is not; trust weighs them later (a forged invoice gets no `finance` topic without alignment).
- Identifiers that do not fit the contract are left out (never cut); display text is cut to 512 characters; only `https`/`http` URLs; equal items collapse; at most 16.
- Actions map `View`, `Confirm`, `Save`, `Track`, `Rsvp` to `LinkAction`. Anyone can write action markup, so the display host and the warnings (punycode, mixed script) are derived from the target URL (`bento_insight::web_destination`), a target with an IP host or user info is dropped, and an action is `Certain` only when its target has no warning and lies in the single `From` address's registrable domain; otherwise it is `Likely` with score 900. Invitations are not mapped yet (DECISIONS).

```sh
mise exec -- cargo test -p bento-insight-structured
```
