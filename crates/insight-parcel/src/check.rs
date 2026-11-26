//! Check digits of tracking numbers. Every function takes the compact uppercase number and
//! returns `None` when it does not have the scheme's shape, `Some(valid)` otherwise.

fn digit(b: u8) -> u32 {
    u32::from(b.saturating_sub(b'0'))
}

/// UPU S10: 2 letters, 8 digits, check digit, 2 letters; weights 8,6,4,2,3,5,9,7;
/// `11 - sum % 11`, 10 gives 0 and 11 gives 5.
pub fn s10(n: &[u8]) -> Option<bool> {
    if n.len() != 13
        || !n[..2].iter().all(u8::is_ascii_uppercase)
        || !n[11..].iter().all(u8::is_ascii_uppercase)
        || !n[2..11].iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    let sum: u32 = n[2..10]
        .iter()
        .zip([8, 6, 4, 2, 3, 5, 9, 7])
        .map(|(d, w)| digit(*d) * w)
        .sum();
    let expected = match 11 - sum % 11 {
        10 => 0,
        11 => 5,
        r => r,
    };
    Some(digit(n[10]) == expected)
}

/// UPS: `1Z`, 15 letters or digits, check digit; letters as `(code - 63) % 10`, weights 1,2
/// from the left, `(10 - sum % 10) % 10`.
pub fn ups(n: &[u8]) -> Option<bool> {
    if n.len() != 18
        || !n.starts_with(b"1Z")
        || !n[2..]
            .iter()
            .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
    {
        return None;
    }
    let sum: u32 = n[2..17]
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let v = if b.is_ascii_digit() {
                digit(*b)
            } else {
                (u32::from(*b) - 63) % 10
            };
            if i % 2 == 0 { v } else { v * 2 }
        })
        .sum();
    Some(n[17].is_ascii_digit() && digit(n[17]) == (10 - sum % 10) % 10)
}

fn mod10_from_right(body: &[u8]) -> u32 {
    let sum: u32 = body
        .iter()
        .rev()
        .enumerate()
        .map(|(i, d)| digit(*d) * if i % 2 == 0 { 3 } else { 1 })
        .sum();
    (10 - sum % 10) % 10
}

fn digits(n: &[u8]) -> bool {
    n.iter().all(u8::is_ascii_digit)
}

/// USPS: 20 to 22 digits; weights 3,1 from the right of the body, `(10 - sum % 10) % 10`.
pub fn usps(n: &[u8]) -> Option<bool> {
    ((20..=22).contains(&n.len()) && digits(n))
        .then(|| digit(n[n.len() - 1]) == mod10_from_right(&n[..n.len() - 1]))
}

/// FedEx: 12 digits (weights 3,1,7 from the left over the first 11, `sum % 11 % 10`) or 15
/// digits (weights 3,1 from the right of the body, `(10 - sum % 10) % 10`).
pub fn fedex(n: &[u8]) -> Option<bool> {
    if !digits(n) {
        return None;
    }
    match n.len() {
        12 => {
            let sum: u32 = n[..11]
                .iter()
                .zip([3, 1, 7].iter().cycle())
                .map(|(d, w)| digit(*d) * w)
                .sum();
            Some(digit(n[11]) == sum % 11 % 10)
        }
        15 => Some(digit(n[14]) == mod10_from_right(&n[..14])),
        _ => None,
    }
}

/// DHL Express: 10 digits, the first 9 as a number `% 7`.
pub fn dhl_express(n: &[u8]) -> Option<bool> {
    (n.len() == 10 && digits(n)).then(|| {
        let value = n[..9]
            .iter()
            .fold(0u64, |acc, d| acc * 10 + u64::from(d - b'0'));
        u64::from(digit(n[9])) == value % 7
    })
}

/// Russian Post domestic: 14 digits, weights 3,1 from the left over the first 13,
/// `(10 - sum % 10) % 10`.
pub fn russian_post(n: &[u8]) -> Option<bool> {
    (n.len() == 14 && digits(n)).then(|| {
        let sum: u32 = n[..13]
            .iter()
            .enumerate()
            .map(|(i, d)| digit(*d) * if i % 2 == 0 { 3 } else { 1 })
            .sum();
        digit(n[13]) == (10 - sum % 10) % 10
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bump(n: &str, at: usize) -> String {
        n.char_indices()
            .map(|(i, c)| match c.to_digit(10) {
                Some(d) if i == at => char::from_digit((d + 1) % 10, 10).unwrap_or(c),
                _ => c,
            })
            .collect()
    }

    fn valid(f: fn(&[u8]) -> Option<bool>, n: &str, check_at: usize) {
        assert_eq!(f(n.as_bytes()), Some(true), "{n}");
        assert_eq!(f(bump(n, check_at).as_bytes()), Some(false), "{n}");
    }

    #[test]
    fn known_numbers() {
        valid(s10, "RA123456785RU", 10);
        valid(s10, "CP473829103DE", 10);
        valid(ups, "1Z999AA10123456784", 17);
        valid(ups, "1Z4E8752A038192654", 17);
        valid(usps, "9400111899223197428497", 21);
        valid(usps, "03070200000112345677", 19);
        valid(fedex, "798530184721", 11);
        valid(fedex, "041441760228964", 14);
        valid(dhl_express, "4738291051", 9);
        valid(russian_post, "14102081078442", 13);
    }

    #[test]
    fn shapes() {
        assert_eq!(s10(b"RA12345678RU"), None);
        assert_eq!(ups(b"1Y999AA10123456784"), None);
        assert_eq!(usps(b"0307020000011234567"), None);
        assert_eq!(fedex(b"1234567890123"), None);
        assert_eq!(dhl_express(b"473829105"), None);
        assert_eq!(russian_post(b""), None);
    }
}
