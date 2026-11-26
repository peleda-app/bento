//! Multilingual concept phrases and the matcher that finds them.
//!
//! A [`Lexicon`] is compiled from TOML tables of the form
//!
//! ```toml
//! [otp_keyword]
//! en = ["verification code", "code"]
//! ru = ["код подтверждения", "код"]
//! ```
//!
//! Phrases are put in NFC and folded with [`bento_text::fold_chars`], the folding the text
//! gets. Phrases in spaced scripts match as whole words: the characters next to a hit must not be
//! letters or digits of a spaced script ([`bento_text::is_word_char`]), so "PIN" matches in
//! "PINコード". Phrases with a CJK, kana, Hangul or Thai character match as substrings. A phrase
//! written with a leading `-` also matches at the end of a longer word ("-straße" in
//! "Musterstraße").
//!
//! The compiler adds spelling variants, so a table writes one spelling: an apostrophe (`'`, `’` or
//! `ʼ`) matches any of the three, `ё` also matches `е`, and `ß` also matches `ss`. A hit on a
//! variant reports the phrase as written.
//!
//! Within a [`Group`], a hit inside a strictly longer hit of another concept is dropped, so "promo
//! code" is a promo phrase and not a code keyword. Hits of one concept never hide each other, and
//! hits of different concepts on the same span are all kept.
//!
//! Scanning is linear in the text length (Aho-Corasick over the folded text) and the number of
//! hits is capped by [`MAX_HITS`].
//!
//! The [`Group::Markers`] concepts are never scanned. Their phrases are compared with a whole line
//! ([`Lexicon::is_forward_marker_line`]) or with the reply or forward prefix of a subject
//! ([`Lexicon::reply_or_forward_subject`]), spelling variants included, so every reader shares one
//! reviewed list and one rule.

mod concepts;
mod lang;

pub use concepts::{Concept, Group};
pub use lang::Lang;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use aho_corasick::{AhoCorasick, AhoCorasickBuilder, MatchKind};
use bento_text::{fold_chars, is_cjk, is_word_char};
use unicode_normalization::UnicodeNormalization;

/// Most hits one scan records; further hits are ignored.
pub const MAX_HITS: usize = 65_536;
/// Most folded characters in one phrase as written.
pub const MAX_PHRASE_CHARS: usize = 64;
/// Most folded characters of one line read as a possible forward marker line.
pub const MAX_MARKER_LINE_CHARS: usize = 128;
/// A subject prefix is shorter than this many folded characters; the subject is read this far
/// past its bracketed tags for the prefix's colon, a counter (`[2]`) included.
pub const MAX_SUBJECT_PREFIX_CHARS: usize = 16;
/// Most characters of one bracketed tag before a subject prefix (`[External]`).
pub const MAX_SUBJECT_TAG_CHARS: usize = 64;

const FORMAT: &str = "bento-lexicon/3";
type Table = BTreeMap<String, BTreeMap<String, Vec<String>>>;
const APOSTROPHES: [char; 3] = ['\'', '\u{2019}', '\u{02BC}'];

const EMBEDDED: &[(&str, &str)] = &[
    ("values.toml", include_str!("../data/values.toml")),
    ("links.toml", include_str!("../data/links.toml")),
    ("classes.toml", include_str!("../data/classes.toml")),
    ("markers.toml", include_str!("../data/markers.toml")),
];

/// Why a table was refused. Names the file, the rule and, for table structure, the concept and
/// language keys, which are part of the schema, never a phrase.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LexiconError {
    /// The file is not valid TOML of the expected shape.
    #[error("lexicon {file}: not a table of concepts")]
    Syntax {
        /// The file name.
        file: String,
    },
    /// A concept name is unknown.
    #[error("lexicon {file}: unknown concept `{concept}`")]
    UnknownConcept {
        /// The file name.
        file: String,
        /// The key.
        concept: String,
    },
    /// A language code is unknown.
    #[error("lexicon {file}: unknown language `{lang}` in `{concept}`")]
    UnknownLanguage {
        /// The file name.
        file: String,
        /// The concept.
        concept: String,
        /// The key.
        lang: String,
    },
    /// A concept is defined twice.
    #[error("lexicon {file}: concept `{concept}` defined twice")]
    Duplicate {
        /// The file name.
        file: String,
        /// The concept.
        concept: String,
    },
    /// A phrase is empty after folding or longer than [`MAX_PHRASE_CHARS`].
    #[error("lexicon {file}: bad phrase length in `{concept}`.{lang}")]
    PhraseLength {
        /// The file name.
        file: String,
        /// The concept.
        concept: String,
        /// The language.
        lang: String,
    },
    /// A [`Group::Markers`] phrase its rule could never match: a forward marker that starts or
    /// ends with a frame character, a subject prefix of 16 or more characters or with a space,
    /// colon, dot, `[` or `(`, or either written with a leading `-`.
    #[error("lexicon {file}: bad marker phrase in `{concept}`.{lang}")]
    MarkerShape {
        /// The file name.
        file: String,
        /// The concept.
        concept: String,
        /// The language.
        lang: String,
    },
    /// The automaton could not be built.
    #[error("lexicon: matcher could not be built")]
    Build,
}

#[derive(Debug, Clone)]
struct Entry {
    concept: Concept,
    lang: Lang,
    whole_start: bool,
    whole_end: bool,
    phrase: u32,
}

/// A compiled lexicon: immutable after [`Lexicon::compile`], `Send + Sync`, shared by reference.
/// Its `Debug` output shows only the phrase count and the version.
pub struct Lexicon {
    automaton: Option<AhoCorasick>,
    entries: Vec<Vec<Entry>>,
    pattern_chars: Vec<usize>,
    phrases: Vec<String>,
    by_concept: Vec<BTreeMap<Lang, Vec<u32>>>,
    forward_markers: BTreeSet<Vec<char>>,
    subject_prefixes: BTreeSet<Vec<char>>,
    max_len: usize,
    version: String,
}

impl std::fmt::Debug for Lexicon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Lexicon")
            .field("phrases", &self.phrases.len())
            .field("version", &self.version)
            .finish()
    }
}

impl Lexicon {
    /// The lexicon compiled from the tables embedded in this crate, built on first use; every call
    /// returns the same lexicon, or the same error if the embedded tables broke a rule.
    pub fn embedded() -> Result<&'static Lexicon, LexiconError> {
        static CELL: OnceLock<Result<Lexicon, LexiconError>> = OnceLock::new();
        CELL.get_or_init(|| Lexicon::compile(EMBEDDED))
            .as_ref()
            .map_err(Clone::clone)
    }

    /// Compiles `(file name, TOML text)` tables. Deterministic: equal tables give an equal
    /// lexicon and version. Refuses unknown concepts and languages, a concept defined twice,
    /// phrases that are empty or longer than [`MAX_PHRASE_CHARS`] after folding, and
    /// [`Group::Markers`] phrases their rule could never match.
    pub fn compile(files: &[(&str, &str)]) -> Result<Lexicon, LexiconError> {
        let mut hasher = blake3::Hasher::new();
        hasher.update(FORMAT.as_bytes());
        hasher.update(&[0]);
        let mut seen = vec![false; Concept::ALL.len()];
        let mut raw: Vec<(Concept, Lang, bool, Vec<char>)> = Vec::new();
        for (file, text) in files {
            hasher.update(file.as_bytes());
            hasher.update(&[0]);
            hasher.update(text.as_bytes());
            hasher.update(&[0]);
            let table: Table = toml::from_str(text).map_err(|_| LexiconError::Syntax {
                file: file.to_string(),
            })?;
            for (concept_name, langs) in table {
                let concept = Concept::from_name(&concept_name).ok_or_else(|| {
                    LexiconError::UnknownConcept {
                        file: file.to_string(),
                        concept: concept_name.clone(),
                    }
                })?;
                if std::mem::replace(&mut seen[concept.index()], true) {
                    return Err(LexiconError::Duplicate {
                        file: file.to_string(),
                        concept: concept_name,
                    });
                }
                for (lang_code, phrases) in langs {
                    let lang = Lang::from_code(&lang_code).ok_or_else(|| {
                        LexiconError::UnknownLanguage {
                            file: file.to_string(),
                            concept: concept_name.clone(),
                            lang: lang_code.clone(),
                        }
                    })?;
                    for phrase in phrases {
                        let trimmed = phrase.trim();
                        let (suffix, body) = match trimmed.strip_prefix('-') {
                            Some(rest) if !rest.is_empty() => (true, rest),
                            _ => (false, trimmed),
                        };
                        let nfc: String = body.nfc().collect();
                        let chars = fold_chars(&nfc);
                        if chars.is_empty() || chars.len() > MAX_PHRASE_CHARS {
                            return Err(LexiconError::PhraseLength {
                                file: file.to_string(),
                                concept: concept_name.clone(),
                                lang: lang_code.clone(),
                            });
                        }
                        if concept.group() == Group::Markers
                            && (suffix || !marker_shaped(concept, &chars))
                        {
                            return Err(LexiconError::MarkerShape {
                                file: file.to_string(),
                                concept: concept_name.clone(),
                                lang: lang_code.clone(),
                            });
                        }
                        raw.push((concept, lang, suffix, chars));
                    }
                }
            }
        }

        let mut patterns: Vec<String> = Vec::new();
        let mut index: BTreeMap<String, usize> = BTreeMap::new();
        let mut entries: Vec<Vec<Entry>> = Vec::new();
        let mut pattern_chars = Vec::new();
        let mut phrases = Vec::new();
        let mut by_concept: Vec<BTreeMap<Lang, Vec<u32>>> =
            vec![BTreeMap::new(); Concept::ALL.len()];
        let mut forward_markers = BTreeSet::new();
        let mut subject_prefixes = BTreeSet::new();
        let mut max_len = 1;
        for (concept, lang, suffix, chars) in raw {
            let phrase_id = u32::try_from(phrases.len()).map_err(|_| LexiconError::Build)?;
            phrases.push(chars.iter().collect::<String>());
            by_concept[concept.index()]
                .entry(lang)
                .or_default()
                .push(phrase_id);
            match concept {
                Concept::ForwardMarker => {
                    forward_markers.extend(variants(&chars));
                    continue;
                }
                Concept::SubjectPrefix => {
                    subject_prefixes.extend(variants(&chars));
                    continue;
                }
                _ => {}
            }
            for variant in variants(&chars) {
                let (Some(&head), Some(&tail)) = (variant.first(), variant.last()) else {
                    continue;
                };
                let spaced = !variant.iter().any(|&c| is_cjk(c));
                let pattern: String = variant.iter().collect();
                max_len = max_len.max(variant.len());
                let id = *index.entry(pattern.clone()).or_insert_with(|| {
                    patterns.push(pattern);
                    entries.push(Vec::new());
                    pattern_chars.push(variant.len());
                    patterns.len() - 1
                });
                entries[id].push(Entry {
                    concept,
                    lang,
                    whole_start: spaced && !suffix && is_word_char(head),
                    whole_end: spaced && is_word_char(tail),
                    phrase: phrase_id,
                });
            }
        }
        let automaton = if patterns.is_empty() {
            None
        } else {
            Some(
                AhoCorasickBuilder::new()
                    .match_kind(MatchKind::Standard)
                    .build(&patterns)
                    .map_err(|_| LexiconError::Build)?,
            )
        };
        let hash = hasher.finalize().to_hex();
        Ok(Lexicon {
            automaton,
            entries,
            pattern_chars,
            phrases,
            by_concept,
            forward_markers,
            subject_prefixes,
            max_len,
            version: hash.as_str()[..12].to_string(),
        })
    }

    /// The first 12 hex characters of the BLAKE3 hash over the compiler's format tag and every
    /// table's name and text. Changes whenever any phrase or the matching rules change.
    pub fn version(&self) -> &str {
        &self.version
    }

    /// The phrase as written in its table, in NFC and folded, without a leading `-`; empty for an
    /// unknown id. For explain output: table content, never message content.
    pub fn phrase(&self, id: u32) -> &str {
        self.phrases.get(id as usize).map_or("", String::as_str)
    }

    /// The folded phrases of a concept in one language, in table order.
    pub fn phrases(&self, concept: Concept, lang: Lang) -> impl Iterator<Item = &str> {
        self.by_concept[concept.index()]
            .get(&lang)
            .into_iter()
            .flatten()
            .map(|&id| self.phrase(id))
    }

    /// The languages a concept has phrases in.
    pub fn languages(&self, concept: Concept) -> impl Iterator<Item = Lang> + '_ {
        self.by_concept[concept.index()].keys().copied()
    }

    /// The longest scanned pattern in folded characters, spelling variants included;
    /// [`Group::Markers`] phrases are not scanned and do not count.
    pub fn max_phrase_chars(&self) -> usize {
        self.max_len
    }

    /// Folded `line`, without its line break, is a forward marker line: at most
    /// [`MAX_MARKER_LINE_CHARS`] characters that, once the spaces, dashes (`-`, `–`, `—`),
    /// underscores, equals signs, asterisks, colons, tildes and `>` around them are removed, are
    /// one `forward_marker` phrase or a spelling variant of one (`---------- Forwarded message
    /// ---------`, `> -----Original Message-----`, `Begin forwarded message:`). A sentence that
    /// only contains such a phrase never is.
    pub fn is_forward_marker_line(&self, line: &[char]) -> bool {
        if line.len() > MAX_MARKER_LINE_CHARS {
            return false;
        }
        let start = line
            .iter()
            .position(|&c| !is_marker_frame(c))
            .unwrap_or(line.len());
        let end = line
            .iter()
            .rposition(|&c| !is_marker_frame(c))
            .map_or(start, |e| e + 1);
        let core = line.get(start..end).unwrap_or_default();
        !core.is_empty() && self.forward_markers.contains(core)
    }

    /// The start of the first line of folded `text` (lines end at `\n`) that is a forward marker
    /// line ([`Lexicon::is_forward_marker_line`]). Linear in the text length.
    pub fn forward_marker_line(&self, text: &[char]) -> Option<usize> {
        let mut line_start = 0;
        for (i, &c) in text.iter().chain(std::iter::once(&'\n')).enumerate() {
            if c != '\n' {
                continue;
            }
            if self.is_forward_marker_line(text.get(line_start..i).unwrap_or_default()) {
                return Some(line_start);
            }
            line_start = i + 1;
        }
        None
    }

    /// Folded `subject` starts with a reply or forward prefix (`Fwd:`, `RE[2]:`, `Пересл.:`,
    /// `[External] FW:`): after any bracketed tags of at most [`MAX_SUBJECT_TAG_CHARS`]
    /// characters, a colon within [`MAX_SUBJECT_PREFIX_CHARS`] characters, and before it, once a
    /// counter in brackets or parentheses and trailing dots are dropped, a `subject_prefix`
    /// phrase or a spelling variant of one. Such a subject is not the sender's own.
    pub fn reply_or_forward_subject(&self, subject: &[char]) -> bool {
        let mut rest = subject;
        loop {
            rest = trim(rest);
            if rest.first() != Some(&'[') {
                break;
            }
            match rest
                .iter()
                .take(MAX_SUBJECT_TAG_CHARS)
                .position(|&c| c == ']')
            {
                Some(end) => rest = rest.get(end + 1..).unwrap_or_default(),
                None => return false,
            }
        }
        let Some(colon) = rest
            .iter()
            .take(MAX_SUBJECT_PREFIX_CHARS + 1)
            .position(|&c| c == ':')
        else {
            return false;
        };
        let mut token = trim(rest.get(..colon).unwrap_or_default());
        if let Some((&close, inner)) = token.split_last()
            && let Some(open) = match close {
                ']' => Some('['),
                ')' => Some('('),
                _ => None,
            }
            && let Some(at) = inner.iter().rposition(|&c| c == open)
            && inner
                .get(at + 1..)
                .is_some_and(|n| !n.is_empty() && n.iter().all(char::is_ascii_digit))
        {
            token = trim(inner.get(..at).unwrap_or_default());
        }
        while let Some((&'.', head)) = token.split_last() {
            token = trim(head);
        }
        self.subject_prefixes.contains(token)
    }

    /// Every hit in folded characters `chars`, as produced by
    /// [`bento_text::fold_chars`] or [`bento_text::Folded::fold`]. Linear in the
    /// text length; records at most [`MAX_HITS`] hits before the group rule is applied.
    pub fn scan(&self, chars: &[char]) -> Hits {
        Hits::from_found(self.raw_hits(chars), self.max_len)
    }

    fn raw_hits(&self, chars: &[char]) -> Vec<Hit> {
        let mut found: Vec<Hit> = Vec::new();
        let Some(automaton) = &self.automaton else {
            return found;
        };
        let mut text = String::with_capacity(chars.len());
        let mut char_at_byte = Vec::with_capacity(chars.len() * 2 + 1);
        for (i, &c) in chars.iter().enumerate() {
            let ci = u32::try_from(i).unwrap_or(u32::MAX);
            for _ in 0..c.len_utf8() {
                char_at_byte.push(ci);
            }
            text.push(c);
        }
        char_at_byte.push(u32::try_from(chars.len()).unwrap_or(u32::MAX));
        'outer: for m in automaton.find_overlapping_iter(&text) {
            let start = char_at_byte[m.start()] as usize;
            let pid = m.pattern().as_usize();
            let end = start + self.pattern_chars[pid];
            for entry in &self.entries[pid] {
                if entry.whole_start && start > 0 && is_word_char(chars[start - 1]) {
                    continue;
                }
                if entry.whole_end && chars.get(end).is_some_and(|&c| is_word_char(c)) {
                    continue;
                }
                if found.len() >= MAX_HITS {
                    break 'outer;
                }
                found.push(Hit {
                    start: u32::try_from(start).unwrap_or(u32::MAX),
                    end: u32::try_from(end).unwrap_or(u32::MAX),
                    concept: entry.concept,
                    lang: entry.lang,
                    phrase: entry.phrase,
                });
            }
        }
        found
    }
}

fn is_marker_frame(c: char) -> bool {
    c.is_whitespace() || matches!(c, '-' | '–' | '—' | '_' | '=' | '*' | ':' | '~' | '>')
}

fn trim(chars: &[char]) -> &[char] {
    let start = chars
        .iter()
        .position(|c| !c.is_whitespace())
        .unwrap_or(chars.len());
    let end = chars
        .iter()
        .rposition(|c| !c.is_whitespace())
        .map_or(start, |e| e + 1);
    chars.get(start..end).unwrap_or_default()
}

fn marker_shaped(concept: Concept, chars: &[char]) -> bool {
    match concept {
        Concept::ForwardMarker => {
            chars.first().is_some_and(|&c| !is_marker_frame(c))
                && chars.last().is_some_and(|&c| !is_marker_frame(c))
        }
        Concept::SubjectPrefix => {
            chars.len() < MAX_SUBJECT_PREFIX_CHARS
                && !chars
                    .iter()
                    .any(|&c| c.is_whitespace() || matches!(c, ':' | '.' | '[' | '('))
        }
        _ => true,
    }
}

fn variants(chars: &[char]) -> Vec<Vec<char>> {
    let mut out = vec![chars.to_vec()];
    if chars.iter().any(|c| APOSTROPHES.contains(c)) {
        for apostrophe in APOSTROPHES {
            out.push(
                chars
                    .iter()
                    .map(|&c| {
                        if APOSTROPHES.contains(&c) {
                            apostrophe
                        } else {
                            c
                        }
                    })
                    .collect(),
            );
        }
    }
    if chars.contains(&'ё') {
        let plain: Vec<Vec<char>> = out
            .iter()
            .map(|v| v.iter().map(|&c| if c == 'ё' { 'е' } else { c }).collect())
            .collect();
        out.extend(plain);
    }
    if chars.contains(&'ß') {
        let plain: Vec<Vec<char>> = out
            .iter()
            .map(|v| {
                v.iter()
                    .flat_map(|&c| {
                        if c == 'ß' {
                            ['s', 's'].to_vec()
                        } else {
                            [c].to_vec()
                        }
                    })
                    .collect()
            })
            .collect();
        out.extend(plain);
    }
    out.sort();
    out.dedup();
    out
}

/// One phrase hit, in folded character positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    /// First folded index.
    pub start: u32,
    /// One past the last folded index.
    pub end: u32,
    /// The concept.
    pub concept: Concept,
    /// The language of the phrase.
    pub lang: Lang,
    /// The phrase id, for [`Lexicon::phrase`].
    pub phrase: u32,
}

/// The hits of one scan, per concept, sorted by start then longest first.
#[derive(Debug, Clone, Default)]
pub struct Hits {
    by_concept: Vec<Vec<Hit>>,
    max_len: usize,
}

impl Hits {
    fn from_found(mut found: Vec<Hit>, max_len: usize) -> Self {
        found.sort_by(|a, b| {
            a.start
                .cmp(&b.start)
                .then(b.end.cmp(&a.end))
                .then(a.concept.cmp(&b.concept))
        });
        let mut by_concept: Vec<Vec<Hit>> = vec![Vec::new(); Concept::ALL.len()];
        let mut reach: Vec<Option<(u32, u32)>> = vec![None; Concept::ALL.len()];
        for hit in found {
            let group = hit.concept.group();
            let inside = Concept::ALL.iter().any(|other| {
                *other != hit.concept
                    && other.group() == group
                    && reach[other.index()].is_some_and(|(end, start)| {
                        end > hit.end || (end == hit.end && start < hit.start)
                    })
            });
            let list = &mut by_concept[hit.concept.index()];
            if !inside
                && list
                    .last()
                    .is_none_or(|l| (l.start, l.end, l.phrase) != (hit.start, hit.end, hit.phrase))
            {
                list.push(hit);
            }
            let slot = &mut reach[hit.concept.index()];
            if slot.is_none_or(|(end, _)| hit.end > end) {
                *slot = Some((hit.end, hit.start));
            }
        }
        Self {
            by_concept,
            max_len,
        }
    }

    /// The hits of a concept, sorted by start.
    pub fn of(&self, concept: Concept) -> &[Hit] {
        self.by_concept
            .get(concept.index())
            .map_or(&[], Vec::as_slice)
    }

    /// The concept has at least one hit.
    pub fn any(&self, concept: Concept) -> bool {
        !self.of(concept).is_empty()
    }

    /// The first hit of a concept.
    pub fn first(&self, concept: Concept) -> Option<Hit> {
        self.of(concept).first().copied()
    }

    /// The first hit of a concept that starts before `limit`.
    pub fn first_before(&self, concept: Concept, limit: usize) -> Option<Hit> {
        self.first(concept).filter(|h| (h.start as usize) < limit)
    }

    /// The hits of a concept that overlap `[a, b)`.
    pub fn overlapping(
        &self,
        concept: Concept,
        a: usize,
        b: usize,
    ) -> impl Iterator<Item = Hit> + '_ {
        let hits = self.of(concept);
        let low = a.saturating_sub(self.max_len);
        let skip = hits.partition_point(|h| (h.start as usize) < low);
        hits[skip..]
            .iter()
            .copied()
            .take_while(move |h| (h.start as usize) < b)
            .filter(move |h| h.end as usize > a)
    }

    /// The nearest hit of a concept to `[a, b)` within `max` characters, with its distance
    /// (0 when it overlaps); the earliest on ties.
    pub fn nearest(
        &self,
        concept: Concept,
        a: usize,
        b: usize,
        max: usize,
    ) -> Option<(usize, Hit)> {
        let hits = self.of(concept);
        let low = a.saturating_sub(max + self.max_len);
        let skip = hits.partition_point(|h| (h.start as usize) < low);
        hits[skip..]
            .iter()
            .copied()
            .take_while(|h| (h.start as usize) < b.saturating_add(max))
            .map(|h| {
                let (s, e) = (h.start as usize, h.end as usize);
                let d = if e <= a { a - e } else { s.saturating_sub(b) };
                (d, h)
            })
            .filter(|&(d, _)| d <= max)
            .min_by_key(|&(d, h)| (d, h.start))
    }

    /// The number of hits per language over every concept, for a language guess.
    pub fn language_counts(&self) -> BTreeMap<Lang, u32> {
        let mut counts = BTreeMap::new();
        for hit in self.by_concept.iter().flatten() {
            if hit.lang != Lang::Any {
                *counts.entry(hit.lang).or_insert(0) += 1;
            }
        }
        counts
    }
}

#[cfg(test)]
mod tests;
