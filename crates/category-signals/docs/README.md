# bento-category-signals

Implementation of `bento-category` (id `signals`, version `1`), ported from Holtmail's rules. Always votes.

- Kind from headers, first match: own or auto-replied → personal; `List-Id` and `List-Post` → list; `List-Unsubscribe` with precedence bulk, feedback id, ESP fields or a `List-Id` without `List-Post` → bulk; `Auto-Submitted`, a no-reply sender, or ESP fields without unsubscribe → notification; else personal.
- `Notification` from content (source `Content`) when the message is not own, not a forward, and has structured data, or has items other than unsubscribe while the headers say bulk or notification.
- Topics from items: travel (flight, lodging, train, bus, rental car), events, purchases (orders, parcels), finance (invoices; gated later).
