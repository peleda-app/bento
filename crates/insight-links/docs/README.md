# bento-insight-links

Implementation of the `bento-insight` contract (id `links`, version `1+<table digest>`). Action links from the links `rinse-mail` listed, with their text, `aria-label`, button-likeness and placement. Never fetches, prefetches or unwraps a link.

## Rules

- Considered: `https`/`http` links not removed, at most 2 KiB, not in the footer, not below a forward marker, not to social hosts, not unsubscribe or preference links. Links with an IP host or user info are dropped; both are recomputed from the URL, not taken from the worker's warnings.
- A label (link text, else `aria-label`) must match an action table (verify, confirm, activate, reset password, sign in, magic link, view order, track, check in, wallet save; 12 languages); the earliest and then longest label wins. A path token alone never makes an action.
- Score: label 400 (aria 300), matching path token +150, button-like +150, first action link +50; `Likely` from 600, `Possible` from 400. Google Wallet save URLs are always `WalletSave`.
- One item per action (the best), at most 16. `host` and `warnings` (punycode, mixed script, text/href mismatch) come from `bento_insight::web_destination`: derived from the URL and link text, with the worker's warnings kept when set (it can add a warning, never clear one, nor rename the host), so the UI can warn.

```sh
mise exec -- cargo test -p bento-insight-links
```
