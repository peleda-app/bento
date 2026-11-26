use bento_extract::{Location, Prepared};
use bento_input::BlockRole;
use bento_lexicon::{Concept, Hits};
use bento_text::Folded;

const MAX_URL_CHARS: usize = 8 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum PartKind {
    Subject,
    Body,
}

/// The subject or the body as matched: folded text, lexicon hits, URL marks and where the
/// message's own text ends.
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
        let blocks = &prepared.input.blocks;
        Self {
            kind: PartKind::Body,
            prepared,
            folded: &prepared.body,
            hits: &prepared.body_hits,
            url: mark_urls(&prepared.body.fold),
            footer_start: if blocks.iter().any(|b| b.in_footer) {
                None
            } else {
                prepared
                    .body_hits
                    .first(Concept::Footer)
                    .map(|h| h.start as usize)
            },
            forward_start: if blocks.iter().any(|b| b.below_forward) {
                None
            } else {
                prepared.lexicon.forward_marker_line(&prepared.body.fold)
            },
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.folded.fold.len()
    }

    /// The NFKC character at `i` (letter case kept), NUL outside the part.
    pub(crate) fn norm(&self, i: usize) -> char {
        self.folded.norm.get(i).copied().unwrap_or('\0')
    }

    /// The NFKC character before `i`, NUL at the start.
    pub(crate) fn norm_before(&self, i: usize) -> char {
        i.checked_sub(1).map_or('\0', |j| self.norm(j))
    }

    /// The folded characters of `[a, b)`, empty when out of bounds.
    pub(crate) fn fold_slice(&self, a: usize, b: usize) -> &[char] {
        self.folded.fold.get(a..b).unwrap_or_default()
    }

    /// Why position `i` is not the message's own text, or `None` when it is: below a forward
    /// marker, in the footer, quoted, or inside a URL written in the text.
    pub(crate) fn excluded(&self, i: usize) -> Option<&'static str> {
        if self.url.get(i).copied().unwrap_or(false) {
            return Some("in_url");
        }
        if self.kind == PartKind::Subject {
            return None;
        }
        let Some(block) = self.prepared.block_of(i) else {
            return Some("outside");
        };
        if block.below_forward || self.forward_start.is_some_and(|f| i >= f) {
            Some("forwarded")
        } else if block.in_footer || self.footer_start.is_some_and(|f| i >= f) {
            Some("footer")
        } else if block.role == BlockRole::Quote {
            Some("quoted")
        } else {
            None
        }
    }

    /// The location of `[a, b)`, `None` when empty or across blocks.
    pub(crate) fn location(&self, a: usize, b: usize) -> Option<Location> {
        match self.kind {
            PartKind::Subject => self.prepared.subject_location(a, b),
            PartKind::Body => self.prepared.body_location(a, b),
        }
    }
}

/// Marks every character inside a URL or a markup attribute written in the text (`https://`,
/// `http://`, `www.`, `mailto:`, `href=`, `src=`, `style=`), up to 8 KiB each.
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

#[cfg(test)]
mod tests {
    use super::*;
    use bento_text::fold_chars;

    #[test]
    fn urls_are_marked_to_their_end() {
        let fold = fold_chars("pay https://example.com/p?a=12.50&c=eur now");
        let marks = mark_urls(&fold);
        let marked: String = fold
            .iter()
            .zip(&marks)
            .filter(|(_, m)| **m)
            .map(|(c, _)| *c)
            .collect();
        assert_eq!(marked, "https://example.com/p?a=12.50&c=eur");
        assert!(!marks.first().copied().unwrap_or(true));
    }

    #[test]
    fn quoted_attributes_are_marked() {
        let fold = fold_chars("<a href=\"x 12 €\">12 €</a>");
        let marks = mark_urls(&fold);
        assert_eq!(
            marks.iter().filter(|m| **m).count(),
            "href=\"x 12 €".chars().count()
        );
    }
}
