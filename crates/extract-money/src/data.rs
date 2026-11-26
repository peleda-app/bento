use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

use bento_extract::ExtractError;
use bento_lexicon::Lang;
use bento_text::{fold_chars, fold_str, is_cjk, is_word_char};
use serde::Deserialize;

pub(crate) const CURRENCIES: &str = include_str!("../data/currencies.toml");
pub(crate) const CONTEXT: &str = include_str!("../data/context.toml");
const CURRENCIES_FORMAT: &str = "bento-currencies/1";
const CONTEXT_FORMAT: &str = "bento-money-context/2";

const MAX_CURRENCIES: usize = 256;
const MAX_SYMBOL_CHARS: usize = 4;
const MAX_WORD_CHARS: usize = 32;
const MAX_LIST: usize = 64;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CurrenciesFile {
    format: String,
    currencies: BTreeMap<String, CurrencyFile>,
    #[serde(default)]
    language_symbols: Vec<LanguageSymbolFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CurrencyFile {
    minor: u8,
    #[serde(default = "yes")]
    iso: bool,
    #[serde(default)]
    symbols: Vec<String>,
    #[serde(default)]
    words: Vec<String>,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LanguageSymbolFile {
    symbol: String,
    lang: String,
    currency: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ContextFile {
    format: String,
    roles: RolesFile,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RolesFile {
    paid: Vec<String>,
    charge: Vec<String>,
}

/// A currency of the table.
#[derive(Debug)]
pub(crate) struct Currency {
    pub code: String,
    pub minor: u8,
}

/// A symbol or abbreviation, folded for matching.
#[derive(Debug)]
pub(crate) struct Symbol {
    pub written: String,
    pub folded: Vec<char>,
    pub currency: usize,
    pub cjk: bool,
    pub ends_in_word: bool,
}

/// A parsed and checked pair of tables.
#[derive(Debug)]
pub(crate) struct Data {
    pub currencies: Vec<Currency>,
    /// Longest first, then in folded order.
    pub symbols: Vec<Symbol>,
    /// Lowercase ISO code to currency, for codes read as written in capitals.
    pub iso: BTreeMap<String, usize>,
    /// Lexicon phrase to currency.
    pub words: BTreeMap<String, usize>,
    /// (folded symbol, language) to the currency it names there, `None` for none.
    pub language_symbols: BTreeMap<(String, Lang), Option<usize>>,
    pub paid: BTreeSet<String>,
    pub charge: BTreeSet<String>,
    pub hash: String,
}

impl Data {
    /// Parses and checks both tables. The error names the broken rule, never table text.
    pub(crate) fn parse(currencies: &str, context: &str) -> Result<Self, ExtractError> {
        let file: CurrenciesFile =
            toml::from_str(currencies).map_err(|_| ExtractError::Data("currencies_syntax"))?;
        if file.format != CURRENCIES_FORMAT {
            return Err(ExtractError::Data("currencies_format"));
        }
        if file.currencies.is_empty() || file.currencies.len() > MAX_CURRENCIES {
            return Err(ExtractError::Data("currencies_count"));
        }
        let mut list = Vec::with_capacity(file.currencies.len());
        let mut symbols = Vec::new();
        let mut iso = BTreeMap::new();
        let mut words = BTreeMap::new();
        let mut seen_symbols = BTreeSet::new();
        for (code, currency) in file.currencies {
            if code.len() != 3 || !code.bytes().all(|b| b.is_ascii_uppercase()) {
                return Err(ExtractError::Data("currency_code"));
            }
            if currency.minor > crate::number::MAX_MINOR_DIGITS {
                return Err(ExtractError::Data("minor_units"));
            }
            if currency.symbols.len() > MAX_LIST || currency.words.len() > MAX_LIST {
                return Err(ExtractError::Data("currency_list"));
            }
            let index = list.len();
            for written in &currency.symbols {
                let symbol = symbol_of(written, index)?;
                if !seen_symbols.insert(symbol.folded.clone()) {
                    return Err(ExtractError::Data("symbol_duplicate"));
                }
                symbols.push(symbol);
            }
            for word in &currency.words {
                if word.is_empty()
                    || word.chars().count() > MAX_WORD_CHARS
                    || fold_str(word) != *word
                    || word.trim() != word
                {
                    return Err(ExtractError::Data("currency_word"));
                }
                if words.insert(word.clone(), index).is_some() {
                    return Err(ExtractError::Data("word_duplicate"));
                }
            }
            if currency.iso {
                iso.insert(code.to_ascii_lowercase(), index);
            }
            list.push(Currency {
                code,
                minor: currency.minor,
            });
        }
        for symbol in &symbols {
            let text: String = symbol.folded.iter().collect();
            if iso.contains_key(&text) || words.contains_key(&text) {
                return Err(ExtractError::Data("symbol_duplicate"));
            }
        }
        symbols.sort_by(|a, b| {
            b.folded
                .len()
                .cmp(&a.folded.len())
                .then(a.folded.cmp(&b.folded))
        });

        let mut language_symbols = BTreeMap::new();
        if file.language_symbols.len() > MAX_LIST {
            return Err(ExtractError::Data("language_symbol"));
        }
        for entry in file.language_symbols {
            let folded = fold_str(&entry.symbol);
            let known = symbols
                .iter()
                .any(|s| s.folded.iter().copied().eq(folded.chars()));
            let lang = Lang::from_code(&entry.lang).filter(|l| *l != Lang::Any);
            let currency = match entry.currency {
                Some(code) => Some(
                    list.iter()
                        .position(|c| c.code == code)
                        .ok_or(ExtractError::Data("language_symbol"))?,
                ),
                None => None,
            };
            let (true, Some(lang)) = (known, lang) else {
                return Err(ExtractError::Data("language_symbol"));
            };
            if language_symbols.insert((folded, lang), currency).is_some() {
                return Err(ExtractError::Data("language_symbol"));
            }
        }

        let source = context;
        let context: ContextFile =
            toml::from_str(source).map_err(|_| ExtractError::Data("context_syntax"))?;
        if context.format != CONTEXT_FORMAT {
            return Err(ExtractError::Data("context_format"));
        }
        let phrases = |list: Vec<String>| -> Result<BTreeSet<String>, ExtractError> {
            if list.len() > MAX_LIST
                || !list
                    .iter()
                    .all(|p| !p.is_empty() && fold_str(p) == *p && p.trim() == p)
            {
                return Err(ExtractError::Data("role_phrase"));
            }
            Ok(list.into_iter().collect())
        };
        let paid = phrases(context.roles.paid)?;
        let charge = phrases(context.roles.charge)?;
        if paid.intersection(&charge).next().is_some() {
            return Err(ExtractError::Data("role_phrase"));
        }

        let mut hasher = blake3::Hasher::new();
        for (name, text) in [("currencies.toml", currencies), ("context.toml", source)] {
            hasher.update(name.as_bytes());
            hasher.update(&[0]);
            hasher.update(text.as_bytes());
            hasher.update(&[0]);
        }
        let hash = hasher.finalize().to_hex();
        Ok(Self {
            currencies: list,
            symbols,
            iso,
            words,
            language_symbols,
            paid,
            charge,
            hash: hash.as_str().get(..12).unwrap_or_default().to_string(),
        })
    }

    /// The currency a symbol names in a message whose language guess is `lang`.
    pub(crate) fn symbol_currency(&self, symbol: &Symbol, lang: Option<Lang>) -> Option<usize> {
        if let Some(lang) = lang {
            let key: String = symbol.folded.iter().collect();
            if let Some(over) = self.language_symbols.get(&(key, lang)) {
                return *over;
            }
        }
        Some(symbol.currency)
    }
}

fn symbol_of(written: &str, currency: usize) -> Result<Symbol, ExtractError> {
    let folded = fold_chars(written);
    let ok = !folded.is_empty()
        && folded.len() <= MAX_SYMBOL_CHARS
        && written.trim() == written
        && folded
            .iter()
            .all(|c| !c.is_whitespace() && !c.is_ascii_digit() && !c.is_control());
    if !ok {
        return Err(ExtractError::Data("symbol"));
    }
    let cjk = folded.iter().all(|&c| is_cjk(c));
    let ends_in_word = folded.last().is_some_and(|&c| is_word_char(c));
    Ok(Symbol {
        written: written.to_string(),
        folded,
        currency,
        cjk,
        ends_in_word,
    })
}

/// The embedded tables, parsed once.
pub(crate) fn embedded() -> Result<Arc<Data>, ExtractError> {
    static CELL: OnceLock<Result<Arc<Data>, ExtractError>> = OnceLock::new();
    CELL.get_or_init(|| Data::parse(CURRENCIES, CONTEXT).map(Arc::new))
        .clone()
}
