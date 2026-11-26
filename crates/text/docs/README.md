# bento-text

Text folding, offset maps, tokens and shape skeletons for bento's matchers. Every matcher in bento (the lexicon, the code, reference, amount and date scanners) runs on *folded* text, and every value it reports is mapped back to the original text through the map kept here. The crate has no data and one dependency (`unicode-normalization`).

## Folding

Each character is folded on its own:

1. ASCII characters, `№` and `º` are only lowercased. `№` and `º` are kept on purpose: NFKC would turn them into `No` and `o`, and they are reference marks.
2. Every other character is NFKC-normalized (full-width `４` becomes `4`, `ﬁ` becomes `fi`, mathematical `𝟒` becomes `4`), and each resulting character is lowercased when lowercasing gives exactly one character; otherwise it is kept as it is.

One source character can give several folded characters (`ﬁ` → `f`, `i`); every folded character remembers its source index. Because each character is folded alone, folding is linear, streaming and never reorders text.

## Public API

| Item | Guarantees |
| --- | --- |
| `Folded` | Folded text with a map back to its source. Its four vectors always have equal length: `fold[i]` is the matching form, `norm[i]` the NFKC form before lowercasing (the form values are reported in), `source[i]` the index of the source character it came from (or `SEPARATOR`), `plain[i]` whether that source character was ASCII or a full-width form (`U+FF01`–`U+FF5E`). Source indices never decrease. |
| `Folded::new()`, `Folded::of(text)` | Empty folded text; folded `text` alone with source indices counting its characters from 0. |
| `Folded::push_text(text)` | Appends `text`; its first character gets the source index after the last pushed character (separators do not count). |
| `Folded::push_separator(c)` | Appends one character with source `SEPARATOR` (`u32::MAX`), for the line break `Prepared` puts between blocks. |
| `len`, `is_empty`, `source_len` | Folded length; number of source characters pushed. |
| `source_range(a, b)` | The source range `[start, end)` covered by folded `[a, b)`, or `None` when the range is empty, out of bounds or touches a separator. |
| `norm_string(a, b)`, `fold_string(a, b)` | The NFKC or folded form of `[a, b)`; empty when out of bounds. |
| `is_plain(a, b)` | Every source character of `[a, b)` was ASCII or full-width, so no look-alike digit or letter from another script or a mathematical alphabet was folded into it. `false` for an out-of-bounds range. The code extractor uses it to refuse `𝟒𝟖𝟐𝟗𝟏𝟑` while accepting `４８２９１３`. |
| `fold_chars(text)`, `fold_str(text)` | The folded characters of `text` without the map; equal to `Folded::of(text).fold` (property test). |
| `is_cjk(c)` | A character of a script written without spaces: CJK ideographs (with extensions and compatibility ideographs), kana (with half-width katakana), Hangul (jamo, compatibility jamo, syllables) and Thai. |
| `is_word_char(c)` | A letter or digit that is not `is_cjk`: a character that joins its neighbours into one word. |
| `is_invisible(c)` | A Unicode `Default_Ignorable_Code_Point` (zero-width joiners, variation selectors, Hangul fillers, format controls, tag characters), whether or not `bento_input::verify` lets it through. It renders as nothing, so matchers that read text as a person sees it (brand claims, the host a link text reads as) drop it instead of splitting a word at it. |
| `is_mark(c)` | A combining mark (general category `M`): it attaches to the character before it and never starts a word. |
| `tokens(chars) -> Vec<Token>` | Tokens in order: runs of word characters, and every `is_cjk` character as a token of its own. Punctuation, spaces and other symbols separate tokens and are not tokens. |
| `skeleton(value)` | A shape for explain output: ASCII digits become `d`, letters `A`, anything else `x`. Carries only length and shape. |
| `SEPARATOR` | The source index of a separator. |

Everything is pure, deterministic and linear in the input size, does no I/O and never panics on any input.

## Limits and known gaps

- Folding is per character, so a sequence that only composes under normalization (a base letter followed by a combining mark) stays decomposed. Message text is checked to be NFC by `bento_input::verify`, and the lexicon puts phrases in NFC, so precomposed text and phrases agree. Half-width katakana with a separate voiced mark (`ｶﾞ`) folds to `カ` plus a combining mark and does not equal `ガ`.
- Lowercasing that yields more than one character is skipped: Turkish dotted capital `İ` stays `İ` and does not match `i`; Turkish text written in capitals with `İ` misses lowercase phrases.
- No language-specific folding: `ё` is not folded to `е`, `ß` not to `ss`, typographic apostrophes not to `'`. The lexicon compiler adds those spelling variants to its phrases instead.
- Only full-width forms count as `plain` besides ASCII: a range folded from mathematical alphanumerics or any other compatibility form is not plain. Digits of other scripts (Arabic-Indic, Devanagari) are not changed by NFKC, so they never fold to ASCII digits in the first place.

## Tests

Unit tests in `src/lib.rs` (`mise exec -- cargo test -p bento-text -j 4`): case, width and compatibility folding with `№` and `º` kept; invisible characters and combining marks; the source map pointing back through multi-character folds; separators without a source; `is_plain` refusing mathematical digits and accepting full-width ones; CJK characters as single tokens next to digits and Turkish letters; skeletons without content. A property test checks on arbitrary text that the four vectors stay equal in length, source indices never decrease, `source_len` counts the input characters and `fold_chars` equals `Folded::of(...).fold`.

## Provenance

`fold_chars`, `fold_str` and `is_cjk` follow Holtmail `crates/insight-code/src/doc.rs` (the maintainer's earlier project, MIT OR Apache-2.0); the source map, `plain` flags, separators, tokens and skeletons are new.
