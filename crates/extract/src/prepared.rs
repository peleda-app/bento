use std::collections::BTreeMap;

use bento_input::{MessageInput, TextBlock};
use bento_lexicon::{Hits, Lang, Lexicon};
use bento_text::Folded;

use crate::Location;

/// What every extractor reads: the verified input plus what is computed once per message.
///
/// The body is folded as one text: blocks in order, joined by a line break that has no source
/// (so phrase hits and token windows never cross blocks). Folded positions map back to a block
/// and a character offset inside it.
pub struct Prepared<'a> {
    /// The verified input.
    pub input: &'a MessageInput,
    /// The lexicon the hits come from.
    pub lexicon: &'a Lexicon,
    /// The folded subject; source offsets are subject characters.
    pub subject: Folded,
    /// Phrase hits in the subject.
    pub subject_hits: Hits,
    /// The folded body; source offsets count characters over all blocks.
    pub body: Folded,
    /// Phrase hits in the body.
    pub body_hits: Hits,
    block_start: Vec<usize>,
    block_source: Vec<u32>,
    languages: BTreeMap<Lang, u32>,
}

impl<'a> Prepared<'a> {
    /// Prepares an input that passed [`bento_input::verify`]. Linear in the input size.
    pub fn new(input: &'a MessageInput, lexicon: &'a Lexicon) -> Self {
        let subject = Folded::of(&input.subject);
        let mut body = Folded::new();
        let mut block_start = Vec::with_capacity(input.blocks.len());
        let mut block_source = Vec::with_capacity(input.blocks.len());
        for (i, block) in input.blocks.iter().enumerate() {
            if i > 0 {
                body.push_separator('\n');
            }
            block_start.push(body.len());
            block_source.push(body.source_len());
            body.push_text(&block.text);
        }
        let subject_hits = lexicon.scan(&subject.fold);
        let body_hits = lexicon.scan(&body.fold);
        let mut languages = subject_hits.language_counts();
        for (lang, n) in body_hits.language_counts() {
            *languages.entry(lang).or_insert(0) += n;
        }
        Self {
            input,
            lexicon,
            subject,
            subject_hits,
            body,
            body_hits,
            block_start,
            block_source,
            languages,
        }
    }

    /// The index of the block holding folded body position `at`, or `None` for a separator or
    /// a position past the end.
    pub fn block_at(&self, at: usize) -> Option<u32> {
        if at >= self.body.len() || self.body.source.get(at) == Some(&bento_text::SEPARATOR) {
            return None;
        }
        let i = self
            .block_start
            .partition_point(|&s| s <= at)
            .checked_sub(1)?;
        u32::try_from(i).ok()
    }

    /// The block holding folded body position `at`.
    pub fn block_of(&self, at: usize) -> Option<&'a TextBlock> {
        self.block_at(at)
            .and_then(|i| self.input.blocks.get(i as usize))
    }

    /// The folded range `[start, end)` of block `i` in the body.
    pub fn block_range(&self, i: usize) -> Option<(usize, usize)> {
        let start = *self.block_start.get(i)?;
        let end = self
            .block_start
            .get(i + 1)
            .map_or(self.body.len(), |&next| next - 1);
        Some((start, end))
    }

    /// The location of the folded body range `[a, b)`: one block and character offsets inside
    /// it. `None` when the range is empty or spans blocks.
    pub fn body_location(&self, a: usize, b: usize) -> Option<Location> {
        let block = self.block_at(a)?;
        if b == 0 || self.block_at(b - 1)? != block {
            return None;
        }
        let (s, e) = self.body.source_range(a, b)?;
        let base = *self.block_source.get(block as usize)?;
        Some(Location::Block {
            block,
            start: s - base,
            end: e - base,
        })
    }

    /// The location of the folded subject range `[a, b)`.
    pub fn subject_location(&self, a: usize, b: usize) -> Option<Location> {
        let (start, end) = self.subject.source_range(a, b)?;
        Some(Location::Subject { start, end })
    }

    /// Phrase hits per language over subject and body, excluding language-neutral phrases.
    pub fn language_counts(&self) -> &BTreeMap<Lang, u32> {
        &self.languages
    }

    /// The language with the most phrase hits, ties to the earlier language in [`Lang::ALL`];
    /// `None` without hits.
    pub fn primary_language(&self) -> Option<Lang> {
        let mut best: Option<(Lang, u32)> = None;
        for (&lang, &n) in &self.languages {
            if best.is_none_or(|(_, m)| n > m) {
                best = Some((lang, n));
            }
        }
        best.map(|(l, _)| l)
    }
}
