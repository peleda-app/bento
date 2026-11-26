# bento-insight-code

Implementation of the `bento-insight` contract (id `code`, version `1+<table digest>`). One-time codes from the subject and the main body text; quoted, forwarded and footer text never count.

## Rules

- Gate: a code keyword (12 languages) in the subject or the first 4,096 characters of the main text, or an origin-bound line; otherwise nothing.
- WICG origin-bound lines (`@example.com #123456`) give `Certain` items with `origin_bound` and suppress heuristics.
- Candidates: 4 to 8 digits, uppercase alphanumeric runs of 6 to 10 with at least two digits, digit groups `123 456` / `123-456` (2 or 3 groups of 3 or 4); fullwidth forms count as ASCII. At most 64 candidates per message.
- Score: base 300, keyword within 80 characters before or 40 after (or at the end of the previous segment) +300, keyword in the subject +150, emphasis +150, alone on its line +100, within the first 1,024 characters +50, alphanumeric −100, year-like −150, repeated value +25 each up to +75. `Likely` from 600 when it leads the runner-up by 150, else `Possible` from 450; at most 3 items.
- Hard negatives: attached to a word, a never-word (`code128`, `utf8`, ...), inside a URL or address, money symbols or codes next to it, decimals, dates and times, phone-like runs (a `+` or 9 or more digits), a promo keyword within 40 characters before, a reference word (order, invoice, `#`, ...) within 24 characters before with no code keyword between, a year next to a month name, a year in prose (not bold, not alone).

Linear-time matching only (`bento_insight_view::text::PhraseSet`). Tables are compiled in; their digest is part of the version. Ported in substance from Holtmail's `insight-code`.

```sh
mise exec -- cargo test -p bento-insight-code
```
