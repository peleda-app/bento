use bento_extract::{Location, Prepared};
use bento_input::{BlockRole, TextBlock};
use bento_lexicon::{Concept, Hit, Hits};
use bento_text::{Folded, is_cjk, is_word_char};

use crate::data::Data;

const MAX_CONTEXT_CHARS: usize = 256;
const MAX_ALONE_LINE: usize = 256;
const MAX_URL_CHARS: usize = 8 * 1024;
const MAX_TOKEN_CHARS: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PartKind {
    Subject,
    Body,
}

/// The subject or the body as matched: folded characters, lexicon hits, URL marks and, for the
/// body, the blocks behind every position.
pub(crate) struct Part<'p> {
    pub kind: PartKind,
    pub prepared: &'p Prepared<'p>,
    pub folded: &'p Folded,
    pub hits: &'p Hits,
    url: Vec<bool>,
    footer_start: Option<usize>,
    forward_start: Option<usize>,
}

impl<'p> Part<'p> {
    pub(crate) fn subject(prepared: &'p Prepared<'p>) -> Self {
        Self {
            kind: PartKind::Subject,
            prepared,
            folded: &prepared.subject,
            hits: &prepared.subject_hits,
            url: mark_urls(&prepared.subject.fold),
            footer_start: None,
            forward_start: None,
        }
    }

    pub(crate) fn body(prepared: &'p Prepared<'p>) -> Self {
        Self {
            kind: PartKind::Body,
            prepared,
            folded: &prepared.body,
            hits: &prepared.body_hits,
            url: mark_urls(&prepared.body.fold),
            footer_start: if prepared.input.blocks.iter().any(|b| b.in_footer) {
                None
            } else {
                prepared
                    .body_hits
                    .first(Concept::Footer)
                    .map(|h| h.start as usize)
            },
            forward_start: forward_marker(prepared),
        }
    }

    /// The folded position of a text forward marker that applies to this part.
    pub(crate) fn forward_start(&self) -> Option<usize> {
        self.forward_start
    }

    pub(crate) fn len(&self) -> usize {
        self.folded.fold.len()
    }

    pub(crate) fn fold(&self) -> &[char] {
        &self.folded.fold
    }

    /// The folded character at `i`, NUL outside the part.
    pub(crate) fn at(&self, i: usize) -> char {
        self.folded.fold.get(i).copied().unwrap_or('\0')
    }

    /// The folded character before `i`, NUL at the start.
    pub(crate) fn before(&self, i: usize) -> char {
        i.checked_sub(1).map_or('\0', |j| self.at(j))
    }

    pub(crate) fn in_url(&self, a: usize, b: usize) -> bool {
        self.url.get(a..b).is_some_and(|s| s.iter().any(|&u| u))
    }

    /// `[a, b)` is part of a URL or an address written without a scheme: in its run of
    /// non-space characters (at most 1,024 each way), it follows an address's `@`, a `?…=` or
    /// `&…=` query, a path that starts with `/`, or a host and a `/` (`example.com/v/482913`); or
    /// it is followed by `@` and a letter or digit (`482913@example.com`) or by two or more host
    /// labels (`482913.example.com`).
    pub(crate) fn url_like(&self, a: usize, b: usize) -> bool {
        let stops = |c: char| {
            c == '\0' || c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '(' | ')')
        };
        let mut start = a;
        while start > 0 && a - start < MAX_TOKEN_CHARS && !stops(self.before(start)) {
            start -= 1;
        }
        let mut end = b;
        while end < self.len() && end - b < MAX_TOKEN_CHARS && !stops(self.at(end)) {
            end += 1;
        }
        let prefix = self.fold().get(start..a).unwrap_or_default();
        let suffix = self.fold().get(b..end).unwrap_or_default();
        let address = prefix.windows(2).any(
            |w| matches!(w, [l, '@'] if l.is_ascii_alphanumeric() || matches!(l, '.' | '_' | '-')),
        );
        let query = prefix
            .iter()
            .position(|&c| matches!(c, '?' | '&'))
            .is_some_and(|q| prefix.get(q..).is_some_and(|r| r.contains(&'=')));
        if address || query {
            return true;
        }
        if let Some(slash) = prefix.iter().position(|&c| c == '/')
            && (slash == 0 || host_like(prefix.get(..slash).unwrap_or_default(), 2))
        {
            return true;
        }
        match suffix {
            ['@', next, ..] => next.is_ascii_alphanumeric(),
            ['.', rest @ ..] => {
                let host_end = rest
                    .iter()
                    .position(|&c| matches!(c, '/' | '?' | '#' | ':'))
                    .unwrap_or(rest.len());
                host_like(rest.get(..host_end).unwrap_or_default(), 2)
            }
            _ => false,
        }
    }

    pub(crate) fn block(&self, i: usize) -> Option<&'p TextBlock> {
        match self.kind {
            PartKind::Body => self.prepared.block_of(i),
            PartKind::Subject => None,
        }
    }

    /// The position is at or after the footer marker: a footer block when the content pipeline
    /// marked any, otherwise at or after the first footer phrase (`©`, unsubscribe) of the body.
    pub(crate) fn footer(&self, i: usize) -> bool {
        self.kind == PartKind::Body
            && (self.block(i).is_some_and(|b| b.in_footer)
                || self.footer_start.is_some_and(|f| i >= f))
    }

    /// The position is below an inline-forward marker: in a block the content pipeline marked,
    /// or, when it marked none, at or after a forward marker line of the text.
    pub(crate) fn forwarded(&self, i: usize) -> bool {
        self.kind == PartKind::Body
            && (self.block(i).is_some_and(|b| b.below_forward)
                || self.forward_start.is_some_and(|f| i >= f))
    }

    /// The position belongs to the message's own content: always in the subject; in the body,
    /// a block that is not forwarded, not in the footer and not a quote, above any forward
    /// marker line.
    pub(crate) fn own(&self, i: usize) -> bool {
        match self.kind {
            PartKind::Subject => i < self.len(),
            PartKind::Body => own_block(self.block(i)) && !self.forwarded(i),
        }
    }

    pub(crate) fn location(&self, a: usize, b: usize) -> Option<Location> {
        match self.kind {
            PartKind::Subject => self.prepared.subject_location(a, b),
            PartKind::Body => self.prepared.body_location(a, b),
        }
    }

    pub(crate) fn emphasis(&self, i: usize) -> bool {
        self.block(i).is_some_and(|b| b.emphasis)
    }

    /// `[a, b)` is the only alphanumeric text on its line, and the line is a line of its own: the
    /// block is marked alone, or the block holds several lines.
    pub(crate) fn alone(&self, a: usize, b: usize) -> bool {
        let Some(block) = self.block(a) else {
            return false;
        };
        if !(block.alone || block.text.contains('\n')) {
            return false;
        }
        let floor = a.saturating_sub(MAX_ALONE_LINE);
        let mut start = a;
        while start > 0 && self.before(start) != '\n' {
            if start <= floor {
                return false;
            }
            start -= 1;
        }
        let ceiling = b.saturating_add(MAX_ALONE_LINE);
        let mut end = b;
        while end < self.len() && self.at(end) != '\n' {
            if end >= ceiling {
                return false;
            }
            end += 1;
        }
        (start..end)
            .filter(|&i| i < a || i >= b)
            .all(|i| !self.at(i).is_alphanumeric())
    }

    /// The hits of `concept` within `window` characters of `[a, b)` that `keep` accepts, with
    /// their distance (0 when overlapping), in text order.
    pub(crate) fn hits_near(
        &self,
        concept: Concept,
        a: usize,
        b: usize,
        window: usize,
        keep: impl Fn(&Hit) -> bool,
    ) -> Vec<(usize, Hit)> {
        let hits = self.hits.of(concept);
        let low = a.saturating_sub(window.saturating_add(self.prepared.lexicon.max_phrase_chars()));
        let skip = hits.partition_point(|h| (h.start as usize) < low);
        hits.get(skip..)
            .unwrap_or_default()
            .iter()
            .take_while(|h| (h.start as usize) < b.saturating_add(window))
            .filter(|h| keep(h))
            .map(|h| (distance(h, a, b), *h))
            .filter(|&(d, _)| d <= window)
            .collect()
    }
}

/// `chars` reads as a host name of at least `labels` labels: labels of ASCII letters, digits and
/// hyphens, the last of two or more letters, optionally followed by a port.
fn host_like(chars: &[char], labels: usize) -> bool {
    let host = match chars.iter().rposition(|&c| c == ':') {
        Some(colon)
            if chars
                .get(colon + 1..)
                .is_some_and(|p| !p.is_empty() && p.iter().all(char::is_ascii_digit)) =>
        {
            chars.get(..colon).unwrap_or_default()
        }
        _ => chars,
    };
    let parts: Vec<&[char]> = host.split(|&c| c == '.').collect();
    let well_formed = parts.iter().all(|label| {
        !label.is_empty() && label.iter().all(|c| c.is_ascii_alphanumeric() || *c == '-')
    });
    let tld = parts
        .last()
        .is_some_and(|t| t.len() >= 2 && t.iter().all(char::is_ascii_alphabetic));
    parts.len() >= labels && well_formed && tld
}

/// Characters between the hit and `[a, b)`, 0 when they overlap.
pub(crate) fn distance(hit: &Hit, a: usize, b: usize) -> usize {
    let (start, end) = (hit.start as usize, hit.end as usize);
    if end <= a {
        a - end
    } else {
        start.saturating_sub(b)
    }
}

/// The folded body position where forwarded content starts by a text marker, when the content
/// pipeline marked no block as forwarded: the start of the first lexicon forward marker line
/// (`---------- Forwarded message ---------`, `Begin forwarded message:`).
pub(crate) fn forward_marker(prepared: &Prepared<'_>) -> Option<usize> {
    if prepared.input.blocks.iter().any(|b| b.below_forward) {
        return None;
    }
    prepared.lexicon.forward_marker_line(&prepared.body.fold)
}

pub(crate) fn own_block(block: Option<&TextBlock>) -> bool {
    block.is_some_and(|b| !b.below_forward && !b.in_footer && b.role != BlockRole::Quote)
}

/// Marks every character inside a URL or a markup attribute written in the text
/// (`https://`, `http://`, `www.`, `mailto:`, `href=`, `src=`, `style=`).
fn mark_urls(fold: &[char]) -> Vec<bool> {
    const OPENERS: [&str; 7] = [
        "https://", "http://", "www.", "mailto:", "href=", "src=", "style=",
    ];
    let openers: Vec<Vec<char>> = OPENERS.iter().map(|o| o.chars().collect()).collect();
    let at = |i: usize| fold.get(i).copied().unwrap_or('\0');
    let mut marks = vec![false; fold.len()];
    let mut i = 0;
    while i < fold.len() {
        let c = at(i);
        let previous = i.checked_sub(1).map_or('\0', at);
        if !matches!(c, 'h' | 'w' | 'm' | 's') || previous.is_alphanumeric() {
            i += 1;
            continue;
        }
        let Some(opener) = openers
            .iter()
            .find(|o| fold.get(i..i + o.len()) == Some(o.as_slice()))
        else {
            i += 1;
            continue;
        };
        let mut j = i + opener.len();
        let quote = at(j);
        let quoted = opener.last() == Some(&'=') && matches!(quote, '"' | '\'');
        if quoted {
            j += 1;
        }
        let limit = j.saturating_add(MAX_URL_CHARS).min(fold.len());
        while j < limit {
            let c = at(j);
            let stop = if quoted {
                c == quote
            } else {
                c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'')
            };
            if stop {
                break;
            }
            j += 1;
        }
        for mark in marks.get_mut(i..j).into_iter().flatten() {
            *mark = true;
        }
        i = j.max(i + 1);
    }
    marks
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TokenClass {
    Word,
    Cjk,
}

fn class(c: char) -> Option<TokenClass> {
    if is_cjk(c) {
        Some(TokenClass::Cjk)
    } else if c.is_alphanumeric() {
        Some(TokenClass::Word)
    } else {
        None
    }
}

/// The start of the span holding the `n` tokens before `at` on its line, with the separators
/// before them.
pub(crate) fn context_before(part: &Part<'_>, at: usize, n: usize) -> usize {
    let floor = at.saturating_sub(MAX_CONTEXT_CHARS);
    let mut pos = at;
    for _ in 0..n {
        let mut start = pos;
        while start > floor && class(part.before(start)).is_none() {
            if part.before(start) == '\n' {
                return start;
            }
            start -= 1;
        }
        let Some(kind) = class(part.before(start)).filter(|_| start > floor) else {
            return start;
        };
        start -= 1;
        if kind == TokenClass::Word {
            while start > floor && class(part.before(start)) == Some(kind) {
                start -= 1;
            }
        }
        pos = start;
    }
    while pos > floor && class(part.before(pos)).is_none() && part.before(pos) != '\n' {
        pos -= 1;
    }
    pos
}

/// The end of the span holding the `n` tokens after `at` on its line, with the separators after
/// them.
pub(crate) fn context_after(part: &Part<'_>, at: usize, n: usize) -> usize {
    let ceiling = at.saturating_add(MAX_CONTEXT_CHARS).min(part.len());
    let mut pos = at;
    for _ in 0..n {
        let mut end = pos;
        while end < ceiling && class(part.at(end)).is_none() {
            if part.at(end) == '\n' {
                return end;
            }
            end += 1;
        }
        let Some(kind) = class(part.at(end)).filter(|_| end < ceiling) else {
            return end;
        };
        end += 1;
        if kind == TokenClass::Word {
            while end < ceiling && class(part.at(end)) == Some(kind) {
                end += 1;
            }
        }
        pos = end;
    }
    while pos < ceiling && class(part.at(pos)).is_none() && part.at(pos) != '\n' {
        pos += 1;
    }
    pos
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shape {
    Digits,
    Alphanumeric,
}

/// A code-shaped value: folded range, the value as the person types it, its shape and location.
#[derive(Debug, Clone)]
pub(crate) struct Candidate {
    pub start: usize,
    pub end: usize,
    pub value: String,
    pub shape: Shape,
    pub location: Location,
}

impl Candidate {
    pub(crate) fn year_like(&self) -> bool {
        self.shape == Shape::Digits
            && self.value.len() == 4
            && self
                .value
                .parse::<u32>()
                .is_ok_and(|y| (1900..=2099).contains(&y))
    }
}

/// Why a code-shaped run is no candidate at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// It touches a letter or digit of a spaced script (`48291з`).
    Boundary,
    /// It touches an invisible or combining character, a non-ASCII digit or a listed digit
    /// look-alike that is not a letter of a spaced script (`48\u{200D}2913`, `48291๐`, `48291丨`):
    /// the text shows more than the run.
    Neighbour,
    /// A character of it was folded from a look-alike (mathematical digits, superscripts).
    Lookalike,
    /// Its letters all read as digits (`4829l3`).
    Confusable,
}

impl Refusal {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Boundary => "refused:boundary",
            Self::Neighbour => "refused:neighbour",
            Self::Lookalike => "refused:lookalike",
            Self::Confusable => "refused:confusable",
        }
    }
}

/// A character that changes how the digits next to it read, or hides that they continue:
/// combining marks (they draw on the digit before them), joiners and other format characters,
/// Hangul jamo and fillers, digits of other scripts, and the table's look-alikes.
pub(crate) fn suspicious_neighbour(data: &Data, c: char) -> bool {
    if c.is_ascii() {
        return false;
    }
    c.is_numeric()
        || unicode_normalization::char::is_combining_mark(c)
        || data.lookalike_neighbours.contains(&c)
        || matches!(
            c,
            '\u{200C}'
                | '\u{200D}'
                | '\u{0600}'..='\u{0605}'
                | '\u{06DD}'
                | '\u{070F}'
                | '\u{0890}'..='\u{0891}'
                | '\u{08E2}'
                | '\u{1100}'..='\u{11FF}'
                | '\u{206A}'..='\u{206F}'
                | '\u{3130}'..='\u{318F}'
                | '\u{A960}'..='\u{A97F}'
                | '\u{D7B0}'..='\u{D7FF}'
                | '\u{FFA0}'..='\u{FFDC}'
                | '\u{FFFC}'
                | '\u{110BD}'
                | '\u{110CD}'
                | '\u{13430}'..='\u{1343F}'
                | '\u{1BCA0}'..='\u{1BCA3}'
                | '\u{1D173}'..='\u{1D17A}'
        )
}

/// The candidates of one part, the runs refused (up to the occurrence cap) and whether any
/// refusal was a look-alike of digits.
#[derive(Debug, Default)]
pub(crate) struct Found {
    pub candidates: Vec<Candidate>,
    pub refused: Vec<(usize, usize, Refusal)>,
    pub lookalike: bool,
}

/// Every candidate of `part`: 4–8 ASCII digits, `ddd ddd` or `ddd-ddd`, and (when `alphanumeric`)
/// 6–8 ASCII letters and digits with both. `None` when there are more than the cap.
pub(crate) fn candidates(part: &Part<'_>, data: &Data, alphanumeric: bool) -> Option<Found> {
    let max = data.weights.max_occurrences;
    let mut found = Found::default();
    let len = part.len();
    let mut i = 0;
    while i < len {
        if !part.at(i).is_ascii_alphanumeric() {
            i += 1;
            continue;
        }
        let start = i;
        while i < len && part.at(i).is_ascii_alphanumeric() {
            i += 1;
        }
        let end = i;
        let run = end - start;
        let digits = (start..end).all(|j| part.at(j).is_ascii_digit());
        let shaped = if digits && (4..=8).contains(&run) {
            Some((end, Shape::Digits, None))
        } else if digits && run == 3 {
            split(part, start, end).map(|stop| (stop, Shape::Digits, Some(end)))
        } else if alphanumeric
            && (6..=8).contains(&run)
            && !digits
            && (start..end).any(|j| part.at(j).is_ascii_digit())
        {
            Some((end, Shape::Alphanumeric, None))
        } else {
            None
        };
        let Some((stop, shape, first_group_end)) = shaped else {
            continue;
        };
        if let Some(refusal) = refusal(part, data, start, stop, shape, first_group_end) {
            if refusal != Refusal::Boundary || touches_lookalike(part, data, start, stop) {
                found.lookalike = true;
            }
            if found.refused.len() < max {
                found.refused.push((start, stop, refusal));
            }
            continue;
        }
        let Some(location) = part.location(start, stop) else {
            continue;
        };
        if found.candidates.len() >= max {
            return None;
        }
        let value = part
            .folded
            .norm
            .get(start..stop)
            .unwrap_or_default()
            .iter()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect();
        found.candidates.push(Candidate {
            start,
            end: stop,
            value,
            shape,
            location,
        });
    }
    Some(found)
}

fn refusal(
    part: &Part<'_>,
    data: &Data,
    start: usize,
    stop: usize,
    shape: Shape,
    first_group_end: Option<usize>,
) -> Option<Refusal> {
    let (before, after) = (part.before(start), part.at(stop));
    if is_word_char(before) || is_word_char(after) {
        return Some(Refusal::Boundary);
    }
    if suspicious_neighbour(data, before) || suspicious_neighbour(data, after) {
        return Some(Refusal::Neighbour);
    }
    let plain = match first_group_end {
        Some(end) => part.folded.is_plain(start, end) && part.folded.is_plain(end + 1, stop),
        None => part.folded.is_plain(start, stop),
    };
    if !plain {
        return Some(Refusal::Lookalike);
    }
    let mut letters = part
        .fold()
        .get(start..stop)
        .unwrap_or_default()
        .iter()
        .filter(|c| c.is_ascii_alphabetic());
    if shape == Shape::Alphanumeric && letters.all(|c| data.confusable_letters.contains(c)) {
        return Some(Refusal::Confusable);
    }
    None
}

fn touches_lookalike(part: &Part<'_>, data: &Data, start: usize, stop: usize) -> bool {
    [part.before(start), part.at(stop)]
        .into_iter()
        .any(|c| !c.is_ascii() && (c.is_numeric() || data.lookalike_neighbours.contains(&c)))
}

/// The end of a `ddd ddd` or `ddd-ddd` value starting with the 3-digit run `[start, end)`, unless
/// a third group is joined with the same separator.
fn split(part: &Part<'_>, start: usize, end: usize) -> Option<usize> {
    let sep = part.at(end);
    if !matches!(sep, ' ' | '-' | '\u{2010}') {
        return None;
    }
    let second = end + 1;
    let mut stop = second;
    while part.at(stop).is_ascii_alphanumeric() {
        stop += 1;
    }
    if stop - second != 3 || !(second..stop).all(|j| part.at(j).is_ascii_digit()) {
        return None;
    }
    let joined_before =
        start >= 2 && part.before(start) == sep && part.before(start - 1).is_ascii_digit();
    let joined_after = part.at(stop) == sep && part.at(stop + 1).is_ascii_digit();
    if joined_before || joined_after {
        return None;
    }
    Some(stop)
}

/// The folded body range of the characters `[start, end)` of block `block`.
pub(crate) fn folded_range(
    prepared: &Prepared<'_>,
    block: usize,
    start: u32,
    end: u32,
) -> Option<(usize, usize)> {
    let (from, to) = prepared.block_range(block)?;
    let source = prepared.body.source.get(from..to)?;
    let base = *source.first()?;
    let mut range: Option<(usize, usize)> = None;
    for (offset, &s) in source.iter().enumerate() {
        let at = s.checked_sub(base)?;
        if at >= start && at < end {
            let i = from + offset;
            range = Some(range.map_or((i, i + 1), |(a, _)| (a, i + 1)));
        }
    }
    range
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::data::embedded;
    use bento_extract::testing::message;
    use bento_input::MessageInput;
    use bento_lexicon::Lexicon;

    pub(crate) fn prepared(input: &MessageInput) -> Prepared<'_> {
        Prepared::new(input, Lexicon::embedded().unwrap())
    }

    pub(crate) fn values(text: &str) -> Vec<String> {
        let input = message("", text);
        let p = prepared(&input);
        let part = Part::body(&p);
        candidates(&part, embedded().unwrap(), true)
            .unwrap()
            .candidates
            .into_iter()
            .map(|c| c.value)
            .collect()
    }

    fn refused(text: &str) -> Found {
        let input = message("", text);
        let p = prepared(&input);
        let part = Part::body(&p);
        candidates(&part, embedded().unwrap(), true).unwrap()
    }

    #[test]
    fn candidate_shapes() {
        assert_eq!(
            values(
                "code 1234 123-456 12345678 A1B2C3 abcdef 123456789 #a1b2c3 1234ab 验证码是654321"
            ),
            [
                "1234", "123456", "12345678", "A1B2C3", "a1b2c3", "1234ab", "654321"
            ]
        );
        assert!(values("12 345 678 and 123 456 789 and 1-234-567").is_empty());
    }

    #[test]
    fn full_width_digits_are_stored_as_ascii() {
        assert_eq!(values("認証コード：８７６５４３"), ["876543"]);
        assert_eq!(values("code ４８２ ９１３"), ["482913"]);
    }

    #[test]
    fn boundary_refuses_runs_touching_letters_of_spaced_scripts() {
        assert!(values("код 48291З").is_empty());
        assert!(values("код é482913").is_empty());
        assert_eq!(values("验证码是123456，请勿泄露"), ["123456"]);
        assert_eq!(values("code_482913"), ["482913"]);
        let found = refused("код 48291З");
        assert_eq!(found.refused.len(), 1);
        assert_eq!(found.refused[0].2, Refusal::Boundary);
        assert!(
            found.lookalike,
            "a Cyrillic Ze next to digits reads as a digit"
        );
        let plain = refused("Größe 482913ä");
        assert_eq!(plain.refused.len(), 1);
        assert!(!plain.lookalike);
    }

    #[test]
    fn lookalike_digits_are_refused() {
        let found = refused("code 𝟒𝟖𝟐𝟗𝟏𝟑 and 48291𝟑 and ⁴⁸²⁹¹³");
        assert!(found.candidates.is_empty());
        assert!(found.refused.iter().all(|r| r.2 == Refusal::Lookalike));
        assert!(found.lookalike);
        assert!(values("code ٤٨٢٩١٣ and १२३४५६").is_empty());
        assert!(refused("code 482913٤").lookalike);
    }

    #[test]
    fn confusable_letters_are_refused() {
        let found = refused("code 4829l3 and 1OO2OO");
        assert!(found.candidates.is_empty());
        assert!(found.refused.iter().all(|r| r.2 == Refusal::Confusable));
        assert_eq!(values("code K7P2QX"), ["K7P2QX"]);
    }

    #[test]
    fn invisible_and_lookalike_neighbours_are_refused() {
        for text in [
            "code 48\u{200D}2913",
            "code 482913\u{0338}",
            "code 482913\u{20DD}",
            "code \u{3164}482913",
            "code 48291๐",
            "code 48291ㅇ",
            "code 48291丨",
            "code 48291○",
        ] {
            let found = refused(text);
            assert!(found.candidates.is_empty(), "{text:?}");
            assert!(found.lookalike, "{text:?}");
            assert!(
                found.refused.iter().any(|r| r.2 == Refusal::Neighbour),
                "{text:?}"
            );
        }
        assert_eq!(values("验证码是482913，请"), ["482913"]);
        assert_eq!(values("code «482913»"), ["482913"]);
        assert_eq!(values("code 🔑482913"), ["482913"]);
    }

    #[test]
    fn hosts_are_recognised() {
        let chars = |s: &str| s.chars().collect::<Vec<_>>();
        assert!(host_like(&chars("example.com"), 2));
        assert!(host_like(&chars("a.example.com:8080"), 2));
        assert!(!host_like(&chars("example"), 2));
        assert!(!host_like(&chars("v2.14"), 2));
        assert!(!host_like(&chars("a..com"), 2));
        assert!(!host_like(&chars("ex_ample.com"), 2));
    }

    #[test]
    fn forward_marker_lines() {
        for (text, at) in [
            ("Hi\n---------- Forwarded message ---------\nx", Some(3)),
            ("Hi\nBegin forwarded message:\nx", Some(3)),
            ("-----Original Message-----", Some(0)),
            ("Hi\nThis is a forwarded message.\nx", None),
            ("Hi\nforwarded message x", None),
        ] {
            let input = message("", text);
            let p = prepared(&input);
            assert_eq!(forward_marker(&p), at, "{text:?}");
        }
        let mut flagged = message("", "Hi\n-----Original Message-----\nx");
        flagged.blocks[2].below_forward = true;
        assert_eq!(forward_marker(&prepared(&flagged)), None);
    }

    #[test]
    fn split_separators_can_be_non_ascii_spaces() {
        assert_eq!(values("code 482\u{a0}913"), ["482913"]);
    }

    #[test]
    fn too_many_candidates_give_none() {
        let input = message("", &"1234 ".repeat(5000));
        let p = prepared(&input);
        assert!(candidates(&Part::body(&p), embedded().unwrap(), true).is_none());
    }

    #[test]
    fn urls_are_marked() {
        let marks = mark_urls(&bento_text::fold_chars(
            "go https://example.com/v?c=482913 now",
        ));
        assert!(marks[30]);
        assert!(!marks[35]);
        let marks = mark_urls(&bento_text::fold_chars("<td style=\"color: #a1b2c3\">"));
        assert!(marks[20]);
    }

    #[test]
    fn lines_are_units() {
        let mut input = message("", "Your code:\n482913");
        input.blocks[1].alone = false;
        let p = prepared(&input);
        let part = Part::body(&p);
        assert!(!part.alone(11, 17), "a block not alone on its visual line");
        let mut input = message("", "x");
        input.blocks[0].text = "Your code:\n482913\nThanks".into();
        let p = prepared(&input);
        let part = Part::body(&p);
        assert!(part.alone(11, 17), "a line of its own inside a block");
        assert!(!part.alone(0, 4));
    }

    #[test]
    fn folded_range_maps_block_characters() {
        let input = message("", "ab\nＣＤ ef");
        let p = prepared(&input);
        assert_eq!(folded_range(&p, 1, 3, 5), Some((6, 8)));
        assert_eq!(folded_range(&p, 1, 9, 10), None);
    }
}
