use std::net::{Ipv4Addr, Ipv6Addr};

use unicode_normalization::is_nfc;

use crate::*;

/// Why an input was refused. Names only the field and the rule, never content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum VerifyError {
    /// A list holds more entries than its cap.
    #[error("input field `{0}`: too many entries")]
    TooMany(&'static str),
    /// A string is longer than its cap.
    #[error("input field `{0}`: too long")]
    TooLong(&'static str),
    /// A string holds a control, bidi or invisible character, or a line break where one line is
    /// required.
    #[error("input field `{0}`: forbidden character")]
    Character(&'static str),
    /// A string is not in Unicode normalization form C.
    #[error("input field `{0}`: not NFC")]
    NotNfc(&'static str),
    /// A URL is not printable ASCII with an allowed scheme.
    #[error("input field `{0}`: bad URL")]
    Url(&'static str),
    /// A domain or host is not a lowercase A-label name (or IP literal where allowed).
    #[error("input field `{0}`: bad domain")]
    Domain(&'static str),
    /// An index points past the list it refers to, or indices are out of order.
    #[error("input field `{0}`: bad index")]
    Index(&'static str),
    /// A value does not have the required shape.
    #[error("input field `{0}`: bad format")]
    Format(&'static str),
}

/// Checks every cap and character rule of [`MessageInput`].
///
/// Passing means: every list is within its cap; every string is NFC and within its cap; one-line
/// strings hold no control character; block texts hold no control character other than line
/// breaks and tabs; no string holds a bidi control, zero-width space, word joiner, byte order mark,
/// soft hyphen or tag character; every URL is printable ASCII with an `http`, `https` or `mailto`
/// scheme; every domain is a lowercase A-label name; every index points into its list. Pure and
/// linear in the input size; never panics.
pub fn verify(input: &MessageInput) -> Result<(), VerifyError> {
    line(&input.subject, MAX_SUBJECT_CHARS, "subject")?;

    cap(input.blocks.len(), MAX_BLOCKS, "blocks")?;
    let mut total = 0usize;
    for block in &input.blocks {
        if block.text.len() > MAX_BLOCK_BYTES {
            return Err(VerifyError::TooLong("blocks.text"));
        }
        total += block.text.len();
        text(&block.text, "blocks.text")?;
    }
    if total > MAX_TEXT_BYTES {
        return Err(VerifyError::TooLong("blocks"));
    }

    cap(input.links.len(), MAX_LINKS, "links")?;
    for link in &input.links {
        if let Some(href) = &link.href {
            url(href, "links.href")?;
        }
        if let Some(host) = &link.host {
            if !is_valid_host(host) {
                return Err(VerifyError::Domain("links.host"));
            }
            if link
                .href
                .as_deref()
                .and_then(href_host)
                .is_none_or(|h| !h.eq_ignore_ascii_case(host))
            {
                return Err(VerifyError::Format("links.host"));
            }
        }
        line(&link.text, MAX_LABEL_CHARS, "links.text")?;
        if let Some(label) = &link.aria_label {
            line(label, MAX_LABEL_CHARS, "links.aria_label")?;
        }
        if let Some(block) = link.block {
            index(block, input.blocks.len(), "links.block")?;
        }
    }

    cap(
        input.list.unsubscribe.len(),
        MAX_UNSUBSCRIBE_TARGETS,
        "list.unsubscribe",
    )?;
    for target in &input.list.unsubscribe {
        match target {
            UnsubscribeTarget::Https { url: u } => {
                url(u, "list.unsubscribe.url")?;
                if !u.starts_with("https://") {
                    return Err(VerifyError::Url("list.unsubscribe.url"));
                }
            }
            UnsubscribeTarget::Mailto {
                address: a,
                subject,
            } => {
                address(a, "list.unsubscribe.address")?;
                if let Some(s) = subject {
                    line(s, MAX_NAME_CHARS, "list.unsubscribe.subject")?;
                }
            }
        }
    }

    let sender = &input.sender;
    if let Some(a) = &sender.address {
        address(a, "sender.address")?;
    }
    if let Some(name) = &sender.display_name {
        line(name, MAX_LABEL_CHARS, "sender.display_name")?;
    }
    domain_opt(&sender.domain, "sender.domain")?;
    if let (Some(a), Some(d)) = (&sender.address, &sender.domain)
        && a.rsplit_once('@')
            .is_none_or(|(_, ad)| !ad.eq_ignore_ascii_case(d))
    {
        return Err(VerifyError::Format("sender.domain"));
    }
    domain_opt(&sender.registrable_domain, "sender.registrable_domain")?;
    domain_opt(&sender.reply_to_domain, "sender.reply_to_domain")?;
    domain_opt(&sender.return_path_domain, "sender.return_path_domain")?;

    match &input.auth.trust {
        Trust::Aligned { domain } => domain_req(domain, "auth.trust.domain")?,
        Trust::Relayed { provider } => domain_req(provider, "auth.trust.provider")?,
        Trust::Unverified | Trust::Unknown => {}
    }
    cap(
        input.auth.dkim_pass_domains.len(),
        MAX_DKIM_DOMAINS,
        "auth.dkim_pass_domains",
    )?;
    for d in &input.auth.dkim_pass_domains {
        domain_req(d, "auth.dkim_pass_domains")?;
    }

    cap(input.structured.len(), MAX_STRUCTURED, "structured")?;
    for hint in &input.structured {
        structured(&hint.item, input.links.len())?;
    }

    cap(
        input.machine_codes.len(),
        MAX_MACHINE_CODES,
        "machine_codes",
    )?;
    for code in &input.machine_codes {
        let ok = (1..=MAX_IDENTIFIER_CHARS).contains(&code.code.len())
            && code
                .code
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        if !ok {
            return Err(VerifyError::Format("machine_codes.code"));
        }
        domain_opt(&code.origin, "machine_codes.origin")?;
    }

    cap(
        input.findings.hidden_after.len(),
        MAX_HIDDEN_MARKS,
        "findings.hidden_after",
    )?;
    let mut previous: Option<u32> = None;
    for &mark in &input.findings.hidden_after {
        index(mark, input.blocks.len(), "findings.hidden_after")?;
        if previous.is_some_and(|p| p >= mark) {
            return Err(VerifyError::Index("findings.hidden_after"));
        }
        previous = Some(mark);
    }

    if let Some(tag) = &input.locale_hint {
        let ok = !tag.is_empty()
            && tag.len() <= MAX_LANGUAGE_TAG_BYTES
            && tag
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !ok {
            return Err(VerifyError::Format("locale_hint"));
        }
    }

    if let Some(inv) = &input.invitation {
        invitation(inv)?;
    }
    cap(input.reservations.len(), MAX_RESERVATIONS, "reservations")?;
    for r in &input.reservations {
        reservation(r)?;
    }
    Ok(())
}

fn invitation(inv: &Invitation) -> Result<(), VerifyError> {
    if let Some(uid) = &inv.uid {
        let ok = !uid.is_empty()
            && uid.len() <= MAX_UID_BYTES
            && uid.bytes().all(|b| (0x21..=0x7e).contains(&b));
        if !ok {
            return Err(VerifyError::Format("invitation.uid"));
        }
    }
    if let Some(s) = &inv.summary {
        line(s, MAX_LABEL_CHARS, "invitation.summary")?;
    }
    if let Some(o) = &inv.organizer {
        address(&o.address, "invitation.organizer.address")?;
        if let Some(n) = &o.name {
            line(n, MAX_LABEL_CHARS, "invitation.organizer.name")?;
        }
    }
    when_opt(&inv.start, "invitation.start")?;
    when_opt(&inv.end, "invitation.end")?;
    zone_opt(&inv.time_zone, "invitation.time_zone")?;
    zone_opt(&inv.end_time_zone, "invitation.end_time_zone")?;
    if let Some(l) = &inv.location {
        line(l, MAX_LABEL_CHARS, "invitation.location")?;
    }
    Ok(())
}

fn reservation(r: &ReservationFact) -> Result<(), VerifyError> {
    ident_opt(&r.reference, "reservations.reference")?;
    name_opt(&r.name, "reservations.name")?;
    name_opt(&r.provider, "reservations.provider")?;
    name_opt(&r.from, "reservations.from")?;
    name_opt(&r.to, "reservations.to")?;
    when_opt(&r.start, "reservations.start")?;
    when_opt(&r.end, "reservations.end")?;
    zone_opt(&r.time_zone, "reservations.time_zone")?;
    zone_opt(&r.end_time_zone, "reservations.end_time_zone")
}

fn when_opt(w: &Option<When>, field: &'static str) -> Result<(), VerifyError> {
    match w {
        Some(w) if !w.is_valid() => Err(VerifyError::Format(field)),
        _ => Ok(()),
    }
}

/// Whether `zone` has the shape of a time zone identifier: 1 to [`MAX_ZONE_BYTES`] bytes of
/// ASCII letters, digits, `/`, `_`, `-`, `+`, `.`, `:` and inner single spaces.
pub fn is_zone_identifier(zone: &str) -> bool {
    !zone.is_empty()
        && zone.len() <= MAX_ZONE_BYTES
        && !zone.starts_with(' ')
        && !zone.ends_with(' ')
        && !zone.contains("  ")
        && zone
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/_-+.: ".contains(&b))
}

fn zone_opt(z: &Option<String>, field: &'static str) -> Result<(), VerifyError> {
    match z {
        Some(z) if !is_zone_identifier(z) => Err(VerifyError::Format(field)),
        _ => Ok(()),
    }
}

/// A lowercase A-label domain name: at least two labels of `[a-z0-9-]{1,63}` without a leading or
/// trailing hyphen, at most 253 bytes, no trailing dot, a last label that is not all digits.
pub fn is_valid_domain(name: &str) -> bool {
    if name.is_empty() || name.len() > MAX_DOMAIN_BYTES {
        return false;
    }
    let mut labels = 0;
    let mut last = "";
    for label in name.split('.') {
        let ok = !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !ok {
            return false;
        }
        labels += 1;
        last = label;
    }
    labels >= 2 && !last.bytes().all(|b| b.is_ascii_digit())
}

fn is_valid_host(host: &str) -> bool {
    if is_valid_domain(host) || host.parse::<Ipv4Addr>().is_ok() {
        return true;
    }
    host.strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .is_some_and(|h| h.parse::<Ipv6Addr>().is_ok())
}

/// The host a browser opens for an `http` or `https` URL: the authority after the scheme, up to
/// `/`, `\\`, `?` or `#`, without user information, port or one trailing dot. `None` for any
/// other scheme. Percent escapes are not decoded: an adapter whose URL parser decodes them sets
/// `Link::host` to `None` rather than a host this function would not find.
pub fn href_host(href: &str) -> Option<&str> {
    let rest = href
        .strip_prefix("https://")
        .or_else(|| href.strip_prefix("http://"))?;
    let end = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = if host.starts_with('[') {
        host.find(']').map(|i| &host[..=i])?
    } else {
        host.rsplit_once(':').map_or(host, |(h, _)| h)
    };
    let host = host.strip_suffix('.').unwrap_or(host);
    (!host.is_empty()).then_some(host)
}

fn structured(item: &StructuredItem, links: usize) -> Result<(), VerifyError> {
    match item {
        StructuredItem::Order {
            number,
            merchant,
            total,
        } => {
            ident_opt(number, "structured.order.number")?;
            name_opt(merchant, "structured.order.merchant")?;
            money_opt(total, "structured.order.total")
        }
        StructuredItem::Invoice {
            number,
            provider,
            total,
            due: _,
        } => {
            ident_opt(number, "structured.invoice.number")?;
            name_opt(provider, "structured.invoice.provider")?;
            money_opt(total, "structured.invoice.total")
        }
        StructuredItem::Parcel {
            carrier,
            tracking_number,
        } => {
            name_opt(carrier, "structured.parcel.carrier")?;
            ident_opt(tracking_number, "structured.parcel.tracking_number")
        }
        StructuredItem::Reservation {
            reference,
            provider,
            ..
        } => {
            ident_opt(reference, "structured.reservation.reference")?;
            name_opt(provider, "structured.reservation.provider")
        }
        StructuredItem::Action { link, .. } => index(*link, links, "structured.action.link"),
        StructuredItem::Pass { organization, .. } => {
            name_opt(organization, "structured.pass.organization")
        }
    }
}

fn cap(len: usize, max: usize, field: &'static str) -> Result<(), VerifyError> {
    if len > max {
        Err(VerifyError::TooMany(field))
    } else {
        Ok(())
    }
}

fn index(i: u32, len: usize, field: &'static str) -> Result<(), VerifyError> {
    if (i as usize) < len {
        Ok(())
    } else {
        Err(VerifyError::Index(field))
    }
}

fn forbidden(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{061C}'
            | '\u{180E}'
            | '\u{200B}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}'
            | '\u{E0000}'..='\u{E007F}'
    )
}

fn line(s: &str, max_chars: usize, field: &'static str) -> Result<(), VerifyError> {
    if s.len() > max_chars * 4 || s.chars().count() > max_chars {
        return Err(VerifyError::TooLong(field));
    }
    if s.chars().any(|c| c.is_control() || forbidden(c)) {
        return Err(VerifyError::Character(field));
    }
    nfc(s, field)
}

fn text(s: &str, field: &'static str) -> Result<(), VerifyError> {
    if s.chars()
        .any(|c| (c.is_control() && c != '\n' && c != '\t') || forbidden(c))
    {
        return Err(VerifyError::Character(field));
    }
    nfc(s, field)
}

fn nfc(s: &str, field: &'static str) -> Result<(), VerifyError> {
    if s.is_ascii() || is_nfc(s) {
        Ok(())
    } else {
        Err(VerifyError::NotNfc(field))
    }
}

fn url(s: &str, field: &'static str) -> Result<(), VerifyError> {
    if s.len() > MAX_URL_BYTES {
        return Err(VerifyError::TooLong(field));
    }
    let printable = s.bytes().all(|b| (0x21..=0x7e).contains(&b));
    let scheme = s.starts_with("https://") || s.starts_with("http://") || s.starts_with("mailto:");
    if printable && scheme {
        Ok(())
    } else {
        Err(VerifyError::Url(field))
    }
}

fn address(s: &str, field: &'static str) -> Result<(), VerifyError> {
    if s.len() > MAX_ADDRESS_BYTES {
        return Err(VerifyError::TooLong(field));
    }
    line(s, MAX_ADDRESS_BYTES, field)?;
    let Some((local, domain)) = s.rsplit_once('@') else {
        return Err(VerifyError::Format(field));
    };
    if local.is_empty() || s.chars().any(char::is_whitespace) || !is_valid_host(domain) {
        return Err(VerifyError::Format(field));
    }
    Ok(())
}

fn domain_req(d: &str, field: &'static str) -> Result<(), VerifyError> {
    if is_valid_domain(d) {
        Ok(())
    } else {
        Err(VerifyError::Domain(field))
    }
}

fn domain_opt(d: &Option<String>, field: &'static str) -> Result<(), VerifyError> {
    d.as_deref().map_or(Ok(()), |d| domain_req(d, field))
}

fn ident_opt(s: &Option<String>, field: &'static str) -> Result<(), VerifyError> {
    s.as_deref()
        .map_or(Ok(()), |s| line(s, MAX_IDENTIFIER_CHARS, field))
}

fn name_opt(s: &Option<String>, field: &'static str) -> Result<(), VerifyError> {
    s.as_deref()
        .map_or(Ok(()), |s| line(s, MAX_NAME_CHARS, field))
}

fn money_opt(m: &Option<Money>, field: &'static str) -> Result<(), VerifyError> {
    match m {
        Some(m)
            if !(m.currency.len() == 3 && m.currency.bytes().all(|b| b.is_ascii_uppercase())) =>
        {
            Err(VerifyError::Format(field))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn sample() -> MessageInput {
        MessageInput {
            subject: "Your code".into(),
            blocks: vec![TextBlock {
                text: "Code: 482913\nThanks".into(),
                ..Default::default()
            }],
            links: vec![Link {
                href: Some("https://login.example.com/verify?t=1".into()),
                host: Some("login.example.com".into()),
                text: "Verify".into(),
                block: Some(0),
                ..Default::default()
            }],
            sender: Sender {
                address: Some("no-reply@example.com".into()),
                domain: Some("example.com".into()),
                registrable_domain: Some("example.com".into()),
                ..Default::default()
            },
            auth: SenderAuth {
                trust: Trust::Aligned {
                    domain: "example.com".into(),
                },
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn accepts_a_normal_message() {
        assert_eq!(verify(&sample()), Ok(()));
        assert_eq!(verify(&MessageInput::default()), Ok(()));
    }

    fn invitation() -> Invitation {
        Invitation {
            method: CalendarMethod::Request,
            uid: Some("evt-1@example.com".into()),
            sequence: Some(0),
            summary: Some("Planning".into()),
            organizer: Some(Organizer {
                address: "anna@example.com".into(),
                name: Some("Anna".into()),
            }),
            start: Some(When::Local(LocalDateTime {
                date: CalendarDate {
                    year: 2027,
                    month: 3,
                    day: 14,
                },
                hour: 10,
                minute: 0,
                second: 0,
            })),
            end: Some(When::Instant(1_805_000_000)),
            time_zone: Some("Europe/Berlin".into()),
            end_time_zone: None,
            location: Some("Room 4".into()),
            status: None,
            attendees: 3,
            below_forward: false,
        }
    }

    type Mutation = (fn(&mut Invitation), VerifyError);

    #[test]
    fn calendar_facts_are_checked() {
        let mut input = sample();
        input.invitation = Some(invitation());
        assert_eq!(verify(&input), Ok(()));
        let bad: [Mutation; 7] = [
            (
                |i| i.uid = Some("a b".into()),
                VerifyError::Format("invitation.uid"),
            ),
            (
                |i| i.uid = Some("x".repeat(256)),
                VerifyError::Format("invitation.uid"),
            ),
            (
                |i| i.summary = Some("a\u{202E}b".into()),
                VerifyError::Character("invitation.summary"),
            ),
            (
                |i| i.start = Some(When::Instant(MAX_INSTANT + 1)),
                VerifyError::Format("invitation.start"),
            ),
            (
                |i| {
                    i.end = Some(When::Date(CalendarDate {
                        year: 2027,
                        month: 2,
                        day: 30,
                    }))
                },
                VerifyError::Format("invitation.end"),
            ),
            (
                |i| i.time_zone = Some("Europe/Berlin\n".into()),
                VerifyError::Format("invitation.time_zone"),
            ),
            (
                |i| {
                    i.organizer = Some(Organizer {
                        address: "nobody".into(),
                        name: None,
                    })
                },
                VerifyError::Format("invitation.organizer.address"),
            ),
        ];
        for (mutate, want) in bad {
            let mut inv = invitation();
            mutate(&mut inv);
            let mut input = sample();
            input.invitation = Some(inv);
            assert_eq!(verify(&input), Err(want));
        }
    }

    #[test]
    fn reservations_are_capped_and_checked() {
        let fact = ReservationFact {
            kind: ReservationKind::Flight,
            status: Some(ReservationStatus::Confirmed),
            reference: Some("K7QX2M".into()),
            name: Some("EA 101".into()),
            provider: Some("Example Air".into()),
            start: Some(When::Instant(1_805_000_000)),
            end: None,
            time_zone: None,
            end_time_zone: None,
            from: Some("AAA".into()),
            to: Some("BBB".into()),
            below_forward: false,
        };
        let mut input = sample();
        input.reservations = vec![fact.clone(); MAX_RESERVATIONS];
        assert_eq!(verify(&input), Ok(()));
        input.reservations.push(fact.clone());
        assert_eq!(verify(&input), Err(VerifyError::TooMany("reservations")));
        let mut input = sample();
        let mut long = fact;
        long.reference = Some("X".repeat(MAX_IDENTIFIER_CHARS + 1));
        input.reservations = vec![long];
        assert_eq!(
            verify(&input),
            Err(VerifyError::TooLong("reservations.reference"))
        );
    }

    #[test]
    fn zone_identifiers() {
        for ok in [
            "Europe/Berlin",
            "UTC",
            "Etc/GMT+3",
            "W. Europe Standard Time",
        ] {
            assert!(is_zone_identifier(ok), "{ok}");
        }
        for bad in [
            "",
            " UTC",
            "UTC ",
            "a  b",
            "Europe/Berlin\u{0}",
            "Зона",
            &"a".repeat(65),
        ] {
            assert!(!is_zone_identifier(bad));
        }
    }

    #[test]
    fn refuses_bidi_and_invisible_characters() {
        for bad in [
            '\u{202E}',
            '\u{200B}',
            '\u{2066}',
            '\u{FEFF}',
            '\u{00AD}',
            '\u{E0041}',
        ] {
            let mut input = sample();
            input.subject = format!("a{bad}b");
            assert_eq!(verify(&input), Err(VerifyError::Character("subject")));
            let mut input = sample();
            input.blocks[0].text = format!("a{bad}b");
            assert_eq!(verify(&input), Err(VerifyError::Character("blocks.text")));
        }
    }

    #[test]
    fn line_breaks_only_in_blocks() {
        let mut input = sample();
        input.subject = "a\nb".into();
        assert_eq!(verify(&input), Err(VerifyError::Character("subject")));
        let mut input = sample();
        input.blocks[0].text = "a\rb".into();
        assert_eq!(verify(&input), Err(VerifyError::Character("blocks.text")));
    }

    #[test]
    fn refuses_non_nfc() {
        let mut input = sample();
        input.subject = "e\u{0301}".into();
        assert_eq!(verify(&input), Err(VerifyError::NotNfc("subject")));
    }

    #[test]
    fn refuses_bad_urls_and_domains() {
        let mut input = sample();
        input.links[0].href = Some("javascript:alert(1)".into());
        assert_eq!(verify(&input), Err(VerifyError::Url("links.href")));
        let mut input = sample();
        input.links[0].href = Some("https://exa mple.com/".into());
        assert_eq!(verify(&input), Err(VerifyError::Url("links.href")));
        let mut input = sample();
        input.links[0].host = Some("Example.com".into());
        assert_eq!(verify(&input), Err(VerifyError::Domain("links.host")));
        let mut input = sample();
        input.links[0].href = Some("https://192.0.2.1/x".into());
        input.links[0].host = Some("192.0.2.1".into());
        assert_eq!(verify(&input), Ok(()));
        let mut input = sample();
        input.auth.trust = Trust::Aligned {
            domain: "com".into(),
        };
        assert_eq!(
            verify(&input),
            Err(VerifyError::Domain("auth.trust.domain"))
        );
    }

    #[test]
    fn link_host_is_the_host_of_its_href() {
        for href in [
            "https://evil.example/login.example.com",
            "https://login.example.com@evil.example/",
            "https://evil.example\\@login.example.com/",
            "mailto:a@login.example.com",
        ] {
            let mut input = sample();
            input.links[0].href = Some(href.into());
            assert_eq!(
                verify(&input),
                Err(VerifyError::Format("links.host")),
                "{href}"
            );
        }
        let mut input = sample();
        input.links[0].href = None;
        assert_eq!(verify(&input), Err(VerifyError::Format("links.host")));
        for href in [
            "https://LOGIN.example.com:8443/x",
            "https://user@login.example.com/",
            "http://login.example.com?x",
            "https://login.example.com#a",
            "https://login.example.com./x",
        ] {
            let mut input = sample();
            input.links[0].href = Some(href.into());
            assert_eq!(verify(&input), Ok(()), "{href}");
        }
        let mut input = sample();
        input.links[0].host = None;
        assert_eq!(verify(&input), Ok(()));
        assert_eq!(
            href_host("https://[2001:db8::1]:443/"),
            Some("[2001:db8::1]")
        );
        assert_eq!(href_host("https:///x"), None);
    }

    #[test]
    fn sender_domain_is_the_domain_of_the_address() {
        let mut input = sample();
        input.sender.domain = Some("bank.example".into());
        assert_eq!(verify(&input), Err(VerifyError::Format("sender.domain")));
    }

    #[test]
    fn refuses_dangling_indices() {
        let mut input = sample();
        input.links[0].block = Some(1);
        assert_eq!(verify(&input), Err(VerifyError::Index("links.block")));
        let mut input = sample();
        input.structured.push(StructuredHint {
            item: StructuredItem::Action {
                kind: StructuredAction::Confirm,
                link: 3,
            },
            below_forward: false,
        });
        assert_eq!(
            verify(&input),
            Err(VerifyError::Index("structured.action.link"))
        );
        let mut input = sample();
        input.blocks.push(TextBlock::default());
        input.findings.hidden_after = vec![1, 0];
        assert_eq!(
            verify(&input),
            Err(VerifyError::Index("findings.hidden_after"))
        );
    }

    #[test]
    fn enforces_caps() {
        let mut input = sample();
        input.blocks = vec![TextBlock::default(); MAX_BLOCKS + 1];
        assert_eq!(verify(&input), Err(VerifyError::TooMany("blocks")));
        let mut input = sample();
        input.blocks = vec![
            TextBlock {
                text: "a".repeat(MAX_BLOCK_BYTES),
                ..Default::default()
            };
            5
        ];
        assert_eq!(verify(&input), Err(VerifyError::TooLong("blocks")));
        let mut input = sample();
        input.subject = "a".repeat(MAX_SUBJECT_CHARS + 1);
        assert_eq!(verify(&input), Err(VerifyError::TooLong("subject")));
    }

    #[test]
    fn domain_rule() {
        for ok in [
            "example.com",
            "a-b.example.org",
            "xn--80ak6aa92e.com",
            "1.example",
        ] {
            assert!(is_valid_domain(ok), "{ok}");
        }
        for bad in [
            "",
            "com",
            "example.com.",
            "-a.com",
            "a-.com",
            "EXAMPLE.com",
            "a..com",
            "1.2",
            "ex ample.com",
        ] {
            assert!(!is_valid_domain(bad), "{bad}");
        }
    }

    #[test]
    fn errors_carry_no_content() {
        let mut input = sample();
        input.subject = "secret-482913\u{202E}".into();
        let shown = verify(&input).unwrap_err().to_string();
        assert!(!shown.contains("482913"));
    }

    proptest! {
        #[test]
        fn never_panics(subject in ".{0,64}", text in "(?s).{0,256}", href in ".{0,64}") {
            let mut input = sample();
            input.subject = subject;
            input.blocks[0].text = text;
            input.links[0].href = Some(href);
            let _ = verify(&input);
        }
    }
}
