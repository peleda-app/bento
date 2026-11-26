//! The number grammar of amounts: digit groups, group and decimal separators, minor units.

/// Most digits before the decimal separator.
pub(crate) const MAX_INTEGER_DIGITS: usize = 13;
/// Most minor-unit digits a currency may have.
pub(crate) const MAX_MINOR_DIGITS: u8 = 4;

/// The group and decimal separators a message or a language uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Convention {
    pub group: char,
    pub decimal: char,
}

impl Convention {
    /// `1,234.56`: English, Chinese, Japanese, Korean.
    pub(crate) const COMMA_GROUP: Self = Self {
        group: ',',
        decimal: '.',
    };
    /// `1.234,56`: German, Italian, Portuguese, Dutch, Turkish.
    pub(crate) const DOT_GROUP: Self = Self {
        group: '.',
        decimal: ',',
    };
    /// `1 234,56`: Russian, French, Polish, Ukrainian.
    pub(crate) const SPACE_GROUP: Self = Self {
        group: ' ',
        decimal: ',',
    };

    /// The convention whose decimal separator is `decimal`, read for a single `.` or `,`.
    pub(crate) fn of_decimal(decimal: char) -> Option<Self> {
        match decimal {
            '.' => Some(Self::COMMA_GROUP),
            ',' => Some(Self::DOT_GROUP),
            _ => None,
        }
    }
}

/// How the separators were read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reading {
    /// Digits only.
    Plain,
    /// Digit groups, no fraction.
    Grouped,
    /// A fraction after a decimal separator, no groups.
    Decimal,
    /// Digit groups and a fraction.
    GroupedDecimal,
}

/// What settled the reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Settled {
    /// The shape alone: two kinds of separators, a repeated separator, a space or an apostrophe,
    /// or a fraction that cannot be a digit group.
    Shape,
    /// The currency has no minor unit, so a separator can only group.
    MinorUnits,
    /// The message's or the language's convention.
    Convention,
}

/// A number read as an amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Parsed {
    /// The amount in minor units.
    pub minor: i64,
    pub reading: Reading,
    pub settled: Settled,
}

impl Parsed {
    /// The decimal separator this number shows by its shape alone: evidence of the message's
    /// convention.
    pub(crate) fn shown_decimal(&self, text: &[char]) -> Option<char> {
        let decimal = matches!(self.reading, Reading::Decimal | Reading::GroupedDecimal);
        if !decimal || self.settled != Settled::Shape {
            return None;
        }
        text.iter().rev().copied().find(|c| matches!(c, '.' | ','))
    }
}

/// Why a number is not an amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// Not digits and separators.
    Shape,
    /// More integer digits than an amount has.
    TooLong,
    /// A leading zero.
    LeadingZero,
    /// Digit groups of the wrong size.
    Grouping,
    /// A fraction with a number of digits other than the currency's minor units.
    Fraction,
    /// Separators of more than two kinds, or a space or apostrophe last.
    Mixed,
    /// A single `.` or `,` before three digits that could be a digit group or a fraction, with no
    /// hint to settle it.
    Ambiguous,
}

impl Refusal {
    /// The rule name.
    pub(crate) fn rule(self) -> &'static str {
        match self {
            Self::Shape => "shape",
            Self::TooLong => "too_long",
            Self::LeadingZero => "leading_zero",
            Self::Grouping => "grouping",
            Self::Fraction => "fraction",
            Self::Mixed => "mixed_separators",
            Self::Ambiguous => "ambiguous_separator",
        }
    }
}

fn first_group_ok(group: &[char], lakh: bool) -> bool {
    let max = if lakh { 2 } else { 3 };
    (1..=max).contains(&group.len()) && group.first() != Some(&'0')
}

fn integer_ok(digits: &[char]) -> Result<(), Refusal> {
    if digits.len() > MAX_INTEGER_DIGITS {
        Err(Refusal::TooLong)
    } else if digits.len() > 1 && digits.first() == Some(&'0') {
        Err(Refusal::LeadingZero)
    } else {
        Ok(())
    }
}

/// Groups after the first are three digits; with `lakh` (Indian grouping) the last is three and
/// the ones between are two.
fn groups_ok(groups: &[&[char]], lakh: bool) -> Result<(), Refusal> {
    let Some((first, rest)) = groups.split_first() else {
        return Err(Refusal::Shape);
    };
    let digits: usize = groups.iter().map(|g| g.len()).sum();
    if digits > MAX_INTEGER_DIGITS {
        return Err(Refusal::TooLong);
    }
    let western = first_group_ok(first, false) && rest.iter().all(|g| g.len() == 3);
    let indian = lakh
        && rest.len() >= 2
        && first_group_ok(first, true)
        && rest.last().is_some_and(|g| g.len() == 3)
        && rest
            .get(..rest.len() - 1)
            .is_some_and(|middle| middle.iter().all(|g| g.len() == 2));
    if western || indian {
        Ok(())
    } else {
        Err(Refusal::Grouping)
    }
}

fn value(groups: &[&[char]]) -> Option<i64> {
    let mut v: i64 = 0;
    for c in groups.iter().flat_map(|g| g.iter()) {
        v = v.checked_mul(10)?.checked_add(i64::from(c.to_digit(10)?))?;
    }
    Some(v)
}

fn scaled(whole: &[&[char]], fraction: &[char], minor: u8) -> Result<i64, Refusal> {
    let mut v = value(whole).ok_or(Refusal::TooLong)?;
    for _ in 0..minor {
        v = v.checked_mul(10).ok_or(Refusal::TooLong)?;
    }
    let f = value(&[fraction]).ok_or(Refusal::TooLong)?;
    v.checked_add(f).ok_or(Refusal::TooLong)
}

/// Reads `text` (ASCII digits separated by single `.`, `,`, space, `'` or `’`) as an amount of a
/// currency with `minor` minor-unit digits.
///
/// - Digits only: an integer without a leading zero.
/// - Two kinds of separators: the last one, a `.` or `,` appearing once, is the decimal
///   separator, followed by exactly `minor` digits; the other one groups.
/// - One kind, repeated, or a space or apostrophe: digit groups (a first group of 1 to 3 digits
///   without a leading zero, then groups of 3; Indian groups of 2 with `lakh`).
/// - A single `.` or `,`: a fraction when followed by exactly `minor` digits and no digit group
///   fits; a digit group when the currency has no minor unit; otherwise (three digits after it,
///   which may be a group or a three-digit price) only `hint` settles it, and without one the
///   number is [`Refusal::Ambiguous`].
///
/// Never panics; amounts beyond `MAX_INTEGER_DIGITS` integer digits are refused.
pub(crate) fn parse(
    text: &[char],
    minor: u8,
    hint: Option<Convention>,
    lakh: bool,
) -> Result<Parsed, Refusal> {
    if minor > MAX_MINOR_DIGITS {
        return Err(Refusal::Shape);
    }
    let mut groups: Vec<&[char]> = Vec::new();
    let mut seps: Vec<char> = Vec::new();
    let mut start = 0;
    for (i, &c) in text.iter().enumerate() {
        if c.is_ascii_digit() {
            continue;
        }
        let sep = match c {
            '\u{2019}' => '\'',
            ' ' | '\'' | '.' | ',' => c,
            _ => return Err(Refusal::Shape),
        };
        let group = text.get(start..i).unwrap_or_default();
        if group.is_empty() {
            return Err(Refusal::Shape);
        }
        groups.push(group);
        seps.push(sep);
        start = i + 1;
    }
    let tail = text.get(start..).unwrap_or_default();
    if tail.is_empty() {
        return Err(Refusal::Shape);
    }
    groups.push(tail);
    let units = |whole: &[&[char]], fraction: &[char]| scaled(whole, fraction, minor);
    let done = |minor: i64, reading: Reading, settled: Settled| -> Result<Parsed, Refusal> {
        Ok(Parsed {
            minor,
            reading,
            settled,
        })
    };

    let Some(&last) = seps.last() else {
        integer_ok(tail)?;
        return done(units(&[tail], &[])?, Reading::Plain, Settled::Shape);
    };
    let before_last = seps.get(..seps.len() - 1).unwrap_or_default();
    if before_last.iter().any(|&s| s != last) {
        let group = before_last.first().copied().unwrap_or(last);
        if !matches!(last, '.' | ',') || before_last.iter().any(|&s| s != group) {
            return Err(Refusal::Mixed);
        }
        let whole = groups.get(..groups.len() - 1).unwrap_or_default();
        groups_ok(whole, lakh)?;
        if minor == 0 || tail.len() != usize::from(minor) {
            return Err(Refusal::Fraction);
        }
        return done(units(whole, tail)?, Reading::GroupedDecimal, Settled::Shape);
    }
    if seps.len() >= 2 || matches!(last, ' ' | '\'') {
        groups_ok(&groups, lakh)?;
        return done(units(&groups, &[])?, Reading::Grouped, Settled::Shape);
    }

    let head = groups.first().copied().unwrap_or_default();
    let can_group = tail.len() == 3 && first_group_ok(head, false);
    let can_decimal = minor > 0 && tail.len() == usize::from(minor) && integer_ok(head).is_ok();
    let grouped = |settled| done(units(&[head, tail], &[])?, Reading::Grouped, settled);
    let decimal = |settled| done(units(&[head], tail)?, Reading::Decimal, settled);
    match (can_group, can_decimal) {
        (true, true) => match hint {
            Some(h) if h.decimal == last => decimal(Settled::Convention),
            Some(h) if h.group == last => grouped(Settled::Convention),
            _ => Err(Refusal::Ambiguous),
        },
        (true, false) if minor == 0 => grouped(Settled::MinorUnits),
        (true, false) => match hint {
            Some(h) if h.group == last => grouped(Settled::Convention),
            Some(h) if h.decimal == last => Err(Refusal::Fraction),
            _ => Err(Refusal::Ambiguous),
        },
        (false, true) => decimal(Settled::Shape),
        (false, false) if tail.len() == 3 => {
            Err(integer_ok(head).err().unwrap_or(Refusal::Grouping))
        }
        (false, false) => Err(Refusal::Fraction),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    fn read(s: &str, minor: u8, hint: Option<Convention>) -> Result<i64, Refusal> {
        parse(&chars(s), minor, hint, false).map(|p| p.minor)
    }

    #[test]
    fn plain_integers() {
        assert_eq!(read("5", 2, None), Ok(500));
        assert_eq!(read("0", 2, None), Ok(0));
        assert_eq!(read("1234", 0, None), Ok(1234));
        assert_eq!(read("007", 2, None), Err(Refusal::LeadingZero));
        assert_eq!(read("12345678901234", 2, None), Err(Refusal::TooLong));
    }

    #[test]
    fn two_kinds_of_separators() {
        assert_eq!(read("1.234,56", 2, None), Ok(123_456));
        assert_eq!(read("1,234.56", 2, None), Ok(123_456));
        assert_eq!(read("1 234,56", 2, None), Ok(123_456));
        assert_eq!(read("1'234.50", 2, None), Ok(123_450));
        assert_eq!(read("1\u{2019}234.50", 2, None), Ok(123_450));
        assert_eq!(read("12,345,678.90", 2, None), Ok(1_234_567_890));
        assert_eq!(read("1,234.5", 2, None), Err(Refusal::Fraction));
        assert_eq!(read("1,234.567", 3, None), Ok(1_234_567));
        assert_eq!(read("1,23.45", 2, None), Err(Refusal::Grouping));
        assert_eq!(read("1.234,56", 0, None), Err(Refusal::Fraction));
        assert_eq!(read("1,234 567", 2, None), Err(Refusal::Mixed));
        assert_eq!(read("1.234,567.89", 2, None), Err(Refusal::Mixed));
    }

    #[test]
    fn repeated_separators_and_spaces_group() {
        assert_eq!(read("1.234.567", 2, None), Ok(123_456_700));
        assert_eq!(read("1,234,567", 0, None), Ok(1_234_567));
        assert_eq!(read("45 000", 2, None), Ok(4_500_000));
        assert_eq!(read("1'234", 2, None), Ok(123_400));
        assert_eq!(read("12 50", 2, None), Err(Refusal::Grouping));
        assert_eq!(read("1.2.3", 2, None), Err(Refusal::Grouping));
        assert_eq!(read("192.168.0.1", 2, None), Err(Refusal::Grouping));
        assert_eq!(read("8 800 555 35 35", 2, None), Err(Refusal::Grouping));
        assert_eq!(read("0.500.000", 2, None), Err(Refusal::Grouping));
    }

    #[test]
    fn a_single_separator_before_two_digits_is_a_fraction() {
        assert_eq!(read("12,50", 2, None), Ok(1250));
        assert_eq!(read("12.50", 2, None), Ok(1250));
        assert_eq!(read("1234.56", 2, None), Ok(123_456));
        assert_eq!(read("0.99", 2, None), Ok(99));
        assert_eq!(read("12.5", 2, None), Err(Refusal::Fraction));
        assert_eq!(read("12.50", 0, None), Err(Refusal::Fraction));
    }

    #[test]
    fn a_single_separator_before_three_digits_needs_a_hint() {
        assert_eq!(read("1,234", 2, None), Err(Refusal::Ambiguous));
        assert_eq!(read("1.234", 2, None), Err(Refusal::Ambiguous));
        assert_eq!(read("1,234", 0, None), Ok(1234));
        assert_eq!(read("1,234", 2, Some(Convention::COMMA_GROUP)), Ok(123_400));
        assert_eq!(
            read("1,234", 2, Some(Convention::DOT_GROUP)),
            Err(Refusal::Fraction)
        );
        assert_eq!(read("1.234", 2, Some(Convention::DOT_GROUP)), Ok(123_400));
        assert_eq!(
            read("1.234", 2, Some(Convention::SPACE_GROUP)),
            Err(Refusal::Ambiguous)
        );
        assert_eq!(
            read("1,234", 2, Some(Convention::SPACE_GROUP)),
            Err(Refusal::Fraction)
        );
        assert_eq!(
            read("1234,567", 2, Some(Convention::COMMA_GROUP)),
            Err(Refusal::Grouping)
        );
        assert_eq!(
            read("0,500", 2, Some(Convention::COMMA_GROUP)),
            Err(Refusal::Grouping)
        );
    }

    #[test]
    fn three_minor_digits_are_ambiguous_without_a_hint() {
        assert_eq!(read("12.500", 3, None), Err(Refusal::Ambiguous));
        assert_eq!(read("12.500", 3, Some(Convention::COMMA_GROUP)), Ok(12_500));
        assert_eq!(
            read("12.500", 3, Some(Convention::DOT_GROUP)),
            Ok(12_500_000)
        );
        assert_eq!(read("0.500", 3, None), Ok(500));
    }

    #[test]
    fn indian_grouping_only_with_lakh() {
        let lakh = |s: &str| parse(&chars(s), 2, None, true).map(|p| p.minor);
        assert_eq!(lakh("1,23,456.00"), Ok(12_345_600));
        assert_eq!(lakh("12,34,56,789"), Ok(12_345_678_900));
        assert_eq!(lakh("1,234,567"), Ok(123_456_700));
        assert_eq!(read("1,23,456.00", 2, None), Err(Refusal::Grouping));
    }

    #[test]
    fn shape_errors() {
        assert_eq!(read("", 2, None), Err(Refusal::Shape));
        assert_eq!(read("1..2", 2, None), Err(Refusal::Shape));
        assert_eq!(read("1,", 2, None), Err(Refusal::Shape));
        assert_eq!(read("1-2", 2, None), Err(Refusal::Shape));
        assert_eq!(read("1", 5, None), Err(Refusal::Shape));
    }

    #[test]
    fn shown_decimal_only_from_the_shape() {
        let p = parse(&chars("12,50"), 2, None, false).unwrap();
        assert_eq!(p.shown_decimal(&chars("12,50")), Some(','));
        let p = parse(&chars("1,234"), 2, Some(Convention::COMMA_GROUP), false).unwrap();
        assert_eq!(p.shown_decimal(&chars("1,234")), None);
        let p = parse(&chars("1.234,56"), 2, None, false).unwrap();
        assert_eq!(p.shown_decimal(&chars("1.234,56")), Some(','));
    }
}
