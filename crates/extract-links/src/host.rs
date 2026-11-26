use bento_input::is_valid_domain;
use bento_text::fold_str;

use crate::data::Data;
use crate::href::host_in;

const MAX_LABEL_CHARS: usize = 63;

/// The host is, or is under, a listed ESP click-tracking host.
pub(crate) fn is_tracker(data: &Data, host: &str) -> bool {
    data.trackers.iter().any(|t| host_in(host, t))
}

/// The visible text as a lowercase A-label host, when the whole text, without the spaces,
/// punctuation and symbols around it (`accounts.example.com →`, `<https://example.com/>`,
/// `(example.com)`), reads as a host or an `http(s)` URL: an optional scheme, a host, an
/// optional port, then optionally a path, query or fragment. No spaces inside, no user
/// information, not a number (`3.50`, `1.5/10`) or IP address.
pub(crate) fn text_host(text: &str) -> Option<String> {
    let text = text.trim_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '/' | '[' | ']'));
    let bare = ["https://", "http://"]
        .iter()
        .find_map(|s| {
            text.get(..s.len())
                .filter(|p| p.eq_ignore_ascii_case(s))
                .and_then(|_| text.get(s.len()..))
        })
        .unwrap_or(text);
    if bare.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let end = bare.find(['/', '?', '#']).unwrap_or(bare.len());
    let authority = bare.get(..end)?;
    let authority = match authority.rsplit_once(':') {
        Some((host, port))
            if !port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit()) =>
        {
            host
        }
        _ => authority,
    };
    let authority = authority.strip_suffix('.').unwrap_or(authority);
    if authority.is_empty()
        || authority.len() > 253 * 4
        || authority.chars().any(|c| "/\\?#@:%[]<>\"'`".contains(c))
        || !authority.contains('.')
    {
        return None;
    }
    let last = authority.rsplit('.').next()?;
    if last.is_empty() || last.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    a_label(authority)
}

/// The A-label form of a host written in Unicode: every character NFKC-normalized and lowercased
/// (the folding of `bento-text`), labels split on `.` and `。`, non-ASCII labels of
/// letters, digits and hyphens encoded with Punycode. `None` unless the result is a valid domain.
pub(crate) fn a_label(host: &str) -> Option<String> {
    let folded = fold_str(host);
    let mut labels = Vec::new();
    for label in folded.split(['.', '\u{3002}']) {
        if label.is_ascii() {
            labels.push(label.to_string());
            continue;
        }
        let chars: Vec<char> = label.chars().collect();
        if chars.len() > MAX_LABEL_CHARS || !chars.iter().all(|&c| c.is_alphanumeric() || c == '-')
        {
            return None;
        }
        labels.push(format!("xn--{}", punycode(&chars)?));
    }
    let host = labels.join(".");
    is_valid_domain(&host).then_some(host)
}

const BASE: u32 = 36;
const T_MIN: u32 = 1;
const T_MAX: u32 = 26;
const SKEW: u32 = 38;
const DAMP: u32 = 700;
const INITIAL_BIAS: u32 = 72;
const INITIAL_N: u32 = 128;

fn adapt(delta: u32, points: u32, first: bool) -> u32 {
    let mut delta = if first { delta / DAMP } else { delta / 2 };
    delta += delta / points;
    let mut k = 0;
    while delta > ((BASE - T_MIN) * T_MAX) / 2 {
        delta /= BASE - T_MIN;
        k += BASE;
    }
    k + (((BASE - T_MIN + 1) * delta) / (delta + SKEW))
}

fn digit(d: u32) -> Option<char> {
    match d {
        0..=25 => char::from_u32(u32::from(b'a') + d),
        26..=35 => char::from_u32(u32::from(b'0') + d - 26),
        _ => None,
    }
}

/// RFC 3492 Punycode encoding; `None` on arithmetic overflow.
fn punycode(input: &[char]) -> Option<String> {
    let mut out: String = input.iter().filter(|c| c.is_ascii()).collect();
    let basic = u32::try_from(out.len()).ok()?;
    let total = u32::try_from(input.len()).ok()?;
    if basic > 0 {
        out.push('-');
    }
    let mut n = INITIAL_N;
    let mut delta: u32 = 0;
    let mut bias = INITIAL_BIAS;
    let mut handled = basic;
    while handled < total {
        let m = input
            .iter()
            .map(|&c| u32::from(c))
            .filter(|&c| c >= n)
            .min()?;
        delta = delta.checked_add((m - n).checked_mul(handled + 1)?)?;
        n = m;
        for &c in input {
            let c = u32::from(c);
            if c < n {
                delta = delta.checked_add(1)?;
            }
            if c == n {
                let mut q = delta;
                let mut k = BASE;
                loop {
                    let t = if k <= bias {
                        T_MIN
                    } else if k >= bias + T_MAX {
                        T_MAX
                    } else {
                        k - bias
                    };
                    if q < t {
                        break;
                    }
                    out.push(digit(t + (q - t) % (BASE - t))?);
                    q = (q - t) / (BASE - t);
                    k += BASE;
                }
                out.push(digit(q)?);
                bias = adapt(delta, handled + 1, handled == basic);
                delta = 0;
                handled += 1;
            }
        }
        delta = delta.checked_add(1)?;
        n = n.checked_add(1)?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::embedded;

    fn encode(s: &str) -> Option<String> {
        punycode(&s.chars().collect::<Vec<_>>())
    }

    #[test]
    fn punycode_known_vectors() {
        assert_eq!(encode("bücher").as_deref(), Some("bcher-kva"));
        assert_eq!(encode("münchen").as_deref(), Some("mnchen-3ya"));
        assert_eq!(encode("exаmple").as_deref(), Some("exmple-4nf"));
        assert_eq!(encode("пример").as_deref(), Some("e1afmkfd"));
        assert_eq!(encode("испытание").as_deref(), Some("80akhbyknj4f"));
        assert_eq!(encode("日本語").as_deref(), Some("wgv71a119e"));
        assert_eq!(encode("ü").as_deref(), Some("tda"));
    }

    #[test]
    fn text_host_reads_hosts_and_urls() {
        assert_eq!(text_host("example.com").as_deref(), Some("example.com"));
        assert_eq!(
            text_host(" www.example.org/ ").as_deref(),
            Some("www.example.org")
        );
        assert_eq!(
            text_host("https://Accounts.Example.com/").as_deref(),
            Some("accounts.example.com")
        );
        assert_eq!(
            text_host("http://example.org").as_deref(),
            Some("example.org")
        );
        assert_eq!(
            text_host("bücher.example").as_deref(),
            Some("xn--bcher-kva.example")
        );
        assert_eq!(
            text_host("exаmple.com").as_deref(),
            Some("xn--exmple-4nf.com")
        );
        assert_eq!(
            text_host("ПРИМЕР.испытание").as_deref(),
            Some("xn--e1afmkfd.xn--80akhbyknj4f")
        );
        assert_eq!(
            text_host("ｅｘａｍｐｌｅ.com").as_deref(),
            Some("example.com")
        );
        for (url, host) in [
            ("example.com/reset", "example.com"),
            ("https://www.Bank.example/login", "www.bank.example"),
            (
                "https://accounts.example.com/login?next=/home#top",
                "accounts.example.com",
            ),
            ("example.com:8080", "example.com"),
            ("http://example.org:8443/a/b", "example.org"),
            ("example.org?ref=mail", "example.org"),
            ("example.com.", "example.com"),
        ] {
            assert_eq!(text_host(url).as_deref(), Some(host), "{url}");
        }
        for not in [
            "",
            "Verify",
            "Verify example.com",
            "ada@example.com",
            "https://ada@example.com/reset",
            "https://example.com/reset now",
            "1.5/10",
            "192.168.1.1/admin",
            "3.50",
            "192.168.1.1",
            "example",
            "example.com:port",
            "https://",
            "ex_ample.com",
            "a..example.com",
            "例え♥.example",
        ] {
            assert_eq!(text_host(not), None, "{not}");
        }
    }

    #[test]
    fn decorations_around_a_host_are_ignored() {
        for text in [
            "accounts.example.com →",
            "› accounts.example.com",
            "<https://accounts.example.com/reset>",
            "(accounts.example.com)",
            "«accounts.example.com»",
            "accounts.example.com.",
            "🔒 https://accounts.example.com/",
        ] {
            assert_eq!(
                text_host(text).as_deref(),
                Some("accounts.example.com"),
                "{text}"
            );
        }
        for text in [
            "→",
            "Go to accounts.example.com",
            "accounts.example.com now",
        ] {
            assert_eq!(text_host(text), None, "{text}");
        }
    }

    #[test]
    fn trackers_match_hosts_and_subdomains() {
        let data = embedded().unwrap();
        assert!(is_tracker(data, "u4812.ct.sendgrid.net"));
        assert!(is_tracker(data, "ct.sendgrid.net"));
        assert!(is_tracker(data, "example.us1.list-manage.com"));
        assert!(!is_tracker(data, "notsendgrid.net"));
        assert!(!is_tracker(data, "ct.sendgrid.net.evil.example"));
        assert!(!is_tracker(data, "example.com"));
    }
}
