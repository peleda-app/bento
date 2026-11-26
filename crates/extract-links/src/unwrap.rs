use bento_input::is_valid_domain;

use crate::data::{Data, Decoder, Wrapper};
use crate::href::{percent_decode_lossy, percent_decode_strict};

/// Most wrappers removed; a deeper chain gives no target.
pub(crate) const MAX_DEPTH: usize = 4;
/// Longest URL read at any step.
pub(crate) const MAX_BYTES: usize = 8 * 1024;

const RUN_CODES: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// The parts of an absolute `http(s)` URL with a host and no user information.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Parts<'a> {
    pub host: String,
    pub path: &'a str,
    pub query: Option<&'a str>,
}

enum Step {
    NotWrapper,
    Malformed,
    Unwrapped(String),
}

fn strip_scheme(s: &str) -> Option<&str> {
    for scheme in ["https://", "http://"] {
        if s.get(..scheme.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(scheme))
        {
            return s.get(scheme.len()..);
        }
    }
    None
}

/// Splits an absolute `http(s)` URL. `None` without such a scheme, with user information, an
/// empty authority, a character outside `[A-Za-z0-9.-]` in the host, an IP-literal bracket or a
/// bad port. A backslash ends the authority, as browsers read it.
pub(crate) fn split_url(s: &str) -> Option<Parts<'_>> {
    let rest = strip_scheme(s)?;
    let end = rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len());
    let authority = rest.get(..end)?;
    let host = match authority.rsplit_once(':') {
        Some((host, port)) => {
            if port.is_empty() || port.len() > 5 || !port.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            host
        }
        None => authority,
    };
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return None;
    }
    let after = rest.get(end..)?;
    let path_end = after.find(['?', '#']).unwrap_or(after.len());
    let path = after.get(..path_end)?;
    let query = after
        .get(path_end..)
        .and_then(|q| q.strip_prefix('?'))
        .map(|q| q.split('#').next().unwrap_or(q));
    Some(Parts {
        host: host.to_ascii_lowercase(),
        path,
        query,
    })
}

fn form_decode(s: &str) -> String {
    percent_decode_lossy(&s.replace('+', " "))
}

fn query_params<'q>(query: &'q str, name: &'q str) -> impl Iterator<Item = String> + 'q {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter_map(move |pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (form_decode(key) == name).then(|| form_decode(value))
        })
}

/// The one value the listed parameters carry: `None` when none is present or when they carry
/// different values, since the wrapper's own choice among them is unknown (fail closed).
fn only_value(values: impl Iterator<Item = String>) -> Option<String> {
    let mut values = values;
    let first = values.next()?;
    values.all(|v| v == first).then_some(first)
}

fn raw_param(query: &str, name: &str) -> Option<String> {
    only_value(
        query
            .split('&')
            .filter_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))
            .map(str::to_string),
    )
}

fn second_round(value: String) -> String {
    if strip_scheme(&value).is_some() {
        return value;
    }
    let encoded = ["http%3a", "https%3a"].iter().any(|p| {
        value
            .get(..p.len())
            .is_some_and(|v| v.eq_ignore_ascii_case(p))
    });
    if encoded {
        percent_decode_lossy(&value)
    } else {
        value
    }
}

fn decode(wrapper: &Wrapper, parts: &Parts<'_>, current: &str) -> Option<String> {
    match wrapper.decoder {
        Decoder::Query => {
            let query = parts.query?;
            only_value(wrapper.params.iter().flat_map(|p| query_params(query, p))).map(second_round)
        }
        Decoder::Percent => {
            percent_decode_strict(&raw_param(parts.query?, wrapper.params.first()?)?)
        }
        Decoder::ProofpointV2 => {
            let raw = raw_param(parts.query?, wrapper.params.first()?)?;
            percent_decode_strict(&raw.replace('-', "%").replace('_', "/"))
        }
        Decoder::ProofpointV3 => decode_v3(current),
    }
}

fn step(data: &Data, current: &str) -> Step {
    let Some(parts) = split_url(current) else {
        return Step::NotWrapper;
    };
    let Some(wrapper) = data.wrapper_for(&parts.host, parts.path) else {
        return Step::NotWrapper;
    };
    match decode(wrapper, &parts, current)
        .filter(|d| d.len() <= MAX_BYTES && split_url(d).is_some())
    {
        Some(next) => Step::Unwrapped(next),
        None => Step::Malformed,
    }
}

/// The host of the target of a known wrapper, as a valid lowercase A-label domain.
///
/// `None` when the href is not a wrapper of the table, when any step meets a wrapper it cannot
/// decode (fail closed), when the chain is deeper than [`MAX_DEPTH`], or when the final host is
/// not a valid domain (IP literals, non-ASCII hosts, user information, trailing dots).
pub(crate) fn unwrapped_host(data: &Data, href: &str) -> Option<String> {
    if href.len() > MAX_BYTES {
        return None;
    }
    let mut current = href.to_owned();
    let mut depth = 0;
    loop {
        match step(data, &current) {
            Step::NotWrapper => break,
            Step::Malformed => return None,
            Step::Unwrapped(next) => {
                if depth == MAX_DEPTH {
                    return None;
                }
                depth += 1;
                current = next;
            }
        }
    }
    if depth == 0 {
        return None;
    }
    let host = split_url(&current)?.host;
    is_valid_domain(&host).then_some(host)
}

fn base64url(s: &str) -> Option<Vec<u8>> {
    let body = s.trim_end_matches('=');
    if body.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() * 3 / 4);
    let mut acc: u32 = 0;
    let mut bits = 0;
    for b in body.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

/// Proofpoint v3: `/v3/__<url>__;<base64 markers>!...`, each `*` in the URL replaced by the next
/// marker character and `**X` by a run of 2 to 65 of them; too few or unused markers fail.
fn decode_v3(input: &str) -> Option<String> {
    let (_, after_scheme) = input.split_once("://")?;
    let start = after_scheme.find(['/', '\\', '?', '#'])?;
    let body = after_scheme.get(start..)?.strip_prefix("/v3/__")?;
    let (encoded_url, tail) = body.split_once("__;")?;
    if encoded_url.is_empty() {
        return None;
    }
    let (encoded_markers, _) = tail.split_once('!')?;
    let url = percent_decode_strict(encoded_url)?;
    let markers = String::from_utf8(base64url(encoded_markers)?).ok()?;
    let mut markers = markers.chars();
    let mut out = String::with_capacity(url.len());
    let mut chars = url.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '*' {
            out.push(c);
            continue;
        }
        if chars.next_if_eq(&'*').is_some() {
            let code = u8::try_from(chars.next()?).ok()?;
            let run = RUN_CODES.iter().position(|&r| r == code)? + 2;
            for _ in 0..run {
                out.push(markers.next()?);
            }
        } else {
            out.push(markers.next()?);
        }
    }
    markers.next().is_none().then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::embedded;

    fn host(url: &str) -> Option<String> {
        unwrapped_host(embedded().unwrap(), url)
    }

    fn b64(s: &str) -> String {
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let bytes = s.as_bytes();
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let n = chunk.iter().fold(0u32, |acc, &b| (acc << 8) | u32::from(b))
                << (8 * (3 - chunk.len()));
            for i in 0..=chunk.len() {
                out.push(A[((n >> (18 - 6 * i)) & 63) as usize] as char);
            }
        }
        out
    }

    fn google(inner: &str) -> String {
        let mut enc = String::new();
        for b in inner.bytes() {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                enc.push(b as char);
            } else {
                enc.push_str(&format!("%{b:02X}"));
            }
        }
        format!("https://www.google.com/url?q={enc}")
    }

    #[test]
    fn google_url() {
        assert_eq!(
            host("https://www.google.com/url?q=https%3A%2F%2Fexample.com%2Freset%3Ft%3D1&sa=D")
                .as_deref(),
            Some("example.com")
        );
        assert_eq!(
            host("https://WWW.GOOGLE.COM/url?url=https://Example.ORG/a").as_deref(),
            Some("example.org")
        );
        assert_eq!(
            host("https://www.google.com/url?q=https%253A%252F%252Fexample.net%252Fverify")
                .as_deref(),
            Some("example.net")
        );
    }

    #[test]
    fn repeated_parameters_must_agree() {
        assert_eq!(
            host("https://www.google.com/url?q=https://a.example/&q=https://b.example/"),
            None
        );
        assert_eq!(
            host("https://www.google.com/url?q=https://a.example/&url=https://b.example/"),
            None
        );
        assert_eq!(
            host("https://www.google.com/url?q=https://a.example/&%71=https://b.example/"),
            None,
            "an encoded parameter name counts"
        );
        assert_eq!(
            host("https://www.google.com/url?q=https://a.example/&q=https://a.example/").as_deref(),
            Some("a.example")
        );
        assert_eq!(
            host(
                "https://urldefense.proofpoint.com/v1/url?u=https%3A%2F%2Fa.example%2F&u=https%3A%2F%2Fb.example%2F"
            ),
            None
        );
        assert_eq!(
            host(
                "https://urldefense.proofpoint.com/v2/url?u=https-3A__a.example_&u=https-3A__b.example_"
            ),
            None
        );
    }

    #[test]
    fn safelinks() {
        assert_eq!(
            host("https://nam12.safelinks.protection.outlook.com/?url=https%3A%2F%2Faccounts.example.com%2Fverify&data=05%7C01&reserved=0")
                .as_deref(),
            Some("accounts.example.com")
        );
        assert_eq!(
            host("https://eur01.safelinks.protection.outlook.com/ap/t-59584e83/?url=https%3A%2F%2Fexample.org%2F").as_deref(),
            Some("example.org")
        );
    }

    #[test]
    fn proofpoint_v1_and_v2() {
        assert_eq!(
            host("https://urldefense.proofpoint.com/v1/url?u=https%3A%2F%2Fexample.com%2Fsign-in%3Fa%3Db&k=abc%3D%0A&r=x").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            host("https://urldefense.proofpoint.com/v2/url?u=https-3A__example.com_path-5Fname_page-3Fid-3D7-26x-3Dy&d=DwMFaQ&c=abc&e=")
                .as_deref(),
            Some("example.com")
        );
    }

    #[test]
    fn proofpoint_v3() {
        let url = format!(
            "https://urldefense.com/v3/__https://example.com/confirm?id=*1&next=**Edone__;{}!!AbCdEf!GhIjKl$",
            b64("2/a/b/c")
        );
        assert_eq!(host(&url).as_deref(), Some("example.com"));
        assert_eq!(
            decode_v3(&url).as_deref(),
            Some("https://example.com/confirm?id=21&next=/a/b/cdone")
        );
        assert_eq!(
            host("https://urldefense.com/v3/__https://example.org/plain__;!!AbC!dEf$").as_deref(),
            Some("example.org")
        );
        let starred_host = format!(
            "https://urldefense.com/v3/__https://ex*mple.com/__;{}!!x",
            b64("a")
        );
        assert_eq!(host(&starred_host).as_deref(), Some("example.com"));
    }

    #[test]
    fn nested_wrappers_unwrap_to_the_last_target() {
        let inner =
            "https://nam01.safelinks.protection.outlook.com/?url=https%3A%2F%2Fexample.com%2Fmagic";
        assert_eq!(host(&google(inner)).as_deref(), Some("example.com"));
        let mut chain = "https://example.net/end".to_string();
        for _ in 0..MAX_DEPTH {
            chain = google(&chain);
        }
        assert_eq!(host(&chain).as_deref(), Some("example.net"));
        assert_eq!(host(&google(&chain)), None);
    }

    #[test]
    fn malformed_wrappers_fail_closed() {
        for case in [
            "https://www.google.com/url?sa=D",
            "https://www.google.com/url?q=not%20a%20url",
            "https://www.google.com/url?q=%2Frelative",
            "https://www.google.com/url?q=javascript%3Aalert(1)",
            "https://www.google.com/url?q=ftp%3A%2F%2Fexample.com%2F",
            "https://www.google.com/url?q=https%3A%2F%2Fuser%3Apw%40example.com%2F",
            "https://www.google.com/url?q=https%3A%2F%2F192.168.0.1%2F",
            "https://www.google.com/url?q=https%3A%2F%2F%5B%3A%3A1%5D%2F",
            "https://www.google.com/url?q=https%3A%2F%2Fb%C3%BCcher.example%2F",
            "https://www.google.com/url?q=https%3A%2F%2Fexample.com.%2F",
            "https://www.google.com/url?q=https%3A%2F%2Fexa%09mple.com%2F",
            "https://nam12.safelinks.protection.outlook.com/?data=x",
            "https://urldefense.proofpoint.com/v1/url?u=https%3A%2F%2Fexample.com%zz",
            "https://urldefense.proofpoint.com/v2/url?u=https-3A__example.com-ZZ",
            "https://urldefense.proofpoint.com/v2/url?d=x",
            "https://urldefense.com/v3/__https://example.com/*__;!!x",
            "https://urldefense.com/v3/__https://example.com/__;YQ!!x",
            "https://urldefense.com/v3/__https://example.com/**?__;YWJj!!x",
            "https://urldefense.com/v3/__https://example.com/*__;@@@!!x",
            "https://urldefense.com/v3/__https://example.com/__;",
            "https://urldefense.com/v3/____;!!x",
            "https://urldefense.com/v3/__mailto:a@example.com__;!!x",
        ] {
            assert_eq!(host(case), None, "{case}");
        }
        assert_eq!(host(&google("https://www.google.com/url?sa=D")), None);
    }

    #[test]
    fn look_alikes_are_not_wrappers() {
        for case in [
            "https://evil.example/url?q=https%3A%2F%2Fexample.com%2F",
            "https://safelinks.protection.outlook.com.evil.example/?url=https%3A%2F%2Fexample.com%2F",
            "https://safelinks.protection.outlook.com/?url=https%3A%2F%2Fexample.com%2F",
            "https://evilsafelinks.protection.outlook.com/?url=https%3A%2F%2Fexample.com%2F",
            "https://www.google.com.evil.example/url?q=https%3A%2F%2Fexample.com%2F",
            "https://google.com/url?q=https%3A%2F%2Fexample.com%2F",
            "https://www.google.com/search?q=https%3A%2F%2Fexample.com%2F",
            "https://urldefense.com@evil.example/v3/__https://example.com/__;!!x",
            "https://user@www.google.com/url?q=https%3A%2F%2Fexample.com%2F",
            "https://urldefense.com.evil.example/v3/__https://example.com/__;!!x",
            "https://urldefense.proofpoint.com/v3/__https://example.com/__;!!x",
            "https://urldefense.com/v2/url?u=https-3A__example.com",
            "ftp://www.google.com/url?q=https%3A%2F%2Fexample.com%2F",
            "https://www.google.com./url?q=https%3A%2F%2Fexample.com%2F",
            "https://example.com/verify",
            "not a url",
            "",
        ] {
            assert_eq!(host(case), None, "{case}");
        }
    }

    #[test]
    fn long_input_is_refused() {
        let long = format!(
            "https://www.google.com/url?q=https%3A%2F%2Fexample.com%2F{}",
            "a".repeat(MAX_BYTES)
        );
        assert_eq!(host(&long), None);
    }

    #[test]
    fn urls_split_like_browsers() {
        assert_eq!(
            split_url("HTTPS://Example.COM:8443/a/b?x=1#top"),
            Some(Parts {
                host: "example.com".into(),
                path: "/a/b",
                query: Some("x=1")
            })
        );
        assert_eq!(
            split_url("https://evil.example\\@bank.example/").map(|p| p.host),
            Some("evil.example".into())
        );
        assert_eq!(
            split_url("https://example.com"),
            Some(Parts {
                host: "example.com".into(),
                path: "",
                query: None
            })
        );
        for bad in [
            "https://",
            "https://a@b.example/",
            "https://b.example:x/",
            "https://[::1]/",
            "mailto:a@b.example",
            "https:/b.example",
        ] {
            assert_eq!(split_url(bad), None, "{bad}");
        }
    }

    proptest::proptest! {
        #[test]
        fn never_panics_on_any_string(s in "\\PC{0,200}", t in "[a-zA-Z0-9:/?=&%._~*!;$@\\\\-]{0,200}") {
            let data = embedded().unwrap();
            let _ = unwrapped_host(data, &s);
            let _ = unwrapped_host(data, &t);
            let _ = split_url(&t);
            let _ = decode_v3(&t);
            let _ = crate::host::text_host(&s);
            let _ = crate::href::Href::new(&t).path_token(data);
            let _ = crate::href::authority_host(&s);
            let _ = crate::href::authority_host(&t);
        }

        #[test]
        fn a_second_different_target_hides_the_first(a in "[a-z]{1,10}\\.example", b in "[a-z]{1,10}\\.test") {
            let href = format!("{}&q=https%3A%2F%2F{b}%2F", google(&format!("https://{a}/")));
            proptest::prop_assert_eq!(unwrapped_host(embedded().unwrap(), &href), None);
        }

        #[test]
        fn hosts_off_the_list_are_never_unwrapped(host in "[a-z]{1,12}\\.(example|test)", path in "[a-zA-Z0-9/?=&%._-]{0,60}") {
            let href = format!("https://{host}/{path}");
            proptest::prop_assert_eq!(unwrapped_host(embedded().unwrap(), &href), None);
        }

        #[test]
        fn unwrapped_hosts_are_valid_domains(target in "[a-z]{1,10}\\.(example|test)", path in "[a-z0-9/]{0,20}") {
            let inner = format!("https://{target}/{path}");
            let href = google(&inner);
            let host = unwrapped_host(embedded().unwrap(), &href);
            proptest::prop_assert_eq!(host.as_deref(), Some(target.as_str()));
        }
    }

    #[test]
    fn base64url_decodes_with_or_without_padding() {
        assert_eq!(base64url("YWJj").as_deref(), Some(&b"abc"[..]));
        assert_eq!(base64url("YQ").as_deref(), Some(&b"a"[..]));
        assert_eq!(base64url("YQ==").as_deref(), Some(&b"a"[..]));
        assert_eq!(base64url("w6k").as_deref(), Some("é".as_bytes()));
        assert_eq!(base64url("Y"), None);
        assert_eq!(base64url("@@"), None);
        assert_eq!(base64url("").as_deref(), Some(&b""[..]));
    }
}
