/// The longest address [`normalize_address`] accepts, in bytes.
pub const MAX_ADDRESS_BYTES: usize = 320;
/// The longest domain [`registrable_domain`] accepts, in bytes.
pub const MAX_DOMAIN_BYTES: usize = 253;

/// The address in lowercase with surrounding white space removed, when it has exactly one `@`
/// with a non-empty local part and domain, no white space or control characters and at most
/// [`MAX_ADDRESS_BYTES`] bytes.
pub fn normalize_address(address: &str) -> Option<String> {
    let address = address.trim();
    if address.is_empty()
        || address.len() > MAX_ADDRESS_BYTES
        || address.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return None;
    }
    let (local, domain) = address.split_once('@')?;
    if local.is_empty() || domain.is_empty() || domain.contains('@') {
        return None;
    }
    let domain = domain.trim_end_matches('.');
    if domain.is_empty() || domain.starts_with('.') || domain.contains("..") {
        return None;
    }
    Some(format!(
        "{}@{}",
        local.to_lowercase(),
        domain.to_lowercase()
    ))
}

/// The local part of a normalized address.
pub fn local_part(address: &str) -> &str {
    address.split_once('@').map_or("", |(local, _)| local)
}

/// The domain of a normalized address.
pub fn domain_part(address: &str) -> &str {
    address.split_once('@').map_or("", |(_, domain)| domain)
}

/// The registrable domain (public suffix plus one label) of `domain`, lowercase, from the
/// public suffix list compiled into the `psl` crate. `None` for empty or malformed domains,
/// IP literals and public suffixes themselves.
pub fn registrable_domain(domain: &str) -> Option<String> {
    let domain = domain.trim().trim_end_matches('.').to_lowercase();
    if domain.is_empty()
        || domain.len() > MAX_DOMAIN_BYTES
        || domain.starts_with('.')
        || domain.contains("..")
        || domain.starts_with('[')
        || domain
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '@' | '/' | ':' | '\\'))
        || domain
            .split('.')
            .all(|label| label.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let registrable = psl::domain_str(&domain)?;
    (registrable.contains('.')).then(|| registrable.to_owned())
}

/// The version of the compiled public suffix list handling; part of every fingerprint that
/// depends on [`registrable_domain`].
pub const PSL_VERSION: &str = "psl-2.1";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(
            normalize_address(" Alice@Example.COM ").as_deref(),
            Some("alice@example.com")
        );
        assert_eq!(normalize_address("a@b@c"), None);
        assert_eq!(normalize_address("@example.com"), None);
        assert_eq!(normalize_address("a b@example.com"), None);
        assert_eq!(normalize_address("a@example..com"), None);
        assert_eq!(
            normalize_address("a@example.com.").as_deref(),
            Some("a@example.com")
        );
    }

    #[test]
    fn registrable() {
        assert_eq!(
            registrable_domain("mail.example.com").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            registrable_domain("a.b.example.co.uk").as_deref(),
            Some("example.co.uk")
        );
        assert_eq!(registrable_domain("co.uk"), None);
        assert_eq!(registrable_domain("192.168.0.1"), None);
        assert_eq!(registrable_domain(""), None);
        assert_eq!(registrable_domain("example.com/evil"), None);
    }
}
