//! Text folding for bento's matchers.
//!
//! Matching runs on *folded* text: every character NFKC-normalized on its own, then lowercased
//! when that gives a single character. `№` and `º` are kept, so they stay reference marks. Each
//! folded character remembers the source character it came from, so a match can be reported at
//! its place in the original text and checked against it.
//!
//! Everything here is pure, deterministic and linear in the input size.

use unicode_normalization::UnicodeNormalization;

/// The source index of a separator pushed with [`Folded::push_separator`].
pub const SEPARATOR: u32 = u32::MAX;

/// Folded text with a map back to its source.
///
/// The four vectors have equal length: `fold[i]` is the matching form, `norm[i]` the NFKC form
/// before lowercasing (the form values are reported in), `source[i]` the index of the source
/// character it came from (or [`SEPARATOR`]), and `plain[i]` says whether that source character
/// is ASCII or a full-width form (`U+FF01`–`U+FF5E`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Folded {
    /// The matching form.
    pub fold: Vec<char>,
    /// The NFKC form, letter case kept.
    pub norm: Vec<char>,
    /// The index of the source character of each folded character.
    pub source: Vec<u32>,
    /// The source character was ASCII or full-width.
    pub plain: Vec<bool>,
    next_source: u32,
}

impl Folded {
    /// Empty folded text.
    pub fn new() -> Self {
        Self::default()
    }

    /// Folds `text` alone; source indices count its characters from 0.
    pub fn of(text: &str) -> Self {
        let mut folded = Self::new();
        folded.push_text(text);
        folded
    }

    /// Appends `text`. Its first character gets the source index following the last pushed
    /// text's last character (separators do not count).
    pub fn push_text(&mut self, text: &str) {
        for c in text.chars() {
            let source = self.next_source;
            self.next_source = self.next_source.saturating_add(1);
            let plain = c.is_ascii() || ('\u{FF01}'..='\u{FF5E}').contains(&c);
            normalize(c, |n, f| {
                self.norm.push(n);
                self.fold.push(f);
                self.source.push(source);
                self.plain.push(plain);
            });
        }
    }

    /// Appends one separator character that has no source (a line break between blocks).
    pub fn push_separator(&mut self, c: char) {
        self.norm.push(c);
        self.fold.push(c);
        self.source.push(SEPARATOR);
        self.plain.push(true);
    }

    /// Number of folded characters.
    pub fn len(&self) -> usize {
        self.fold.len()
    }

    /// No folded characters.
    pub fn is_empty(&self) -> bool {
        self.fold.is_empty()
    }

    /// Number of source characters pushed so far.
    pub fn source_len(&self) -> u32 {
        self.next_source
    }

    /// The source range `[start, end)` covered by the folded range `[a, b)`, or `None` when the
    /// range is empty, out of bounds or touches a separator.
    pub fn source_range(&self, a: usize, b: usize) -> Option<(u32, u32)> {
        let slice = self.source.get(a..b)?;
        if slice.is_empty() || slice.contains(&SEPARATOR) {
            return None;
        }
        let first = *slice.first()?;
        let last = *slice.last()?;
        Some((first, last.saturating_add(1)))
    }

    /// The NFKC form of the folded range `[a, b)`.
    pub fn norm_string(&self, a: usize, b: usize) -> String {
        self.norm
            .get(a..b)
            .map(|s| s.iter().collect())
            .unwrap_or_default()
    }

    /// The folded form of `[a, b)`.
    pub fn fold_string(&self, a: usize, b: usize) -> String {
        self.fold
            .get(a..b)
            .map(|s| s.iter().collect())
            .unwrap_or_default()
    }

    /// Every source character of `[a, b)` was ASCII or full-width, so no look-alike digits or
    /// letters from other scripts or from mathematical alphabets were folded into it.
    pub fn is_plain(&self, a: usize, b: usize) -> bool {
        self.plain.get(a..b).is_some_and(|s| s.iter().all(|&p| p))
    }
}

/// The folded characters of `text`, without the source map.
pub fn fold_chars(text: &str) -> Vec<char> {
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars() {
        normalize(c, |_, f| out.push(f));
    }
    out
}

/// The folded form of `text` as a string.
pub fn fold_str(text: &str) -> String {
    fold_chars(text).into_iter().collect()
}

fn normalize(c: char, mut out: impl FnMut(char, char)) {
    if c.is_ascii() || matches!(c, '№' | 'º') {
        out(c, c.to_ascii_lowercase());
        return;
    }
    for n in std::iter::once(c).nfkc() {
        let mut lower = n.to_lowercase();
        let folded = match (lower.next(), lower.next()) {
            (Some(single), None) => single,
            _ => n,
        };
        out(n, folded);
    }
}

/// A character of a script written without spaces between words: CJK ideographs, kana, Hangul
/// and Thai. Each such character is a token of its own, and phrases containing one match as
/// substrings.
pub fn is_cjk(c: char) -> bool {
    matches!(
        u32::from(c),
        0x0E00..=0x0E7F
            | 0x1100..=0x11FF
            | 0x3040..=0x30FF
            | 0x3130..=0x318F
            | 0x31F0..=0x31FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
            | 0xFF66..=0xFF9F
            | 0x20000..=0x2FA1F
    )
}

/// A letter or digit of a spaced script: a character that joins its neighbours into one word.
pub fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() && !is_cjk(c)
}

/// One token: a run of word characters, or a single CJK, kana, Hangul or Thai character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token {
    /// First folded index.
    pub start: usize,
    /// One past the last folded index.
    pub end: usize,
}

/// The tokens of `chars` in order.
pub fn tokens(chars: &[char]) -> Vec<Token> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (i, &c) in chars.iter().enumerate() {
        if is_word_char(c) {
            start.get_or_insert(i);
            continue;
        }
        if let Some(s) = start.take() {
            out.push(Token { start: s, end: i });
        }
        if is_cjk(c) {
            out.push(Token {
                start: i,
                end: i + 1,
            });
        }
    }
    if let Some(s) = start {
        out.push(Token {
            start: s,
            end: chars.len(),
        });
    }
    out
}

/// A character that renders as nothing and joins nothing a reader sees: a Unicode
/// `Default_Ignorable_Code_Point` (joiners, variation selectors, Hangul fillers, format
/// controls, tag characters), whether or not `bento_input::verify` lets it through.
/// Matchers that read text as a person sees it drop such characters instead of splitting a word
/// at them.
pub fn is_invisible(c: char) -> bool {
    matches!(
        u32::from(c),
        0x00AD
            | 0x034F
            | 0x061C
            | 0x115F..=0x1160
            | 0x17B4..=0x17B5
            | 0x180B..=0x180F
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x206F
            | 0x3164
            | 0xFE00..=0xFE0F
            | 0xFEFF
            | 0xFFA0
            | 0xFFF0..=0xFFF8
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0000..=0xE0FFF
    )
}

/// A combining mark (Unicode general category `M`): it attaches to the character before it and
/// never starts a word of its own.
pub fn is_mark(c: char) -> bool {
    unicode_normalization::char::is_combining_mark(c)
}

/// A shape skeleton of a value for explain output: ASCII digits become `d`, letters `A`, anything
/// else `x`. Carries no content beyond length and shape.
pub fn skeleton(value: &str) -> String {
    value
        .chars()
        .map(|c| {
            if c.is_ascii_digit() {
                'd'
            } else if c.is_alphabetic() {
                'A'
            } else {
                'x'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn folds_case_width_and_compatibility_forms() {
        assert_eq!(
            fold_str("Код ＶＥＲＩＦＹ １２３４ ﬁle"),
            "код verify 1234 file"
        );
        assert_eq!(fold_str("№ 5 Nº"), "№ 5 nº");
    }

    #[test]
    fn source_map_points_back() {
        let f = Folded::of("ａb ﬁ");
        assert_eq!(f.fold, vec!['a', 'b', ' ', 'f', 'i']);
        assert_eq!(f.source, vec![0, 1, 2, 3, 3]);
        assert_eq!(f.source_range(3, 5), Some((3, 4)));
        assert_eq!(f.norm_string(0, 2), "ab");
    }

    #[test]
    fn separators_have_no_source() {
        let mut f = Folded::new();
        f.push_text("ab");
        f.push_separator('\n');
        f.push_text("cd");
        assert_eq!(f.source, vec![0, 1, SEPARATOR, 2, 3]);
        assert_eq!(f.source_range(1, 4), None);
        assert_eq!(f.source_range(3, 5), Some((2, 4)));
        assert_eq!(f.source_len(), 4);
    }

    #[test]
    fn plain_rejects_lookalike_digits() {
        let math = Folded::of("𝟒𝟖𝟐𝟗𝟏𝟑");
        assert_eq!(math.fold_string(0, math.len()), "482913");
        assert!(!math.is_plain(0, math.len()));
        let wide = Folded::of("４８２９１３");
        assert!(wide.is_plain(0, wide.len()));
        let ascii = Folded::of("482913");
        assert!(ascii.is_plain(0, 6));
    }

    #[test]
    fn tokens_split_cjk_per_character() {
        let chars = fold_chars("验证码是123456 numaranız: x");
        let t: Vec<String> = tokens(&chars)
            .iter()
            .map(|t| chars[t.start..t.end].iter().collect())
            .collect();
        assert_eq!(t, vec!["验", "证", "码", "是", "123456", "numaranız", "x"]);
    }

    #[test]
    fn invisible_characters_and_marks() {
        for c in [
            '\u{200D}',
            '\u{200C}',
            '\u{034F}',
            '\u{206A}',
            '\u{115F}',
            '\u{3164}',
            '\u{FFA0}',
            '\u{FE0F}',
            '\u{180B}',
            '\u{E0100}',
        ] {
            assert!(is_invisible(c), "U+{:04X}", u32::from(c));
        }
        for c in ['a', ' ', '-', 'я', '验', '\u{0301}'] {
            assert!(!is_invisible(c), "U+{:04X}", u32::from(c));
        }
        assert!(is_mark('\u{0301}'));
        assert!(is_mark('\u{0335}'));
        assert!(!is_mark('a'));
        assert!(!is_mark('\u{200D}'));
    }

    #[test]
    fn skeleton_hides_content() {
        assert_eq!(skeleton("AB12-x"), "AAddxA");
    }

    proptest! {
        #[test]
        fn maps_stay_consistent(s in "\\PC{0,64}") {
            let f = Folded::of(&s);
            prop_assert_eq!(f.fold.len(), f.norm.len());
            prop_assert_eq!(f.fold.len(), f.source.len());
            prop_assert_eq!(f.fold.len(), f.plain.len());
            prop_assert!(f.source.windows(2).all(|w| w[0] <= w[1]));
            prop_assert_eq!(f.source_len() as usize, s.chars().count());
            prop_assert_eq!(f.fold.clone(), fold_chars(&s));
        }
    }
}
