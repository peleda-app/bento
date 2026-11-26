use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use bento_extract::ExtractError;
use bento_input::is_valid_domain;
use bento_text::fold_chars;
use serde::Deserialize;

use crate::check::Scheme;

pub(crate) const SOURCE: &str = include_str!("../data/carriers.toml");
const FORMAT: &str = "bento-carriers/1";

/// Most characters in one pattern, and so in one number.
pub(crate) const MAX_PATTERN_CHARS: usize = 32;
/// Most carriers in one table.
pub(crate) const MAX_CARRIERS: usize = 64;
/// Most characters of context the keyword and negative windows may span.
pub(crate) const MAX_WINDOW: usize = 256;
/// Most space-separated groups one number may span.
pub(crate) const MAX_GROUP_WORDS: usize = 16;

const MAX_PATTERNS: usize = 8;
const MAX_WORDS: usize = 32;
const MAX_KEYWORD_CHARS: usize = 64;
const MAX_TEMPLATE_BYTES: usize = 512;
const NUMBER: &str = "{number}";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: String,
    scores: Scores,
    context: Context,
    carriers: BTreeMap<String, CarrierFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CarrierFile {
    check: String,
    patterns: Vec<String>,
    #[serde(default)]
    keywords: Vec<String>,
    #[serde(default)]
    hosts: Vec<String>,
    track_url: Option<String>,
    #[serde(default)]
    track_urls: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Scores {
    pub keyword: u16,
    pub host: u16,
    pub keyword_and_host: u16,
    pub likely: u16,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Context {
    pub keyword_window: usize,
    pub negative_window: usize,
    pub max_group_words: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shape {
    Letter,
    Digit,
    Either,
    Exact(u8),
}

impl Shape {
    fn fits(self, b: u8) -> bool {
        match self {
            Self::Letter => b.is_ascii_uppercase(),
            Self::Digit => b.is_ascii_digit(),
            Self::Either => b.is_ascii_uppercase() || b.is_ascii_digit(),
            Self::Exact(e) => b == e,
        }
    }
}

/// A carrier's own word: as written in the table (for explain) and folded (for matching).
#[derive(Debug)]
pub(crate) struct Keyword {
    pub written: String,
    pub folded: Vec<char>,
}

#[derive(Debug)]
pub(crate) struct Carrier {
    pub id: String,
    pub scheme: Scheme,
    pub patterns: Vec<Vec<Shape>>,
    pub keywords: Vec<Keyword>,
    pub hosts: Vec<String>,
    track_url: Option<String>,
    track_urls: BTreeMap<String, String>,
}

impl Carrier {
    /// The number fits one of the carrier's patterns exactly.
    pub(crate) fn fits(&self, number: &str) -> bool {
        self.patterns.iter().any(|pattern| {
            pattern.len() == number.len()
                && pattern
                    .iter()
                    .zip(number.bytes())
                    .all(|(shape, b)| shape.fits(b))
        })
    }

    /// The tracking page for `number`, built from the table's template only. S10 numbers pick the
    /// template by their two-letter country suffix.
    pub(crate) fn track_url(&self, number: &str) -> Option<String> {
        if !number
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        {
            return None;
        }
        let template = match &self.track_url {
            Some(template) => template,
            None => {
                let country = number.get(number.len().checked_sub(2)?..)?;
                self.track_urls.get(country)?
            }
        };
        Some(template.replacen(NUMBER, number, 1))
    }
}

/// A parsed and checked carrier table.
#[derive(Debug)]
pub(crate) struct Data {
    pub scores: Scores,
    pub context: Context,
    pub carriers: Vec<Carrier>,
    pub max_len: usize,
    lengths: [bool; MAX_PATTERN_CHARS + 1],
    pub hash: String,
}

impl Data {
    /// Some pattern has exactly `len` characters.
    pub(crate) fn has_length(&self, len: usize) -> bool {
        self.lengths.get(len).copied().unwrap_or(false)
    }

    /// Parses and checks a table. The error names the broken rule, never table text.
    pub(crate) fn parse(source: &str) -> Result<Self, ExtractError> {
        let file: File =
            toml::from_str(source).map_err(|_| ExtractError::Data("carriers_syntax"))?;
        if file.format != FORMAT {
            return Err(ExtractError::Data("carriers_format"));
        }
        let scores = file.scores;
        if [
            scores.keyword,
            scores.host,
            scores.keyword_and_host,
            scores.likely,
        ]
        .iter()
        .any(|s| *s > 999)
        {
            return Err(ExtractError::Data("scores_range"));
        }
        let context = file.context;
        if !(1..=MAX_WINDOW).contains(&context.keyword_window) {
            return Err(ExtractError::Data("keyword_window"));
        }
        if !(1..=MAX_WINDOW).contains(&context.negative_window) {
            return Err(ExtractError::Data("negative_window"));
        }
        if !(1..=MAX_GROUP_WORDS).contains(&context.max_group_words) {
            return Err(ExtractError::Data("max_group_words"));
        }
        if file.carriers.is_empty() || file.carriers.len() > MAX_CARRIERS {
            return Err(ExtractError::Data("carriers_count"));
        }

        let mut carriers = Vec::with_capacity(file.carriers.len());
        let mut lengths = [false; MAX_PATTERN_CHARS + 1];
        for (id, carrier) in file.carriers {
            carriers.push(carrier_of(id, carrier, &mut lengths)?);
        }
        let max_len = (0..=MAX_PATTERN_CHARS)
            .rev()
            .find(|&n| lengths.get(n).copied().unwrap_or(false))
            .unwrap_or(0);
        let hash = blake3::hash(source.as_bytes()).to_hex();
        Ok(Self {
            scores,
            context,
            carriers,
            max_len,
            lengths,
            hash: hash.as_str().get(..12).unwrap_or_default().to_string(),
        })
    }
}

fn carrier_of(
    id: String,
    file: CarrierFile,
    lengths: &mut [bool; MAX_PATTERN_CHARS + 1],
) -> Result<Carrier, ExtractError> {
    let id_ok = (1..=32).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if !id_ok {
        return Err(ExtractError::Data("carrier_id"));
    }
    let scheme = Scheme::from_name(&file.check).ok_or(ExtractError::Data("check_scheme"))?;
    if file.patterns.is_empty() || file.patterns.len() > MAX_PATTERNS {
        return Err(ExtractError::Data("patterns_count"));
    }
    let patterns = file
        .patterns
        .iter()
        .map(|p| pattern(p))
        .collect::<Result<Vec<_>, _>>()?;
    for p in &patterns {
        if let Some(slot) = lengths.get_mut(p.len()) {
            *slot = true;
        }
    }
    if file.keywords.len() > MAX_WORDS || file.hosts.len() > MAX_WORDS {
        return Err(ExtractError::Data("carrier_words_count"));
    }
    let keywords = file
        .keywords
        .iter()
        .map(|w| keyword(w))
        .collect::<Result<Vec<_>, _>>()?;
    if !file.hosts.iter().all(|h| is_valid_domain(h)) {
        return Err(ExtractError::Data("host_hint"));
    }
    if file.track_url.is_some() && !file.track_urls.is_empty() {
        return Err(ExtractError::Data("track_url_both"));
    }
    let templates = file.track_url.iter().chain(file.track_urls.values());
    if !templates.into_iter().all(|t| template_ok(t)) {
        return Err(ExtractError::Data("track_url_template"));
    }
    if !file
        .track_urls
        .keys()
        .all(|k| k.len() == 2 && k.bytes().all(|b| b.is_ascii_uppercase()))
    {
        return Err(ExtractError::Data("track_urls_key"));
    }
    Ok(Carrier {
        id,
        scheme,
        patterns,
        keywords,
        hosts: file.hosts,
        track_url: file.track_url,
        track_urls: file.track_urls,
    })
}

fn pattern(text: &str) -> Result<Vec<Shape>, ExtractError> {
    if text.is_empty() || text.len() > MAX_PATTERN_CHARS {
        return Err(ExtractError::Data("pattern_length"));
    }
    text.bytes()
        .map(|b| match b {
            b'A' => Ok(Shape::Letter),
            b'D' => Ok(Shape::Digit),
            b'X' => Ok(Shape::Either),
            b if b.is_ascii_uppercase() || b.is_ascii_digit() => Ok(Shape::Exact(b)),
            _ => Err(ExtractError::Data("pattern_shape")),
        })
        .collect()
}

fn keyword(written: &str) -> Result<Keyword, ExtractError> {
    let written = written.trim();
    let folded = fold_chars(written);
    if folded.is_empty() || folded.len() > MAX_KEYWORD_CHARS {
        return Err(ExtractError::Data("keyword_length"));
    }
    Ok(Keyword {
        written: written.to_string(),
        folded,
    })
}

/// An https template with one `{number}` after a valid host, printable ASCII only.
fn template_ok(template: &str) -> bool {
    let Some(rest) = template.strip_prefix("https://") else {
        return false;
    };
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = rest.get(..host_end).unwrap_or_default();
    template.len() <= MAX_TEMPLATE_BYTES
        && template.bytes().all(|b| (0x21..=0x7e).contains(&b))
        && template.matches(NUMBER).count() == 1
        && is_valid_domain(host)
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
        let data = Data::parse(SOURCE).unwrap();
        assert_eq!(data.hash.len(), 12);
        assert!(data.hash.bytes().all(|b| b.is_ascii_hexdigit()));
        let ids: Vec<&str> = data.carriers.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(
            ids,
            ["dhl_express", "fedex", "russian_post", "s10", "ups", "usps"]
        );
        assert_eq!(data.max_len, 22);
        for len in [10, 12, 13, 14, 15, 18, 20, 21, 22] {
            assert!(data.has_length(len), "{len}");
        }
        for len in [0, 9, 11, 16, 17, 19, 23, 99] {
            assert!(!data.has_length(len), "{len}");
        }
        assert!(embedded().is_ok());
    }

    #[test]
    fn templates_build_https_urls() {
        let data = Data::parse(SOURCE).unwrap();
        let carrier = |id: &str| data.carriers.iter().find(|c| c.id == id).unwrap();
        let s10 = carrier("s10");
        for number in [
            "RA123456785RU",
            "LX908172638US",
            "CP473829103DE",
            "EE582039171CN",
        ] {
            let url = s10.track_url(number).unwrap();
            assert!(url.starts_with("https://") && url.ends_with(number));
        }
        assert!(s10.track_url("RA123456785ZZ").is_none());
        assert!(s10.track_url("ra123456785ru").is_none());
        assert_eq!(
            carrier("ups").track_url("1Z999AA10123456784").as_deref(),
            Some("https://www.ups.com/track?tracknum=1Z999AA10123456784")
        );
        assert_eq!(
            carrier("russian_post")
                .track_url("14102081078442")
                .as_deref(),
            Some("https://www.pochta.ru/tracking?barcode=14102081078442")
        );
    }

    #[test]
    fn patterns_fit_exactly() {
        let data = Data::parse(SOURCE).unwrap();
        let ups = data.carriers.iter().find(|c| c.id == "ups").unwrap();
        assert!(ups.fits("1Z999AA10123456784"));
        assert!(!ups.fits("1Z999AA1012345678"));
        assert!(!ups.fits("1Y999AA10123456784"));
        assert!(!ups.fits("1Z999aa10123456784"));
    }

    #[test]
    fn broken_tables_are_refused_by_rule() {
        for (from, to, rule) in [
            (
                "format = \"bento-carriers/1\"",
                "format = \"x/2\"",
                "carriers_format",
            ),
            ("check = \"ups\"", "check = \"royal\"", "check_scheme"),
            ("[carriers.ups]", "[carriers.UPS]", "carrier_id"),
            (
                "https://www.ups.com/track?tracknum={number}",
                "http://www.ups.com/{number}",
                "track_url_template",
            ),
            (
                "https://www.ups.com/track?tracknum={number}",
                "https://www.ups.com/track",
                "track_url_template",
            ),
            (
                "https://www.ups.com/track?tracknum={number}",
                "https://{number}.ups.com/track",
                "track_url_template",
            ),
            (
                "https://www.ups.com/track?tracknum={number}",
                "https://www.ups.com/t?a={number}&b={number}",
                "track_url_template",
            ),
            (
                "patterns = [\"1ZXXXXXXXXXXXXXXXX\"]",
                "patterns = [\"1z-x\"]",
                "pattern_shape",
            ),
            (
                "patterns = [\"1ZXXXXXXXXXXXXXXXX\"]",
                "patterns = []",
                "patterns_count",
            ),
            (
                "RU = \"https://www.pochta.ru",
                "Ru = \"https://www.pochta.ru",
                "track_urls_key",
            ),
            (
                "hosts = [\"ups.com\"]",
                "hosts = [\"UPS.com\"]",
                "host_hint",
            ),
            (
                "hosts = [\"ups.com\"]",
                "hosts = [\"localhost\"]",
                "host_hint",
            ),
            (
                "keywords = [\"ups\"]",
                "keywords = [\"  \"]",
                "keyword_length",
            ),
            ("likely = 700", "likely = 1000", "scores_range"),
            (
                "max_group_words = 8",
                "max_group_words = 0",
                "max_group_words",
            ),
            (
                "keyword_window = 64",
                "keyword_window = 999",
                "keyword_window",
            ),
            (
                "negative_window = 24",
                "negative_window = 0",
                "negative_window",
            ),
            (
                "track_url = \"https://www.ups.com/track?tracknum={number}\"",
                "track_url = \"https://www.ups.com/track?tracknum={number}\"\n[carriers.ups.track_urls]\nUS = \"https://www.ups.com/{number}\"",
                "track_url_both",
            ),
            (
                "[scores]",
                "[scores]\nno_check_digit = 500",
                "carriers_syntax",
            ),
        ] {
            assert!(SOURCE.contains(from), "{rule}");
            let broken = SOURCE.replacen(from, to, 1);
            assert_eq!(
                Data::parse(&broken).err(),
                Some(ExtractError::Data(rule)),
                "{rule}"
            );
        }
        let long = format!("patterns = [\"{}\"]", "D".repeat(MAX_PATTERN_CHARS + 1));
        let broken = SOURCE.replacen("patterns = [\"1ZXXXXXXXXXXXXXXXX\"]", &long, 1);
        assert_eq!(
            Data::parse(&broken).err(),
            Some(ExtractError::Data("pattern_length"))
        );
        assert_eq!(
            Data::parse("not toml [").err(),
            Some(ExtractError::Data("carriers_syntax"))
        );
    }

    #[test]
    fn errors_carry_no_table_text() {
        let broken = SOURCE.replacen("check = \"ups\"", "check = \"CANARY7Q3Z\"", 1);
        let error = Data::parse(&broken).unwrap_err().to_string();
        assert!(!error.contains("CANARY7Q3Z"), "{error}");
    }
}
