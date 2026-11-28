use bento_brands::Brands;
use bento_input::{
    BlockRole, HeaderSignal, MessageInput, Sender, SenderAuth, SpamBucket, Trust, verify,
};
use bento_text::fold_str;
use serde::{Deserialize, Serialize};

use crate::names::name_words;

/// Most characters of a suggested role or organization.
pub const MAX_HINT_CHARS: usize = 100;
/// Most lines read after the sign-off.
pub const MAX_SIGNATURE_LINES: usize = 8;
/// Most lines of the message the reader looks at, from the end.
pub const MAX_SCAN_LINES: usize = 80;

/// What a signature block suggests about its sender: a role and an organization, nothing more.
/// Display text the sender chose; it never joins addresses, never raises trust and never names
/// a phone number, address or link.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SignatureHint {
    /// A job title (`Head of Finance`, `Ведущий инженер`), at most [`MAX_HINT_CHARS`] characters.
    pub role: Option<String>,
    /// An organization (`Example Logistics`), at most [`MAX_HINT_CHARS`] characters; never a brand
    /// of the brands table that the sender's domain does not belong to.
    pub organization: Option<String>,
}

const SIGN_OFFS: [&str; 26] = [
    "best regards",
    "kind regards",
    "regards",
    "best",
    "thanks",
    "thank you",
    "cheers",
    "sincerely",
    "yours sincerely",
    "best wishes",
    "warm regards",
    "с уважением",
    "с наилучшими пожеланиями",
    "спасибо",
    "всего доброго",
    "всего хорошего",
    "хорошего дня",
    "mit freundlichen grüßen",
    "viele grüße",
    "beste grüße",
    "cordialement",
    "bien à vous",
    "saludos",
    "un saludo",
    "atentamente",
    "distinti saluti",
];

const ROLE_WORDS: [&str; 64] = [
    "manager",
    "director",
    "engineer",
    "developer",
    "designer",
    "head",
    "lead",
    "ceo",
    "cto",
    "cfo",
    "coo",
    "founder",
    "cofounder",
    "analyst",
    "consultant",
    "specialist",
    "coordinator",
    "officer",
    "president",
    "partner",
    "architect",
    "administrator",
    "assistant",
    "accountant",
    "lawyer",
    "counsel",
    "recruiter",
    "editor",
    "producer",
    "researcher",
    "scientist",
    "teacher",
    "professor",
    "doctor",
    "nurse",
    "advisor",
    "executive",
    "owner",
    "intern",
    "secretary",
    "менеджер",
    "директор",
    "руководитель",
    "инженер",
    "разработчик",
    "дизайнер",
    "аналитик",
    "специалист",
    "консультант",
    "юрист",
    "бухгалтер",
    "основатель",
    "сооснователь",
    "координатор",
    "ассистент",
    "помощник",
    "архитектор",
    "администратор",
    "редактор",
    "преподаватель",
    "врач",
    "начальник",
    "заместитель",
    "партнёр",
];

const ROLE_SEPARATORS: [&str; 6] = [" | ", " · ", " — ", " - ", ", ", " at "];
const ROLE_SEPARATORS_RU: [&str; 1] = [" в "];

fn words(text: &str) -> Vec<String> {
    fold_str(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

fn is_sign_off(line: &str) -> bool {
    let w = words(line).join(" ");
    !w.is_empty() && SIGN_OFFS.contains(&w.as_str())
}

fn is_role(line: &str) -> bool {
    words(line).iter().any(|w| ROLE_WORDS.contains(&w.as_str()))
}

fn plain(line: &str) -> bool {
    let n = line.chars().count();
    (2..=MAX_HINT_CHARS).contains(&n)
        && !line
            .chars()
            .any(|c| c.is_ascii_digit() || matches!(c, '@' | '/' | ':' | '+' | '<' | '>' | '#'))
        && !line.to_ascii_lowercase().contains("www.")
        && words(line).len() <= 8
        && line.chars().any(char::is_alphabetic)
}

fn claims_foreign_brand(brands: &Brands, organization: &str, sender: &Sender) -> bool {
    if brands.is_empty() {
        return false;
    }
    let probe = MessageInput {
        sender: Sender {
            display_name: Some(organization.to_string()),
            ..sender.clone()
        },
        auth: SenderAuth::default(),
        ..MessageInput::default()
    };
    brands.check(&probe).claimed && brands.check(&probe).impersonation
}

fn bulk(input: &MessageInput) -> bool {
    [
        HeaderSignal::ListId,
        HeaderSignal::PrecedenceBulk,
        HeaderSignal::Esp,
        HeaderSignal::FeedbackId,
        HeaderSignal::Noreply,
        HeaderSignal::AutoSubmitted,
        HeaderSignal::AutoReplied,
        HeaderSignal::Unsubscribe,
    ]
    .iter()
    .any(|s| input.header.contains(*s))
}

/// Reads the signature block of personal mail for a role and an organization.
///
/// Gives `None` unless: the input passes `verify`; the sender is `Aligned` with its own
/// registrable domain and the spam bucket is not `Suspicious`; no bulk, list, mail-service,
/// no-reply or automatic header signal is set. The block is the last sign-off line (`Best
/// regards`, `С уважением`, a line `--`) among the last [`MAX_SCAN_LINES`] lines of the message's
/// own text (no quote, footer or forwarded block), followed by at most [`MAX_SIGNATURE_LINES`]
/// lines. The first line that reads as the sender's display name is skipped; a line with a role
/// word (`manager`, `инженер`, ...) is the role, split at ` | `, ` — `, `, ` or ` at ` into role and
/// organization when it holds both; otherwise the next plain line after the role is the
/// organization. Lines with digits, `@`, `/`, `:`, `+` or `www.` are never read, so no phone
/// number, address or link comes out. An organization naming a brand of `brands` whose domains
/// the sender is not under is dropped. Never panics; linear in the input size.
pub fn read_signature(input: &MessageInput, brands: &Brands) -> Option<SignatureHint> {
    verify(input).ok()?;
    let Trust::Aligned { domain } = &input.auth.trust else {
        return None;
    };
    if input.sender.registrable_domain.as_deref() != Some(domain.as_str())
        || input.auth.spam == SpamBucket::Suspicious
        || bulk(input)
    {
        return None;
    }
    let mut lines: Vec<&str> = Vec::new();
    for block in &input.blocks {
        if block.in_footer || block.below_forward || block.role == BlockRole::Quote {
            continue;
        }
        lines.extend(block.text.split('\n'));
    }
    let tail_start = lines.len().saturating_sub(MAX_SCAN_LINES);
    let tail = lines.get(tail_start..).unwrap_or_default();
    let at = tail
        .iter()
        .rposition(|l| is_sign_off(l) || matches!(l.trim(), "--" | "-- " | "—"))?;
    let name = input.sender.display_name.as_deref().and_then(name_words);
    let mut hint = SignatureHint::default();
    let mut skipped_name = false;
    for raw in tail.iter().skip(at + 1).take(MAX_SIGNATURE_LINES) {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if !skipped_name
            && hint.role.is_none()
            && name_words(line).is_some_and(|w| name.as_ref().is_some_and(|n| *n == w))
        {
            skipped_name = true;
            continue;
        }
        if hint.role.is_none() && is_role(line) {
            let mut role = line.to_string();
            for sep in ROLE_SEPARATORS.iter().chain(ROLE_SEPARATORS_RU.iter()) {
                if let Some((r, o)) = line.split_once(sep)
                    && is_role(r)
                    && !is_role(o)
                    && plain(o)
                {
                    role = r.trim().to_string();
                    hint.organization = Some(o.trim().to_string());
                    break;
                }
            }
            if plain(&role) {
                hint.role = Some(role);
            }
            continue;
        }
        if hint.role.is_some() && hint.organization.is_none() && plain(line) && !is_sign_off(line) {
            hint.organization = Some(line.to_string());
            break;
        }
    }
    if let Some(o) = &hint.organization
        && (claims_foreign_brand(brands, o, &input.sender) || !plain(o))
    {
        hint.organization = None;
    }
    hint.role = hint.role.map(|r| cap(&r));
    hint.organization = hint.organization.map(|o| cap(&o));
    (hint.role.is_some() || hint.organization.is_some()).then_some(hint)
}

fn cap(s: &str) -> String {
    s.chars()
        .take(MAX_HINT_CHARS)
        .collect::<String>()
        .trim()
        .to_string()
}
