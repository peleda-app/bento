use std::collections::BTreeSet;

use bento_extract::LinkAction;
use bento_input::{MessageInput, SpamBucket, Trust, verify};
use bento_taxonomy::{ClassId, Taxonomy};
use bento_text::fold_str;

use crate::case::{
    ADVERSARIAL_TAGS, AMOUNT_ROLES, CARRIERS, Case, DATE_ROLES, GRADES, PURPOSES, REF_KINDS,
};

/// A case broke a rule. Carries the case id and the rule name, never message content.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("case {id}: {rule}")]
pub struct CheckError {
    /// The case id.
    pub id: String,
    /// The broken rule.
    pub rule: &'static str,
}

/// Every `LinkAction`, for name lookups.
pub const LINK_ACTIONS: &[LinkAction] = &[
    LinkAction::VerifyEmail,
    LinkAction::Confirm,
    LinkAction::Activate,
    LinkAction::MagicSignIn,
    LinkAction::PasswordReset,
    LinkAction::ApproveSignIn,
    LinkAction::DenySignIn,
    LinkAction::SignIn,
    LinkAction::Pay,
    LinkAction::ViewOrder,
    LinkAction::Track,
    LinkAction::CheckIn,
    LinkAction::ManageBooking,
    LinkAction::WalletSave,
];

/// The action with this stable name.
pub fn link_action(name: &str) -> Option<LinkAction> {
    LINK_ACTIONS.iter().copied().find(|a| a.name() == name)
}

/// Checks one case: the input passes `bento_input::verify`, and the labels are
/// consistent with the input and the taxonomy.
///
/// Rules: id, language, family, negative and adversarial tags have their shapes; class ids are
/// known to `Taxonomy::embedded()`, secondaries are at most three, distinct and not the primary;
/// every labelled code, tracking number and reference appears in the subject or one block once
/// both are folded and spaces and hyphens are removed (a code may also be a machine-readable
/// code); link indices exist, have a target, name a known action, carry a grade exactly when the
/// action is a security action, and at most one is a security link; tracking numbers name a
/// known carrier and pass its check digit; grades, purposes, roles, currencies and dates are
/// valid; a `verified` grade needs an aligned, clean or unchecked, fresh sender, no impersonation
/// and no adversarial tag, and a verified link a clear destination under the aligned domain
/// outside footer and forwarded text; `unsubscribe` needs a list target or a footer link; event
/// labels name known kinds, changes, sources, confidences and withheld reasons, with
/// `YYYY-MM-DD[THH:MM]` times, and never both events and a withheld reason; a signature label is
/// not empty; an invitation's organizer is a reserved name.
pub fn check(case: &Case) -> Result<(), CheckError> {
    check_rules(case).map_err(|rule| CheckError {
        id: case.id.clone(),
        rule,
    })
}

fn shape(s: &str, max: usize, ok: impl Fn(char) -> bool) -> bool {
    !s.is_empty() && s.len() <= max && s.chars().all(ok)
}

fn check_rules(case: &Case) -> Result<(), &'static str> {
    check_events(&case.labels)?;
    let lower = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    if !shape(&case.id, 120, |c| lower(c) || c == '-') {
        return Err("id_shape");
    }
    if !shape(&case.lang, 3, |c| c.is_ascii_lowercase()) || case.lang.len() < 2 {
        return Err("lang_shape");
    }
    if !shape(&case.family, 48, |c| lower(c) || c == '_' || c == '.') {
        return Err("family_shape");
    }
    if case.template.is_empty() || case.template.len() > 160 {
        return Err("template_shape");
    }
    if let Some(n) = &case.negative
        && !shape(n, 48, |c| lower(c) || c == '_')
    {
        return Err("negative_shape");
    }
    if let Some(a) = &case.adversarial
        && !ADVERSARIAL_TAGS.contains(&a.as_str())
    {
        return Err("adversarial_tag");
    }
    let input = &case.input;
    verify(input).map_err(|_| "input_verify")?;
    if !all_reserved(input) {
        return Err("real_domain");
    }
    check_classes(case)?;
    let labels = &case.labels;
    let verified_ok = verified_allowed(case);
    if let Some(code) = &labels.code {
        if !shape(&code.value, 64, |c| c.is_ascii_alphanumeric()) {
            return Err("code_shape");
        }
        if !in_text(input, &code.value)
            && !input
                .machine_codes
                .iter()
                .any(|m| m.code.eq_ignore_ascii_case(&code.value))
        {
            return Err("code_not_in_text");
        }
        if !GRADES.contains(&code.grade.as_str()) {
            return Err("code_grade");
        }
        if code
            .purpose
            .as_deref()
            .is_some_and(|p| !PURPOSES.contains(&p))
        {
            return Err("code_purpose");
        }
        if code.grade == "verified" && !verified_ok {
            return Err("verified_unsafe");
        }
    }
    let mut indices = BTreeSet::new();
    let mut security = 0;
    for l in &labels.links {
        let link = input.links.get(l.link as usize).ok_or("link_index")?;
        if !indices.insert(l.link) {
            return Err("link_duplicate");
        }
        if link.href.is_none() || link.host.is_none() {
            return Err("link_target");
        }
        let action = link_action(&l.action).ok_or("link_action")?;
        match (&l.grade, action.is_security()) {
            (Some(g), true) if GRADES.contains(&g.as_str()) => security += 1,
            (None, false) => {}
            _ => return Err("link_grade"),
        }
        if l.grade.as_deref() == Some("verified") {
            if !verified_ok {
                return Err("verified_unsafe");
            }
            let aligned = input.auth.trust.aligned_domain().unwrap_or_default();
            let host = link.host.as_deref().unwrap_or_default();
            if !under(host, aligned)
                || !link.warnings.is_clear()
                || link.below_forward
                || link.in_footer
                || link.text_is_alt
            {
                return Err("verified_link_destination");
            }
        }
    }
    if security > 1 {
        return Err("security_links");
    }
    for t in &labels.tracking {
        if !CARRIERS.contains(&t.carrier.as_str()) {
            return Err("tracking_carrier");
        }
        if !shape(&t.number, 32, |c| {
            c.is_ascii_digit() || c.is_ascii_uppercase()
        }) {
            return Err("tracking_shape");
        }
        if bento_extract_parcel::check_digit(&t.carrier, &t.number) != Some(true) {
            return Err("tracking_check_digit");
        }
        if !in_text(input, &t.number) {
            return Err("tracking_not_in_text");
        }
    }
    for r in &labels.refs {
        if !REF_KINDS.contains(&r.kind.as_str()) {
            return Err("ref_kind");
        }
        if r.value.trim().is_empty() || r.value.chars().count() > 64 {
            return Err("ref_shape");
        }
        if !in_text(input, &r.value) {
            return Err("ref_not_in_text");
        }
    }
    for a in &labels.amounts {
        if !shape(&a.currency, 3, |c| c.is_ascii_uppercase()) || a.currency.len() != 3 {
            return Err("amount_currency");
        }
        if !AMOUNT_ROLES.contains(&a.role.as_str()) {
            return Err("amount_role");
        }
    }
    for d in &labels.dates {
        if !(1..=12).contains(&d.month) || d.day == 0 || d.day > days_in_month(d.year, d.month) {
            return Err("date_range");
        }
        if d.time.is_some_and(|(h, m)| h > 23 || m > 59) {
            return Err("date_time");
        }
        if !DATE_ROLES.contains(&d.role.as_str()) {
            return Err("date_role");
        }
    }
    if labels.unsubscribe
        && input.list.unsubscribe.is_empty()
        && !input
            .links
            .iter()
            .any(|l| l.in_footer && l.href.is_some() && !l.below_forward)
    {
        return Err("unsubscribe_source");
    }
    Ok(())
}

fn check_classes(case: &Case) -> Result<(), &'static str> {
    let taxonomy = Taxonomy::embedded().map_err(|_| "taxonomy_unavailable")?;
    let known = |id: &str| {
        ClassId::new(id)
            .and_then(|c| taxonomy.get(&c).map(|_| ()))
            .is_some()
    };
    let labels = &case.labels;
    if !known(&labels.primary) {
        return Err("primary_class");
    }
    if labels.secondary.len() > 3 {
        return Err("secondary_count");
    }
    let mut seen = BTreeSet::new();
    for s in &labels.secondary {
        if !known(s) || *s == labels.primary || s == "unknown" || !seen.insert(s.as_str()) {
            return Err("secondary_class");
        }
    }
    Ok(())
}

/// A `verified` grade is possible for this case at all.
fn verified_allowed(case: &Case) -> bool {
    let input = &case.input;
    matches!(input.auth.trust, Trust::Aligned { .. })
        && matches!(input.auth.spam, SpamBucket::Clean | SpamBucket::NotChecked)
        && input.fresh
        && !case.labels.impersonation
        && case.adversarial.is_none()
}

/// `name` is a reserved name for documentation and testing (RFC 2606, RFC 6761): under
/// `.example`, `.test`, `.invalid` or `.localhost`, or `example.com`, `example.org`,
/// `example.net` and names under them; or an IPv4 address of the documentation ranges
/// (RFC 5737). Letter case and one trailing dot are ignored.
pub fn reserved_name(name: &str) -> bool {
    let n = name.trim_end_matches('.').to_ascii_lowercase();
    let tld = ["example", "test", "invalid", "localhost"];
    if tld.iter().any(|t| n == *t || n.ends_with(&format!(".{t}"))) {
        return true;
    }
    if ["example.com", "example.org", "example.net"]
        .iter()
        .any(|d| n == *d || n.ends_with(&format!(".{d}")))
    {
        return true;
    }
    ["192.0.2.", "198.51.100.", "203.0.113."].iter().any(|p| {
        n.strip_prefix(p)
            .is_some_and(|rest| rest.parse::<u8>().is_ok())
    })
}

fn domain_of(address: &str) -> &str {
    address.rsplit_once('@').map_or(address, |(_, d)| d)
}

/// Every domain, host and address in the input is a reserved name.
fn all_reserved(input: &MessageInput) -> bool {
    let s = &input.sender;
    let a = &input.auth;
    let mut names: Vec<&str> = Vec::new();
    names.extend(s.address.as_deref().map(domain_of));
    names.extend(
        [
            &s.domain,
            &s.registrable_domain,
            &s.reply_to_domain,
            &s.return_path_domain,
        ]
        .into_iter()
        .flatten()
        .map(String::as_str),
    );
    match &a.trust {
        Trust::Aligned { domain } => names.push(domain),
        Trust::Relayed { provider } => names.push(provider),
        _ => {}
    }
    names.extend(a.dkim_pass_domains.iter().map(String::as_str));
    for l in &input.links {
        names.extend(l.host.as_deref());
        if let Some(h) = &l.href
            && let Some(rest) = h.strip_prefix("mailto:")
        {
            names.push(domain_of(rest.split('?').next().unwrap_or(rest)));
        }
    }
    for t in &input.list.unsubscribe {
        match t {
            bento_input::UnsubscribeTarget::Https { url } => {
                names.extend(bento_input::href_host(url));
            }
            bento_input::UnsubscribeTarget::Mailto { address, .. } => {
                names.push(domain_of(address));
            }
        }
    }
    names.extend(
        input
            .machine_codes
            .iter()
            .filter_map(|m| m.origin.as_deref()),
    );
    if let Some(o) = input.invitation.as_ref().and_then(|i| i.organizer.as_ref()) {
        names.push(domain_of(&o.address));
    }
    names.into_iter().all(reserved_name)
}

fn label_time(s: &str) -> bool {
    let (date, time) = match s.split_once('T') {
        Some((d, t)) => (d, Some(t)),
        None => (s, None),
    };
    let b = date.as_bytes();
    let date_ok = b.len() == 10
        && b.get(4) == Some(&b'-')
        && b.get(7) == Some(&b'-')
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
    let time_ok = time.is_none_or(|t| {
        let tb = t.as_bytes();
        tb.len() == 5
            && tb.get(2) == Some(&b':')
            && tb
                .iter()
                .enumerate()
                .all(|(i, c)| i == 2 || c.is_ascii_digit())
    });
    date_ok && time_ok
}

fn check_events(labels: &crate::Labels) -> Result<(), &'static str> {
    use crate::case::{CONFIDENCES, EVENT_CHANGES, EVENT_KINDS, EVENT_SOURCES, EVENT_WITHHELD};
    if let Some(w) = &labels.events_withheld {
        if !EVENT_WITHHELD.contains(&w.as_str()) {
            return Err("events_withheld");
        }
        if labels.events.as_ref().is_some_and(|e| !e.is_empty()) {
            return Err("events_withheld_with_events");
        }
    }
    for e in labels.events.iter().flatten() {
        if !EVENT_KINDS.contains(&e.kind.as_str()) {
            return Err("event_kind");
        }
        if e.change
            .as_deref()
            .is_some_and(|c| !EVENT_CHANGES.contains(&c))
        {
            return Err("event_change");
        }
        if !EVENT_SOURCES.contains(&e.source.as_str()) {
            return Err("event_source");
        }
        if !label_time(&e.start) || e.end.as_deref().is_some_and(|t| !label_time(t)) {
            return Err("event_time");
        }
        if !CONFIDENCES.contains(&e.confidence.as_str()) {
            return Err("event_confidence");
        }
        if e.zone.is_empty() || e.zone.len() > 70 {
            return Err("event_zone");
        }
    }
    if let Some(sig) = &labels.signature
        && sig.role.is_none()
        && sig.organization.is_none()
    {
        return Err("signature_empty");
    }
    Ok(())
}

/// `host` is `domain` or a name under it.
pub(crate) fn under(host: &str, domain: &str) -> bool {
    !domain.is_empty()
        && (host == domain
            || host
                .strip_suffix(domain)
                .is_some_and(|rest| rest.ends_with('.')))
}

fn compact(s: &str) -> String {
    fold_str(s)
        .chars()
        .filter(|c| {
            !matches!(
                c,
                ' ' | '-' | '\u{a0}' | '\u{2009}' | '\u{202f}' | '\u{2010}'
            )
        })
        .collect()
}

/// `value` appears in the subject or in one block once both are folded and spaces and hyphens
/// are removed.
pub(crate) fn in_text(input: &MessageInput, value: &str) -> bool {
    std::iter::once(input.subject.as_str())
        .chain(input.blocks.iter().map(|b| b.text.as_str()))
        .any(|t| in_text_block(t, value))
}

/// `value` appears in `text` once both are folded and spaces and hyphens are removed.
pub(crate) fn in_text_block(text: &str, value: &str) -> bool {
    let needle = compact(value);
    !needle.is_empty() && compact(text).contains(&needle)
}

fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        2 if (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400) => {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_action_names_round_trip() {
        for a in LINK_ACTIONS {
            assert_eq!(link_action(a.name()), Some(*a));
        }
        assert_eq!(link_action("unsubscribe"), None);
    }

    #[test]
    fn under_needs_a_label_boundary() {
        assert!(under("a.example.com", "example.com"));
        assert!(under("example.com", "example.com"));
        assert!(!under("badexample.com", "example.com"));
        assert!(!under("example.com", ""));
    }

    #[test]
    fn in_text_folds_and_drops_separators() {
        let input = MessageInput {
            subject: "Код ４８２ ９１３".into(),
            ..MessageInput::default()
        };
        assert!(in_text(&input, "482913"));
        assert!(!in_text(&input, "482914"));
        assert!(!in_text(&input, ""));
    }

    #[test]
    fn reserved_names() {
        for ok in [
            "example.com",
            "a.example.org",
            "bank.example",
            "x.test",
            "Example.NET.",
            "192.0.2.7",
            "203.0.113.250",
        ] {
            assert!(reserved_name(ok), "{ok}");
        }
        for bad in [
            "example.co",
            "notexample.com",
            "example.com.evil",
            "192.0.3.1",
            "10.0.0.1",
            "192.0.2.300",
        ] {
            assert!(!reserved_name(bad), "{bad}");
        }
    }

    #[test]
    fn leap_years() {
        assert_eq!(days_in_month(2028, 2), 29);
        assert_eq!(days_in_month(2027, 2), 28);
        assert_eq!(days_in_month(2100, 2), 28);
        assert_eq!(days_in_month(2000, 2), 29);
    }
}
