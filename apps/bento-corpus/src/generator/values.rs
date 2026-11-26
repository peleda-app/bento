//! Invented values: codes, references, amounts, dates, phone numbers and tracking numbers with
//! their check digits computed here, independently of `extract-parcel`.

use super::Lang;
use crate::rng::SplitMix64;

fn digits(rng: &mut SplitMix64, n: usize) -> String {
    (0..n)
        .map(|_| char::from(b'0' + u8::try_from(rng.below(10)).unwrap_or(0)))
        .collect()
}

fn from_alphabet(rng: &mut SplitMix64, alphabet: &[u8], n: usize) -> String {
    (0..n).map(|_| char::from(*rng.pick(alphabet))).collect()
}

const UPPER: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
const PNR: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// A code as written and as bento reports it.
#[derive(Debug, Clone)]
pub(crate) struct Code {
    pub written: String,
    pub value: String,
}

/// A one-time code: mostly six digits, sometimes 4, 5, 7 or 8 digits, `ddd ddd`, `ddd-ddd` or
/// letters and digits. Never a year-like four-digit value and never one repeated digit.
pub(crate) fn code(rng: &mut SplitMix64) -> Code {
    loop {
        let roll = rng.below(100);
        let (written, value) = match roll {
            0..=54 => {
                let d = digits(rng, 6);
                (d.clone(), d)
            }
            55..=62 => {
                let d = digits(rng, 4);
                (d.clone(), d)
            }
            63..=68 => {
                let d = digits(rng, 5);
                (d.clone(), d)
            }
            69..=74 => {
                let d = digits(rng, 8);
                (d.clone(), d)
            }
            75..=84 => {
                let d = digits(rng, 6);
                (format!("{} {}", &d[..3], &d[3..]), d)
            }
            85..=92 => {
                let d = digits(rng, 6);
                (format!("{}-{}", &d[..3], &d[3..]), d)
            }
            _ => {
                let mut s = from_alphabet(rng, b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789", 6);
                if !s.bytes().any(|b| b.is_ascii_digit()) {
                    s.replace_range(2..3, "7");
                }
                if !s.bytes().any(|b| b.is_ascii_uppercase()) {
                    s.replace_range(0..1, "K");
                }
                (s.clone(), s)
            }
        };
        let year_like = value.len() == 4 && (value.starts_with("19") || value.starts_with("20"));
        let repeated = value.bytes().all(|b| Some(&b) == value.as_bytes().first());
        if !year_like && !repeated {
            return Code { written, value };
        }
    }
}

/// Six digits written in full-width forms.
pub(crate) fn fullwidth(value: &str) -> String {
    value
        .chars()
        .map(|c| match c.to_digit(10) {
            Some(d) => char::from_u32(0xFF10 + d).unwrap_or(c),
            None => c,
        })
        .collect()
}

/// A promotion code: letters and digits, or digits only.
pub(crate) fn promo(rng: &mut SplitMix64) -> String {
    const WORDS: &[&str] = &[
        "SAVE", "SPRING", "WINTER", "WELCOME", "EXTRA", "HELLO", "BONUS", "FRIENDS", "AUTUMN",
    ];
    match rng.below(3) {
        0 => format!("{}{}", rng.pick(WORDS), rng.range(10, 40)),
        1 => digits(rng, 6),
        _ => format!("{}{}", from_alphabet(rng, UPPER, 3), digits(rng, 3)),
    }
}

/// An order number as written and as a label value.
pub(crate) fn order_number(rng: &mut SplitMix64, initials: &str) -> String {
    match rng.below(4) {
        0 => format!("{initials}-{}", digits(rng, 6)),
        1 => format!("{}{}", rng.range(1, 9), digits(rng, 6)),
        2 => format!(
            "{}{}",
            initials.chars().next().unwrap_or('W'),
            digits(rng, 8)
        ),
        _ => format!("{}-{}-{}", digits(rng, 3), digits(rng, 4), digits(rng, 4)),
    }
}

/// An airline record locator: six of `A-Z` (no `I`, `O`) and `2-9`, at least one digit.
pub(crate) fn pnr(rng: &mut SplitMix64) -> String {
    let mut s = from_alphabet(rng, PNR, 6);
    if !s.bytes().any(|b| b.is_ascii_digit()) {
        s.replace_range(3..4, "4");
    }
    if !s.bytes().any(|b| b.is_ascii_uppercase()) {
        s.replace_range(1..2, "Q");
    }
    s
}

/// A 13-digit e-ticket number.
pub(crate) fn ticket(rng: &mut SplitMix64) -> String {
    format!("{}{}", rng.pick(&["900", "901", "999"]), digits(rng, 10))
}

/// An invoice number.
pub(crate) fn invoice(rng: &mut SplitMix64) -> String {
    match rng.below(2) {
        0 => format!("INV-{}", digits(rng, 6)),
        _ => format!("RF-2027-{}", digits(rng, 5)),
    }
}

/// A hotel or rental confirmation number.
pub(crate) fn confirmation(rng: &mut SplitMix64, initials: &str) -> String {
    format!("{initials}{}", digits(rng, 8))
}

/// A card tail.
pub(crate) fn card_tail(rng: &mut SplitMix64) -> String {
    loop {
        let d = digits(rng, 4);
        if !(d.starts_with("19") || d.starts_with("20")) {
            return d;
        }
    }
}

/// A phone number in the reserved fictional ranges, as written.
pub(crate) fn phone(rng: &mut SplitMix64, lang: Lang) -> String {
    match lang {
        Lang::En => format!("+1 555 010 {}", digits(rng, 4)),
        Lang::Ru => format!(
            "+7 000 {}-{}-{}",
            digits(rng, 3),
            digits(rng, 2),
            digits(rng, 2)
        ),
    }
}

/// An amount of money.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Money {
    pub minor: i64,
    pub currency: &'static str,
}

/// A random amount for the language: USD, EUR or GBP in English, RUB, EUR or USD in Russian.
pub(crate) fn money(rng: &mut SplitMix64, lang: Lang, lo: u32, hi: u32) -> Money {
    let currency = match lang {
        Lang::En => *rng.pick(&["USD", "EUR", "GBP", "USD"]),
        Lang::Ru => *rng.pick(&["RUB", "RUB", "EUR", "USD"]),
    };
    let scale = if currency == "RUB" { 80 } else { 1 };
    let units = i64::from(rng.range(lo, hi)) * scale;
    let cents = if currency == "RUB" && rng.chance(600) {
        0
    } else {
        i64::from(*rng.pick(&[0u32, 0, 50, 90, 99, 49, 25]))
    };
    Money {
        minor: units * 100 + cents,
        currency,
    }
}

fn group(units: i64, sep: &str) -> String {
    let s = units.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push_str(sep);
        }
        out.push(c);
    }
    out
}

/// Writes an amount in a form the language uses.
pub(crate) fn fmt_money(rng: &mut SplitMix64, lang: Lang, m: Money) -> String {
    let units = m.minor / 100;
    let cents = m.minor % 100;
    match lang {
        Lang::En => {
            let n = format!("{}.{cents:02}", group(units, ","));
            let sym = match m.currency {
                "USD" => "$",
                "EUR" => "€",
                "GBP" => "£",
                _ => "",
            };
            match rng.below(3) {
                0 | 1 if !sym.is_empty() => format!("{sym}{n}"),
                _ => format!("{n} {}", m.currency),
            }
        }
        Lang::Ru => {
            let sep = if rng.chance(500) { "\u{a0}" } else { " " };
            let n = if cents == 0 && m.currency == "RUB" && rng.chance(500) {
                group(units, sep)
            } else {
                format!("{},{cents:02}", group(units, sep))
            };
            match m.currency {
                "RUB" => match rng.below(3) {
                    0 => format!("{n} руб."),
                    _ => format!("{n} ₽"),
                },
                "EUR" if rng.chance(500) => format!("{n} €"),
                "USD" if rng.chance(500) => format!("{n} $"),
                c => format!("{n} {c}"),
            }
        }
    }
}

/// A calendar date with an optional time.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Date {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub time: Option<(u8, u8)>,
}

/// A date in 2027, with a time when `with_time`.
pub(crate) fn date(rng: &mut SplitMix64, with_time: bool) -> Date {
    Date {
        year: 2027,
        month: u8::try_from(rng.range(1, 12)).unwrap_or(1),
        day: u8::try_from(rng.range(1, 28)).unwrap_or(1),
        time: with_time.then(|| {
            (
                u8::try_from(rng.range(6, 22)).unwrap_or(9),
                u8::try_from(rng.range(0, 11) * 5).unwrap_or(0),
            )
        }),
    }
}

/// The date `days` after `d` (at most 28 days later), keeping the time.
pub(crate) fn later(d: Date, days: u8) -> Date {
    let mut day = d.day + days;
    let mut month = d.month;
    let mut year = d.year;
    if day > 28 {
        day -= 28;
        month += 1;
        if month > 12 {
            month = 1;
            year += 1;
        }
    }
    Date {
        year,
        month,
        day,
        time: d.time,
    }
}

/// 0 for Sunday through 6 for Saturday (Sakamoto's method).
pub(crate) fn weekday(d: Date) -> usize {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let mut y = i32::from(d.year);
    let m = usize::from(d.month);
    if m < 3 {
        y -= 1;
    }
    let w = (y + y / 4 - y / 100 + y / 400 + T[m - 1] + i32::from(d.day)) % 7;
    usize::try_from(w).unwrap_or(0)
}

const MONTHS_EN: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const MONTHS_RU: [&str; 12] = [
    "января",
    "февраля",
    "марта",
    "апреля",
    "мая",
    "июня",
    "июля",
    "августа",
    "сентября",
    "октября",
    "ноября",
    "декабря",
];
const WEEKDAYS_EN: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const WEEKDAYS_RU: [&str; 7] = [
    "воскресенье",
    "понедельник",
    "вторник",
    "среда",
    "четверг",
    "пятница",
    "суббота",
];

/// Writes a date (and its time, when set) unambiguously in a form the language uses.
pub(crate) fn fmt_date(rng: &mut SplitMix64, lang: Lang, d: Date) -> String {
    let m = usize::from(d.month - 1);
    let day = match lang {
        Lang::En => match rng.below(4) {
            0 => format!("{} {}, {}", MONTHS_EN[m], d.day, d.year),
            1 => format!("{} {} {}", d.day, MONTHS_EN[m], d.year),
            2 => format!(
                "{}, {} {}, {}",
                WEEKDAYS_EN[weekday(d)],
                MONTHS_EN[m],
                d.day,
                d.year
            ),
            _ => format!("{}-{:02}-{:02}", d.year, d.month, d.day),
        },
        Lang::Ru => match rng.below(4) {
            0 => format!("{} {} {}", d.day, MONTHS_RU[m], d.year),
            1 => format!("{} {} {} г.", d.day, MONTHS_RU[m], d.year),
            2 => format!("{:02}.{:02}.{}", d.day, d.month, d.year),
            _ => format!(
                "{}, {} {} {}",
                WEEKDAYS_RU[weekday(d)],
                d.day,
                MONTHS_RU[m],
                d.year
            ),
        },
    };
    match (d.time, lang) {
        (None, _) => day,
        (Some((h, mi)), Lang::En) => format!("{day} at {h:02}:{mi:02}"),
        (Some((h, mi)), Lang::Ru) => format!("{day} в {h:02}:{mi:02}"),
    }
}

/// A tracking number: carrier id, compact form and the form written in the message.
#[derive(Debug, Clone)]
pub(crate) struct Tracking {
    pub carrier: &'static str,
    pub number: String,
    pub written: String,
}

fn digit_value(b: u8) -> u32 {
    u32::from(b.saturating_sub(b'0'))
}

/// The S10 check digit of eight serial digits.
pub(crate) fn s10_check(serial: &str) -> u32 {
    let sum: u32 = serial
        .bytes()
        .zip([8, 6, 4, 2, 3, 5, 9, 7])
        .map(|(d, w)| digit_value(d) * w)
        .sum();
    match 11 - sum % 11 {
        10 => 0,
        11 => 5,
        r => r,
    }
}

/// The UPS check digit of the 15 characters after `1Z`.
pub(crate) fn ups_check(body: &str) -> u32 {
    let sum: u32 = body
        .bytes()
        .enumerate()
        .map(|(i, b)| {
            let v = if b.is_ascii_digit() {
                digit_value(b)
            } else {
                (u32::from(b) - 63) % 10
            };
            if i % 2 == 0 { v } else { v * 2 }
        })
        .sum();
    (10 - sum % 10) % 10
}

/// The 3-1 check digit counted from the right of the body (USPS, FedEx 15).
pub(crate) fn mod10_right(body: &str) -> u32 {
    let sum: u32 = body
        .bytes()
        .rev()
        .enumerate()
        .map(|(i, d)| digit_value(d) * if i % 2 == 0 { 3 } else { 1 })
        .sum();
    (10 - sum % 10) % 10
}

/// The FedEx 12-digit check digit of the first 11 digits.
pub(crate) fn fedex12_check(body: &str) -> u32 {
    let sum: u32 = body
        .bytes()
        .zip([3, 1, 7].iter().cycle())
        .map(|(d, w)| digit_value(d) * w)
        .sum();
    sum % 11 % 10
}

/// The DHL Express check digit of the first nine digits.
pub(crate) fn dhl_check(body: &str) -> u32 {
    let n = body
        .bytes()
        .fold(0u64, |n, d| n * 10 + u64::from(digit_value(d)));
    u32::try_from(n % 7).unwrap_or(0)
}

/// The Russian Post check digit of the first 13 digits.
pub(crate) fn russian_post_check(body: &str) -> u32 {
    let sum: u32 = body
        .bytes()
        .enumerate()
        .map(|(i, d)| digit_value(d) * if i % 2 == 0 { 3 } else { 1 })
        .sum();
    (10 - sum % 10) % 10
}

fn wrong(rng: &mut SplitMix64, right: u32) -> u32 {
    (right + 1 + u32::try_from(rng.below(9)).unwrap_or(0)) % 10
}

fn spaced(s: &str, groups: &[usize]) -> String {
    let mut out = String::new();
    let mut at = 0;
    for g in groups {
        if at > 0 {
            out.push(' ');
        }
        out.push_str(s.get(at..at + g).unwrap_or(""));
        at += g;
    }
    if at < s.len() {
        out.push(' ');
        out.push_str(s.get(at..).unwrap_or(""));
    }
    out
}

/// A tracking number of a carrier the language's mail plausibly uses; its check digit is right
/// when `valid`, and deliberately wrong otherwise.
pub(crate) fn tracking(rng: &mut SplitMix64, lang: Lang, valid: bool) -> Tracking {
    let carriers: &[&'static str] = match lang {
        Lang::En => &["ups", "usps", "fedex", "fedex", "dhl_express", "s10"],
        Lang::Ru => &[
            "russian_post",
            "russian_post",
            "s10",
            "s10",
            "dhl_express",
            "ups",
        ],
    };
    let carrier = *rng.pick(carriers);
    let fix = |rng: &mut SplitMix64, right: u32| if valid { right } else { wrong(rng, right) };
    let (number, written) = match carrier {
        "s10" => {
            let prefix = *rng.pick(&["RA", "RR", "EE", "CP", "LX", "RB"]);
            let country = match lang {
                Lang::En => *rng.pick(&["US", "GB", "DE", "CN"]),
                Lang::Ru => *rng.pick(&["RU", "RU", "CN", "DE"]),
            };
            let serial = digits(rng, 8);
            let c = fix(rng, s10_check(&serial));
            let n = format!("{prefix}{serial}{c}{country}");
            let w = if rng.chance(300) {
                format!(
                    "{prefix} {} {} {}{c} {country}",
                    &serial[..3],
                    &serial[3..6],
                    &serial[6..]
                )
            } else {
                n.clone()
            };
            (n, w)
        }
        "ups" => {
            let shipper = from_alphabet(rng, b"0123456789ABCDEFGHJKLMNPRSTVWXY", 6);
            let body = format!("{shipper}{}", digits(rng, 9));
            let c = fix(rng, ups_check(&body));
            let n = format!("1Z{body}{c}");
            let w = if rng.chance(400) {
                spaced(&n, &[2, 3, 3, 2, 4])
            } else {
                n.clone()
            };
            (n, w)
        }
        "usps" => {
            let body = format!("{}{}", rng.pick(&["9400", "9205", "9261"]), digits(rng, 17));
            let c = fix(rng, mod10_right(&body));
            let n = format!("{body}{c}");
            let w = if rng.chance(400) {
                spaced(&n, &[4, 4, 4, 4, 4])
            } else {
                n.clone()
            };
            (n, w)
        }
        "fedex" => {
            if rng.chance(700) {
                let body = format!("{}{}", rng.range(1, 9), digits(rng, 10));
                let c = fix(rng, fedex12_check(&body));
                let n = format!("{body}{c}");
                (n.clone(), n)
            } else {
                let body = format!("{}{}", rng.range(1, 9), digits(rng, 13));
                let c = fix(rng, mod10_right(&body));
                let n = format!("{body}{c}");
                (n.clone(), n)
            }
        }
        "dhl_express" => {
            let body = format!("{}{}", rng.range(1, 9), digits(rng, 8));
            let right = dhl_check(&body);
            let c = if valid {
                right
            } else {
                (right + 1 + u32::try_from(rng.below(6)).unwrap_or(0)) % 7
            };
            let n = format!("{body}{c}");
            (n.clone(), n)
        }
        _ => {
            let body = format!("{}{}", rng.range(1, 6), digits(rng, 12));
            let c = fix(rng, russian_post_check(&body));
            let n = format!("{body}{c}");
            (n.clone(), n)
        }
    };
    Tracking {
        carrier,
        number,
        written,
    }
}

/// A token for invented URLs: 16 lowercase hex characters.
pub(crate) fn token(rng: &mut SplitMix64) -> String {
    format!("{:016x}", rng.next_u64())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bento_extract_parcel::check_digit;

    #[test]
    fn tracking_numbers_agree_with_extract_parcel() {
        let mut rng = SplitMix64::new(42);
        for i in 0..4000 {
            let lang = if i % 2 == 0 { Lang::En } else { Lang::Ru };
            let valid = i % 3 != 0;
            let t = tracking(&mut rng, lang, valid);
            assert_eq!(
                check_digit(t.carrier, &t.number),
                Some(valid),
                "{} {i}",
                t.carrier
            );
            let compact: String = t.written.chars().filter(|c| *c != ' ').collect();
            assert_eq!(compact, t.number);
        }
    }

    #[test]
    fn codes_have_a_known_shape() {
        let mut rng = SplitMix64::new(3);
        for _ in 0..2000 {
            let c = code(&mut rng);
            assert!((4..=8).contains(&c.value.len()));
            assert!(c.value.bytes().all(|b| b.is_ascii_alphanumeric()));
            let compact: String = c
                .written
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .collect();
            assert_eq!(compact, c.value);
        }
    }

    #[test]
    fn weekdays_are_right() {
        let d = |year, month, day| Date {
            year,
            month,
            day,
            time: None,
        };
        assert_eq!(weekday(d(2027, 1, 1)), 5);
        assert_eq!(weekday(d(2026, 11, 25)), 3);
        assert_eq!(weekday(d(2027, 3, 14)), 0);
    }

    #[test]
    fn money_formats() {
        let mut rng = SplitMix64::new(9);
        let m = Money {
            minor: 124_950,
            currency: "RUB",
        };
        for _ in 0..20 {
            let s = fmt_money(&mut rng, Lang::Ru, m);
            assert!(s.starts_with("1 249") || s.starts_with("1\u{a0}249"));
        }
        let e = Money {
            minor: 4_990,
            currency: "EUR",
        };
        for _ in 0..20 {
            let s = fmt_money(&mut rng, Lang::En, e);
            assert!(s == "€49.90" || s == "49.90 EUR");
        }
    }
}
