use std::cmp::Reverse;
use std::collections::BTreeMap;

use bento_extract::{
    Confidence, Destination, Entity, EntityValue, Explanation, LinkAction, Location, Prepared,
    Provenance,
};
use bento_input::{BlockRole, HeaderSignal, Link, MessageInput, TextBlock};
use bento_lexicon::{Concept, Hits, Lexicon};
use bento_text::{fold_chars, is_cjk, is_word_char};

use crate::ID;
use crate::data::Data;
use crate::host::{is_tracker, text_host};
use crate::href::{Href, authority_host, host_in};
use crate::unwrap::unwrapped_host;

const MAX_ACTIONS: usize = 2;

const LABELS: [(Concept, LinkAction); 14] = [
    (Concept::LinkVerify, LinkAction::VerifyEmail),
    (Concept::LinkConfirm, LinkAction::Confirm),
    (Concept::LinkActivate, LinkAction::Activate),
    (Concept::LinkResetPassword, LinkAction::PasswordReset),
    (Concept::LinkSignIn, LinkAction::SignIn),
    (Concept::LinkMagicLink, LinkAction::MagicSignIn),
    (Concept::LinkApproveSignIn, LinkAction::ApproveSignIn),
    (Concept::LinkDenySignIn, LinkAction::DenySignIn),
    (Concept::LinkViewOrder, LinkAction::ViewOrder),
    (Concept::LinkTrack, LinkAction::Track),
    (Concept::LinkCheckIn, LinkAction::CheckIn),
    (Concept::LinkManageBooking, LinkAction::ManageBooking),
    (Concept::LinkPay, LinkAction::Pay),
    (Concept::LinkWalletSave, LinkAction::WalletSave),
];

/// The steps of a run, recorded only when explaining.
pub(crate) struct Log(Option<Vec<Explanation>>);

impl Log {
    pub(crate) fn off() -> Self {
        Self(None)
    }

    pub(crate) fn on() -> Self {
        Self(Some(Vec::new()))
    }

    fn push(&mut self, step: impl FnOnce() -> Explanation) {
        if let Some(steps) = &mut self.0 {
            steps.push(step());
        }
    }

    pub(crate) fn into_steps(self) -> Vec<Explanation> {
        self.0.unwrap_or_default()
    }
}

fn at(index: usize) -> Option<Location> {
    u32::try_from(index)
        .ok()
        .map(|link| Location::Link { link })
}

fn step(rule: &str, index: usize, score: Option<i32>, keyword: Option<&str>) -> Explanation {
    Explanation {
        rule: rule.to_string(),
        at: at(index),
        score,
        skeleton: None,
        keyword: keyword.map(str::to_string),
    }
}

/// What a label, an aria-label or the text before a plain URL says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reading {
    Action(LinkAction, u32),
    Unsubscribe(u32),
}

impl Reading {
    fn action(self) -> Option<(LinkAction, u32)> {
        match self {
            Self::Action(action, phrase) => Some((action, phrase)),
            Self::Unsubscribe(_) => None,
        }
    }
}

fn folded(text: &str, max_chars: usize) -> Vec<char> {
    let mut out = String::with_capacity(text.len().min(max_chars.saturating_mul(4)));
    let mut space = false;
    for c in text.chars().take(max_chars) {
        if c.is_whitespace() {
            space = !out.is_empty();
            continue;
        }
        if space {
            out.push(' ');
            space = false;
        }
        out.push(c);
    }
    fold_chars(&out)
}

/// Any unsubscribe phrase wins; otherwise the label that starts first, the longest there, the
/// earliest concept on equal spans.
fn first_reading(lexicon: &Lexicon, text: &str, max_chars: usize) -> Option<Reading> {
    let hits = lexicon.scan(&folded(text, max_chars));
    if let Some(hit) = hits.first(Concept::LinkUnsubscribe) {
        return Some(Reading::Unsubscribe(hit.phrase));
    }
    LABELS
        .iter()
        .enumerate()
        .filter_map(|(i, (concept, action))| {
            hits.first(*concept).map(|hit| {
                (
                    (hit.start, Reverse(hit.end), i),
                    Reading::Action(*action, hit.phrase),
                )
            })
        })
        .min_by_key(|(key, _)| *key)
        .map(|(_, reading)| reading)
}

/// The label or unsubscribe phrase that ends last, the longest there, the earliest concept on
/// equal spans: the words right before a plain URL.
fn last_reading(hits: &Hits) -> Option<Reading> {
    LABELS
        .iter()
        .map(|(c, a)| (*c, Some(*a)))
        .chain([(Concept::LinkUnsubscribe, None)])
        .enumerate()
        .flat_map(|(i, (concept, action))| {
            hits.of(concept).iter().map(move |hit| {
                let reading = match action {
                    Some(a) => Reading::Action(a, hit.phrase),
                    None => Reading::Unsubscribe(hit.phrase),
                };
                ((Reverse(hit.end), hit.start, i), reading)
            })
        })
        .min_by_key(|(key, _)| *key)
        .map(|(_, reading)| reading)
}

/// The last `n` characters of `text`, without a word cut at the front.
fn tail(text: &str, n: usize) -> &str {
    let Some((i, c)) = text.char_indices().rev().nth(n) else {
        return text;
    };
    let window = text.get(i + c.len_utf8()..).unwrap_or_default();
    if is_word_char(c) {
        let skip = window
            .find(|ch: char| !is_word_char(ch))
            .unwrap_or(window.len());
        return window.get(skip..).unwrap_or_default();
    }
    window
}

/// Where a plain-text URL sits in its block: byte offsets, and where the text that belongs to it
/// starts (after the previous plain URL of the same block).
#[derive(Debug, Clone, Copy)]
struct Place {
    block: usize,
    from: usize,
    start: usize,
    end: usize,
}

fn locate(
    input: &MessageInput,
    link: &Link,
    href: &str,
    cursors: &mut BTreeMap<usize, usize>,
) -> Option<Place> {
    let block = usize::try_from(link.block?).ok()?;
    let text = &input.blocks.get(block)?.text;
    let needle = match link.text.trim() {
        "" => href,
        visible => visible,
    };
    let from = cursors.get(&block).copied().unwrap_or(0);
    let start = from + text.get(from..)?.find(needle)?;
    let end = start + needle.len();
    cursors.insert(block, end);
    Some(Place {
        block,
        from,
        start,
        end,
    })
}

fn usable(block: &TextBlock) -> bool {
    !block.below_forward && !block.in_footer && block.role != BlockRole::Quote
}

/// The URL is the last thing on its line and either alone on it or introduced by a colon.
fn standalone(text: &str, place: Place) -> bool {
    let (Some(head), Some(rest)) = (text.get(..place.start), text.get(place.end..)) else {
        return false;
    };
    let line_start = head.rfind('\n').map_or(0, |i| i + 1);
    let before = head.get(line_start..).unwrap_or_default().trim();
    let after = rest.split('\n').next().unwrap_or_default();
    let after_ok = !after.chars().any(|c| is_word_char(c) || is_cjk(c));
    after_ok && (before.is_empty() || before.ends_with(':') || before.ends_with('\u{FF1A}'))
}

/// The label context of a plain-text URL: the words before it in its block, else the end of the
/// previous block; and whether it stands alone on its line. An anchor whose URL text is not in
/// its block's text (`unlocated_anchor`) stands on its own line after that text, which is read
/// as the line before it.
fn context(
    input: &MessageInput,
    link: &Link,
    place: Option<Place>,
    lexicon: &Lexicon,
    chars: usize,
    unlocated_anchor: bool,
) -> (Option<Reading>, bool) {
    let mut reading = None;
    let mut alone = false;
    let mut words_on_line = false;
    if place.is_none() && unlocated_anchor {
        let own = link
            .block
            .and_then(|b| usize::try_from(b).ok())
            .and_then(|b| input.blocks.get(b));
        if let Some(block) = own {
            reading = last_reading(&lexicon.scan(&folded(tail(&block.text, chars), chars)));
        }
        return (reading, true);
    }
    if let Some(place) = place {
        let text = input
            .blocks
            .get(place.block)
            .map_or("", |b| b.text.as_str());
        let before = text.get(place.from..place.start).unwrap_or_default();
        let line = before
            .rfind('\n')
            .map_or(before, |i| before.get(i + 1..).unwrap_or_default());
        words_on_line = line.chars().any(|c| is_word_char(c) || is_cjk(c));
        let scope = if words_on_line { line } else { before };
        reading = last_reading(&lexicon.scan(&folded(tail(scope, chars), chars)));
        alone = standalone(text, place);
    }
    if reading.is_none() && !words_on_line && place.is_none_or(|p| p.from == 0) {
        let previous = link
            .block
            .and_then(|b| usize::try_from(b).ok())
            .and_then(|b| b.checked_sub(1))
            .and_then(|b| input.blocks.get(b))
            .filter(|b| usable(b));
        if let Some(block) = previous {
            reading = last_reading(&lexicon.scan(&folded(tail(&block.text, chars), chars)));
        }
    }
    (reading, alone)
}

struct Candidate<'a> {
    index: usize,
    link: &'a Link,
    href: &'a str,
    action: LinkAction,
    score: u16,
    footer: bool,
    social: bool,
    evidence: Vec<&'static str>,
}

/// A link to return, with its final score.
struct Pick<'c, 'a> {
    candidate: &'c Candidate<'a>,
    score: u16,
    tie: bool,
    agrees: bool,
}

/// Two actions a label and an aria-label, or a label and a URL token, may name for one link
/// without contradicting each other.
fn compatible(a: LinkAction, b: LinkAction) -> bool {
    use LinkAction::*;
    let together = |group: &[LinkAction]| group.contains(&a) && group.contains(&b);
    a == b
        || together(&[VerifyEmail, Confirm, Activate])
        || together(&[SignIn, MagicSignIn])
        || together(&[ApproveSignIn, Confirm])
        || together(&[DenySignIn, PasswordReset])
}

/// The index of the first block holding a lexicon forward marker line, when the content pipeline
/// marked no block as forwarded.
fn forward_block(lexicon: &Lexicon, input: &MessageInput) -> Option<usize> {
    if input.blocks.iter().any(|b| b.below_forward) {
        return None;
    }
    input.blocks.iter().position(|b| {
        b.text
            .split('\n')
            .any(|line| lexicon.is_forward_marker_line(&fold_chars(line)))
    })
}

/// The subject is the sender's own: nothing in the message was forwarded (no forward marker
/// header, no block, link or structured item below a forward marker, no text forward marker
/// line), the message is no reply (no `In-Reply-To` or `References`, no quoted block), and the
/// subject starts with no reply or forward prefix of the lexicon.
fn own_subject(prepared: &Prepared<'_>, forward: Option<usize>) -> bool {
    let input = prepared.input;
    forward.is_none()
        && !input.header.contains(HeaderSignal::ForwardMarker)
        && !input.header.contains(HeaderSignal::Reply)
        && !input
            .blocks
            .iter()
            .any(|b| b.below_forward || b.role == BlockRole::Quote)
        && !input.links.iter().any(|l| l.below_forward)
        && !input.structured.iter().any(|s| s.below_forward)
        && !prepared
            .lexicon
            .reply_or_forward_subject(&prepared.subject.fold)
}

fn subject_agrees(subject: &Hits, action: LinkAction) -> bool {
    match action {
        LinkAction::PasswordReset => subject.any(Concept::PasswordReset),
        LinkAction::SignIn
        | LinkAction::MagicSignIn
        | LinkAction::ApproveSignIn
        | LinkAction::DenySignIn => {
            subject.any(Concept::MagicLink) || subject.any(Concept::SigninAlert)
        }
        LinkAction::VerifyEmail | LinkAction::Confirm | LinkAction::Activate => {
            subject.any(Concept::VerifyEmail)
        }
        _ => false,
    }
}

/// Bulk mail: `List-Unsubscribe` with `Precedence: bulk`, `Feedback-ID`, a mail service provider
/// header, or a `List-Id` without `List-Post`. Password resets, sign-ins and verifications are
/// one-to-one mail; a security label in bulk mail is an article or a promotion.
pub(crate) fn bulk(input: &MessageInput) -> bool {
    let h = input.header;
    h.contains(HeaderSignal::Unsubscribe)
        && (h.contains(HeaderSignal::PrecedenceBulk)
            || h.contains(HeaderSignal::FeedbackId)
            || h.contains(HeaderSignal::Esp)
            || (h.contains(HeaderSignal::ListId) && !h.contains(HeaderSignal::ListPost)))
}

/// The security link: the highest score; equal top scores of different actions keep the earliest
/// link only when the subject is the sender's own (`own`) and its class concept agrees with the
/// link's action.
fn choose_security<'c, 'a>(
    likely: &[&'c Candidate<'a>],
    subject: &Hits,
    own: bool,
    log: &mut Log,
) -> Option<(&'c Candidate<'a>, bool)> {
    let top = likely
        .iter()
        .filter(|c| c.action.is_security())
        .map(|c| c.score)
        .max()?;
    let tops: Vec<&&Candidate<'a>> = likely
        .iter()
        .filter(|c| c.action.is_security() && c.score == top)
        .collect();
    let first = **tops.first()?;
    if tops.iter().all(|c| c.action == first.action) {
        return Some((first, false));
    }
    if own && subject_agrees(subject, first.action) {
        log.push(|| step("tie_subject", first.index, Some(i32::from(top)), None));
        Some((first, true))
    } else {
        log.push(|| step("tie_dropped", first.index, Some(i32::from(top)), None));
        None
    }
}

fn destination(data: &Data, link: &Link, href: &str) -> Destination {
    let unwrapped = unwrapped_host(data, href);
    let tracked = |h: Option<&str>| h.is_some_and(|h| is_tracker(data, h));
    Destination {
        opaque_tracker: tracked(link.host.as_deref()) || tracked(unwrapped.as_deref()),
        host: link.host.clone(),
        unwrapped_host: unwrapped,
        text_host: text_host(&link.text),
        warnings: link.warnings,
    }
}

/// The links of `input` worth acting on: at most one security link and two action links, best
/// first.
pub(crate) fn run(data: &Data, prepared: &Prepared<'_>, log: &mut Log) -> Vec<Entity> {
    let input = prepared.input;
    let lexicon = prepared.lexicon;
    let w = &data.weights;
    let mut first_seen = false;
    let forward = forward_block(lexicon, input);
    let mut cursors: BTreeMap<usize, usize> = BTreeMap::new();
    let mut candidates: Vec<Candidate<'_>> = Vec::new();

    for (index, link) in input.links.iter().enumerate() {
        let Some(href) = link.href.as_deref() else {
            log.push(|| step("removed", index, Some(0), None));
            continue;
        };
        let url_text =
            !link.from_plain_text && !link.text_is_alt && text_host(&link.text).is_some();
        let place = if link.from_plain_text || url_text {
            locate(input, link, href, &mut cursors)
        } else {
            None
        };
        let block = link
            .block
            .and_then(|b| input.blocks.get(usize::try_from(b).ok()?));
        if href
            .get(..7)
            .is_some_and(|p| p.eq_ignore_ascii_case("mailto:"))
        {
            log.push(|| step("mailto", index, Some(0), None));
            continue;
        }
        let below_marker = forward.is_some_and(|f| {
            link.block
                .and_then(|b| usize::try_from(b).ok())
                .is_some_and(|b| b >= f)
        });
        if link.below_forward || block.is_some_and(|b| b.below_forward) || below_marker {
            log.push(|| step("forwarded", index, Some(0), None));
            continue;
        }
        if block.is_some_and(|b| b.role == BlockRole::Quote) {
            log.push(|| step("quoted", index, Some(0), None));
            continue;
        }
        if link.host.is_none() {
            log.push(|| step("no_host", index, Some(0), None));
            continue;
        }
        if authority_host(href) != link.host {
            log.push(|| step("host_mismatch", index, Some(0), None));
            continue;
        }
        let parsed = Href::new(href);
        if let Some(token) = parsed.skip(data) {
            log.push(|| step("unsubscribe", index, Some(0), Some(token)));
            continue;
        }

        let label = if link.from_plain_text {
            None
        } else {
            first_reading(lexicon, &link.text, w.label_chars)
        };
        let aria = link
            .aria_label
            .as_deref()
            .and_then(|a| first_reading(lexicon, a, w.label_chars));
        let (context, alone) = if link.from_plain_text {
            context(input, link, place, lexicon, w.context_chars, false)
        } else if url_text && label.is_none() {
            let (reading, alone) = context(input, link, place, lexicon, w.context_chars, true);
            (reading, alone && !link.button_like)
        } else {
            (None, false)
        };
        if let Some(phrase) = [label, aria, context]
            .into_iter()
            .flatten()
            .find_map(|r| match r {
                Reading::Unsubscribe(p) => Some(p),
                Reading::Action(..) => None,
            })
        {
            log.push(|| {
                step(
                    "unsubscribe_label",
                    index,
                    Some(0),
                    Some(lexicon.phrase(phrase)),
                )
            });
            continue;
        }
        let label = label.and_then(Reading::action);
        let mut aria = aria.and_then(Reading::action);
        let context = context.and_then(Reading::action);
        let mut path = parsed.path_token(data);
        let wallet = data
            .wallet
            .iter()
            .any(|p| parsed.lowered().starts_with(p.as_str()));
        let action = if wallet {
            Some(LinkAction::WalletSave)
        } else {
            label
                .or(context)
                .or(aria)
                .map(|(a, _)| a)
                .or(path.and_then(|p| p.action))
        };
        let Some(action) = action else {
            log.push(|| step("no_action", index, None, None));
            continue;
        };
        let no_visible_text =
            !link.from_plain_text && !link.text.chars().any(char::is_alphanumeric);
        if (link.text_is_alt || no_visible_text) && action.is_security() {
            log.push(|| step("image_only", index, Some(0), None));
            continue;
        }
        if let (Some((seen, _)), Some((named, _))) = (label.or(context), aria)
            && !compatible(seen, named)
        {
            if named.is_security() {
                log.push(|| step("label_conflict", index, Some(0), None));
                continue;
            }
            if seen.is_security() {
                aria = None;
            }
        }
        if let Some(token) = path
            && let Some(named) = token.action
            && action.is_security()
            && named.is_security()
            && !compatible(action, named)
        {
            path = None;
        }

        let mut evidence: Vec<&'static str> = Vec::new();
        let mut positive = 0;
        let mut add = |rule: &'static str, weight: i32, keyword: Option<&str>, log: &mut Log| {
            positive += weight;
            evidence.push(rule);
            log.push(|| step(rule, index, Some(weight), keyword));
        };
        if let Some((_, phrase)) = label {
            add("label", w.label, Some(lexicon.phrase(phrase)), log);
        }
        if let Some((_, phrase)) = context {
            add(
                "context_label",
                w.context_label,
                Some(lexicon.phrase(phrase)),
                log,
            );
        }
        if let Some((_, phrase)) = aria {
            add(
                "aria_label",
                w.aria_label,
                Some(lexicon.phrase(phrase)),
                log,
            );
        }
        if link.button_like {
            add("button_like", w.button_like, None, log);
        }
        if alone {
            add("standalone", w.standalone, None, log);
        }
        if let Some(token) = path {
            add("path_token", w.path_token, Some(&token.token), log);
        }
        if !first_seen {
            first_seen = true;
            add("first", w.first, None, log);
        }
        if wallet {
            positive = positive.max(w.wallet);
            evidence.push("wallet");
            log.push(|| step("wallet", index, Some(w.wallet), None));
        }
        let mut total = positive;
        let footer = link.in_footer || block.is_some_and(|b| b.in_footer);
        if footer {
            total += w.in_footer;
            evidence.push("footer");
            log.push(|| step("footer", index, Some(w.in_footer), None));
        }
        let social = data.social.iter().any(|d| {
            link.host
                .as_deref()
                .into_iter()
                .chain(parsed.hosts())
                .any(|h| host_in(h, d))
        });
        if social {
            total += w.social;
            evidence.push("social");
            log.push(|| step("social", index, Some(w.social), None));
        }
        let score = u16::try_from(total.clamp(0, 1000)).unwrap_or(0);
        log.push(|| step("score", index, Some(i32::from(score)), None));
        candidates.push(Candidate {
            index,
            link,
            href,
            action,
            score,
            footer,
            social,
            evidence,
        });
    }

    let mut likely: Vec<&Candidate<'_>> = Vec::new();
    for c in &candidates {
        if i32::from(c.score) < w.likely {
            continue;
        }
        if c.footer {
            log.push(|| step("footer_never", c.index, Some(i32::from(c.score)), None));
            continue;
        }
        if c.social {
            log.push(|| step("social_never", c.index, Some(i32::from(c.score)), None));
            continue;
        }
        likely.push(c);
    }
    log.push(|| Explanation {
        rule: "candidates".into(),
        score: i32::try_from(likely.len()).ok(),
        ..Explanation::default()
    });

    let own = own_subject(prepared, forward);
    let mut chosen: Vec<Pick<'_, '_>> = Vec::new();
    if bulk(prepared.input) {
        if let Some(c) = likely.iter().find(|c| c.action.is_security()) {
            log.push(|| step("bulk_never", c.index, Some(i32::from(c.score)), None));
        }
    } else if let Some((c, tie)) = choose_security(&likely, &prepared.subject_hits, own, log) {
        let agrees = !tie && own && subject_agrees(&prepared.subject_hits, c.action);
        let mut score = c.score;
        if agrees {
            score = u16::try_from((i32::from(c.score) + w.subject_agrees).clamp(0, 1000))
                .unwrap_or(c.score);
            log.push(|| step("subject_agrees", c.index, Some(w.subject_agrees), None));
        }
        chosen.push(Pick {
            candidate: c,
            score,
            tie,
            agrees,
        });
    }
    let mut actions: Vec<&Candidate<'_>> = likely
        .iter()
        .copied()
        .filter(|c| !c.action.is_security())
        .collect();
    actions.sort_by_key(|c| (Reverse(c.score), c.index));
    let mut taken = 0;
    for c in actions {
        if taken >= MAX_ACTIONS {
            break;
        }
        if chosen.iter().any(|o| o.candidate.href == c.href) {
            continue;
        }
        chosen.push(Pick {
            candidate: c,
            score: c.score,
            tie: false,
            agrees: false,
        });
        taken += 1;
    }
    chosen.sort_by_key(|p| (Reverse(p.score), p.candidate.index));

    chosen
        .into_iter()
        .filter_map(|pick| {
            let c = pick.candidate;
            let link = u32::try_from(c.index).ok()?;
            log.push(|| {
                step(
                    "chosen",
                    c.index,
                    Some(i32::from(pick.score)),
                    Some(c.action.name()),
                )
            });
            let mut evidence: Vec<String> = c.evidence.iter().map(|e| (*e).to_string()).collect();
            if pick.agrees {
                evidence.push("subject_agrees".into());
            }
            if pick.tie {
                evidence.push("tie_subject".into());
            }
            Some(Entity {
                value: EntityValue::Link {
                    action: c.action,
                    link,
                    destination: destination(data, c.link, c.href),
                },
                confidence: Confidence::Likely,
                score: pick.score,
                grade: None,
                provenance: Provenance::Link,
                location: Location::Link { link },
                evidence,
                extractor: ID.to_string(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
