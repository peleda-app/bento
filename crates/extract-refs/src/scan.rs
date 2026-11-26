//! Character-level reading of the text after a prefix: gaps, tokens, values and their shapes.
//! Positions are folded positions; the characters read are the NFKC forms (`Folded::norm`),
//! which keep letter case.

use bento_text::{is_cjk, is_word_char};

/// The character at `i`, or `'\0'` past either end.
pub(crate) fn at(chars: &[char], i: usize) -> char {
    chars.get(i).copied().unwrap_or('\0')
}

/// A character that may sit between a prefix and its value without counting as a token:
/// whitespace, `:`, `#`, `№`, `°`, `.`, `=`, brackets, quotes, a dash that stands alone.
pub(crate) fn is_gap(chars: &[char], i: usize) -> bool {
    let c = at(chars, i);
    c.is_whitespace()
        || matches!(
            c,
            ':' | '#'
                | '№'
                | '°'
                | '.'
                | '='
                | '('
                | ')'
                | '['
                | ']'
                | '"'
                | '\''
                | '«'
                | '»'
                | '“'
                | '”'
                | '„'
                | '–'
                | '—'
        )
        || (c == '-' && at(chars, i + 1).is_whitespace())
}

/// The end of the word starting at `start`: letters and digits of spaced scripts, with single
/// hyphens between them.
pub(crate) fn word_end(chars: &[char], start: usize, limit: usize) -> usize {
    let mut j = start;
    while j < limit {
        let c = at(chars, j);
        let inner_hyphen = c == '-' && j > start && j + 1 < limit && is_word_char(at(chars, j + 1));
        if !(is_word_char(c) || inner_hyphen) {
            break;
        }
        j += 1;
    }
    j
}

/// The word could be a value: it holds a digit of any script, or it is at least 4 characters of
/// ASCII capitals, digits and hyphens.
pub(crate) fn valueish(chars: &[char], start: usize, end: usize) -> bool {
    let word = chars.get(start..end).unwrap_or_default();
    word.iter().any(|c| c.is_numeric())
        || (word.len() >= 4
            && word
                .iter()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '-'))
}

/// What reading after a prefix found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Read {
    /// A value-like word at `[start, end)`.
    Value { start: usize, end: usize },
    /// No value: the window ran out or a character that ends the search came first.
    Stop(&'static str),
    /// The limit came first, after `used` tokens.
    End { used: usize },
}

/// Reads at most `budget` tokens from `from` up to `limit`: gaps are skipped, a CJK character or
/// an ordinary word is one token, and the first value-like word is the answer.
pub(crate) fn read(chars: &[char], from: usize, limit: usize, budget: usize) -> Read {
    let mut i = from;
    let mut used = 0;
    loop {
        while i < limit && is_gap(chars, i) {
            i += 1;
        }
        if i >= limit {
            return Read::End { used };
        }
        let c = at(chars, i);
        if is_cjk(c) {
            used += 1;
            i += 1;
        } else if is_word_char(c) {
            let end = word_end(chars, i, limit);
            if valueish(chars, i, end) {
                return Read::Value { start: i, end };
            }
            used += 1;
            i = end;
        } else {
            return Read::Stop("punctuation");
        }
        if used >= budget {
            return Read::Stop("window");
        }
    }
}

/// The value continues across a joining mark into more digits (`45.00`, `2027/03`, `12:30`),
/// before or after it.
pub(crate) fn joined(chars: &[char], start: usize, end: usize) -> bool {
    let joins = |c: char| {
        matches!(
            c,
            '/' | '.' | ',' | ':' | '+' | '-' | '\u{2010}' | '\u{2011}'
        )
    };
    let before = start.checked_sub(1).is_some_and(|i| {
        joins(at(chars, i))
            && i.checked_sub(1)
                .is_some_and(|j| at(chars, j).is_ascii_digit())
    });
    let after = joins(at(chars, end)) && at(chars, end + 1).is_ascii_digit();
    before || after
}

/// The ASCII digits-only word right after `end` and one space, when there is one.
pub(crate) fn next_digit_group(chars: &[char], end: usize, limit: usize) -> Option<(usize, usize)> {
    if at(chars, end) != ' ' {
        return None;
    }
    let start = end + 1;
    let stop = word_end(chars, start, limit);
    let word = chars.get(start..stop).unwrap_or_default();
    (!word.is_empty() && word.iter().all(char::is_ascii_digit)).then_some((start, stop))
}

/// Every character is an ASCII capital, digit or hyphen.
pub(crate) fn reference_chars(value: &str) -> bool {
    value
        .bytes()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')
}

/// A date written with hyphens: `yyyy-mm-dd`, `dd-mm-yyyy`, `mm-dd-yyyy`, `yyyy-mm` or
/// `mm-yyyy`, with a month from 1 to 12 and a day from 1 to 31.
pub(crate) fn date_shape(value: &str) -> bool {
    let groups: Vec<&str> = value.split('-').collect();
    if groups.len() < 2
        || !groups
            .iter()
            .all(|g| !g.is_empty() && g.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    let n = |g: &str| g.parse::<u32>().unwrap_or(0);
    let month = |g: &str| g.len() <= 2 && (1..=12).contains(&n(g));
    let day = |g: &str| g.len() <= 2 && (1..=31).contains(&n(g));
    let year = |g: &str| g.len() == 4;
    match groups.as_slice() {
        [y, m, d] if year(y) => month(m) && day(d),
        [a, b, y] if year(y) => (day(a) && month(b)) || (month(a) && day(b)),
        [y, m] if year(y) => month(m),
        [m, y] if year(y) => month(m),
        _ => false,
    }
}

/// Marks every character inside a URL or a markup attribute written in the text.
pub(crate) fn mark_urls(fold: &[char], max_url_chars: usize) -> Vec<bool> {
    const OPENERS: [&str; 7] = [
        "https://", "http://", "www.", "mailto:", "href=", "src=", "style=",
    ];
    let openers: Vec<Vec<char>> = OPENERS.iter().map(|o| o.chars().collect()).collect();
    let mut marks = vec![false; fold.len()];
    let mut i = 0;
    while i < fold.len() {
        let c = at(fold, i);
        let previous = i.checked_sub(1).map_or('\0', |j| at(fold, j));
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
        let quote = at(fold, j);
        let quoted = opener.last() == Some(&'=') && matches!(quote, '"' | '\'');
        if quoted {
            j += 1;
        }
        let limit = j.saturating_add(max_url_chars).min(fold.len());
        while j < limit {
            let c = at(fold, j);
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
#[allow(clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    fn read_str(s: &str, budget: usize) -> Read {
        let c = chars(s);
        read(&c, 0, c.len(), budget)
    }

    fn value(s: &str, budget: usize) -> Option<String> {
        let c = chars(s);
        match read(&c, 0, c.len(), budget) {
            Read::Value { start, end } => Some(c[start..end].iter().collect()),
            _ => None,
        }
    }

    #[test]
    fn gaps_are_skipped() {
        assert_eq!(value(": #12345", 3).as_deref(), Some("12345"));
        assert_eq!(value(" № 12345", 3).as_deref(), Some("12345"));
        assert_eq!(value(" (QX7T2B)", 3).as_deref(), Some("QX7T2B"));
        assert_eq!(value(" «2027-0042»", 3).as_deref(), Some("2027-0042"));
        assert_eq!(value(" - 4711", 3).as_deref(), Some("4711"));
        assert_eq!(value("\u{a0}=\u{3000}4711", 3).as_deref(), Some("4711"));
    }

    #[test]
    fn words_count_and_the_window_ends() {
        assert_eq!(value(" is 12345", 3).as_deref(), Some("12345"));
        assert_eq!(value(" for your trip 12345", 3), None);
        assert_eq!(read_str(" for your trip 12345", 3), Read::Stop("window"));
        assert_eq!(value(" lautet 4711-2027", 3).as_deref(), Some("4711-2027"));
        assert_eq!(value("是12345", 3).as_deref(), Some("12345"));
        assert_eq!(value("は12345です", 3).as_deref(), Some("12345"));
        assert_eq!(read_str(" is", 3), Read::End { used: 1 });
        assert_eq!(read_str("  ", 3), Read::End { used: 0 });
    }

    #[test]
    fn punctuation_stops_the_search() {
        for s in [
            ", 12345", "? 12345", " / 12345", " +1 555", " €45", " -12345",
        ] {
            assert_eq!(value(s, 3), None, "{s}");
        }
    }

    #[test]
    fn capitals_and_digits_are_value_like() {
        assert!(valueish(&chars("QX7T2B"), 0, 6));
        assert!(valueish(&chars("PLEASE"), 0, 6));
        assert!(valueish(&chars("١٢٣"), 0, 3));
        assert!(!valueish(&chars("IS"), 0, 2));
        assert!(!valueish(&chars("Please"), 0, 6));
        assert!(!valueish(&chars("номер"), 0, 5));
    }

    #[test]
    fn words_keep_inner_hyphens_only() {
        let c = chars("2027-0042- x");
        assert_eq!(word_end(&c, 0, c.len()), 9);
        let c = chars("12--34");
        assert_eq!(word_end(&c, 0, c.len()), 2);
    }

    #[test]
    fn joining_marks_join_digits() {
        let c = chars("45.00");
        assert!(joined(&c, 0, 2));
        let c = chars("2027/03");
        assert!(joined(&c, 0, 4));
        let c = chars("12345. Next");
        assert!(!joined(&c, 0, 5));
        let c = chars("1.2345");
        assert!(joined(&c, 2, 6));
    }

    #[test]
    fn digit_groups_follow_after_one_space() {
        let c = chars("1234 5678 x");
        assert_eq!(next_digit_group(&c, 4, c.len()), Some((5, 9)));
        let c = chars("1234 items");
        assert_eq!(next_digit_group(&c, 4, c.len()), None);
        let c = chars("1234  5678");
        assert_eq!(next_digit_group(&c, 4, c.len()), None);
    }

    #[test]
    fn dates_with_hyphens() {
        for d in [
            "2027-03-14",
            "14-03-2027",
            "03-14-2027",
            "2027-03",
            "03-2027",
        ] {
            assert!(date_shape(d), "{d}");
        }
        for not in [
            "2027-0042",
            "4711-2027",
            "2027-13-01",
            "2027-03-32",
            "A1-2027",
            "12345",
            "99-99-2027",
        ] {
            assert!(!date_shape(not), "{not}");
        }
    }

    #[test]
    fn urls_are_marked() {
        let c = chars("see https://shop.example.com/order/12345 now www.example.com/x");
        let marks = mark_urls(&c, 8 * 1024);
        assert!(!marks[0] && marks[4] && marks[39] && !marks[41]);
        assert!(marks[c.len() - 1]);
    }
}
