use bento_extract::{CodePurpose, Prepared};
use bento_lexicon::{Concept, Hit};
use bento_text::{is_cjk, is_word_char};

use crate::data::Data;
use crate::scan::{Part, PartKind};

/// Where a code sits: a folded range of the subject or the body. `None` for a code from a
/// machine-readable header.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Near {
    pub kind: PartKind,
    pub start: usize,
    pub end: usize,
}

/// The places phrases are looked up for a code, in order: the code's own neighbourhood (within
/// `window` characters), then the other part as a whole (the subject, or the first `gate_chars`
/// characters of the body). Only the message's own content counts.
pub(crate) struct Scopes<'s, 'p> {
    pub subject: &'s Part<'p>,
    pub body: &'s Part<'p>,
}

impl<'p> Scopes<'_, 'p> {
    fn part(&self, kind: PartKind) -> &Part<'p> {
        match kind {
            PartKind::Subject => self.subject,
            PartKind::Body => self.body,
        }
    }

    /// Hits near the code, with their distance, in text order.
    fn near(
        &self,
        near: Option<Near>,
        concept: Concept,
        window: usize,
    ) -> Vec<(PartKind, usize, Hit)> {
        let Some(n) = near else {
            return Vec::new();
        };
        let part = self.part(n.kind);
        let window = if n.kind == PartKind::Subject {
            part.len()
        } else {
            window
        };
        part.hits_near(concept, n.start, n.end, window, |h| {
            part.own(h.start as usize)
        })
        .into_iter()
        .map(|(d, h)| (n.kind, d, h))
        .collect()
    }

    /// Hits of the part the code is not in, in text order.
    fn elsewhere(
        &self,
        near: Option<Near>,
        concept: Concept,
        gate_chars: usize,
    ) -> Vec<(PartKind, usize, Hit)> {
        let kinds: &[PartKind] = match near.map(|n| n.kind) {
            Some(PartKind::Body) => &[PartKind::Subject],
            Some(PartKind::Subject) => &[PartKind::Body],
            None => &[PartKind::Subject, PartKind::Body],
        };
        let mut out = Vec::new();
        for &kind in kinds {
            let part = self.part(kind);
            for hit in part.hits.of(concept) {
                let at = hit.start as usize;
                if kind == PartKind::Body && at >= gate_chars {
                    break;
                }
                if part.own(at) {
                    let order = if kind == PartKind::Subject { 0 } else { at + 1 };
                    out.push((kind, order, *hit));
                }
            }
        }
        out
    }
}

fn best(found: Vec<(PartKind, usize, Hit)>) -> Option<(PartKind, usize, Hit)> {
    found
        .into_iter()
        .min_by_key(|&(kind, d, h)| (d, kind == PartKind::Body, h.start))
}

/// The purpose of a code, the phrase that gave it, and whether that phrase lies within
/// `purpose_window` characters of the code and outside the footer (also one a text footer marker
/// starts, which the phrase lookup otherwise reads) while no sign-in or reset phrase stands next
/// to the code ([`sign_in_or_reset`]).
pub(crate) struct Purpose {
    pub purpose: CodePurpose,
    pub hit: Option<(PartKind, Hit)>,
    pub near: bool,
}

/// The purpose of a code and the phrase that gave it.
///
/// A transaction phrase near the code or anywhere in the other part makes it a transaction code
/// (the safe direction: such codes never reach a lock screen). Otherwise the nearest sign-in or
/// reset phrase near the code, else the first one elsewhere. Without any, `Unknown`.
pub(crate) fn purpose(data: &Data, scopes: &Scopes<'_, '_>, near: Option<Near>) -> Purpose {
    let w = &data.weights;
    let window = w.purpose_window;
    let close = best(scopes.near(near, Concept::PurposeTransaction, window));
    let transaction = close
        .map(|(kind, d, hit)| {
            let beside = d <= window
                && !scopes.part(kind).footer(hit.start as usize)
                && !sign_in_or_reset(scopes, near, window);
            (kind, hit, beside)
        })
        .or_else(|| {
            best(scopes.elsewhere(near, Concept::PurposeTransaction, w.gate_chars))
                .map(|(kind, _, hit)| (kind, hit, false))
        });
    if let Some((kind, hit, near)) = transaction {
        return Purpose {
            purpose: CodePurpose::Transaction,
            hit: Some((kind, hit)),
            near,
        };
    }
    let others = [
        (Concept::PurposeReset, CodePurpose::Reset),
        (Concept::PurposeSignIn, CodePurpose::SignIn),
    ];
    let pick = |found: &dyn Fn(Concept) -> Vec<(PartKind, usize, Hit)>| {
        others
            .iter()
            .filter_map(|&(concept, purpose)| best(found(concept)).map(|b| (b, purpose)))
            .min_by_key(|&((kind, d, h), _)| (d, kind == PartKind::Body, h.start))
    };
    let chosen = pick(&|c| scopes.near(near, c, window))
        .or_else(|| pick(&|c| scopes.elsewhere(near, c, w.gate_chars)));
    match chosen {
        Some(((kind, _, hit), purpose)) => Purpose {
            purpose,
            hit: Some((kind, hit)),
            near: false,
        },
        None => Purpose {
            purpose: CodePurpose::Unknown,
            hit: None,
            near: false,
        },
    }
}

/// A sign-in or reset phrase of the message's own content stands where the runner reads brand
/// claims for the code: within `window` characters of it, in its block or the block right before
/// or after it, in the subject for a code in the body, anywhere in the body for a code in the
/// subject. The code then also reads as a sign-in or reset code.
fn sign_in_or_reset(scopes: &Scopes<'_, '_>, near: Option<Near>, window: usize) -> bool {
    let Some(n) = near else {
        return false;
    };
    let own_hit = |part: &Part<'_>, concept: Concept, keep: &dyn Fn(usize) -> bool| {
        part.hits.of(concept).iter().any(|h| {
            let at = h.start as usize;
            part.own(at) && keep(at)
        })
    };
    let body = scopes.body;
    let block = body.prepared.block_at(n.start);
    [Concept::PurposeSignIn, Concept::PurposeReset]
        .into_iter()
        .any(|concept| {
            !scopes.near(near, concept, window).is_empty()
                || match n.kind {
                    PartKind::Subject => own_hit(body, concept, &|_| true),
                    PartKind::Body => {
                        own_hit(scopes.subject, concept, &|_| true)
                            || block.is_some_and(|b| {
                                own_hit(body, concept, &|at| {
                                    body.prepared
                                        .block_at(at)
                                        .is_some_and(|hb| hb.abs_diff(b) <= 1)
                                })
                            })
                    }
                }
        })
}

/// How long the code is valid, from a validity phrase with a number and a unit: the nearest one
/// within `expiry_window` of the code, else the first one elsewhere.
pub(crate) fn expiry(
    data: &Data,
    scopes: &Scopes<'_, '_>,
    near: Option<Near>,
) -> Option<(u32, PartKind, Hit)> {
    let w = &data.weights;
    let parse = |found: Vec<(PartKind, usize, Hit)>| {
        let mut parsed: Vec<(usize, PartKind, Hit, u32)> = found
            .into_iter()
            .filter_map(|(kind, d, hit)| {
                duration(data, scopes.part(kind).fold(), &hit).map(|s| (d, kind, hit, s))
            })
            .collect();
        parsed.sort_by_key(|&(d, kind, h, _)| (d, kind == PartKind::Body, h.start));
        parsed
            .into_iter()
            .next()
            .map(|(_, kind, hit, secs)| (secs, kind, hit))
    };
    parse(scopes.near(near, Concept::Validity, w.expiry_window))
        .or_else(|| parse(scopes.elsewhere(near, Concept::Validity, w.gate_chars)))
}

fn at(chars: &[char], i: usize) -> char {
    chars.get(i).copied().unwrap_or('\0')
}

fn digits_before(chars: &[char], end: usize) -> Option<u32> {
    let mut start = end;
    while start > 0 && at(chars, start - 1).is_ascii_digit() && end - start < 5 {
        start -= 1;
    }
    if start == end || end - start > 4 || (start > 0 && is_word_char(at(chars, start - 1))) {
        return None;
    }
    number(chars.get(start..end)?)
}

fn number(digits: &[char]) -> Option<u32> {
    digits
        .iter()
        .try_fold(0u32, |n, c| n.checked_mul(10)?.checked_add(c.to_digit(10)?))
}

fn skip_spaces_back(chars: &[char], mut i: usize) -> usize {
    let mut n = 0;
    while i > 0 && at(chars, i - 1) == ' ' && n < 2 {
        i -= 1;
        n += 1;
    }
    i
}

fn seconds(data: &Data, n: u32, unit: u32) -> Option<u32> {
    let secs = n.checked_mul(unit)?;
    (secs > 0 && secs <= data.weights.expiry_max_secs).then_some(secs)
}

/// The duration a validity phrase states: a number within `expiry_tokens` tokens after it
/// followed by a unit (`valid for 10 minutes`, `有効期限は10分`), or a number and a unit right
/// before it (`10 Minuten gültig`, `5分钟内有效`, `10分間有効`).
pub(crate) fn duration(data: &Data, chars: &[char], hit: &Hit) -> Option<u32> {
    after(data, chars, hit.end as usize)
        .or_else(|| before(data, chars, hit.start as usize, hit.end as usize))
}

fn after(data: &Data, chars: &[char], from: usize) -> Option<u32> {
    let mut pos = from;
    let mut tokens = 0;
    while tokens < data.weights.expiry_tokens {
        while pos < chars.len() && !at(chars, pos).is_alphanumeric() {
            if at(chars, pos) == '\n' {
                return None;
            }
            pos += 1;
        }
        if pos >= chars.len() {
            return None;
        }
        if at(chars, pos).is_ascii_digit() {
            let start = pos;
            while at(chars, pos).is_ascii_digit() && pos - start < 5 {
                pos += 1;
            }
            if pos - start > 4 || at(chars, pos).is_ascii_digit() {
                return None;
            }
            let n = number(chars.get(start..pos)?)?;
            let mut u = pos;
            while at(chars, u) == ' ' && u - pos < 2 {
                u += 1;
            }
            let (_, unit) = data.units.at(chars, u)?;
            return seconds(data, n, unit);
        }
        if is_cjk(at(chars, pos)) {
            pos += 1;
        } else {
            while pos < chars.len() && is_word_char(at(chars, pos)) {
                pos += 1;
            }
        }
        tokens += 1;
    }
    None
}

fn before(data: &Data, chars: &[char], start: usize, end: usize) -> Option<u32> {
    if let Some((_, unit)) = data
        .units
        .at(chars, start)
        .filter(|&(e, _)| e <= end && e > start)
    {
        let n = digits_before(chars, skip_spaces_back(chars, start))?;
        return seconds(data, n, unit);
    }
    let unit_end = skip_spaces_back(chars, start);
    let (unit_start, unit) = data.units.ending(chars, unit_end)?;
    let n = digits_before(chars, skip_spaces_back(chars, unit_start))?;
    seconds(data, n, unit)
}

/// Whether removed hidden content sits right before or after block `block`.
pub(crate) fn hidden_near(prepared: &Prepared<'_>, block: u32) -> bool {
    let marks = &prepared.input.findings.hidden_after;
    marks.contains(&block) || block.checked_sub(1).is_some_and(|b| marks.contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::embedded;
    use crate::scan::tests::prepared;
    use bento_extract::testing::message;

    fn with_scopes<T>(p: &Prepared<'_>, f: impl FnOnce(&Scopes<'_, '_>) -> T) -> T {
        let (subject, body) = (Part::subject(p), Part::body(p));
        f(&Scopes {
            subject: &subject,
            body: &body,
        })
    }

    fn expiry_of(subject: &str, body: &str) -> Option<u32> {
        let input = message(subject, body);
        let p = prepared(&input);
        with_scopes(&p, |s| expiry(embedded().unwrap(), s, None)).map(|(s, _, _)| s)
    }

    fn purpose_of(subject: &str, body: &str, code: &str) -> CodePurpose {
        let input = message(subject, body);
        let p = prepared(&input);
        let text: String = p.body.fold.iter().collect();
        let at = text.find(code).map(|b| text[..b].chars().count());
        let near = at.map(|a| Near {
            kind: PartKind::Body,
            start: a,
            end: a + code.chars().count(),
        });
        with_scopes(&p, |s| purpose(embedded().unwrap(), s, near)).purpose
    }

    #[test]
    fn durations_in_many_orders() {
        assert_eq!(expiry_of("", "It expires in 10 minutes."), Some(600));
        assert_eq!(expiry_of("", "Код действителен 10 минут"), Some(600));
        assert_eq!(
            expiry_of("", "Код действителен в течение 15 минут"),
            Some(900)
        );
        assert_eq!(expiry_of("", "Valid for 2 hours"), Some(7_200));
        assert_eq!(expiry_of("", "Er ist 10 Minuten gültig."), Some(600));
        assert_eq!(
            expiry_of("", "您的验证码是592817，5分钟内有效。"),
            Some(300)
        );
        assert_eq!(expiry_of("", "このコードの有効期限は10分です。"), Some(600));
        assert_eq!(expiry_of("", "コードは10分間有効です"), Some(600));
        assert_eq!(expiry_of("", "valid for 30min"), Some(1_800));
        assert_eq!(expiry_of("Valid for 5 minutes", ""), Some(300));
    }

    #[test]
    fn no_duration_without_number_and_unit() {
        assert_eq!(expiry_of("", "It expires in one hour."), None);
        assert_eq!(expiry_of("", "valid until 10:30"), None);
        assert_eq!(expiry_of("", "в течение 3 рабочих дней"), None);
        assert_eq!(
            expiry_of("", "valid for the next session only, 10 minutes later"),
            None
        );
        assert_eq!(expiry_of("", "valid for 99999 minutes"), None);
        assert_eq!(expiry_of("", "valid for 0 minutes"), None);
    }

    #[test]
    fn transaction_wins_and_nearest_otherwise() {
        assert_eq!(
            purpose_of(
                "Код",
                "Код для подтверждения операции на сумму 1 500 рублей: 482913",
                "482913"
            ),
            CodePurpose::Transaction
        );
        assert_eq!(
            purpose_of("Your sign-in code", "Your code is 482913", "482913"),
            CodePurpose::SignIn
        );
        assert_eq!(
            purpose_of("Code", "Use 482913 to reset your password", "482913"),
            CodePurpose::Reset
        );
        assert_eq!(
            purpose_of(
                "Confirm your payment",
                "Your sign-in code is 482913",
                "482913"
            ),
            CodePurpose::Transaction
        );
        assert_eq!(
            purpose_of("Code", "Your code is 482913", "482913"),
            CodePurpose::Unknown
        );
    }

    #[test]
    fn purpose_ignores_forwarded_content() {
        let mut input = message("Code", "Your code is 482913\nPay with transfer");
        input.blocks[1].below_forward = true;
        let p = prepared(&input);
        let near = Some(Near {
            kind: PartKind::Body,
            start: 13,
            end: 19,
        });
        assert_eq!(
            with_scopes(&p, |s| purpose(embedded().unwrap(), s, near)).purpose,
            CodePurpose::Unknown
        );
    }
}
