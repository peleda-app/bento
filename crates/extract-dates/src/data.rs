use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

use bento_extract::ExtractError;
use bento_lexicon::Lang;
use bento_text::{fold_chars, fold_str};
use serde::Deserialize;

pub(crate) const SOURCE: &str = include_str!("../data/dates.toml");
const FORMAT: &str = "bento-dates/2";

const MAX_LIST: usize = 128;
const MAX_PHRASE_CHARS: usize = 64;
const MAX_ZONE_BYTES: usize = 8;
const MAX_CONNECTOR_CHARS: usize = 16;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: String,
    months: BTreeMap<String, BTreeMap<String, u8>>,
    weekdays: BTreeMap<String, BTreeMap<String, u8>>,
    zones: ZonesFile,
    connectors: BTreeMap<String, Vec<String>>,
    attribution: Markers,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ZonesFile {
    names: Vec<String>,
    offsets: Vec<String>,
    #[serde(default)]
    aliases: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Markers {
    markers: Vec<String>,
}

/// A parsed and checked table.
#[derive(Debug)]
pub(crate) struct Data {
    /// (language, folded phrase) to month 1 to 12.
    pub months: BTreeMap<(Lang, String), u8>,
    /// (language, folded phrase) to weekday 1 (Monday) to 7 (Sunday).
    pub weekdays: BTreeMap<(Lang, String), u8>,
    /// Zone abbreviations, upper-case ASCII.
    pub zones: BTreeSet<String>,
    /// Zone names that may carry an offset.
    pub offsets: BTreeSet<String>,
    /// Folded alias phrases and their zone, longest first.
    pub aliases: Vec<(Vec<char>, String)>,
    /// Folded connector phrases of every language, longest first.
    pub connectors: Vec<Vec<char>>,
    pub attribution: Vec<Vec<char>>,
    pub hash: String,
}

fn folded_phrase(p: &str) -> bool {
    !p.is_empty() && p.chars().count() <= MAX_PHRASE_CHARS && fold_str(p) == p && p.trim() == p
}

fn lang(code: &str) -> Result<Lang, ExtractError> {
    Lang::from_code(code)
        .filter(|l| *l != Lang::Any)
        .ok_or(ExtractError::Data("language"))
}

fn numbered(
    table: BTreeMap<String, BTreeMap<String, u8>>,
    max: u8,
    rule: &'static str,
) -> Result<BTreeMap<(Lang, String), u8>, ExtractError> {
    let mut out = BTreeMap::new();
    for (code, phrases) in table {
        let lang = lang(&code)?;
        if phrases.len() > MAX_LIST {
            return Err(ExtractError::Data(rule));
        }
        for (phrase, n) in phrases {
            if !folded_phrase(&phrase) || !(1..=max).contains(&n) {
                return Err(ExtractError::Data(rule));
            }
            out.insert((lang, phrase), n);
        }
    }
    if out.is_empty() {
        return Err(ExtractError::Data(rule));
    }
    Ok(out)
}

fn markers(list: Vec<String>, rule: &'static str) -> Result<Vec<Vec<char>>, ExtractError> {
    if list.len() > MAX_LIST {
        return Err(ExtractError::Data(rule));
    }
    list.iter()
        .map(|m| {
            let folded = fold_chars(m);
            if folded.is_empty() || folded.len() > MAX_PHRASE_CHARS {
                Err(ExtractError::Data(rule))
            } else {
                Ok(folded)
            }
        })
        .collect()
}

fn zone_ok(zone: &str) -> bool {
    !zone.is_empty() && zone.len() <= MAX_ZONE_BYTES && zone.bytes().all(|b| b.is_ascii_uppercase())
}

impl Data {
    /// Parses and checks a table. The error names the broken rule, never table text.
    pub(crate) fn parse(source: &str) -> Result<Self, ExtractError> {
        let file: File = toml::from_str(source).map_err(|_| ExtractError::Data("dates_syntax"))?;
        if file.format != FORMAT {
            return Err(ExtractError::Data("dates_format"));
        }
        let months = numbered(file.months, 12, "month")?;
        let weekdays = numbered(file.weekdays, 7, "weekday")?;

        let zones = file.zones.names;
        if zones.len() > MAX_LIST || !zones.iter().all(|z| zone_ok(z)) {
            return Err(ExtractError::Data("zone"));
        }
        let zones: BTreeSet<String> = zones.into_iter().collect();
        let offsets: BTreeSet<String> = file.zones.offsets.into_iter().collect();
        if !offsets.iter().all(|o| zones.contains(o)) {
            return Err(ExtractError::Data("zone_offset"));
        }
        if file.zones.aliases.len() > MAX_LIST {
            return Err(ExtractError::Data("zone_alias"));
        }
        let mut aliases = Vec::new();
        for (phrase, zone) in file.zones.aliases {
            if !folded_phrase(&phrase) || !zones.contains(&zone) {
                return Err(ExtractError::Data("zone_alias"));
            }
            aliases.push((phrase.chars().collect::<Vec<char>>(), zone));
        }
        aliases.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.0.cmp(&b.0)));

        let mut connectors = Vec::new();
        for (code, list) in file.connectors {
            lang(&code)?;
            if list.len() > MAX_LIST {
                return Err(ExtractError::Data("connector"));
            }
            for phrase in list {
                let ok = folded_phrase(&phrase)
                    && phrase.chars().count() <= MAX_CONNECTOR_CHARS
                    && !phrase.chars().any(|c| c.is_ascii_digit());
                if !ok {
                    return Err(ExtractError::Data("connector"));
                }
                connectors.push(phrase.chars().collect::<Vec<char>>());
            }
        }
        connectors.sort_by(|a, b| b.len().cmp(&a.len()).then(a.cmp(b)));
        connectors.dedup();

        let attribution = markers(file.attribution.markers, "attribution")?;
        let hash = blake3::hash(source.as_bytes()).to_hex();
        Ok(Self {
            months,
            weekdays,
            zones,
            offsets,
            aliases,
            connectors,
            attribution,
            hash: hash.as_str().get(..12).unwrap_or_default().to_string(),
        })
    }

    /// The folded block text ends with a reply attribution marker.
    pub(crate) fn is_attribution(&self, text: &[char]) -> bool {
        let end = text
            .iter()
            .rposition(|c| !c.is_whitespace())
            .map_or(0, |i| i + 1);
        let text = text.get(..end).unwrap_or_default();
        self.attribution.iter().any(|m| text.ends_with(m))
    }
}

/// The embedded table, parsed once.
pub(crate) fn embedded() -> Result<Arc<Data>, ExtractError> {
    static CELL: OnceLock<Result<Arc<Data>, ExtractError>> = OnceLock::new();
    CELL.get_or_init(|| Data::parse(SOURCE).map(Arc::new))
        .clone()
}
