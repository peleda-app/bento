//! Linear-time text matching over already validated strings: folding and fixed phrase lists.
//! No regular expressions, no backtracking, no patterns from input.

use std::collections::BTreeMap;

/// Text folded for matching: one entry per character of the source, so offsets agree.
/// Fullwidth ASCII forms become ASCII; letters are lowercased (first char of the lowercase
/// mapping, so the length never changes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folded {
    /// The source characters with fullwidth forms made ASCII, case kept.
    pub chars: Vec<char>,
    /// The same characters lowercased.
    pub lower: Vec<char>,
}

/// Fullwidth ASCII (U+FF01 to U+FF5E) to ASCII; any other character unchanged.
pub fn ascii_form(c: char) -> char {
    match c {
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        '\u{3000}' => ' ',
        _ => c,
    }
}

impl Folded {
    /// Folds `text`.
    pub fn new(text: &str) -> Self {
        let chars: Vec<char> = text.chars().map(ascii_form).collect();
        let lower = chars
            .iter()
            .map(|c| c.to_lowercase().next().unwrap_or(*c))
            .collect();
        Self { chars, lower }
    }

    /// The number of characters.
    pub fn len(&self) -> usize {
        self.chars.len()
    }

    /// Whether there are no characters.
    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }
}

/// Whether `c` belongs to a script written without spaces between words (CJK, kana, Hangul,
/// Thai), where phrases match as substrings.
pub fn is_unspaced(c: char) -> bool {
    matches!(c as u32,
        0x0E00..=0x0E7F | 0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric()
}

/// A fixed list of lowercase phrases, matched as whole words in spaced scripts and as
/// substrings in unspaced ones. Matching at one position costs at most the total length of the
/// phrases starting with that character.
#[derive(Debug, Clone, Default)]
pub struct PhraseSet {
    by_first: BTreeMap<char, Vec<Vec<char>>>,
}

impl PhraseSet {
    /// A set of `phrases`, folded like [`Folded::lower`].
    pub fn new(lists: &[&[&str]]) -> Self {
        let mut by_first: BTreeMap<char, Vec<Vec<char>>> = BTreeMap::new();
        for list in lists {
            for phrase in *list {
                let folded = Folded::new(phrase.trim()).lower;
                if let Some(first) = folded.first() {
                    by_first.entry(*first).or_default().push(folded);
                }
            }
        }
        for phrases in by_first.values_mut() {
            phrases.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
            phrases.dedup();
        }
        Self { by_first }
    }

    /// The length of the longest phrase that matches at `at` in `lower`.
    pub fn match_at(&self, lower: &[char], at: usize) -> Option<usize> {
        let first = lower.get(at)?;
        let candidates = self.by_first.get(first)?;
        for phrase in candidates {
            let end = at + phrase.len();
            if end > lower.len() || lower[at..end] != phrase[..] {
                continue;
            }
            let unspaced = phrase.iter().any(|c| is_unspaced(*c));
            if !unspaced {
                let before_ok = at == 0 || !is_word(lower[at - 1]) || !is_word(phrase[0]);
                let after_ok = end == lower.len()
                    || !is_word(lower[end])
                    || !phrase.last().copied().is_some_and(is_word);
                if !(before_ok && after_ok) {
                    continue;
                }
            }
            return Some(phrase.len());
        }
        None
    }

    /// The first match in `lower[start..end]`, as `(position, length)`.
    pub fn find(&self, lower: &[char], start: usize, end: usize) -> Option<(usize, usize)> {
        let end = end.min(lower.len());
        (start..end).find_map(|i| {
            self.match_at(lower, i)
                .filter(|len| i + len <= end)
                .map(|len| (i, len))
        })
    }

    /// The last match in `lower[start..end]`, as `(position, length)`.
    pub fn rfind(&self, lower: &[char], start: usize, end: usize) -> Option<(usize, usize)> {
        let end = end.min(lower.len());
        (start..end).rev().find_map(|i| {
            self.match_at(lower, i)
                .filter(|len| i + len <= end)
                .map(|len| (i, len))
        })
    }

    /// Whether any phrase matches in `lower[start..end]`.
    pub fn any(&self, lower: &[char], start: usize, end: usize) -> bool {
        self.find(lower, start, end).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_words_and_substrings() {
        let set = PhraseSet::new(&[&["code", "verification code", "验证码"]]);
        let f = Folded::new("Your Verification Code: 1");
        assert_eq!(set.find(&f.lower, 0, f.len()), Some((5, 17)));
        let f = Folded::new("barcode");
        assert_eq!(set.find(&f.lower, 0, f.len()), None);
        let f = Folded::new("您的验证码是");
        assert_eq!(set.find(&f.lower, 0, f.len()), Some((2, 3)));
        let f = Folded::new("ＣＯＤＥ １２３");
        assert_eq!(f.chars.iter().collect::<String>(), "CODE 123");
        assert!(set.any(&f.lower, 0, f.len()));
    }

    #[test]
    fn rfind_takes_the_last() {
        let set = PhraseSet::new(&[&["a"]]);
        let f = Folded::new("a b a");
        assert_eq!(set.rfind(&f.lower, 0, f.len()), Some((4, 1)));
    }
}
