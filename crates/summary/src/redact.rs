use std::collections::BTreeSet;

use bento_insight::{Insight, InsightKind, MessageView};
use bento_insight_view::{SegmentKind, domain_part, normalize_address};
use unicode_normalization::UnicodeNormalization;

use crate::types::{REDACTION_VERSION, Reach};

/// Body characters sent to a device or own-server model, at most.
pub const LOCAL_BUDGET_CHARS: usize = 12_000;
/// Body characters sent to an external model, at most (about 2,000 tokens).
pub const EXTERNAL_BUDGET_CHARS: usize = 6_000;

/// What `redact` keeps, fixed per reach (PRIVACY, "What each summarizer sees").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RedactionPolicy {
    /// How far the input will travel.
    pub reach: Reach,
    /// The most body characters.
    pub budget_chars: usize,
}

impl RedactionPolicy {
    /// The default policy for `reach`.
    pub fn for_reach(reach: Reach) -> Self {
        Self {
            reach,
            budget_chars: match reach {
                Reach::External => EXTERNAL_BUDGET_CHARS,
                Reach::Device | Reach::OwnServer => LOCAL_BUDGET_CHARS,
            },
        }
    }
}

/// The only input a summarizer receives. Built only by [`redact`] (no public constructor),
/// so what a model sees is fixed per reach.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RedactedInput {
    subject: String,
    sender_name: Option<String>,
    sender_domain: Option<String>,
    recipients: Option<u32>,
    body: Vec<String>,
    items: Vec<String>,
    attachments: Vec<String>,
    reach: Reach,
    cut: bool,
}

impl RedactedInput {
    /// The subject.
    pub fn subject(&self) -> &str {
        &self.subject
    }
    /// The sender's display name.
    pub fn sender_name(&self) -> Option<&str> {
        self.sender_name.as_deref()
    }
    /// The sender's address domain.
    pub fn sender_domain(&self) -> Option<&str> {
        self.sender_domain.as_deref()
    }
    /// The number of recipients (not for external reach).
    pub fn recipients(&self) -> Option<u32> {
        self.recipients
    }
    /// Body paragraphs, redacted.
    pub fn body(&self) -> &[String] {
        &self.body
    }
    /// Items as short typed facts.
    pub fn items(&self) -> &[String] {
        &self.items
    }
    /// Attachments: names and types, or a count for external reach.
    pub fn attachments(&self) -> &[String] {
        &self.attachments
    }
    /// The reach it was made for.
    pub fn reach(&self) -> Reach {
        self.reach
    }
    /// The body was cut to the budget.
    pub fn cut(&self) -> bool {
        self.cut
    }
    /// [`REDACTION_VERSION`].
    pub fn version(&self) -> u32 {
        REDACTION_VERSION
    }

    /// Every text of the input, one per line: what a model is shown.
    pub fn grounding_text(&self) -> String {
        let mut parts: Vec<&str> = vec![&self.subject];
        parts.extend(self.sender_name.as_deref());
        parts.extend(self.sender_domain.as_deref());
        parts.extend(self.body.iter().map(String::as_str));
        parts.extend(self.items.iter().map(String::as_str));
        parts.extend(self.attachments.iter().map(String::as_str));
        parts.join("\n")
    }

    /// The tokens a summary may repeat, folded like [`fold`] and lowercase: every token of the
    /// subject, sender name and domain, body and item facts, with the hosts of link
    /// placeholders left out, plus the tokens of attachment names that look like neither a
    /// domain nor an email address. A host or file name the sender chose never grounds a
    /// domain in a summary.
    pub(crate) fn grounding_tokens(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let mut add = |text: &str, strict: bool| {
            for token in text.split_whitespace() {
                let key = token_key(token);
                if key.is_empty() || (strict && (key.contains('@') || is_domain_like(&key))) {
                    continue;
                }
                out.insert(key);
            }
        };
        add(&self.subject, false);
        add(self.sender_name.as_deref().unwrap_or_default(), false);
        add(self.sender_domain.as_deref().unwrap_or_default(), false);
        for p in &self.body {
            add(&strip_link_hosts(p), false);
        }
        for i in &self.items {
            add(i, false);
        }
        for a in &self.attachments {
            add(a, true);
        }
        out
    }
}

/// `[link N: host]` becomes `[link N]`.
fn strip_link_hosts(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find("[link ") {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        let Some(end) = tail.find(']') else {
            out.push_str(tail);
            return out;
        };
        let inner = &tail[..end];
        out.push_str(inner.split_once(": ").map_or(inner, |(head, _)| head));
        out.push(']');
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

/// NFKC with the ideographic full stop (which IDNA maps to `.`) read as `.` when the rest of
/// the token is ASCII, so fullwidth and ideographic forms of dots, `@`, `/`, `\` and letters
/// compare like their ASCII forms. CJK prose ending in `。` stays prose.
pub(crate) fn fold(token: &str) -> String {
    let nfkc: String = token.nfkc().collect();
    if nfkc.contains('\u{3002}') && nfkc.chars().all(|c| c.is_ascii() || c == '\u{3002}') {
        nfkc.replace('\u{3002}', ".")
    } else {
        nfkc
    }
}

/// A token as compared for grounding: folded, without surrounding punctuation, lowercase.
pub(crate) fn token_key(token: &str) -> String {
    trim_token(&fold(trim_token(token))).to_lowercase()
}

const PUNCT: &[char] = &[
    '.', ',', ';', ':', '!', '?', '"', '\'', '(', ')', '[', ']', '{', '}', '«', '»', '…', '“', '”',
    '‘', '’', '<', '>',
];

/// A whitespace-separated token without surrounding punctuation.
pub(crate) fn trim_token(token: &str) -> &str {
    token.trim_matches(PUNCT)
}

pub(crate) fn is_url_like(token: &str) -> bool {
    let lower = fold(token).to_lowercase();
    lower.contains("://")
        || lower.starts_with("www.")
        || lower.starts_with("mailto:")
        || lower.starts_with("tel:")
        || lower.split_once(':').is_some_and(|(scheme, rest)| {
            scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
                && rest.starts_with(['/', '\\'])
        })
}

pub(crate) fn is_domain_like(token: &str) -> bool {
    let folded = fold(token);
    let token = folded.split('/').next().unwrap_or_default();
    let mut labels = token.split('.');
    let Some(first) = labels.next() else {
        return false;
    };
    let rest: Vec<&str> = labels.collect();
    let Some(last) = rest.last() else {
        return false;
    };
    !first.is_empty()
        && last.len() >= 2
        && last.chars().all(|c| c.is_alphabetic())
        && rest.iter().all(|l| !l.is_empty())
        && token
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '/'))
}

fn is_email_like(token: &str) -> bool {
    let token = fold(token);
    token.contains('@') && token.split('@').nth(1).is_some_and(|d| d.contains('.'))
}

fn digits(s: &str) -> usize {
    s.chars().filter(char::is_ascii_digit).count()
}

/// Replaces phone-like runs (7 to 15 digits with spaces, dashes, dots or parentheses, and an
/// optional leading `+`) and card-like runs (16 or more digits) in `text`.
fn replace_numbers(text: &str, phones: bool) -> String {
    let words: Vec<&str> = text.split(' ').collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let numeric = |w: &str| {
            let t = trim_token(w);
            !t.is_empty()
                && t.chars()
                    .all(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '(' | ')' | '.'))
                && t.chars().any(|c| c.is_ascii_digit())
        };
        if numeric(words[i]) {
            let mut j = i;
            let mut count = 0;
            while j < words.len() && numeric(words[j]) && count < 24 {
                count += digits(words[j]);
                j += 1;
            }
            let leading_plus = trim_token(words[i]).starts_with('+');
            if count >= 13 {
                out.push("[number]".to_owned());
                i = j;
                continue;
            }
            if phones && (7..=15).contains(&count) && (j - i > 1 || leading_plus || count >= 10) {
                out.push("[phone]".to_owned());
                i = j;
                continue;
            }
        }
        out.push(words[i].to_owned());
        i += 1;
    }
    out.join(" ")
}

fn redact_text(text: &str, codes: &[&str], reach: Reach) -> String {
    let external = reach == Reach::External;
    let mut words: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let core = trim_token(word);
        let replaced = if codes.iter().any(|c| core.contains(c)) {
            Some("[code]")
        } else if is_url_like(core) || is_domain_like(trim_token(&fold(core))) {
            Some("[link]")
        } else if external && is_email_like(core) {
            Some("[email]")
        } else {
            None
        };
        words.push(replaced.map_or_else(|| word.to_owned(), str::to_owned));
    }
    replace_numbers(&words.join(" "), external)
}

fn item_fact(item: &Insight, reach: Reach) -> Option<String> {
    let external = reach == Reach::External;
    Some(match &item.kind {
        InsightKind::Code { .. } => "a one-time code".to_owned(),
        InsightKind::Action { .. } | InsightKind::Unsubscribe { .. } => return None,
        InsightKind::Reservation(r) => {
            let kind = format!("{:?}", r.kind).to_lowercase();
            match (&r.name, external) {
                (Some(name), false) => format!("a {kind} reservation: {name}"),
                _ => format!("a {kind} reservation"),
            }
        }
        InsightKind::Order {
            number, merchant, ..
        } => match (external, number, merchant) {
            (false, Some(n), Some(m)) => format!("order {n} from {m}"),
            (false, Some(n), None) => format!("order {n}"),
            (false, None, Some(m)) => format!("an order from {m}"),
            _ => "an order".to_owned(),
        },
        InsightKind::Invoice { payee, .. } => match (external, payee) {
            (false, Some(p)) => format!("an invoice from {p}"),
            _ => "an invoice".to_owned(),
        },
        InsightKind::Parcel {
            carrier_name,
            carrier,
            ..
        } => match (external, carrier_name, carrier) {
            (false, Some(c), _) => format!("a parcel by {c}"),
            (false, None, Some(c)) => format!("a parcel by {c:?}"),
            _ => "a parcel".to_owned(),
        },
        InsightKind::Pass { organization, .. } => {
            if external {
                "a wallet pass".to_owned()
            } else {
                format!("a wallet pass from {organization}")
            }
        }
    })
}

/// The redacted input for `view` and its stage A `items` under `policy`.
///
/// Kept: subject, sender display name, sender domain (never the address), the recipient count
/// (not for external reach), main body text (no quotes, no text below a forward marker, no
/// footer), image alt text (not for external reach), items as short typed facts (type only for
/// external reach), attachment names and types (a count for external reach). Item facts get
/// the same replacements as body text. Replaced: code
/// values by `[code]`, links by `[link N: host]` (`[link N]` for external reach), bare URLs and
/// domains by `[link]`, card-like digit runs by `[number]`, and for external reach email
/// addresses and phone numbers by `[email]` and `[phone]`. The body is cut to the budget at a
/// paragraph boundary.
pub fn redact(
    view: &MessageView<'_>,
    items: &[Insight],
    policy: &RedactionPolicy,
) -> RedactedInput {
    let reach = policy.reach;
    let external = reach == Reach::External;
    let codes: Vec<&str> = items
        .iter()
        .filter_map(|i| match &i.kind {
            InsightKind::Code { value, .. } => Some(value.as_str()),
            _ => None,
        })
        .collect();
    let mut body = Vec::new();
    let mut used = 0usize;
    let mut cut = false;
    for segment in view.segments().iter().filter(|s| s.is_main()) {
        if segment.kind == SegmentKind::ImageAlt && external {
            continue;
        }
        let mut text = String::new();
        let mut last = 0;
        for span in &segment.links {
            if span.start < last || span.end > segment.text.len() {
                continue;
            }
            text.push_str(&redact_text(&segment.text[last..span.start], &codes, reach));
            let number = span.link.map_or(0, |l| l + 1);
            let host = span
                .link
                .and_then(|l| view.links().get(l as usize))
                .and_then(|l| l.info.href.as_ref())
                .and_then(|href| rinse_mail::link_destination(href.as_str())?.display_host);
            text.push(' ');
            match (external, host) {
                (false, Some(h)) => text.push_str(&format!("[link {number}: {h}]")),
                _ => text.push_str(&format!("[link {number}]")),
            }
            text.push(' ');
            last = span.end;
        }
        text.push_str(&redact_text(&segment.text[last..], &codes, reach));
        let text = rinse_text::normalize_line(&text, usize::MAX).text;
        if text.is_empty() {
            continue;
        }
        let text = if segment.kind == SegmentKind::ImageAlt {
            format!("[image: {text}]")
        } else {
            text
        };
        let len = text.chars().count();
        if used + len > policy.budget_chars {
            cut = true;
            if body.is_empty() {
                body.push(text.chars().take(policy.budget_chars).collect());
            }
            break;
        }
        used += len;
        body.push(text);
    }
    let subject = rinse_text::normalize_line(&redact_text(view.subject(), &codes, reach), 300).text;
    let sender = view.sender();
    let sender_domain = sender
        .and_then(|s| normalize_address(&s.address))
        .map(|a| domain_part(&a).to_owned());
    let attachments: Vec<String> = if external {
        let n = view
            .rendered
            .attachments
            .iter()
            .filter(|a| !a.inline)
            .count();
        if n == 0 {
            Vec::new()
        } else {
            vec![format!("attachments: {n}")]
        }
    } else {
        view.rendered
            .attachments
            .iter()
            .filter(|a| !a.inline)
            .take(16)
            .map(|a| {
                let name = a.file_name.as_deref().unwrap_or("unnamed");
                let name = if codes.iter().any(|c| name.contains(c)) {
                    "[code]"
                } else {
                    name
                };
                rinse_text::normalize_line(&format!("{name} ({})", a.declared_type), 120).text
            })
            .collect()
    };
    let recipients = (!external).then(|| {
        let h = &view.rendered.headers;
        u32::try_from(h.to.len() + h.cc.len()).unwrap_or(u32::MAX)
    });
    RedactedInput {
        subject,
        sender_name: sender
            .and_then(|s| s.name.as_deref())
            .map(|n| rinse_text::normalize_line(&redact_text(n, &codes, reach), 100).text),
        sender_domain,
        recipients,
        body,
        items: items
            .iter()
            .filter_map(|i| item_fact(i, reach))
            .take(8)
            .map(|f| redact_text(&f, &codes, reach))
            .collect(),
        attachments,
        reach,
        cut,
    }
}
