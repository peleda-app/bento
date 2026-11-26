use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use bento_extract::ExtractError;
use bento_text::fold_str;
use serde::Deserialize;

pub(crate) const SOURCE: &str = include_str!("../data/structured.toml");
const FORMAT: &str = "bento-structured/1";

/// Most carriers in one table.
pub(crate) const MAX_CARRIERS: usize = 64;
/// Most names of one carrier.
pub(crate) const MAX_NAMES: usize = 32;
/// Most characters of a carrier id, and of an id made from a name.
pub(crate) const MAX_CARRIER_ID: usize = 32;
const MAX_NAME_CHARS: usize = 64;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: String,
    scores: Scores,
    #[serde(default)]
    carriers: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Scores {
    pub certain: u16,
    pub likely: u16,
}

/// A parsed and checked table.
#[derive(Debug)]
pub(crate) struct Data {
    pub scores: Scores,
    names: BTreeMap<String, String>,
    pub hash: String,
}

impl Data {
    /// Parses and checks a table. The error names the broken rule, never table text.
    pub(crate) fn parse(source: &str) -> Result<Self, ExtractError> {
        let file: File =
            toml::from_str(source).map_err(|_| ExtractError::Data("structured_syntax"))?;
        if file.format != FORMAT {
            return Err(ExtractError::Data("structured_format"));
        }
        let scores = file.scores;
        if scores.certain > 1000 || scores.likely == 0 || scores.likely >= scores.certain {
            return Err(ExtractError::Data("scores_range"));
        }
        if file.carriers.len() > MAX_CARRIERS {
            return Err(ExtractError::Data("carriers_count"));
        }
        let mut names = BTreeMap::new();
        for (id, list) in file.carriers {
            let id_ok = (1..=MAX_CARRIER_ID).contains(&id.len())
                && id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
            if !id_ok {
                return Err(ExtractError::Data("carrier_id"));
            }
            if list.is_empty() || list.len() > MAX_NAMES {
                return Err(ExtractError::Data("carrier_names_count"));
            }
            for name in list {
                let key = name_key(&name);
                if key.is_empty() || key.chars().count() > MAX_NAME_CHARS || key != name {
                    return Err(ExtractError::Data("carrier_name"));
                }
                if names.insert(key, id.clone()).is_some() {
                    return Err(ExtractError::Data("carrier_name_twice"));
                }
            }
        }
        let hash = blake3::hash(source.as_bytes()).to_hex();
        Ok(Self {
            scores,
            names,
            hash: hash.as_str().get(..12).unwrap_or_default().to_string(),
        })
    }

    /// The carrier id for a `ParcelDelivery.carrier` name: the table's id when a name matches,
    /// else an id made from the name's ASCII letters and digits, else `unknown`.
    pub(crate) fn carrier(&self, name: Option<&str>) -> String {
        let Some(name) = name else {
            return UNKNOWN.to_string();
        };
        let key = name_key(name);
        if let Some(id) = self.names.get(&key) {
            return id.clone();
        }
        let slug = slug(&key);
        if slug.is_empty() {
            UNKNOWN.to_string()
        } else {
            slug
        }
    }
}

/// The carrier id of a parcel without a usable carrier name.
pub(crate) const UNKNOWN: &str = "unknown";

/// A name folded, with every run of characters that are not letters or digits collapsed to one
/// space and the ends trimmed.
pub(crate) fn name_key(name: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in fold_str(name).chars() {
        if c.is_alphanumeric() {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.push(c);
        } else {
            gap = true;
        }
    }
    out
}

/// ASCII letters and digits of a name key, every other run as one `_`, at most
/// [`MAX_CARRIER_ID`] characters, no `_` at either end.
pub(crate) fn slug(key: &str) -> String {
    let mut out = String::new();
    for c in key.chars() {
        if out.len() >= MAX_CARRIER_ID {
            break;
        }
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('_') {
            out.push('_');
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    out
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
        assert_eq!(data.scores.certain, 1000);
        assert_eq!(data.hash.len(), 12);
        assert!(data.hash.bytes().all(|b| b.is_ascii_hexdigit()));
    }

    #[test]
    fn carriers_match_by_name_then_slug() {
        let data = embedded().unwrap();
        assert_eq!(data.carrier(Some("UPS")), "ups");
        assert_eq!(data.carrier(Some("U.S. Postal Service")), "usps");
        assert_eq!(data.carrier(Some("  FedEx   Ground ")), "fedex");
        assert_eq!(data.carrier(Some("Почта России")), "russian_post");
        assert_eq!(data.carrier(Some("Contoso Parcels")), "contoso_parcels");
        assert_eq!(
            data.carrier(Some("Contoso-Parcels GmbH & Co.")),
            "contoso_parcels_gmbh_co"
        );
        assert_eq!(data.carrier(Some("Контосо")), UNKNOWN);
        assert_eq!(data.carrier(Some("Контосо Express")), "express");
        assert_eq!(data.carrier(Some("")), UNKNOWN);
        assert_eq!(data.carrier(None), UNKNOWN);
        let long = data.carrier(Some(&"Northwind ".repeat(10)));
        assert!(long.len() <= MAX_CARRIER_ID && !long.ends_with('_'));
    }

    #[test]
    fn slugs_are_carrier_names() {
        for name in ["a", "Ü-Bahn Post", "x__y", "--", "１２３ Post", "ＵＰＳ"] {
            let id = embedded().unwrap().carrier(Some(name));
            assert!(!id.is_empty() && id.len() <= MAX_CARRIER_ID);
            assert!(
                id.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            );
        }
        assert_eq!(embedded().unwrap().carrier(Some("ＵＰＳ")), "ups");
    }

    #[test]
    fn broken_tables_are_refused_by_rule() {
        let ok = "format = \"bento-structured/1\"\n[scores]\ncertain = 1000\nlikely = 700\n";
        assert!(Data::parse(ok).is_ok());
        let cases = [
            ("format = 1", "structured_syntax"),
            (
                "format = \"other\"\n[scores]\ncertain = 1000\nlikely = 700\n",
                "structured_format",
            ),
            (
                "format = \"bento-structured/1\"\n[scores]\ncertain = 1001\nlikely = 700\n",
                "scores_range",
            ),
            (
                "format = \"bento-structured/1\"\n[scores]\ncertain = 700\nlikely = 700\n",
                "scores_range",
            ),
            (
                "format = \"bento-structured/1\"\n[scores]\ncertain = 1000\nlikely = 0\n",
                "scores_range",
            ),
            (&format!("{ok}[carriers]\nBad = [\"x\"]\n"), "carrier_id"),
            (&format!("{ok}[carriers]\nx = []\n"), "carrier_names_count"),
            (
                &format!("{ok}[carriers]\nx = [\"Not Folded\"]\n"),
                "carrier_name",
            ),
            (&format!("{ok}[carriers]\nx = [\"  \"]\n"), "carrier_name"),
            (
                &format!("{ok}[carriers]\nx = [\"same\"]\ny = [\"same\"]\n"),
                "carrier_name_twice",
            ),
            (&format!("{ok}extra = 1\n"), "structured_syntax"),
        ];
        for (table, rule) in cases {
            assert_eq!(
                Data::parse(table).err(),
                Some(ExtractError::Data(rule)),
                "{rule}"
            );
        }
        let error =
            Data::parse("format = \"secret-table-text\"\n[scores]\ncertain = 1000\nlikely = 700\n")
                .err()
                .unwrap();
        assert!(!error.to_string().contains("secret"));
    }
}
