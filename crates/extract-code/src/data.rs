use std::collections::BTreeMap;
use std::sync::OnceLock;

use bento_text::{fold_str, is_word_char};
use serde::Deserialize;

pub(crate) const SOURCE: &str = include_str!("../data/code.toml");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    weights: Weights,
    units: UnitsFile,
    time: TimeFile,
    percent: WordsFile,
    quantity: QuantityFile,
    masks: MasksFile,
    confusable: ConfusableFile,
    promo: PromoFile,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PromoFile {
    context: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UnitsFile {
    second: Vec<String>,
    minute: Vec<String>,
    hour: Vec<String>,
    day: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimeFile {
    suffixes: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WordsFile {
    words: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct QuantityFile {
    units: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MasksFile {
    chars: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfusableFile {
    letters: Vec<String>,
    neighbours: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Weights {
    pub base: i32,
    pub keyword: i32,
    pub keyword_window: usize,
    pub subject: i32,
    pub subject_keyword: i32,
    pub emphasis: i32,
    pub alone_on_line: i32,
    pub early: i32,
    pub early_chars: usize,
    pub alphanumeric: i32,
    pub year_like: i32,
    pub extra_occurrence: i32,
    pub extra_cap: i32,
    pub margin: i32,
    pub likely: i32,
    pub gate_chars: usize,
    pub promo_window: usize,
    pub context_tokens: usize,
    pub phone_tokens: usize,
    pub list_values: usize,
    pub max_occurrences: usize,
    pub purpose_window: usize,
    pub expiry_window: usize,
    pub expiry_tokens: usize,
    pub expiry_max_secs: u32,
    pub machine_uncovered: u16,
}

/// A list of folded words, longest first, matched at a position with a word boundary after
/// words of spaced scripts.
#[derive(Debug, Clone, Default)]
pub(crate) struct Words {
    words: Vec<(Vec<char>, u32)>,
}

impl Words {
    fn new(entries: impl IntoIterator<Item = (Vec<char>, u32)>) -> Self {
        let mut words: Vec<(Vec<char>, u32)> = entries.into_iter().collect();
        words.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.0.cmp(&b.0)));
        words.dedup_by(|a, b| a.0 == b.0);
        Self { words }
    }

    /// The end and value of the longest word starting at `at`.
    pub(crate) fn at(&self, chars: &[char], at: usize) -> Option<(usize, u32)> {
        self.words.iter().find_map(|(word, value)| {
            let end = at.checked_add(word.len())?;
            if chars.get(at..end)? != word.as_slice() {
                return None;
            }
            let spaced_end = word.last().is_some_and(|&c| is_word_char(c));
            if spaced_end && chars.get(end).is_some_and(|&c| is_word_char(c)) {
                return None;
            }
            Some((end, *value))
        })
    }

    /// The start and value of the longest word ending at `end`.
    pub(crate) fn ending(&self, chars: &[char], end: usize) -> Option<(usize, u32)> {
        self.words.iter().find_map(|(word, value)| {
            let start = end.checked_sub(word.len())?;
            if chars.get(start..end)? != word.as_slice() {
                return None;
            }
            let spaced_start = word.first().is_some_and(|&c| is_word_char(c));
            if spaced_start && start > 0 && chars.get(start - 1).is_some_and(|&c| is_word_char(c)) {
                return None;
            }
            Some((start, *value))
        })
    }

    /// The length of the longest word, 0 for an empty list.
    pub(crate) fn longest(&self) -> usize {
        self.words.first().map_or(0, |(w, _)| w.len())
    }

    /// A word of the list equals `chars` exactly.
    pub(crate) fn equals(&self, chars: &[char]) -> bool {
        self.words.iter().any(|(word, _)| word.as_slice() == chars)
    }
}

pub(crate) struct Data {
    pub weights: Weights,
    pub units: Words,
    pub time_suffixes: Words,
    pub percent_words: Words,
    pub quantity_units: Words,
    pub masks: Vec<char>,
    pub confusable_letters: Vec<char>,
    pub lookalike_neighbours: Vec<char>,
    pub promo_context: Words,
    pub hash: String,
}

static DATA: OnceLock<Result<Data, &'static str>> = OnceLock::new();

/// The embedded table, parsed once.
pub(crate) fn embedded() -> Result<&'static Data, &'static str> {
    DATA.get_or_init(|| Data::parse(SOURCE))
        .as_ref()
        .map_err(|e| *e)
}

fn folded_words(words: &[String], rule: &'static str) -> Result<Vec<Vec<char>>, &'static str> {
    let mut out = Vec::with_capacity(words.len());
    for word in words {
        if word.is_empty() || word.trim() != word || fold_str(word) != *word {
            return Err(rule);
        }
        out.push(word.chars().collect());
    }
    Ok(out)
}

fn single_chars(words: &[String], rule: &'static str) -> Result<Vec<char>, &'static str> {
    let mut out = Vec::with_capacity(words.len());
    for word in folded_words(words, rule)? {
        match word.as_slice() {
            [c] => out.push(*c),
            _ => return Err(rule),
        }
    }
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

impl Data {
    pub(crate) fn parse(source: &str) -> Result<Self, &'static str> {
        let file: File = toml::from_str(source).map_err(|_| "code_table_syntax")?;
        let w = &file.weights;
        let sane = w.keyword_window > 0
            && w.margin > 0
            && (1..1000).contains(&w.likely)
            && w.gate_chars > 0
            && w.max_occurrences > 0
            && w.list_values >= 2
            && w.context_tokens > 0
            && w.phone_tokens > 0
            && w.expiry_tokens > 0
            && w.expiry_max_secs > 0
            && (1..1000).contains(&w.machine_uncovered)
            && (0..=w.subject.max(0)).contains(&w.subject_keyword);
        if !sane {
            return Err("code_table_weights");
        }

        let mut units: BTreeMap<Vec<char>, u32> = BTreeMap::new();
        for (list, secs) in [
            (&file.units.second, 1u32),
            (&file.units.minute, 60),
            (&file.units.hour, 3_600),
            (&file.units.day, 86_400),
        ] {
            for word in folded_words(list, "code_table_units")? {
                if units.insert(word, secs).is_some_and(|old| old != secs) {
                    return Err("code_table_units");
                }
            }
        }
        if units.is_empty() {
            return Err("code_table_units");
        }
        let plain = |words: Vec<Vec<char>>| Words::new(words.into_iter().map(|w| (w, 0)));

        let hash = blake3::hash(source.as_bytes()).to_hex();
        Ok(Self {
            weights: file.weights,
            units: Words::new(units),
            time_suffixes: plain(folded_words(&file.time.suffixes, "code_table_time")?),
            percent_words: plain(folded_words(&file.percent.words, "code_table_percent")?),
            quantity_units: plain(folded_words(&file.quantity.units, "code_table_quantity")?),
            masks: single_chars(&file.masks.chars, "code_table_masks")?,
            confusable_letters: single_chars(&file.confusable.letters, "code_table_confusable")?,
            lookalike_neighbours: single_chars(
                &file.confusable.neighbours,
                "code_table_confusable",
            )?,
            promo_context: plain(folded_words(&file.promo.context, "code_table_promo")?),
            hash: hash.as_str().get(..12).unwrap_or_default().to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_table_parses() {
        let data = embedded().unwrap();
        assert_eq!(data.hash.len(), 12);
        assert!(data.hash.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(data.weights.margin, 150);
        assert_eq!(data.weights.likely, 600);
        assert_eq!(data.weights.subject_keyword, 50);
    }

    #[test]
    fn units_match_longest_with_boundaries() {
        let data = embedded().unwrap();
        let text: Vec<char> = "10 minutes, 5分钟内, 2 minutesx".chars().collect();
        assert_eq!(data.units.at(&text, 3), Some((10, 60)));
        assert_eq!(data.units.at(&text, 13), Some((15, 60)));
        assert_eq!(data.units.at(&text, 20), None);
        assert_eq!(data.units.ending(&text, 15), Some((13, 60)));
    }

    #[test]
    fn unfolded_or_conflicting_words_are_refused() {
        let upper = SOURCE.replace("\"pcs\"", "\"PCS\"");
        assert_eq!(Data::parse(&upper).err(), Some("code_table_quantity"));
        let conflict = SOURCE.replace("second = [\n  \"second\"", "second = [\n  \"minute\"");
        assert_eq!(Data::parse(&conflict).err(), Some("code_table_units"));
        let weights = SOURCE.replace("margin = 150", "margin = 0");
        assert_eq!(Data::parse(&weights).err(), Some("code_table_weights"));
        for keyword in ["subject_keyword = -50", "subject_keyword = 200"] {
            let broken = SOURCE.replace("subject_keyword = 50", keyword);
            assert_ne!(broken, SOURCE);
            assert_eq!(Data::parse(&broken).err(), Some("code_table_weights"));
        }
        assert_eq!(Data::parse("not toml [").err(), Some("code_table_syntax"));
        let promo = SOURCE.replace("\"checkout\"", "\"Checkout\"");
        assert_eq!(Data::parse(&promo).err(), Some("code_table_promo"));
    }

    #[test]
    fn version_follows_the_table() {
        let a = Data::parse(SOURCE).unwrap();
        let b = Data::parse(&SOURCE.replace("base = 300", "base = 301")).unwrap();
        assert_ne!(a.hash, b.hash);
    }
}
