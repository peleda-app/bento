use crate::data::{Data, PathToken};

const DECODE_ROUNDS: usize = 2;
const MAX_HOSTS: usize = 32;

/// An href in the two forms the scoring rules read: ASCII-lowercased as written, and lowercased
/// after percent-decoding (at most two rounds), so the target of a wrapped link is visible.
pub(crate) struct Href {
    lowered: String,
    decoded: String,
}

impl Href {
    pub(crate) fn new(raw: &str) -> Self {
        let mut decoded = raw.to_owned();
        for _ in 0..DECODE_ROUNDS {
            let next = percent_decode_lossy(&decoded);
            if next == decoded {
                break;
            }
            decoded = next;
        }
        Self {
            lowered: raw.to_ascii_lowercase(),
            decoded: decoded.to_lowercase(),
        }
    }

    pub(crate) fn lowered(&self) -> &str {
        &self.lowered
    }

    fn forms(&self) -> [&str; 2] {
        [&self.lowered, &self.decoded]
    }

    /// The skip token earliest in the table that occurs anywhere in either form.
    pub(crate) fn skip<'a>(&self, data: &'a Data) -> Option<&'a str> {
        let mut best: Option<usize> = None;
        for form in self.forms() {
            for m in data.skip_matcher.find_overlapping_iter(form) {
                let id = m.pattern().as_usize();
                if best.is_none_or(|b| id < b) {
                    best = Some(id);
                }
            }
        }
        best.and_then(|id| data.skip.get(id)).map(String::as_str)
    }

    /// The URL token that names an action before one that does not, then the earliest, then the
    /// longest, then the earliest in the table.
    pub(crate) fn path_token<'a>(&self, data: &'a Data) -> Option<&'a PathToken> {
        self.forms()
            .into_iter()
            .flat_map(|form| {
                data.path_matcher
                    .find_overlapping_iter(form)
                    .filter_map(move |m| {
                        let id = m.pattern().as_usize();
                        let token = data.paths.get(id)?;
                        boundary_ok(form.as_bytes(), m.start(), m.end(), &token.token).then(|| {
                            (
                                (
                                    token.action.is_none(),
                                    m.start(),
                                    usize::MAX - token.token.len(),
                                    id,
                                ),
                                token,
                            )
                        })
                    })
            })
            .min_by_key(|(key, _)| *key)
            .map(|(_, token)| token)
    }

    /// Hosts named after a `://` in the decoded form, without port or user information, at most
    /// 32.
    pub(crate) fn hosts(&self) -> impl Iterator<Item = &str> {
        self.decoded
            .match_indices("://")
            .filter_map(|(at, sep)| {
                let rest = self.decoded.get(at + sep.len()..)?;
                let end = rest
                    .find(|c: char| "/?#&\\\"' ".contains(c) || c.is_whitespace())
                    .unwrap_or(rest.len());
                let authority = rest.get(..end)?;
                let host = authority.rsplit('@').next()?;
                let host = host.split(':').next()?.trim_end_matches('.');
                (!host.is_empty()).then_some(host)
            })
            .take(MAX_HOSTS)
    }
}

/// The host a browser would connect to for an absolute `http(s)` href, lowercased, with a single
/// trailing dot removed: the authority ends at the first `/`, `\\`, `?` or `#`, user information
/// before the last `@` is dropped, then a port. `None` without such a scheme, with an empty host
/// or a malformed IP literal or port. No percent-decoding, so an encoded host never equals a
/// domain.
pub(crate) fn authority_host(href: &str) -> Option<String> {
    let rest = ["https://", "http://"].iter().find_map(|scheme| {
        href.get(..scheme.len())
            .filter(|p| p.eq_ignore_ascii_case(scheme))
            .and_then(|_| href.get(scheme.len()..))
    })?;
    let end = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
    let authority = rest.get(..end)?;
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = if host_port.starts_with('[') {
        let close = host_port.find(']')?;
        let (host, port) = host_port.split_at(close + 1);
        port_ok(port).then_some(host)?
    } else {
        match host_port.rsplit_once(':') {
            Some((host, port)) => port_ok(&format!(":{port}")).then_some(host)?,
            None => host_port,
        }
    };
    let host = host.strip_suffix('.').unwrap_or(host);
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

fn port_ok(port: &str) -> bool {
    match port.strip_prefix(':') {
        Some(digits) => digits.len() <= 5 && digits.bytes().all(|b| b.is_ascii_digit()),
        None => port.is_empty(),
    }
}

fn boundary_ok(bytes: &[u8], start: usize, end: usize, token: &str) -> bool {
    let before = start.checked_sub(1).and_then(|i| bytes.get(i)).copied();
    let after = bytes.get(end).copied();
    if token.starts_with('/') {
        let continues = after.is_some_and(|b| b.is_ascii_alphanumeric() || b >= 0x80);
        !matches!(before, Some(b'/' | b':')) && (token.ends_with('/') || !continues)
    } else if token.ends_with('=') {
        matches!(before, Some(b'?' | b'&' | b';' | b'#'))
    } else {
        true
    }
}

/// Whether `host` is `domain` or one of its subdomains.
pub(crate) fn host_in(host: &str, domain: &str) -> bool {
    host.strip_suffix(domain)
        .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// Percent-decoding that keeps broken escapes as written and replaces invalid UTF-8.
pub(crate) fn percent_decode_lossy(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        if b == b'%'
            && let (Some(hi), Some(lo)) = (
                bytes.get(i + 1).and_then(|h| hex(*h)),
                bytes.get(i + 2).and_then(|l| hex(*l)),
            )
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(b);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Strict percent-decoding: `None` on a broken escape or invalid UTF-8.
pub(crate) fn percent_decode_strict(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut iter = bytes.iter();
    while let Some(&b) = iter.next() {
        if b == b'%' {
            let hi = hex(*iter.next()?)?;
            let lo = hex(*iter.next()?)?;
            out.push((hi << 4) | lo);
        } else {
            out.push(b);
        }
    }
    String::from_utf8(out).ok()
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::embedded;
    use bento_extract::LinkAction;

    fn path(href: &str) -> Option<(Option<LinkAction>, String)> {
        Href::new(href)
            .path_token(embedded().unwrap())
            .map(|t| (t.action, t.token.clone()))
    }

    #[test]
    fn path_tokens_need_segment_boundaries() {
        assert_eq!(
            path("https://example.com/account/Verify?x=1"),
            Some((Some(LinkAction::VerifyEmail), "/verify".into()))
        );
        assert_eq!(
            path("https://example.com/verify-email"),
            Some((Some(LinkAction::VerifyEmail), "/verify-email".into()))
        );
        assert_eq!(path("https://example.com/verifyx"), None);
        assert_eq!(path("https://verify.example.com/"), None);
        assert_eq!(
            path("https://example.com/a?token=1"),
            Some((None, "token=".into()))
        );
        assert_eq!(path("https://example.com/a?mytoken=1"), None);
    }

    #[test]
    fn action_tokens_win_then_earliest_then_longest() {
        assert_eq!(
            path("https://example.com/a?token=1&next=/reset"),
            Some((Some(LinkAction::PasswordReset), "/reset".into()))
        );
        assert_eq!(
            path("https://example.com/approve-sign-in?t=1"),
            Some((Some(LinkAction::ApproveSignIn), "/approve-sign-in".into()))
        );
        assert_eq!(
            path("https://example.com/approve?t=1"),
            Some((Some(LinkAction::Confirm), "/approve".into()))
        );
        assert_eq!(
            path("https://example.com/auth/magic"),
            Some((Some(LinkAction::SignIn), "/auth".into()))
        );
    }

    #[test]
    fn wrapped_paths_are_read_decoded() {
        let wrapped = "https://eur01.safelinks.protection.outlook.com/?url=https%3A%2F%2Fexample.com%2Freset%3Ft%3D1&data=x";
        assert_eq!(
            path(wrapped),
            Some((Some(LinkAction::PasswordReset), "/reset".into()))
        );
        let double = "https://www.google.com/url?q=https%253A%252F%252Fexample.com%252Fverify";
        assert_eq!(
            path(double),
            Some((Some(LinkAction::VerifyEmail), "/verify".into()))
        );
    }

    #[test]
    fn hosts_include_wrapped_targets() {
        let href = Href::new(
            "https://www.google.com/url?q=https%3A%2F%2Fuser@WWW.Facebook.com:443%2Fpage",
        );
        let hosts: Vec<&str> = href.hosts().collect();
        assert_eq!(hosts, ["www.google.com", "www.facebook.com"]);
        assert!(host_in("www.facebook.com", "facebook.com"));
        assert!(host_in("facebook.com", "facebook.com"));
        assert!(!host_in("notfacebook.com", "facebook.com"));
        let many = format!(
            "https://example.com/?{}",
            "a=https://x.example&".repeat(100)
        );
        assert_eq!(Href::new(&many).hosts().count(), MAX_HOSTS);
    }

    #[test]
    fn skip_tokens_read_both_forms() {
        let data = embedded().unwrap();
        assert_eq!(
            Href::new("https://example.com/r?u=%2Funsubscribe").skip(data),
            Some("unsubscribe")
        );
        assert_eq!(
            Href::new("https://example.com/email/preferences").skip(data),
            Some("preferences")
        );
        assert_eq!(Href::new("https://example.com/verify").skip(data), None);
        assert_eq!(
            Href::new("https://example.com/d%C3%A9sinscription").skip(data),
            Some("désinscription")
        );
    }

    #[test]
    fn authority_hosts_follow_browsers() {
        for (href, host) in [
            (
                "https://Accounts.Example.com/reset",
                Some("accounts.example.com"),
            ),
            (
                "https://accounts.example.com:443/x",
                Some("accounts.example.com"),
            ),
            (
                "https://accounts.example.com:/x",
                Some("accounts.example.com"),
            ),
            (
                "https://accounts.example.com./x",
                Some("accounts.example.com"),
            ),
            (
                "https://accounts.example.com?x=1",
                Some("accounts.example.com"),
            ),
            (
                "https://accounts.example.com#x",
                Some("accounts.example.com"),
            ),
            (
                "https://evil.example\\@accounts.example.com/",
                Some("evil.example"),
            ),
            (
                "https://accounts.example.com@evil.example/",
                Some("evil.example"),
            ),
            ("https://a.example%2F@evil.example/", Some("evil.example")),
            ("https://ex%61mple.com/", Some("ex%61mple.com")),
            ("https://[2001:DB8::1]:8443/x", Some("[2001:db8::1]")),
            ("https://192.0.2.1/x", Some("192.0.2.1")),
            ("https:///evil.example/", None),
            ("https://accounts.example.com:x/", None),
            ("https://[::1/", None),
            ("mailto:a@example.com", None),
        ] {
            assert_eq!(authority_host(href).as_deref(), host, "{href}");
        }
    }

    #[test]
    fn decoding_never_panics_on_broken_escapes() {
        for raw in ["%", "%Z1", "%e2%82", "abc%", "%%41", "\u{0}%ff"] {
            let _ = Href::new(raw);
        }
        assert_eq!(percent_decode_lossy("%41%2f%zz"), "A/%zz");
        assert_eq!(
            percent_decode_strict("https%3A%2F%2Fexample.com").as_deref(),
            Some("https://example.com")
        );
        assert_eq!(percent_decode_strict("a+b").as_deref(), Some("a+b"));
        for bad in ["%", "%4", "%zz", "%ff"] {
            assert_eq!(percent_decode_strict(bad), None, "{bad}");
        }
    }
}
