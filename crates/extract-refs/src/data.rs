use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

use bento_extract::ExtractError;
use bento_lexicon::Lang;
use serde::Deserialize;

pub(crate) const SOURCE: &str = include_str!("../data/refs.toml");
const FORMAT: &str = "bento-refs/1";

/// Most values of one kind one message may give.
pub(crate) const MAX_PER_KIND: usize = 4;
/// Most tokens after a prefix the value may sit at.
pub(crate) const MAX_WINDOW_TOKENS: usize = 8;
/// Most characters of a value.
pub(crate) const MAX_VALUE_CHARS: usize = 64;
const MAX_STOP_WORDS: usize = 512;
const MAX_SCORE: i32 = 999;
const MAX_PENALTY: i32 = 500;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: String,
    weights: Weights,
    limits: Limits,
    #[serde(default)]
    stop: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Weights {
    pub same_block: i32,
    pub subject: i32,
    pub next_block: i32,
    pub draft_language: i32,
    pub letters_only: i32,
    pub likely: i32,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Limits {
    pub window_tokens: usize,
    pub min_chars: usize,
    pub max_chars: usize,
    pub max_per_kind: usize,
}

/// A parsed and checked table.
#[derive(Debug)]
pub(crate) struct Data {
    pub weights: Weights,
    pub limits: Limits,
    stop: BTreeSet<String>,
    pub hash: String,
}

/// The value has the airline record locator shape: 6 characters of `A-Z` and `2-9`, at least
/// one of them a letter.
pub(crate) fn pnr_shape(value: &str) -> bool {
    value.len() == 6
        && value
            .bytes()
            .all(|b| b.is_ascii_uppercase() || (b'2'..=b'9').contains(&b))
        && value.bytes().any(|b| b.is_ascii_uppercase())
}

impl Data {
    /// Parses and checks a table. The error names the broken rule, never table text.
    pub(crate) fn parse(source: &str) -> Result<Self, ExtractError> {
        let file: File = toml::from_str(source).map_err(|_| ExtractError::Data("refs_syntax"))?;
        if file.format != FORMAT {
            return Err(ExtractError::Data("refs_format"));
        }
        let w = file.weights;
        let scores_ok = [w.same_block, w.subject, w.next_block, w.likely]
            .iter()
            .all(|s| (1..=MAX_SCORE).contains(s));
        let penalties_ok = [w.draft_language, w.letters_only]
            .iter()
            .all(|p| (-MAX_PENALTY..=0).contains(p));
        if !scores_ok || !penalties_ok {
            return Err(ExtractError::Data("weights_range"));
        }
        let l = file.limits;
        if !(1..=MAX_WINDOW_TOKENS).contains(&l.window_tokens) {
            return Err(ExtractError::Data("window_tokens"));
        }
        if l.min_chars == 0 || l.min_chars > l.max_chars || l.max_chars > MAX_VALUE_CHARS {
            return Err(ExtractError::Data("value_chars"));
        }
        if !(1..=MAX_PER_KIND).contains(&l.max_per_kind) {
            return Err(ExtractError::Data("max_per_kind"));
        }
        let mut stop = BTreeSet::new();
        for (lang, words) in file.stop {
            if Lang::from_code(&lang).is_none_or(|l| l == Lang::Any) {
                return Err(ExtractError::Data("stop_language"));
            }
            if words.len() > MAX_STOP_WORDS {
                return Err(ExtractError::Data("stop_count"));
            }
            let mut seen = BTreeSet::new();
            for word in words {
                if !pnr_shape(&word) {
                    return Err(ExtractError::Data("stop_word_shape"));
                }
                if !seen.insert(word.clone()) {
                    return Err(ExtractError::Data("stop_word_twice"));
                }
                stop.insert(word);
            }
        }
        let hash = blake3::hash(source.as_bytes()).to_hex();
        Ok(Self {
            weights: w,
            limits: l,
            stop,
            hash: hash.as_str().get(..12).unwrap_or_default().to_string(),
        })
    }

    /// The value is a stop word of any language.
    pub(crate) fn is_stop_word(&self, value: &str) -> bool {
        self.stop.contains(value)
    }
}

/// The embedded table, parsed once.
pub(crate) fn embedded() -> Result<Arc<Data>, ExtractError> {
    static CELL: OnceLock<Result<Arc<Data>, ExtractError>> = OnceLock::new();
    CELL.get_or_init(|| Data::parse(SOURCE).map(Arc::new))
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_table_parses() {
        let data = embedded().unwrap();
        assert_eq!(data.limits.window_tokens, 3);
        assert_eq!(data.hash.len(), 12);
        assert!(data.is_stop_word("PLEASE"));
        assert!(data.is_stop_word("NUMMER"));
        assert!(!data.is_stop_word("QX7T2B"));
        assert!(!data.is_stop_word("please"));
    }

    #[test]
    fn pnr_shape_is_exact() {
        for ok in ["QX7T2B", "ABCDEF", "A23456", "Z9Z9Z9"] {
            assert!(pnr_shape(ok), "{ok}");
        }
        for not in [
            "QX7T2", "QX7T2BB", "QX1T2B", "QX0T2B", "qx7t2b", "234567", "QX-T2B", "ЖX7T2B",
        ] {
            assert!(!pnr_shape(not), "{not}");
        }
    }

    #[test]
    fn broken_tables_are_refused_by_rule() {
        let replace = |from: &str, to: &str| {
            assert!(SOURCE.contains(from), "{from}");
            SOURCE.replacen(from, to, 1)
        };
        let cases = [
            ("format = \"bento-refs/1\"", "format = 1", "refs_syntax"),
            (
                "format = \"bento-refs/1\"",
                "format = \"other\"",
                "refs_format",
            ),
            ("same_block = 750", "same_block = 1000", "weights_range"),
            ("likely = 600", "likely = 0", "weights_range"),
            ("letters_only = -100", "letters_only = 5", "weights_range"),
            (
                "draft_language = -50",
                "draft_language = -501",
                "weights_range",
            ),
            ("window_tokens = 3", "window_tokens = 9", "window_tokens"),
            ("window_tokens = 3", "window_tokens = 0", "window_tokens"),
            ("min_chars = 4", "min_chars = 0", "value_chars"),
            ("max_chars = 24", "max_chars = 3", "value_chars"),
            ("max_chars = 24", "max_chars = 65", "value_chars"),
            ("max_per_kind = 4", "max_per_kind = 5", "max_per_kind"),
            ("ru = [", "xx = [", "stop_language"),
            ("ru = [", "any = [", "stop_language"),
            ("\"PLEASE\"", "\"PLEASED\"", "stop_word_shape"),
            ("\"PLEASE\"", "\"please\"", "stop_word_shape"),
            ("\"PLEASE\"", "\"POINTS\"", "stop_word_twice"),
            (
                "max_per_kind = 4",
                "max_per_kind = 4\nextra = 1",
                "refs_syntax",
            ),
        ];
        for (from, to, rule) in cases {
            assert_eq!(
                Data::parse(&replace(from, to)).err(),
                Some(ExtractError::Data(rule)),
                "{rule}"
            );
        }
        let error = Data::parse("format = \"secret-text\"").err().unwrap();
        assert!(!error.to_string().contains("secret"));
    }
}
