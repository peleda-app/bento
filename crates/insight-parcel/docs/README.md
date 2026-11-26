# bento-insight-parcel

Implementation of the `bento-insight` contract (id `parcel`, version `1+<table digest>`). Tracking numbers in the body text (not quoted, not footer; forwarded ones are marked `forwarded`).

## Rules

- A number is accepted only when its carrier's check digit verifies (`check`): UPU S10, UPS, USPS, FedEx (12 and 15 digits), Russian Post, DHL Express. Groups separated by single spaces join (up to 8 groups, 22 characters).
- Context is required: a tracking keyword or carrier name within 64 characters before (score 850), a carrier host as the sender's or a link's registrable domain (900), or both (950). A negative word (order, invoice, phone, card, ...) closer than any keyword within 24 characters drops it; so does a leading `+`.
- `track_url` comes from fixed carrier templates (S10 by country suffix), never from the message. At most 16 items, 256 candidates.

`carrier_of`, `track_url` and the `check` functions are public for reuse.

```sh
mise exec -- cargo test -p bento-insight-parcel
```
