use std::sync::{Arc, OnceLock};

use serde::Deserialize;

use crate::EventsError;

pub(crate) const SOURCE: &str = include_str!("../data/events.toml");
const FORMAT: &str = "bento-events/1";
const MAX_LIST: usize = 256;
const MAX_PHRASE_WORDS: usize = 4;
const MAX_PHRASE_CHARS: usize = 48;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: String,
    labels: Labels,
    cues: Cues,
    prefixes: Prefixes,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Labels {
    title: Vec<String>,
    when: Vec<String>,
    #[serde(rename = "where")]
    place: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cues {
    invite: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Prefixes {
    subject: Vec<String>,
}

pub(crate) type Phrase = Vec<String>;

#[derive(Debug)]
pub(crate) struct Data {
    pub title: Vec<Phrase>,
    pub when: Vec<Phrase>,
    pub place: Vec<Phrase>,
    pub invite: Vec<Phrase>,
    pub prefixes: Vec<Phrase>,
    pub hash: String,
}

pub(crate) fn words(text: &str) -> Vec<String> {
    bento_text::fold_str(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

fn phrases(list: Vec<String>, rule: &'static str) -> Result<Vec<Phrase>, EventsError> {
    if list.is_empty() || list.len() > MAX_LIST {
        return Err(EventsError::Data(rule));
    }
    let mut out: Vec<Phrase> = Vec::new();
    for raw in list {
        let w = words(&raw);
        if w.is_empty() || w.len() > MAX_PHRASE_WORDS || raw.chars().count() > MAX_PHRASE_CHARS {
            return Err(EventsError::Data(rule));
        }
        if !out.contains(&w) {
            out.push(w);
        }
    }
    out.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    Ok(out)
}

impl Data {
    pub(crate) fn parse(text: &str) -> Result<Self, EventsError> {
        let file: File = toml::from_str(text).map_err(|_| EventsError::Data("syntax"))?;
        if file.format != FORMAT {
            return Err(EventsError::Data("format"));
        }
        let hex = blake3::hash(text.as_bytes()).to_hex();
        Ok(Self {
            title: phrases(file.labels.title, "labels.title")?,
            when: phrases(file.labels.when, "labels.when")?,
            place: phrases(file.labels.place, "labels.where")?,
            invite: phrases(file.cues.invite, "cues.invite")?,
            prefixes: phrases(file.prefixes.subject, "prefixes.subject")?,
            hash: hex.as_str().get(..12).unwrap_or_default().to_string(),
        })
    }
}

pub(crate) fn embedded() -> Result<Arc<Data>, EventsError> {
    static DATA: OnceLock<Result<Arc<Data>, EventsError>> = OnceLock::new();
    DATA.get_or_init(|| Data::parse(SOURCE).map(Arc::new))
        .clone()
}

/// The index after `phrase` when `words` starts with it at `at`.
pub(crate) fn starts_with(words: &[String], at: usize, phrase: &[String]) -> bool {
    words
        .get(at..at + phrase.len())
        .is_some_and(|w| w == phrase)
}

pub(crate) fn contains(words: &[String], phrase: &[String]) -> bool {
    (0..words.len()).any(|i| starts_with(words, i, phrase))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_table_loads() {
        let d = embedded().unwrap();
        assert!(d.when.iter().any(|p| p == &["когда"]));
        assert_eq!(d.hash.len(), 12);
        assert_eq!(d.title.first().map(Vec::len), Some(1));
        assert!(d.when.first().map(Vec::len) >= d.when.last().map(Vec::len));
    }

    #[test]
    fn broken_tables_name_the_rule() {
        assert_eq!(
            Data::parse("format = \"x\"").err(),
            Some(EventsError::Data("syntax"))
        );
        let bad = SOURCE.replace("bento-events/1", "bento-events/9");
        assert_eq!(Data::parse(&bad).err(), Some(EventsError::Data("format")));
        let long = SOURCE.replace("\"what\"", "\"a b c d e\"");
        assert_eq!(
            Data::parse(&long).err(),
            Some(EventsError::Data("labels.title"))
        );
    }

    #[test]
    fn words_fold_and_split() {
        assert_eq!(words("Дата и Время:"), ["дата", "и", "время"]);
        assert_eq!(words("MEETING-room"), ["meeting", "room"]);
    }
}
