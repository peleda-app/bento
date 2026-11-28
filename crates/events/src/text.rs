use serde::{Deserialize, Serialize};

use crate::data::{Data, Phrase, starts_with, words};
use crate::{MAX_LINE_CHARS, Zone};

/// A wall-clock hour and minute.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ClockTime {
    /// 0 to 23.
    pub hour: u8,
    /// 0 to 59.
    pub minute: u8,
}

const MAX_OFFSET_MINUTES: i32 = 14 * 60;
const MAX_LABEL_CHARS: usize = 40;
const ABBREVIATIONS: [&str; 37] = [
    "UTC", "GMT", "CET", "CEST", "EET", "EEST", "WET", "WEST", "MSK", "BST", "IST", "EST", "EDT",
    "CST", "CDT", "MST", "MDT", "PST", "PDT", "AKST", "AKDT", "HST", "JST", "KST", "HKT", "SGT",
    "AEST", "AEDT", "ACST", "ACDT", "AWST", "NZST", "NZDT", "ET", "CT", "MT", "PT",
];

/// Reads a clock time at the start of `s`: `H:MM` or `HH:MM` (`.` also separates), optionally
/// `:SS`, optionally followed by `am`, `pm`, `a.m.` or `p.m.` after at most one space. Returns
/// the time and the bytes read. A 12-hour time needs an hour of 1 to 12; a 24-hour time an hour
/// below 24. Never panics; reads at most 16 bytes.
pub fn parse_clock(s: &str) -> Option<(ClockTime, usize)> {
    let b = s.as_bytes();
    let digit = |i: usize| b.get(i).filter(|c| c.is_ascii_digit()).map(|c| c - b'0');
    let h1 = digit(0)?;
    let (hour, mut i) = match digit(1) {
        Some(h2) => (h1 * 10 + h2, 2),
        None => (h1, 1),
    };
    if !matches!(b.get(i), Some(b':' | b'.')) {
        return None;
    }
    let minute = digit(i + 1)? * 10 + digit(i + 2)?;
    i += 3;
    if digit(i).is_some() {
        return None;
    }
    if b.get(i) == Some(&b':') && digit(i + 1).is_some() {
        digit(i + 2)?;
        i += 3;
        if digit(i).is_some() {
            return None;
        }
    }
    if minute > 59 {
        return None;
    }
    let mut j = i;
    if b.get(j) == Some(&b' ') {
        j += 1;
    }
    let rest = s.get(j..).unwrap_or_default();
    let lower: String = rest
        .chars()
        .take(4)
        .collect::<String>()
        .to_ascii_lowercase();
    let meridiem = ["a.m.", "p.m.", "am", "pm"]
        .iter()
        .find(|m| lower.starts_with(**m))
        .filter(|m| {
            rest.get(m.len()..)
                .and_then(|r| r.chars().next())
                .is_none_or(|c| !c.is_alphanumeric())
        });
    let hour = match meridiem {
        Some(m) => {
            if !(1..=12).contains(&hour) {
                return None;
            }
            i = j + m.len();
            let pm = m.starts_with('p');
            match (hour, pm) {
                (12, false) => 0,
                (12, true) => 12,
                (h, true) => h + 12,
                (h, false) => h,
            }
        }
        None if hour < 24 => hour,
        None => return None,
    };
    Some((ClockTime { hour, minute }, i))
}

/// Reads a zone as written in text: `Z`, `UTC`, `GMT` give [`Zone::Utc`]; `UTC+3`,
/// `GMT-05:30`, `+0300`, `-05:00` give [`Zone::Offset`] when the offset is at most ±14:00 in
/// quarter hours; one of the abbreviations `bento-extract-dates` reads (`CET`, `MSK`, `IST`, ...)
/// gives [`Zone::Abbreviation`]; anything else `None`. Never panics.
pub fn parse_zone(s: &str) -> Option<Zone> {
    if matches!(s, "Z" | "UTC" | "GMT") {
        return Some(Zone::Utc);
    }
    let offset = s
        .strip_prefix("UTC")
        .or_else(|| s.strip_prefix("GMT"))
        .unwrap_or(s);
    if let Some(m) = parse_offset(offset) {
        return Some(if m == 0 {
            Zone::Utc
        } else {
            Zone::Offset {
                minutes: i16::try_from(m).ok()?,
            }
        });
    }
    ABBREVIATIONS.contains(&s).then(|| Zone::Abbreviation {
        abbr: s.to_string(),
    })
}

fn parse_offset(s: &str) -> Option<i32> {
    let (sign, rest) = match s.as_bytes().first()? {
        b'+' => (1, s.get(1..)?),
        b'-' | 0xE2 => {
            let rest = s.strip_prefix('-').or_else(|| s.strip_prefix('\u{2212}'))?;
            (-1, rest)
        }
        _ => return None,
    };
    if rest.is_empty() || rest.len() > 5 {
        return None;
    }
    let (h, m) = match rest.split_once(':') {
        Some((h, m)) => (h, m),
        None if rest.len() > 2 => (rest.get(..rest.len() - 2)?, rest.get(rest.len() - 2..)?),
        None => (rest, "0"),
    };
    let all_digits =
        |x: &str| !x.is_empty() && x.len() <= 2 && x.bytes().all(|b| b.is_ascii_digit());
    if !all_digits(h) || !all_digits(m) {
        return None;
    }
    let h: i32 = h.parse().ok()?;
    let m: i32 = m.parse().ok()?;
    if m % 15 != 0 || m > 45 {
        return None;
    }
    let total = h * 60 + m;
    (total <= MAX_OFFSET_MINUTES).then_some(sign * total)
}

/// What kind of labelled line a line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Label {
    Title,
    When,
    Place,
}

/// A labelled line `label: value`: its kind, the value and where the value starts in the
/// block, in characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Labelled {
    pub label: Label,
    pub value: String,
    pub start: usize,
    pub end: usize,
}

fn matches_label(words: &[String], phrases: &[Phrase]) -> bool {
    phrases
        .iter()
        .any(|p| p.len() == words.len() && starts_with(words, 0, p))
}

/// The labelled lines of one block, in order. A line is labelled when the text before its first
/// `:` is at most 40 characters and folds to exactly one phrase of a label list, and the text
/// after it is not empty. Lines longer than [`MAX_LINE_CHARS`] are skipped.
pub(crate) fn labelled_lines(data: &Data, text: &str, budget: &mut usize) -> Vec<Labelled> {
    let mut out = Vec::new();
    let mut offset = 0usize;
    for line in text.split('\n') {
        let chars = line.chars().count();
        let line_start = offset;
        offset += chars + 1;
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        if chars > MAX_LINE_CHARS {
            continue;
        }
        let Some((head, value)) = line.split_once([':', '：']) else {
            continue;
        };
        if head.chars().count() > MAX_LABEL_CHARS {
            continue;
        }
        let w = words(head);
        let label = if w.is_empty() {
            continue;
        } else if matches_label(&w, &data.when) {
            Label::When
        } else if matches_label(&w, &data.place) {
            Label::Place
        } else if matches_label(&w, &data.title) {
            Label::Title
        } else {
            continue;
        };
        let lead = value.chars().take_while(|c| c.is_whitespace()).count();
        let trimmed = value.trim();
        if trimmed.is_empty() {
            continue;
        }
        let start = line_start + head.chars().count() + 1 + lead;
        out.push(Labelled {
            label,
            value: trimmed.to_string(),
            start,
            end: start + trimmed.chars().count(),
        });
    }
    out
}

const RANGE_WORDS: [&str; 8] = ["to", "until", "till", "до", "по", "bis", "à", "hasta"];
const DASHES: [char; 5] = ['-', '\u{2010}', '\u{2013}', '\u{2014}', '\u{2212}'];

/// The token after one space at the start of `s` when it is written like an offset zone (`UTC`,
/// `GMT`, `+`, `-` first) or is a known abbreviation: at most 12 ASCII letters, digits, `+`, `-`
/// and `:`.
pub(crate) fn zone_token(s: &str) -> Option<String> {
    let z = s.strip_prefix(' ')?;
    let token: String = z
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | ':'))
        .take(12)
        .collect();
    let offset_like = token.starts_with("UTC")
        || token.starts_with("GMT")
        || token.starts_with('+')
        || (token.starts_with('-') && token.len() > 1);
    (offset_like || ABBREVIATIONS.contains(&token.as_str())).then_some(token)
}

/// The end of a time range written right after a start: past spaces, one dash or range word
/// and spaces, a clock time, and optionally one space and a zone token ([`zone_token`], not
/// checked). `rest` is the text of the line after the start.
pub(crate) fn range_end(rest: &str) -> Option<(ClockTime, Option<String>)> {
    let s = rest.trim_start_matches([' ', '\u{a0}']);
    let s = if let Some(first) = s.chars().next().filter(|c| DASHES.contains(c)) {
        s.get(first.len_utf8()..)?
    } else {
        let word: String = s.chars().take_while(|c| c.is_alphabetic()).collect();
        let lower = word.to_lowercase();
        if word.is_empty() || !RANGE_WORDS.contains(&lower.as_str()) {
            return None;
        }
        s.get(word.len()..)?
    };
    let s = s.trim_start_matches([' ', '\u{a0}']);
    let (end, used) = parse_clock(s)?;
    let after = s.get(used..).unwrap_or_default();
    Some((end, zone_token(after)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::embedded;
    use proptest::prelude::*;

    fn t(hour: u8, minute: u8) -> ClockTime {
        ClockTime { hour, minute }
    }

    #[test]
    fn clocks() {
        assert_eq!(parse_clock("10:30"), Some((t(10, 30), 5)));
        assert_eq!(parse_clock("9.05 pm"), Some((t(21, 5), 7)));
        assert_eq!(parse_clock("12:00 am,"), Some((t(0, 0), 8)));
        assert_eq!(parse_clock("12:15pm"), Some((t(12, 15), 7)));
        assert_eq!(parse_clock("08:00:30 x"), Some((t(8, 0), 8)));
        assert_eq!(parse_clock("08:00 amber"), Some((t(8, 0), 5)));
        for bad in [
            "24:00", "13:00 pm", "0:00 am", "10:60", "10:305", "1030", ":30", "", "10:3",
        ] {
            assert_eq!(parse_clock(bad), None, "{bad}");
        }
    }

    #[test]
    fn zones() {
        assert_eq!(parse_zone("UTC"), Some(Zone::Utc));
        assert_eq!(parse_zone("UTC+0"), Some(Zone::Utc));
        assert_eq!(parse_zone("UTC+3"), Some(Zone::Offset { minutes: 180 }));
        assert_eq!(
            parse_zone("GMT-05:30"),
            Some(Zone::Offset { minutes: -330 })
        );
        assert_eq!(parse_zone("+0545"), Some(Zone::Offset { minutes: 345 }));
        assert_eq!(parse_zone("UTC+14"), Some(Zone::Offset { minutes: 840 }));
        assert_eq!(
            parse_zone("MSK"),
            Some(Zone::Abbreviation { abbr: "MSK".into() })
        );
        for bad in [
            "UTC+15", "+1407", "+14:30", "-25", "msk", "ABCDEF", "BER", "+", "UTC+", "+0:7",
        ] {
            assert_eq!(parse_zone(bad), None, "{bad}");
        }
    }

    #[test]
    fn labels_and_ranges() {
        let data = embedded().unwrap();
        let mut budget = 100;
        let lines = labelled_lines(
            &data,
            "Hello\nWhen: 14 March 2027 10:00–11:30 CET\nМесто:  Переговорная 4\nNote: x",
            &mut budget,
        );
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].label, Label::When);
        assert_eq!(lines[0].start, 12);
        assert_eq!(lines[1].label, Label::Place);
        assert_eq!(lines[1].value, "Переговорная 4");
        assert_eq!(budget, 96);
        assert_eq!(
            range_end("–11:30 CET, room 4"),
            Some((t(11, 30), Some("CET".into())))
        );
        assert_eq!(range_end(" to 3:00 pm"), Some((t(15, 0), None)));
        assert_eq!(range_end(" до 12:00"), Some((t(12, 0), None)));
        assert_eq!(range_end(" and 12:00"), None);
        assert_eq!(range_end(", 12:00"), None);
        assert_eq!(
            range_end("-11:00 UTC+15"),
            Some((t(11, 0), Some("UTC+15".into())))
        );
        assert_eq!(range_end("-11:00 BER"), Some((t(11, 0), None)));
        assert_eq!(zone_token(" -"), None);
        assert_eq!(zone_token(" MSK,"), Some("MSK".into()));
    }

    proptest! {
        #[test]
        fn readers_never_panic(s in "\\PC{0,40}") {
            let _ = parse_clock(&s);
            let _ = parse_zone(&s);
            let _ = range_end(&s);
            let data = embedded().unwrap();
            let mut budget = 10;
            for l in labelled_lines(&data, &s, &mut budget) {
                prop_assert!(l.start <= l.end);
                prop_assert!(l.end <= s.chars().count());
            }
        }

        #[test]
        fn clocks_are_in_range(s in "[0-9]{1,2}[:.][0-9]{2}( ?[ap]\\.?m\\.?)?") {
            if let Some((c, used)) = parse_clock(&s) {
                prop_assert!(c.hour < 24 && c.minute < 60);
                prop_assert!(used <= s.len());
            }
        }
    }
}
