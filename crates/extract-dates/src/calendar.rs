//! Proleptic Gregorian calendar arithmetic for checking written dates.

/// The earliest year read.
pub(crate) const MIN_YEAR: u16 = 1900;
/// The latest year read.
pub(crate) const MAX_YEAR: u16 = 2199;

/// The year is a leap year.
pub(crate) fn is_leap(year: u16) -> bool {
    (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
}

/// Days in a month, 0 for a month outside 1 to 12.
pub(crate) fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// The date exists and its year is in the range read.
pub(crate) fn is_valid(year: u16, month: u8, day: u8) -> bool {
    (MIN_YEAR..=MAX_YEAR).contains(&year) && day >= 1 && day <= days_in_month(year, month)
}

/// The weekday of a valid date, 1 (Monday) to 7 (Sunday).
pub(crate) fn weekday(year: u16, month: u8, day: u8) -> u8 {
    const OFFSETS: [u32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = u32::from(year) - u32::from(month < 3);
    let offset = OFFSETS
        .get(usize::from(month.saturating_sub(1)))
        .copied()
        .unwrap_or(0);
    let sunday_based = (y + y / 4 - y / 100 + y / 400 + offset + u32::from(day)) % 7;
    u8::try_from((sunday_based + 6) % 7 + 1).unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leap_years() {
        assert!(is_leap(2028));
        assert!(is_leap(2000));
        assert!(!is_leap(2100));
        assert!(!is_leap(2027));
    }

    #[test]
    fn month_lengths() {
        assert_eq!(days_in_month(2027, 2), 28);
        assert_eq!(days_in_month(2028, 2), 29);
        assert_eq!(days_in_month(2027, 4), 30);
        assert_eq!(days_in_month(2027, 12), 31);
        assert_eq!(days_in_month(2027, 13), 0);
        assert_eq!(days_in_month(2027, 0), 0);
    }

    #[test]
    fn validity() {
        assert!(is_valid(2027, 3, 5));
        assert!(is_valid(2028, 2, 29));
        assert!(!is_valid(2027, 2, 29));
        assert!(!is_valid(2027, 4, 31));
        assert!(!is_valid(2027, 13, 1));
        assert!(!is_valid(2027, 1, 0));
        assert!(!is_valid(1899, 1, 1));
        assert!(!is_valid(2200, 1, 1));
    }

    #[test]
    fn weekdays_of_known_dates() {
        assert_eq!(weekday(2000, 1, 1), 6);
        assert_eq!(weekday(2027, 3, 5), 5);
        assert_eq!(weekday(2026, 11, 25), 3);
        assert_eq!(weekday(2028, 2, 29), 2);
        assert_eq!(weekday(1900, 1, 1), 1);
        assert_eq!(weekday(2199, 12, 31), 2);
    }

    #[test]
    fn weekdays_advance_by_one_each_day() {
        let mut expected = weekday(1900, 1, 1);
        for year in MIN_YEAR..=MAX_YEAR {
            for month in 1..=12 {
                for day in 1..=days_in_month(year, month) {
                    assert_eq!(weekday(year, month, day), expected);
                    expected = expected % 7 + 1;
                }
            }
        }
    }
}
