use bento_input::BlockRole;
use bento_lexicon::Concept;
use bento_text::is_word_char;

use crate::data::Data;
use crate::scan::{Candidate, Part, PartKind, Shape, context_after, context_before};

const PHONE_REACH: usize = 32;
const PHONE_DIGITS: usize = 10;
const MASK_REACH: usize = 64;
const CHAIN_REACH: usize = 64;

/// A hard-negative rule: an occurrence it matches scores 0. Checked in declaration order; the
/// first that matches names the occurrence in explain output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Rule {
    Forwarded,
    Quoted,
    Footer,
    InUrl,
    NotCode,
    HexColor,
    MaskedNumber,
    TimeShape,
    DateShape,
    VersionShape,
    YearNearMonth,
    Money,
    Percent,
    Quantity,
    Phone,
    GroupedDigits,
    Postcode,
    ReferencePrefix,
    PromoKeyword,
    SaleContext,
}

impl Rule {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Forwarded => "forwarded",
            Self::Quoted => "quoted",
            Self::Footer => "footer",
            Self::InUrl => "in_url",
            Self::NotCode => "not_code",
            Self::HexColor => "hex_color",
            Self::MaskedNumber => "masked_number",
            Self::TimeShape => "time_shape",
            Self::DateShape => "date_shape",
            Self::VersionShape => "version_shape",
            Self::YearNearMonth => "year_near_month",
            Self::Money => "money",
            Self::Percent => "percent",
            Self::Quantity => "quantity",
            Self::Phone => "phone",
            Self::GroupedDigits => "grouped_digits",
            Self::Postcode => "postcode",
            Self::ReferencePrefix => "reference_prefix",
            Self::PromoKeyword => "promo_keyword",
            Self::SaleContext => "sale_context",
        }
    }
}

/// The first hard-negative rule that matches the candidate, if any.
pub(crate) fn check(part: &Part<'_>, data: &Data, c: &Candidate) -> Option<Rule> {
    let w = &data.weights;
    if part.kind == PartKind::Body {
        let block = part.block(c.start);
        if part.forwarded(c.start) {
            return Some(Rule::Forwarded);
        }
        if block.is_some_and(|b| b.role == BlockRole::Quote) {
            return Some(Rule::Quoted);
        }
        if part.footer(c.start) {
            return Some(Rule::Footer);
        }
    }
    if part.in_url(c.start, c.end) || part.url_like(c.start, c.end) {
        return Some(Rule::InUrl);
    }
    let folded = part.fold().get(c.start..c.end).unwrap_or_default();
    if c.shape == Shape::Alphanumeric {
        if part
            .hits
            .overlapping(Concept::NotCode, c.start, c.end)
            .next()
            .is_some()
        {
            return Some(Rule::NotCode);
        }
        if part.before(c.start) == '#' && folded.iter().all(char::is_ascii_hexdigit) {
            return Some(Rule::HexColor);
        }
    }
    let before = context_before(part, c.start, w.context_tokens);
    let after = context_after(part, c.end, w.context_tokens);
    if masked(part, data, c, before) {
        return Some(Rule::MaskedNumber);
    }
    if time_shape(part, data, c) {
        return Some(Rule::TimeShape);
    }
    if date_shape(part, c) {
        return Some(Rule::DateShape);
    }
    if version_shape(part, c) {
        return Some(Rule::VersionShape);
    }
    if c.year_like()
        && part
            .hits
            .overlapping(Concept::Month, before, after)
            .next()
            .is_some()
    {
        return Some(Rule::YearNearMonth);
    }
    if part
        .hits
        .overlapping(Concept::Money, before, after)
        .next()
        .is_some()
        || decimal(part, c)
    {
        return Some(Rule::Money);
    }
    if percent(part, data, c) {
        return Some(Rule::Percent);
    }
    if quantity(part, data, c) {
        return Some(Rule::Quantity);
    }
    if phone(part, data, c) {
        return Some(Rule::Phone);
    }
    if grouped(part, c) {
        return Some(Rule::GroupedDigits);
    }
    if part
        .hits
        .overlapping(Concept::Address, before, after)
        .next()
        .is_some()
    {
        return Some(Rule::Postcode);
    }
    if reference(part, c, before) {
        return Some(Rule::ReferencePrefix);
    }
    if promo(part, data, c) {
        return Some(Rule::PromoKeyword);
    }
    if sale(part, data, c) {
        return Some(Rule::SaleContext);
    }
    None
}

fn digits_then_letters(folded: &[char]) -> Option<(&[char], &[char])> {
    let split = folded.iter().position(|c| !c.is_ascii_digit())?;
    let (digits, letters) = folded.split_at(split);
    (!digits.is_empty() && letters.iter().all(char::is_ascii_alphabetic))
        .then_some((digits, letters))
}

fn number(digits: &[char]) -> Option<u32> {
    digits
        .iter()
        .try_fold(0u32, |n, c| n.checked_mul(10)?.checked_add(c.to_digit(10)?))
}

fn masked(part: &Part<'_>, data: &Data, c: &Candidate, before: usize) -> bool {
    let tail = part
        .hits
        .overlapping(Concept::CardTail, before, c.start)
        .any(|h| h.end as usize <= c.start);
    if tail {
        return true;
    }
    let folded = part.fold().get(c.start..c.end).unwrap_or_default();
    if c.shape == Shape::Alphanumeric {
        let xs = folded.iter().take_while(|&&ch| ch == 'x').count();
        return xs >= 2
            && folded
                .get(xs..)
                .is_some_and(|rest| rest.iter().all(char::is_ascii_digit));
    }
    if c.value.len() == 4 {
        let right_before = part.before(c.start);
        if !matches!(right_before, 'x' | '×' | '#') && data.masks.contains(&right_before) {
            return true;
        }
        let mut i = c.start;
        while i > 0 && part.before(i) == '.' && c.start - i < MASK_REACH {
            i -= 1;
        }
        if c.start - i >= 2 && !part.before(i).is_ascii_digit() {
            return true;
        }
    }
    let mut i = c.start;
    if matches!(part.before(i), ' ' | '-' | '.') {
        i -= 1;
    }
    let mut masks = 0;
    let mut only_x = true;
    while i > 0 && c.start - i < MASK_REACH {
        let ch = part.before(i);
        if data.masks.contains(&ch) {
            masks += 1;
            only_x &= ch == 'x';
            i -= 1;
        } else if matches!(ch, ' ' | '-')
            && masks > 0
            && i >= 2
            && data.masks.contains(&part.before(i - 1))
        {
            i -= 1;
        } else {
            break;
        }
    }
    masks >= 2 && !(only_x && is_word_char(part.before(i)))
}

fn hhmm(digits: &[char]) -> bool {
    let (h, m) = match digits.len() {
        3 => (digits.get(..1), digits.get(1..)),
        4 => (digits.get(..2), digits.get(2..)),
        _ => return false,
    };
    matches!((h.and_then(number), m.and_then(number)), (Some(h), Some(m)) if h < 24 && m < 60)
}

fn time_shape(part: &Part<'_>, data: &Data, c: &Candidate) -> bool {
    let folded = part.fold().get(c.start..c.end).unwrap_or_default();
    match c.shape {
        Shape::Digits => {
            if part.before(c.start) == ':'
                && part.before(c.start.saturating_sub(1)).is_ascii_digit()
            {
                return true;
            }
            if part.at(c.end) == ':' && part.at(c.end + 1).is_ascii_digit() {
                return true;
            }
            if c.end - c.start != 4 || !hhmm(folded) {
                return false;
            }
            let mut i = c.end;
            if part.at(i) == ' ' {
                i += 1;
            }
            data.time_suffixes.at(part.fold(), i).is_some()
        }
        Shape::Alphanumeric => digits_then_letters(folded)
            .is_some_and(|(d, l)| hhmm(d) && data.time_suffixes.equals(l)),
    }
}

fn date_shape(part: &Part<'_>, c: &Candidate) -> bool {
    if !c.year_like() {
        return false;
    }
    let after = matches!(part.at(c.end), '-' | '.' | '/') && part.at(c.end + 1).is_ascii_digit();
    let before = matches!(part.before(c.start), '-' | '.' | '/')
        && part.before(c.start.saturating_sub(1)).is_ascii_digit();
    after || before
}

fn version_shape(part: &Part<'_>, c: &Candidate) -> bool {
    let folded = part.fold().get(c.start..c.end).unwrap_or_default();
    if c.shape == Shape::Alphanumeric {
        let v = folded.first() == Some(&'v')
            && folded
                .get(1..)
                .is_some_and(|r| r.iter().all(char::is_ascii_digit));
        return v && part.at(c.end) == '.' && part.at(c.end + 1).is_ascii_digit();
    }
    let mut groups = 1;
    let mut i = c.start;
    while i >= 2
        && part.before(i) == '.'
        && part.before(i - 1).is_ascii_digit()
        && c.start - i < CHAIN_REACH
    {
        i -= 1;
        while i > 0 && part.before(i).is_ascii_digit() {
            i -= 1;
        }
        groups += 1;
    }
    let mut j = c.end;
    while part.at(j) == '.' && part.at(j + 1).is_ascii_digit() && j - c.end < CHAIN_REACH {
        j += 1;
        while part.at(j).is_ascii_digit() {
            j += 1;
        }
        groups += 1;
    }
    let v = part.before(i) == 'v' && !is_word_char(part.before(i.saturating_sub(1)));
    groups >= 3 || (groups >= 2 && v)
}

fn decimal(part: &Part<'_>, c: &Candidate) -> bool {
    let grouped_before = c.start >= 2
        && matches!(part.before(c.start), '.' | ',')
        && part.before(c.start - 1).is_ascii_digit();
    let fraction = matches!(part.at(c.end), '.' | ',')
        && part.at(c.end + 1).is_ascii_digit()
        && part.at(c.end + 2).is_ascii_digit()
        && !part.at(c.end + 3).is_ascii_digit();
    grouped_before || fraction
}

fn percent(part: &Part<'_>, data: &Data, c: &Candidate) -> bool {
    let mut i = c.end;
    if part.at(i) == ' ' {
        i += 1;
    }
    matches!(part.at(i), '%' | '‰' | '٪')
        || data.percent_words.at(part.fold(), i).is_some()
        || part.before(c.start) == '%'
}

fn quantity(part: &Part<'_>, data: &Data, c: &Candidate) -> bool {
    let folded = part.fold().get(c.start..c.end).unwrap_or_default();
    if c.shape == Shape::Alphanumeric {
        return digits_then_letters(folded).is_some_and(|(_, l)| data.quantity_units.equals(l));
    }
    let mut i = c.end;
    if part.at(i) == ' ' {
        i += 1;
    }
    if let Some((end, _)) = data.quantity_units.at(part.fold(), i) {
        let unit = part.fold().get(i..end).unwrap_or_default();
        if !matches!(unit, ['x'] | ['×']) {
            return true;
        }
        let k = if part.at(end) == ' ' { end + 1 } else { end };
        if part.at(k).is_ascii_digit() {
            return true;
        }
    }
    let mut k = c.start;
    if part.before(k) == ' ' {
        k -= 1;
    }
    let x = part.before(k);
    x == '×' || (x == 'x' && !is_word_char(part.before(k.saturating_sub(1))))
}

fn phone(part: &Part<'_>, data: &Data, c: &Candidate) -> bool {
    if c.shape != Shape::Digits {
        return false;
    }
    let joins = |ch: char| ch.is_ascii_digit() || matches!(ch, ' ' | '-' | '.' | '(' | ')' | '+');
    let mut start = c.start;
    let floor = c.start.saturating_sub(PHONE_REACH);
    while start > floor && joins(part.before(start)) {
        start -= 1;
    }
    let mut end = c.end;
    let ceiling = c.end.saturating_add(PHONE_REACH).min(part.len());
    while end < ceiling && joins(part.at(end)) {
        end += 1;
    }
    let plus = (start..c.start).any(|i| part.at(i) == '+');
    let digits = (start..end)
        .filter(|&i| part.at(i).is_ascii_digit())
        .count();
    if plus || digits >= PHONE_DIGITS {
        return true;
    }
    let window = context_before(part, c.start, data.weights.phone_tokens);
    part.hits
        .overlapping(Concept::Phone, window, c.start)
        .any(|h| {
            let (s, e) = (h.start as usize, h.end as usize);
            if e > c.start
                || part
                    .hits
                    .overlapping(Concept::OtpKeyword, e, c.start)
                    .next()
                    .is_some()
            {
                return false;
            }
            (e..c.start).all(|i| match part.at(i) {
                '!' | '?' | ';' | '。' | '！' | '？' => false,
                '.' => i == e && e - s <= 3,
                _ => true,
            })
        })
}

/// The digits continue across one separator: the value is a fragment of a longer number
/// (`4829 13`, `1234-5678`), not a code of its own. `ddd ddd` values span both groups already.
fn grouped(part: &Part<'_>, c: &Candidate) -> bool {
    if c.shape != Shape::Digits {
        return false;
    }
    let sep = |ch: char| matches!(ch, ' ' | '-' | '/' | '\u{2010}');
    let before =
        sep(part.before(c.start)) && part.before(c.start.saturating_sub(1)).is_ascii_digit();
    let after = sep(part.at(c.end)) && part.at(c.end + 1).is_ascii_digit();
    before || after
}

fn reference(part: &Part<'_>, c: &Candidate, before: usize) -> bool {
    part.hits
        .overlapping(Concept::Reference, before, c.start)
        .filter(|h| h.end as usize <= c.start)
        .any(|h| {
            part.hits
                .overlapping(Concept::OtpKeyword, h.end as usize, c.start)
                .next()
                .is_none()
        })
}

fn promo(part: &Part<'_>, data: &Data, c: &Candidate) -> bool {
    let w = &data.weights;
    let Some((promo, _)) = part
        .hits
        .nearest(Concept::Promo, c.start, c.end, w.promo_window)
    else {
        return false;
    };
    let code = part
        .hits
        .nearest(Concept::OtpKeyword, c.start, c.end, w.keyword_window)
        .map(|(d, _)| d);
    code.is_none_or(|d| promo <= d)
}

/// A shopping phrase (the lexicon's `sale`, or the table's promo context) within the promo window,
/// with no sentence end between it and the value: `Use code 4821 at checkout for 20% off`.
fn sale(part: &Part<'_>, data: &Data, c: &Candidate) -> bool {
    let window = data.weights.promo_window;
    let low = c.start.saturating_sub(window);
    let high = c.end.saturating_add(window).min(part.len());
    let near = |(s, e): (usize, usize)| {
        let gap = if e <= c.start { e..c.start } else { c.end..s };
        gap.len() <= window && !gap.into_iter().any(|i| sentence_end(part, i))
    };
    if part
        .hits
        .overlapping(Concept::Sale, low, high)
        .any(|h| near((h.start as usize, h.end as usize)))
    {
        return true;
    }
    let low = low.saturating_sub(data.promo_context.longest());
    (low..high).any(|i| {
        let start_ok = !is_word_char(part.before(i)) || !is_word_char(part.at(i));
        start_ok
            && data
                .promo_context
                .at(part.fold(), i)
                .is_some_and(|(end, _)| near((i, end)))
    })
}

fn sentence_end(part: &Part<'_>, i: usize) -> bool {
    match part.at(i) {
        '!' | '?' | ';' | '。' => true,
        '.' => {
            let next = part.at(i + 1);
            next == '\0' || next.is_whitespace()
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::embedded;
    use crate::scan::candidates;
    use crate::scan::tests::prepared;
    use bento_extract::testing::message;
    use bento_input::{MessageInput, TextBlock};

    fn rules_of(input: &MessageInput) -> Vec<(String, Option<Rule>)> {
        let data = embedded().unwrap();
        let p = prepared(input);
        let part = Part::body(&p);
        candidates(&part, data, true)
            .unwrap()
            .candidates
            .iter()
            .map(|c| (c.value.clone(), check(&part, data, c)))
            .collect()
    }

    fn rule_of(text: &str, value: &str) -> Option<Rule> {
        let input = message("", text);
        rules_of(&input)
            .into_iter()
            .find(|(v, _)| v == value)
            .unwrap_or_else(|| panic!("{value} is not a candidate"))
            .1
    }

    #[test]
    fn year_near_month() {
        assert_eq!(
            rule_of("code from November 2026 on", "2026"),
            Some(Rule::YearNearMonth)
        );
        assert_eq!(
            rule_of("код от 6 ноября 2026", "2026"),
            Some(Rule::YearNearMonth)
        );
        assert_eq!(
            rule_of("2026年11月 验证码", "2026"),
            Some(Rule::YearNearMonth)
        );
        assert_eq!(
            rule_of("自2026年11月6日起，验证码", "2026"),
            Some(Rule::YearNearMonth)
        );
        assert_eq!(rule_of("Your code is 2026", "2026"), None);
        assert_eq!(
            rule_of("Your code is 4821, see you in November", "4821"),
            None
        );
    }

    #[test]
    fn date_shape() {
        assert_eq!(
            rule_of("code updated 2026-11-25", "2026"),
            Some(Rule::DateShape)
        );
        assert_eq!(
            rule_of("code updated 25.11.2026", "2026"),
            Some(Rule::DateShape)
        );
        assert_eq!(
            rule_of("code updated 11/25/2026", "2026"),
            Some(Rule::DateShape)
        );
        assert_eq!(
            rule_of("code 2026-11-25T10:00", "2026"),
            Some(Rule::DateShape)
        );
        assert_eq!(
            rule_of("code 4821-1", "4821"),
            Some(Rule::GroupedDigits),
            "not a date"
        );
        assert_eq!(rule_of("code 2026.", "2026"), None);
    }

    #[test]
    fn time_shape() {
        assert_eq!(rule_of("code at 1230 h", "1230"), Some(Rule::TimeShape));
        assert_eq!(rule_of("code at 0930am", "0930am"), Some(Rule::TimeShape));
        assert_eq!(rule_of("code at 1230 UTC", "1230"), Some(Rule::TimeShape));
        assert_eq!(rule_of("code 12:4512", "4512"), Some(Rule::TimeShape));
        assert_eq!(rule_of("Your code: 4821 h", "4821"), None, "48 is no hour");
        assert_eq!(rule_of("Your code: 1230 here", "1230"), None);
        assert_eq!(rule_of("Code:4821", "4821"), None);
    }

    #[test]
    fn version_shape() {
        assert_eq!(
            rule_of("code in version 10.0.19045", "19045"),
            Some(Rule::VersionShape)
        );
        assert_eq!(rule_of("code v2.1403", "1403"), Some(Rule::VersionShape));
        assert_eq!(
            rule_of("code 2.14.3456 released", "3456"),
            Some(Rule::VersionShape)
        );
        assert_eq!(
            rule_of("code v21430.2 build", "v21430"),
            Some(Rule::VersionShape)
        );
        assert_eq!(rule_of("Your code is 482913.", "482913"), None);
    }

    #[test]
    fn masked_number() {
        assert_eq!(
            rule_of("Card •••• 4821, code", "4821"),
            Some(Rule::MaskedNumber)
        );
        assert_eq!(
            rule_of("Card **** **** 4821 code", "4821"),
            Some(Rule::MaskedNumber)
        );
        assert_eq!(
            rule_of("Card XXXX-XXXX-4821 code", "4821"),
            Some(Rule::MaskedNumber)
        );
        assert_eq!(
            rule_of("Card xxxx4821 code", "xxxx4821"),
            Some(Rule::MaskedNumber)
        );
        assert_eq!(
            rule_of("card ending in 4821, security code", "4821"),
            Some(Rule::MaskedNumber)
        );
        assert_eq!(
            rule_of("карта, оканчивающейся на 4821, код", "4821"),
            Some(Rule::MaskedNumber)
        );
        assert_eq!(rule_of("Your code: 4821", "4821"), None);
        assert_eq!(rule_of("Your box 482913 code", "482913"), None);
        assert_eq!(rule_of("Your code is * 482913", "482913"), None);
    }

    #[test]
    fn money() {
        assert_eq!(
            rule_of("code: total $ 1250 today", "1250"),
            Some(Rule::Money)
        );
        assert_eq!(rule_of("code: total 4999 EUR", "4999"), Some(Rule::Money));
        assert_eq!(
            rule_of("code: total 1234.50 due", "1234"),
            Some(Rule::Money)
        );
        assert_eq!(rule_of("code: 1.2345 x", "2345"), Some(Rule::Money));
        assert_eq!(rule_of("Сумма: 4500 ₽\nкод", "4500"), Some(Rule::Money));
        assert_eq!(rule_of("Сумма 4500 рублей, код", "4500"), Some(Rule::Money));
        assert_eq!(rule_of("您的验证码是123456，5分钟内有效", "123456"), None);
    }

    #[test]
    fn percent() {
        assert_eq!(rule_of("code 1500 % more", "1500"), Some(Rule::Percent));
        assert_eq!(rule_of("code 1500% more", "1500"), Some(Rule::Percent));
        assert_eq!(rule_of("code 1500 процентов", "1500"), Some(Rule::Percent));
        assert_eq!(rule_of("code %2000 indirim", "2000"), Some(Rule::Percent));
        assert_eq!(rule_of("Your code is 482913, use it", "482913"), None);
    }

    #[test]
    fn quantity() {
        assert_eq!(rule_of("code x 2000 boxes", "2000"), Some(Rule::Quantity));
        assert_eq!(rule_of("code ×2000", "2000"), Some(Rule::Quantity));
        assert_eq!(rule_of("code 2000 pcs", "2000"), Some(Rule::Quantity));
        assert_eq!(rule_of("код 1500 шт.", "1500"), Some(Rule::Quantity));
        assert_eq!(rule_of("code 1920 x 1080", "1920"), Some(Rule::Quantity));
        assert_eq!(rule_of("code 2000pcs", "2000pcs"), Some(Rule::Quantity));
        assert_eq!(rule_of("code 5000 mAh", "5000"), Some(Rule::Quantity));
        assert_eq!(rule_of("Your code is 482913 to sign in", "482913"), None);
        assert_eq!(rule_of("Your code is 482913 x", "482913"), None);
    }

    #[test]
    fn hex_color() {
        assert_eq!(
            rule_of("code colour #a1b2c3 here", "a1b2c3"),
            Some(Rule::HexColor)
        );
        assert_eq!(
            rule_of("code colour #00ff99 here", "00ff99"),
            Some(Rule::HexColor)
        );
        assert_eq!(rule_of("Your code: A1B2C3", "A1B2C3"), None);
        assert_eq!(
            rule_of("Your code: #K7P2QX", "K7P2QX"),
            Some(Rule::ReferencePrefix),
            "not hex, a mark"
        );
    }

    #[test]
    fn not_code() {
        assert_eq!(
            rule_of("Barcode type Code128 for the code", "Code128"),
            Some(Rule::NotCode)
        );
        assert_eq!(rule_of("code sha256 sum", "sha256"), Some(Rule::NotCode));
        assert_eq!(rule_of("Your code: K7P2QX", "K7P2QX"), None);
    }

    #[test]
    fn phone() {
        assert_eq!(rule_of("code: call +1 5550 100", "5550"), Some(Rule::Phone));
        assert_eq!(
            rule_of("code: call (555) 010-1234", "1234"),
            Some(Rule::Phone)
        );
        assert_eq!(
            rule_of("Questions? Call us at 5550100", "5550100"),
            Some(Rule::Phone)
        );
        assert_eq!(
            rule_of("Tel.: 5550100 for the code", "5550100"),
            Some(Rule::Phone)
        );
        assert_eq!(
            rule_of("Телефон 5550100, код", "5550100"),
            Some(Rule::Phone)
        );
        assert_eq!(
            rule_of("Your code is 482913 for 10 minutes", "482913"),
            None
        );
        assert_eq!(rule_of("We never call. Code 482913", "482913"), None);
        assert_eq!(rule_of("Call us with code 482913", "482913"), None);
    }

    #[test]
    fn grouped_digits() {
        assert_eq!(
            rule_of("Use 4829 13 to sign in", "4829"),
            Some(Rule::GroupedDigits)
        );
        assert_eq!(rule_of("code 1234-5678", "1234"), Some(Rule::GroupedDigits));
        assert_eq!(rule_of("code 1234-5678", "5678"), Some(Rule::GroupedDigits));
        assert_eq!(
            rule_of("code 7 482913", "482913"),
            Some(Rule::GroupedDigits)
        );
        assert_eq!(rule_of("Your code: 482 913 now", "482913"), None);
        assert_eq!(rule_of("Your code: 482913 - valid", "482913"), None);
        assert_eq!(rule_of("Your code: 482913, 10 minutes", "482913"), None);
    }

    #[test]
    fn postcode() {
        assert_eq!(
            rule_of("code: 12 Example Street 94105 Springfield", "94105"),
            Some(Rule::Postcode)
        );
        assert_eq!(
            rule_of("Код: ул. Примерная, 1, индекс 123456", "123456"),
            Some(Rule::Postcode)
        );
        assert_eq!(
            rule_of("Code: Musterstraße 12, 10115 Berlin", "10115"),
            Some(Rule::Postcode)
        );
        assert_eq!(rule_of("Your code is 482913", "482913"), None);
    }

    #[test]
    fn reference_prefix() {
        assert_eq!(
            rule_of("code: Order #12345678 shipped", "12345678"),
            Some(Rule::ReferencePrefix)
        );
        assert_eq!(
            rule_of("code: Bestellung 4567890", "4567890"),
            Some(Rule::ReferencePrefix)
        );
        assert_eq!(
            rule_of("code: Заказ № 482913", "482913"),
            Some(Rule::ReferencePrefix)
        );
        assert_eq!(
            rule_of("code: Invoice no. 9081726", "9081726"),
            Some(Rule::ReferencePrefix)
        );
        assert_eq!(
            rule_of("ご注文番号：48201937", "48201937"),
            Some(Rule::ReferencePrefix)
        );
        assert_eq!(
            rule_of("주문번호 48201937 확인코드", "48201937"),
            Some(Rule::ReferencePrefix)
        );
        assert_eq!(
            rule_of("Sipariş numaranız: 4829173 kodu", "4829173"),
            Some(Rule::ReferencePrefix)
        );
        assert_eq!(
            rule_of("Barcode: 50192837", "50192837"),
            Some(Rule::ReferencePrefix)
        );
        assert_eq!(
            rule_of("Your account ID verification code: 482913", "482913"),
            None
        );
        assert_eq!(rule_of("Order verification code 482913", "482913"), None);
    }

    #[test]
    fn promo_keyword() {
        assert_eq!(
            rule_of("Use promo code SAVE2026 today", "SAVE2026"),
            Some(Rule::PromoKeyword)
        );
        assert_eq!(
            rule_of("Ваш промокод: 7734", "7734"),
            Some(Rule::PromoKeyword)
        );
        assert_eq!(
            rule_of("Dein Gutschein 55AB12 code", "55AB12"),
            Some(Rule::PromoKeyword)
        );
        assert_eq!(rule_of("优惠码 889900", "889900"), Some(Rule::PromoKeyword));
        assert_eq!(
            rule_of(
                "Your login code is 482913. Use promo code SAVE20 for 10% off.",
                "482913"
            ),
            None
        );
    }

    #[test]
    fn in_url() {
        assert_eq!(
            rule_of("code https://example.com/v?c=482913 x", "482913"),
            Some(Rule::InUrl)
        );
        assert_eq!(
            rule_of("code <a href=\"/v/482913\">", "482913"),
            Some(Rule::InUrl)
        );
        assert_eq!(
            rule_of("code www.example.com/482913", "482913"),
            Some(Rule::InUrl)
        );
        assert_eq!(
            rule_of("code 482913 at https://example.com", "482913"),
            None
        );
    }

    #[test]
    fn pipeline_footer_flags_win_over_the_text_marker() {
        let mut input = message(
            "",
            "View online | Unsubscribe\nYour code is 482913\n© 2026 Example 5566",
        );
        assert_eq!(
            rules_of(&input),
            vec![
                ("482913".to_string(), Some(Rule::Footer)),
                ("2026".to_string(), Some(Rule::Footer)),
                ("5566".to_string(), Some(Rule::Footer))
            ]
        );
        input.blocks[2].in_footer = true;
        assert_eq!(
            rules_of(&input),
            vec![
                ("482913".to_string(), None),
                ("2026".to_string(), Some(Rule::Footer)),
                ("5566".to_string(), Some(Rule::Footer))
            ]
        );
    }

    #[test]
    fn footer_forwarded_and_quoted() {
        assert_eq!(
            rule_of("Your code 482913\n© 2026 Example Inc. 5566", "5566"),
            Some(Rule::Footer)
        );
        assert_eq!(
            rule_of("Your code 482913\n© 2026 Example Inc. 5566", "482913"),
            None
        );
        let mut input = message("", "See below\nYour code is 482913");
        input.blocks[1].below_forward = true;
        assert_eq!(
            rules_of(&input),
            vec![("482913".to_string(), Some(Rule::Forwarded))]
        );
        let mut input = message("", "Hi\nYour code is 482913");
        input.blocks[1].in_footer = true;
        assert_eq!(
            rules_of(&input),
            vec![("482913".to_string(), Some(Rule::Footer))]
        );
        let mut input = message("", "Hi");
        input.blocks.push(TextBlock {
            text: "Your code is 482913".into(),
            role: BlockRole::Quote,
            ..TextBlock::default()
        });
        assert_eq!(
            rules_of(&input),
            vec![("482913".to_string(), Some(Rule::Quoted))]
        );
    }

    #[test]
    fn sale_context() {
        assert_eq!(
            rule_of("Use code 4821 at checkout", "4821"),
            Some(Rule::SaleContext)
        );
        assert_eq!(
            rule_of("Your code 4821 gives 20% off", "4821"),
            Some(Rule::SaleContext)
        );
        assert_eq!(
            rule_of("Ваш код 7734 при оформлении заказа", "7734"),
            Some(Rule::SaleContext)
        );
        assert_eq!(
            rule_of("Your code is 482913. Shop now at Example!", "482913"),
            None,
            "a sentence end in between"
        );
        assert_eq!(
            rule_of("Your code is 482913 for 10 minutes", "482913"),
            None
        );
        assert_eq!(
            rule_of("Your code is 482913 for the 5.5 release, 20% off", "482913"),
            Some(Rule::SaleContext),
            "a decimal point is no sentence end"
        );
    }

    #[test]
    fn masked_number_with_one_mask() {
        assert_eq!(rule_of("code card *4821", "4821"), Some(Rule::MaskedNumber));
        assert_eq!(rule_of("code card •4821", "4821"), Some(Rule::MaskedNumber));
        assert_eq!(rule_of("code card …4821", "4821"), Some(Rule::MaskedNumber));
        assert_eq!(
            rule_of("code card ..4821", "4821"),
            Some(Rule::MaskedNumber)
        );
        assert_eq!(rule_of("code *482913", "482913"), None, "six digits");
        assert_eq!(rule_of("code ×2000", "2000"), Some(Rule::Quantity));
        assert_eq!(rule_of("Your code is 4821", "4821"), None);
    }

    #[test]
    fn in_url_without_scheme() {
        for text in [
            "code example.com/v/482913",
            "code accounts.example.com:8080/v/482913",
            "code /verify/482913",
            "code /v?code=482913",
            "code a.example/v?x=1&code=482913",
            "code 482913@example.com",
            "code ada@482913.example.com",
            "code 482913.accounts.example.com",
        ] {
            assert_eq!(rule_of(text, "482913"), Some(Rule::InUrl), "{text}");
        }
        for text in [
            "Your code is 482913.",
            "Your code is 482913.Thanks",
            "Your code: 482913/en",
            "Your code?482913",
            "Code @482913",
            "v2.14/482913 code",
        ] {
            assert_ne!(rule_of(text, "482913"), Some(Rule::InUrl), "{text}");
        }
        assert_eq!(rule_of("code 25/11/2026", "2026"), Some(Rule::DateShape));
    }

    #[test]
    fn text_forward_marker_counts_when_no_block_is_marked() {
        let input = message(
            "",
            "Your code is 739104\n---------- Forwarded message ---------\nYour code is 482913",
        );
        assert_eq!(
            rules_of(&input),
            vec![
                ("739104".to_string(), None),
                ("482913".to_string(), Some(Rule::Forwarded))
            ]
        );
        let mut flagged = input.clone();
        flagged.blocks[0].below_forward = true;
        assert_eq!(
            rules_of(&flagged),
            vec![
                ("739104".to_string(), Some(Rule::Forwarded)),
                ("482913".to_string(), None)
            ],
            "the pipeline's flags win over the text marker"
        );
        for (i, marker) in [
            "> -----Original Message-----",
            "~~~ Forwarded message ~~~",
            "-------- Message dʼorigine --------",
        ]
        .into_iter()
        .enumerate()
        {
            let input = message(
                "",
                &format!("Your code is 739104\n{marker}\nYour code is 482913"),
            );
            assert_eq!(
                rules_of(&input),
                vec![
                    ("739104".to_string(), None),
                    ("482913".to_string(), Some(Rule::Forwarded))
                ],
                "marker {i}"
            );
        }
    }
}
