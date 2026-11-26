# bento-people

Library. Contact cards and correspondents grouped into people.

- `group(scope, cards, correspondents, overrides) -> People`: cards join by normalized email (`email:` keys) or E.164 phone (`tel:` keys) with union-find; an address without a card becomes a person after `MIN_MESSAGES` (2) messages or one the person sent, never when its local part is automated (`is_automated_local`); never merges by name. Input order does not matter.
- `PersonId`: UUIDv8 from BLAKE3 over the scope and the smallest key (`Person::anchor`), stable across rebuilds.
- `PeopleOverride::{Join { a, b }, Split { key }}`: the only stored state. A split key ignores card links; joins always apply.
- `People::lookup(address)`; `Person { id, anchor, keys, name (most common card name), cards, messages, from_me }`. VIP and per-person notification modes are host preferences keyed by the anchor.
- Caps: 50,000 cards, 32 keys per card, 200,000 correspondents, 10,000 overrides. `GROUPING_VERSION` belongs in `derive_fp`.
