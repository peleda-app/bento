use crate::redact::{is_domain_like, is_url_like, token_key, trim_token};
use crate::{RedactedInput, RejectReason, Summary, SummaryError, SummaryStyle};

/// The longest raw output [`verify_summary`] reads, in bytes.
pub const MAX_RAW_BYTES: usize = 16 * 1024;

const PLACEHOLDERS: &[&str] = &["[code", "[link", "[email", "[phone", "[number", "[image"];

/// Checks a model's raw output against the redacted input it was made from and turns it into
/// a [`Summary`]. Run by every summarizer and again by every consumer that receives a summary
/// from elsewhere.
///
/// Rejects: output over [`MAX_RAW_BYTES`]; any redaction placeholder; markup (`<` before a
/// letter or `/`, a Markdown link); any URL (a `scheme:` followed by `/` or `\` included); any
/// email address, domain, token with `\`, or token holding a digit (codes, phone numbers,
/// amounts, dates) that is not a grounding token of the input; nothing left. Tokens are
/// compared after NFKC folding, with `。` read as `.` in otherwise ASCII tokens, so fullwidth
/// and ideographic lookalikes of `.`, `@` and letters count as what they mimic. Hosts of link
/// placeholders and attachment names never ground a domain or address.
/// Otherwise removes emphasis characters, normalizes to one NFC line without bidi, invisible
/// or control characters, and cuts to the style's length with `…`. Pure; never panics.
pub fn verify_summary(
    input: &RedactedInput,
    raw: &str,
    style: SummaryStyle,
) -> Result<Summary, SummaryError> {
    let reject = |r| Err(SummaryError::Rejected(r));
    if raw.len() > MAX_RAW_BYTES {
        return reject(RejectReason::TooLong);
    }
    let raw_chars: Vec<char> = raw
        .chars()
        .filter(|c| {
            !c.is_control() && !rinse_text::is_invisible(*c) && !rinse_text::is_bidi_control(*c)
        })
        .collect();
    if raw_chars
        .windows(2)
        .any(|w| w[0] == '<' && (w[1].is_alphabetic() || w[1] == '/' || w[1] == '!'))
    {
        return reject(RejectReason::Markup);
    }
    let cleaned: String = raw_chars
        .into_iter()
        .filter(|c| !matches!(c, '*' | '_' | '`' | '#' | '~' | '<' | '>'))
        .collect();
    let text = rinse_text::normalize_line(&cleaned, usize::MAX).text;
    let max = style.max_chars();
    let text = if text.chars().count() > max {
        let mut cut: String = text.chars().take(max - 1).collect();
        if let Some(space) = cut.rfind(' ') {
            cut.truncate(space);
        }
        cut = cut.trim_end().to_owned();
        cut.push('\u{2026}');
        cut
    } else {
        text
    };
    check(input, &text)?;
    Ok(Summary {
        text,
        style,
        reach: input.reach(),
        redaction_version: input.version(),
    })
}

fn check(input: &RedactedInput, text: &str) -> Result<(), SummaryError> {
    let reject = |r| Err(SummaryError::Rejected(r));
    if text.trim_matches('\u{2026}').trim().is_empty() {
        return reject(RejectReason::Empty);
    }
    let lower = text.to_lowercase();
    if PLACEHOLDERS.iter().any(|p| lower.contains(p)) {
        return reject(RejectReason::Placeholder);
    }
    if lower.contains("](") {
        return reject(RejectReason::Url);
    }
    let known = input.grounding_tokens();
    for token in text.split_whitespace() {
        let core = trim_token(token);
        if core.is_empty() {
            continue;
        }
        let key = token_key(core);
        if is_url_like(core) || is_url_like(&key) {
            return reject(RejectReason::Url);
        }
        let grounded = known.contains(&key);
        if key.contains('@') && !grounded {
            return reject(RejectReason::Email);
        }
        if (key.contains('\\') || is_domain_like(&key)) && !grounded {
            return reject(RejectReason::Url);
        }
        if key.chars().any(|c| c.is_numeric()) && !grounded {
            return reject(RejectReason::Ungrounded);
        }
    }
    Ok(())
}
