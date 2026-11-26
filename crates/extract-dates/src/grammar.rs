//! Date, time and zone grammars over a part's folded text.

use bento_lexicon::{Concept, Hit};
use bento_text::is_word_char;

use crate::calendar;
use crate::data::Data;
use crate::part::Part;

/// Most month hits examined per part.
pub(crate) const MAX_MONTH_HITS: usize = 4_096;
/// Most characters between a date and the time that belongs to it.
pub(crate) const TIME_REACH: usize = 24;
const ORDINALS: [&str; 5] = ["st", "nd", "rd", "th", "er"];
const DASHES: [char; 3] = ['-', '\u{2013}', '\u{2014}'];

/// How a date is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Form {
    /// Year first: `2027-03-05`, `2027/03/05`, `2027.03.05`.
    YearFirst,
    /// Year last with this separator: `05.03.2027`, `05/03/2027`, `05-03-2027`.
    YearLast(char),
    /// A month name: `5 March 2027`, `March 5, 2027`, `5 марта 2027`.
    MonthName,
    /// `2027年3月5日`, `2027년 3월 5일`.
    Cjk,
}

impl Form {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::YearFirst => "year_first",
            Self::YearLast(_) => "numeric",
            Self::MonthName => "month_name",
            Self::Cjk => "cjk",
        }
    }

    /// Year last with `/` or `-`: written day first in some languages and month first in
    /// others.
    pub(crate) fn has_two_orders(self) -> bool {
        matches!(self, Self::YearLast('/' | '-'))
    }
}

/// Which number comes first in a year-last numeric date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Order {
    DayFirst,
    MonthFirst,
}

/// A date as written, before the checks that need the rest of the message.
#[derive(Debug, Clone)]
pub(crate) struct Raw {
    pub start: usize,
    pub end: usize,
    pub form: Form,
    pub year: u16,
    /// The valid readings as (order, month, day); two only for an ambiguous year-last date.
    pub readings: Vec<(Order, u8, u8)>,
    /// A year-last `/` or `-` date whose shape allows only one order.
    pub shows: Option<Order>,
}

/// A time of day as written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Time {
    pub start: usize,
    pub end: usize,
    pub hour: u8,
    pub minute: u8,
}

/// The value and count of the ASCII digits at `at`, reading at most `max + 1` so that a longer
/// run shows as a count above `max`.
fn digits_at(part: &Part<'_>, at: usize, max: usize) -> (u32, usize) {
    let mut value = 0u32;
    let mut n = 0;
    while n <= max {
        let Some(d) = part.norm(at + n).to_digit(10) else {
            break;
        };
        value = value * 10 + d;
        n += 1;
    }
    (value, n)
}

fn year_of(value: u32) -> Option<u16> {
    u16::try_from(value)
        .ok()
        .filter(|y| (calendar::MIN_YEAR..=calendar::MAX_YEAR).contains(y))
}

/// Year-first and year-last numeric dates, in text order. `log` gets a rule name per refused date
/// shape.
pub(crate) fn numeric(
    part: &Part<'_>,
    mut log: impl FnMut(&'static str, usize, usize),
) -> Vec<Raw> {
    let mut out: Vec<Raw> = Vec::new();
    let len = part.len();
    let mut last_end: Option<usize> = None;
    for i in 0..len {
        if !part.norm(i).is_ascii_digit() || part.norm_before(i).is_ascii_digit() {
            continue;
        }
        let (v0, n0) = digits_at(part, i, 4);
        let sep = part.norm(i + n0);
        if !matches!(sep, '.' | '/' | '-') {
            continue;
        }
        let (v1, n1) = digits_at(part, i + n0 + 1, 2);
        if part.norm(i + n0 + 1 + n1) != sep {
            continue;
        }
        let at2 = i + n0 + 1 + n1 + 1;
        let (v2, n2) = digits_at(part, at2, 4);
        let end = at2 + n2;
        let (form, year, a, b) = match (n0, n1, n2) {
            (4, 2, 2) => (Form::YearFirst, year_of(v0), v1, v2),
            (1 | 2, 1 | 2, 4) => (Form::YearLast(sep), year_of(v2), v0, v1),
            _ => continue,
        };
        let Some(year) = year else {
            log("year_range", i, end);
            continue;
        };
        if !numeric_bounded(part, i, end, sep, last_end) {
            log("boundary", i, end);
            continue;
        }
        let (a, b) = (u8::try_from(a).unwrap_or(0), u8::try_from(b).unwrap_or(0));
        let mut readings = Vec::new();
        let mut push = |order, month: u8, day: u8| {
            if calendar::is_valid(year, month, day)
                && !readings.iter().any(|&(_, m, d)| (m, d) == (month, day))
            {
                readings.push((order, month, day));
            }
        };
        match form {
            Form::YearFirst => push(Order::MonthFirst, a, b),
            Form::YearLast('.') => push(Order::DayFirst, b, a),
            _ => {
                push(Order::DayFirst, b, a);
                push(Order::MonthFirst, a, b);
            }
        }
        if readings.is_empty() {
            log("invalid_date", i, end);
            continue;
        }
        let shows = (form.has_two_orders() && readings.len() == 1 && a != b)
            .then(|| readings.first().map(|r| r.0))
            .flatten();
        last_end = Some(end);
        out.push(Raw {
            start: i,
            end,
            form,
            year,
            readings,
            shows,
        });
    }
    out
}

/// A numeric date stands alone: no letter or digit of a spaced script, path, reference or query
/// mark next to it, no digits joined to it, except a dash between two dates (a range).
fn numeric_bounded(
    part: &Part<'_>,
    start: usize,
    end: usize,
    sep: char,
    last_end: Option<usize>,
) -> bool {
    let before = part.norm_before(start);
    let before2 = start.checked_sub(1).map_or('\0', |i| part.norm_before(i));
    let after = part.norm(end);
    let after2 = part.norm(end + 1);
    let range_before = DASHES.contains(&before) && last_end == Some(start - 1);
    let refused_before = is_word_char(before)
        || matches!(
            before,
            '/' | '\\' | '_' | '#' | '№' | '+' | '@' | '=' | '&' | '%'
        )
        || (matches!(
            before,
            '.' | ',' | ':' | '\'' | '-' | '\u{2013}' | '\u{2212}'
        ) && before2.is_ascii_digit()
            && !range_before)
        || (matches!(before, '.' | '-' | '\u{2013}') && before2.is_alphabetic());
    let iso_time = matches!(after, 'T' | 't') && after2.is_ascii_digit();
    let range_after = DASHES.contains(&after) && sep != '-';
    let refused_after = (is_word_char(after) && !iso_time)
        || matches!(after, '/' | '\\' | '_' | '@' | '%')
        || (matches!(after, '.' | ',' | ':' | '\'' | '-' | '\u{2013}')
            && after2.is_ascii_digit()
            && !range_after);
    !(refused_before || refused_after)
}

/// The day before a month name: `5 March`, `5. März`, `5th of March`, `5 de marzo`, `05-Mar`.
fn day_before(part: &Part<'_>, month_start: usize) -> Option<(u8, usize, bool)> {
    let mut j = month_start;
    let dash = part.fold_before(j) == '-';
    if dash {
        j -= 1;
    } else if part.fold_before(j) == ' ' {
        j -= 1;
        let word = j
            .checked_sub(2)
            .map(|w| part.fold_slice(w, j))
            .unwrap_or_default();
        if (word == ['d', 'e'] || word == ['o', 'f'])
            && j.checked_sub(2).is_some_and(|w| part.fold_before(w) == ' ')
        {
            j -= 3;
        }
    } else {
        return None;
    }
    if !dash && part.fold_before(j) == '.' {
        j -= 1;
    }
    for ordinal in ORDINALS {
        let Some(s) = j.checked_sub(2) else {
            continue;
        };
        if part.fold_slice(s, j).iter().copied().eq(ordinal.chars())
            && part.norm_before(s).is_ascii_digit()
        {
            j = s;
            break;
        }
    }
    let end = j;
    let mut start = j;
    while start > 0 && end - start < 3 && part.norm_before(start).is_ascii_digit() {
        start -= 1;
    }
    if !(1..=2).contains(&(end - start)) {
        return None;
    }
    let (day, _) = digits_at(part, start, 2);
    if !day_bounded(part, start) {
        return None;
    }
    Some((u8::try_from(day).ok()?, start, dash))
}

/// Nothing joined before a day: no letter or digit, no joining mark right before more digits,
/// and no dash after a day number that makes it the end of a range (`5–7 March`,
/// `5 - 7 March`). A dash after a year (`5 March 2027 – 7 March 2027`) is allowed.
fn day_bounded(part: &Part<'_>, start: usize) -> bool {
    let before = part.norm_before(start);
    if is_word_char(before) || matches!(before, '/' | '\\' | '_' | '#' | '№' | '+' | '@' | '=') {
        return false;
    }
    let joined = DASHES.contains(&before) || matches!(before, '.' | ',' | ':' | '\'');
    if joined
        && start
            .checked_sub(1)
            .is_some_and(|k| part.norm_before(k).is_ascii_digit())
    {
        return false;
    }
    if before == ' ' && start >= 2 && DASHES.contains(&part.norm_before(start - 1)) {
        let mut m = start - 2;
        if part.norm_before(m) == ' ' {
            m -= 1;
        }
        let mut run = 0;
        while run < 3 && m > run && part.norm_before(m - run).is_ascii_digit() {
            run += 1;
        }
        if (1..=2).contains(&run) {
            return false;
        }
    }
    true
}

/// Four digits standing alone at `at`: no digit, letter, or joined digits after them; `2027г.`
/// is allowed.
fn year_at(part: &Part<'_>, at: usize) -> Option<(u16, usize)> {
    let (value, n) = digits_at(part, at, 4);
    if n != 4 {
        return None;
    }
    let end = at + 4;
    let after = part.fold(end);
    let after2 = part.fold(end + 1);
    let year_mark = after == 'г' && !is_word_char(after2);
    if (is_word_char(after) && !year_mark)
        || (matches!(after, '.' | ',' | ':' | '-' | '/' | '\u{2013}') && after2.is_ascii_digit())
    {
        return None;
    }
    Some((year_of(value)?, end))
}

/// The year after a month name in the day-first form: `March 2027`, `Mar. 2027`, `марта 2027`,
/// `marzo de 2027`, `Mar-2027` after a dash form.
fn year_after(part: &Part<'_>, month_end: usize, dash: bool) -> Option<(u16, usize)> {
    let mut k = month_end;
    if part.fold(k) == '.' {
        k += 1;
    }
    if dash {
        if part.fold(k) != '-' {
            return None;
        }
        k += 1;
    } else {
        if part.fold(k) == ',' {
            k += 1;
        }
        if part.fold(k) != ' ' {
            return None;
        }
        k += 1;
        if part.fold_slice(k, k + 3) == ['d', 'e', ' '] {
            k += 3;
        }
    }
    year_at(part, k)
}

/// The day and year after a month name in the month-first form: `March 5, 2027`,
/// `Mar 5 2027`, `March 5th, 2027`.
fn day_year_after(part: &Part<'_>, month_end: usize) -> Option<(u8, u16, usize)> {
    let mut k = month_end;
    if part.fold(k) == '.' {
        k += 1;
    }
    if part.fold(k) != ' ' {
        return None;
    }
    k += 1;
    let (day, n) = digits_at(part, k, 2);
    if !(1..=2).contains(&n) {
        return None;
    }
    k += n;
    for ordinal in ORDINALS.iter().take(4) {
        if part
            .fold_slice(k, k + 2)
            .iter()
            .copied()
            .eq(ordinal.chars())
        {
            k += 2;
            break;
        }
    }
    if part.fold(k) == ',' {
        k += 1;
    }
    if part.fold(k) != ' ' {
        return None;
    }
    let (year, end) = year_at(part, k + 1)?;
    Some((u8::try_from(day).ok()?, year, end))
}

/// Dates with a month name of the lexicon (`month` concept), in text order of their month hit.
pub(crate) fn month_names(
    part: &Part<'_>,
    data: &Data,
    mut log: impl FnMut(&'static str, usize, usize),
) -> Vec<Raw> {
    let mut out = Vec::new();
    let mut previous: Option<(u32, u32)> = None;
    for hit in part.hits.of(Concept::Month).iter().take(MAX_MONTH_HITS) {
        if previous == Some((hit.start, hit.end)) {
            continue;
        }
        previous = Some((hit.start, hit.end));
        let phrase = part.prepared.lexicon.phrase(hit.phrase);
        let (ms, me) = (hit.start as usize, hit.end as usize);
        if matches!(phrase, "年" | "년") {
            if let Some(raw) = cjk(part, ms) {
                out.push(raw);
            }
            continue;
        }
        let Some(&month) = data.months.get(&(hit.lang, phrase.to_string())) else {
            continue;
        };
        let day_first = day_before(part, ms).and_then(|(day, start, dash)| {
            year_after(part, me, dash).map(|(y, e)| (day, y, start, e))
        });
        let month_first =
            if part.norm_before(ms) == ' ' && part.norm_before(ms - 1).is_ascii_digit() {
                None
            } else {
                day_year_after(part, me).map(|(day, y, e)| (day, y, ms, e))
            };
        let (day, year, start, end) = match (day_first, month_first) {
            (Some(d), None) | (None, Some(d)) => d,
            (Some(_), Some(_)) => {
                log("ambiguous_form", ms, me);
                continue;
            }
            (None, None) => continue,
        };
        if !calendar::is_valid(year, month, day) {
            log("invalid_date", start, end);
            continue;
        }
        out.push(Raw {
            start,
            end,
            form: Form::MonthName,
            year,
            readings: vec![(Order::DayFirst, month, day)],
            shows: None,
        });
    }
    out
}

/// `2027年3月5日` or `2027년 3월 5일` around a year mark at `mark`.
fn cjk(part: &Part<'_>, mark: usize) -> Option<Raw> {
    let start = mark.checked_sub(4)?;
    let (year, n) = digits_at(part, start, 4);
    if n != 4 || part.norm_before(start).is_ascii_digit() || is_word_char(part.norm_before(start)) {
        return None;
    }
    let year = year_of(year)?;
    let mut k = mark + 1;
    if part.norm(k) == ' ' {
        k += 1;
    }
    let (month, n) = digits_at(part, k, 2);
    if !(1..=2).contains(&n) || !matches!(part.norm(k + n), '月' | '월') {
        return None;
    }
    k += n + 1;
    if part.norm(k) == ' ' {
        k += 1;
    }
    let (day, n) = digits_at(part, k, 2);
    if !(1..=2).contains(&n) || !matches!(part.norm(k + n), '日' | '일') {
        return None;
    }
    let end = k + n + 1;
    let (month, day) = (u8::try_from(month).ok()?, u8::try_from(day).ok()?);
    calendar::is_valid(year, month, day).then(|| Raw {
        start,
        end,
        form: Form::Cjk,
        year,
        readings: vec![(Order::DayFirst, month, day)],
        shows: None,
    })
}

/// `am`, `pm`, `a.m.` or `p.m.` at `at` as a whole word: `Some(true)` for afternoon, and the end.
fn meridiem(part: &Part<'_>, at: usize) -> Option<(bool, usize)> {
    for (text, pm) in [("a.m.", false), ("p.m.", true), ("am", false), ("pm", true)] {
        let end = at + text.chars().count();
        if part.fold_slice(at, end).iter().copied().eq(text.chars())
            && !is_word_char(part.fold(end))
        {
            return Some((pm, end));
        }
    }
    None
}

/// Times of day in text order: `14:30`, `9:05:10`, `2:30 pm`, `2 pm`, `11 a.m.`.
pub(crate) fn times(part: &Part<'_>) -> Vec<Time> {
    let mut out = Vec::new();
    for i in 0..part.len() {
        let c = part.norm(i);
        let before = part.norm_before(i);
        if !c.is_ascii_digit() || before.is_ascii_digit() || matches!(before, ':' | '.' | ',') {
            continue;
        }
        let iso = matches!(before, 'T' | 't') && part.norm_before(i - 1).is_ascii_digit();
        if is_word_char(before) && !iso {
            continue;
        }
        let (hour, nh) = digits_at(part, i, 2);
        if !(1..=2).contains(&nh) {
            continue;
        }
        let mut k = i + nh;
        let mut minute = None;
        if part.norm(k) == ':' {
            let (m, nm) = digits_at(part, k + 1, 2);
            if nm != 2 {
                continue;
            }
            minute = Some(m);
            k += 3;
            if part.norm(k) == ':' {
                let (_, ns) = digits_at(part, k + 1, 2);
                if ns == 2 {
                    k += 3;
                }
            }
            if part.norm(k).is_ascii_digit()
                || (part.norm(k) == ':' && part.norm(k + 1).is_ascii_digit())
            {
                continue;
            }
        }
        let gap = usize::from(part.norm(k) == ' ');
        let meridiem = meridiem(part, k + gap);
        let (hour, end) = match meridiem {
            Some((pm, end)) => {
                if !(1..=12).contains(&hour) {
                    continue;
                }
                (hour % 12 + if pm { 12 } else { 0 }, end)
            }
            None if minute.is_some() && hour < 24 => (hour, k),
            None => continue,
        };
        let minute = minute.unwrap_or(0);
        if minute >= 60 {
            continue;
        }
        out.push(Time {
            start: i,
            end,
            hour: u8::try_from(hour).unwrap_or(0),
            minute: u8::try_from(minute).unwrap_or(0),
        });
    }
    out
}

/// A weekday hit next to `[start, end)`: right before it across at most three spaces, commas,
/// dots or brackets, or right after it across at most three spaces, commas, brackets or dashes.
/// Returns the weekday numbers found (1 = Monday).
pub(crate) fn weekdays_next_to(part: &Part<'_>, data: &Data, start: usize, end: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let low = start.saturating_sub(3 + part.prepared.lexicon.max_phrase_chars());
    for hit in part.hits.overlapping(Concept::Weekday, low, end + 4) {
        let (s, e) = (hit.start as usize, hit.end as usize);
        let adjacent = if e <= start {
            start - e <= 3
                && part
                    .fold_slice(e, start)
                    .iter()
                    .all(|c| matches!(c, ' ' | ',' | '.' | '(' | ')'))
        } else if s >= end {
            s - end <= 3
                && part
                    .fold_slice(end, s)
                    .iter()
                    .all(|c| matches!(c, ' ' | ',' | '(' | '-' | '\u{2013}'))
        } else {
            false
        };
        if !adjacent {
            continue;
        }
        if let Some(&n) = weekday_number(part, data, hit) {
            out.push(n);
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

fn weekday_number<'d>(part: &Part<'_>, data: &'d Data, hit: Hit) -> Option<&'d u8> {
    let phrase = part.prepared.lexicon.phrase(hit.phrase);
    data.weekdays.get(&(hit.lang, phrase.to_string()))
}

/// The folded position where a time after the date at `end` would start: past spaces,
/// punctuation, a weekday and the table's connector words, within [`TIME_REACH`] characters on
/// the same line. `Some((at, iso))`, `iso` when the time follows a `T`.
pub(crate) fn time_start_after(part: &Part<'_>, data: &Data, end: usize) -> Option<(usize, bool)> {
    if matches!(part.norm(end), 'T' | 't') && part.norm(end + 1).is_ascii_digit() {
        return Some((end + 1, true));
    }
    let limit = end + TIME_REACH;
    let mut k = end;
    'scan: while k < limit {
        let c = part.fold(k);
        if c.is_ascii_digit() {
            return Some((k, false));
        }
        if c == '\n' || c == '\0' {
            return None;
        }
        if c.is_whitespace()
            || matches!(
                c,
                ',' | '-' | '\u{2013}' | '\u{2014}' | '|' | '@' | '(' | ')' | '/'
            )
        {
            k += 1;
            continue;
        }
        if let Some(hit) = part
            .hits
            .overlapping(Concept::Weekday, k, k + 1)
            .find(|h| h.start as usize == k)
        {
            k = hit.end as usize;
            continue;
        }
        if !is_word_char(part.fold_before(k)) {
            for connector in &data.connectors {
                let e = k + connector.len();
                if part.fold_slice(k, e) == connector.as_slice() && !is_word_char(part.fold(e)) {
                    k = e;
                    continue 'scan;
                }
            }
        }
        return None;
    }
    None
}

/// A time ending right before `start`, across at most three spaces or commas on the same line.
pub(crate) fn time_before(part: &Part<'_>, times: &[Time], start: usize) -> Option<Time> {
    let i = times.partition_point(|t| t.end <= start);
    let t = *times.get(i.checked_sub(1)?)?;
    let gap = part.fold_slice(t.end, start);
    (gap.len() <= 3 && gap.iter().all(|c| matches!(c, ' ' | ','))).then_some(t)
}

/// A time zone written right after a time ending at `end`: `Z` (as `UTC`), a zone name of the
/// table in capitals with an optional offset for `UTC` and `GMT` (`UTC+3`, `GMT-05:00`), an alias
/// (`мск`), or, after one space or right after an ISO time, a bare offset (`+0300`, `+03:00`).
/// Returns the zone as ASCII and its end.
pub(crate) fn zone_after(
    part: &Part<'_>,
    data: &Data,
    end: usize,
    iso: bool,
) -> Option<(String, usize)> {
    if part.norm(end) == 'Z' && !is_word_char(part.norm(end + 1)) {
        return Some(("UTC".into(), end + 1));
    }
    let mut k = end;
    let spaced = part.norm(k) == ' ';
    if spaced {
        k += 1;
    }
    if part.norm(k) == '(' {
        k += 1;
    }
    if (spaced || iso)
        && let Some((offset, e)) = offset_at(part, k, true)
    {
        return Some((offset, e));
    }
    let mut w = k;
    while w < k + 5 && part.norm(w).is_ascii_uppercase() {
        w += 1;
    }
    if w > k && !part.norm(w).is_ascii_uppercase() && !is_word_char(part.norm_before(k)) {
        let name: String = (k..w).map(|i| part.norm(i)).collect();
        if data.zones.contains(&name) {
            if data.offsets.contains(&name)
                && let Some((offset, e)) = offset_at(part, w, false)
            {
                return Some((format!("{name}{offset}"), e));
            }
            if !is_word_char(part.norm(w)) {
                return Some((name, w));
            }
        }
    }
    for (phrase, zone) in &data.aliases {
        let e = k + phrase.len();
        if part.fold_slice(k, e) == phrase.as_slice()
            && !is_word_char(part.fold(e))
            && !is_word_char(part.fold_before(k))
        {
            return Some((zone.clone(), e));
        }
    }
    None
}

/// A signed offset at `at`: `+3`, `-05:00`, `+0530`. With `strict`, only `HHMM` or `HH:MM`.
fn offset_at(part: &Part<'_>, at: usize, strict: bool) -> Option<(String, usize)> {
    let sign = match part.norm(at) {
        '+' => '+',
        '-' | '\u{2212}' => '-',
        _ => return None,
    };
    let (h, nh) = digits_at(part, at + 1, 4);
    let mut k = at + 1 + nh;
    let (hours, minutes) = match nh {
        4 => (h / 100, Some(h % 100)),
        1 | 2 if part.norm(k) == ':' => {
            let (m, nm) = digits_at(part, k + 1, 2);
            if nm != 2 {
                return None;
            }
            k += 3;
            (h, Some(m))
        }
        1 | 2 if !strict => (h, None),
        _ => return None,
    };
    if strict && nh == 1 {
        return None;
    }
    if hours > 14
        || minutes.is_some_and(|m| m >= 60)
        || part.norm(k).is_ascii_digit()
        || is_word_char(part.norm(k))
    {
        return None;
    }
    let written: String = (at..k)
        .map(|i| if i == at { sign } else { part.norm(i) })
        .collect();
    Some((written, k))
}
