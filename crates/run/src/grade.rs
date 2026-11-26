use bento_brands::Brands;
use bento_classify::ClassResult;
use bento_extract::{
    CodePurpose, Confidence, Destination, Entity, EntityValue, Location, Provenance, SecurityGrade,
};
use bento_input::{
    BlockRole, HeaderSignal, Link, LinkWarnings, MessageInput, Sender, SpamBucket, TextBlock,
    Trust, is_valid_domain,
};
use bento_text::{fold_str, is_invisible, is_mark};

use crate::merge::text_twin;

/// The lowest score a `Likely` entity needs for `Verified`.
pub(crate) const VERIFIED_LIKELY_SCORE: u16 = 800;
/// Evidence name of extract-code: removed hidden content next to the code's block (SECURITY K3).
pub(crate) const HIDDEN_CONTENT_NEAR_CODE: &str = "hidden_content_near_code";
/// Evidence name of extract-code: the message holds look-alike digits.
pub(crate) const LOOKALIKE_PRESENT: &str = "lookalike_present";
/// Evidence name of extract-code: the transaction phrase that set the purpose stands next to the
/// code, not only somewhere in the other part of the message.
pub(crate) const PURPOSE_TRANSACTION_NEAR: &str = "purpose_transaction_near";
/// Characters read on each side of a code for a nearby brand claim.
const NEARBY_CLAIM_CHARS: usize = 1024;
/// Most characters of a host a link's visible text is read as.
const MAX_SHOWN_HOST_CHARS: usize = 253 * 4;

/// What the runner knows about a message beyond its input fields. Built once per message.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Context<'a> {
    /// The message claims a brand its sender domain does not belong to, or comes from a
    /// lookalike of a brand domain ([`Brands::check`]).
    pub impersonation: bool,
    /// The sender itself poses as a brand: the display name claims a brand the sender domain does
    /// not belong to, or the sender or reply-to domain is a lookalike of a brand domain. A brand
    /// named only in the subject, a heading, a link text or structured data (a merchant in a card
    /// alert) does not count.
    pub sender_impersonation: bool,
    /// A claim channel names a brand of the table ([`bento_brands::Check::claimed`]).
    pub claimed: bool,
    /// A cap of the brands check left part of the claim channels unread
    /// ([`bento_brands::Check::truncated`]), so a claim may have gone unseen.
    pub claims_cut: bool,
    /// The brands table the lookalike destination rule reads.
    pub brands: &'a Brands,
}

/// The [`bento_brands::Check`] rules that say who sends, not what the message mentions.
const SENDER_RULES: [&str; 3] = [
    "claim_display_name",
    "lookalike_sender",
    "lookalike_reply_to",
];

impl<'a> Context<'a> {
    pub(crate) fn for_input(input: &MessageInput, brands: &'a Brands) -> Self {
        let check = brands.check(input);
        Self {
            impersonation: check.impersonation,
            sender_impersonation: check.rules.iter().any(|r| SENDER_RULES.contains(r)),
            claimed: check.claimed,
            claims_cut: check.truncated,
            brands,
        }
    }
}

/// The grade of one entity with the conditions that kept it from `Verified` and the triggers
/// that made it `Suspicious`, as rule names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Assessment {
    pub grade: SecurityGrade,
    pub missing: Vec<&'static str>,
    pub suspicious: Vec<&'static str>,
}

/// The security grade of `entity` in a message whose input is `input`, whose entities are
/// `entities` (the analysis's, of which only amounts are read) and whose classes are `primary` and
/// `secondary`; `language_full` tells whether the message's primary language (the language with
/// most lexicon hits) is one of [`bento_lexicon::Lang::FULL`].
///
/// Only one-time codes and links whose action `is_security` get a grade; everything else gives
/// `None`. The grade depends on nothing but the arguments, so another node can recompute it.
///
/// `Verified` needs every one of:
/// - `Trust::Aligned { domain: d }`;
/// - the spam bucket is `Clean` or `NotChecked` (the host computed alignment, so an unchecked
///   message is not held against the sender; a maintainer question);
/// - no impersonation (with the empty brands table there never is; see [`grade_with_brands`]),
///   and the brands check read every claim channel (no cap of it was hit);
/// - confidence `Certain`, or `Likely` with score at least 800;
/// - the class agrees: the primary or a secondary class is `account.*`, or, for a code whose
///   purpose is `Transaction`, `finance.transaction` or `account.*`;
/// - the message is fresh;
/// - the location is not in a block (or a link, or a link's block, or a structured item) below
///   a forward marker, in the footer or quoted;
/// - for codes: the origin, if any, is `d` or under it, where the input decides the origin
///   whatever the entity says: a machine-readable field's own origin, or for a code right after
///   `@host #` on its line that host; no evidence `hidden_content_near_code` and no hidden content
///   removed right before or after the code's block; no evidence `lookalike_present`; for
///   provenance `Text` or `Subject`, `language_full`; for provenance `MachineHeader`, the field is
///   covered by an aligned signature; the text next to the code was read in full when the
///   brands table looks for a nearby claim (below);
/// - for links: the effective host (the unwrapped host when known, else the host) is `d` or
///   under it, or, when `d` is the sender's registrable domain or under it, is that registrable
///   domain or under it (organizational alignment); the input's link is `https`, is not
///   image-only and its visible text holds a letter or digit; no warning on the destination or on
///   the link, counting those the input shows whatever the pipeline set (a punycode label in the
///   host or unwrapped host, an IP-literal host, user information in the `href`); not an opaque
///   click tracker; no text host, or one that is `d` or under it, counting the host the input
///   link's visible text reads as whatever the extractor reported; neither the host nor the
///   effective host is a lookalike of a brand domain; the message is not bulk mail
///   (`List-Unsubscribe` with `Precedence: bulk`, `list` or `junk`, `Feedback-ID` or a mail
///   service provider header, or with `List-Id` and no `List-Post`).
///
/// `Suspicious` when any of: the spam bucket is `Suspicious`; impersonation; `Trust::Unverified`
/// with a brand of the table named in a claim channel ([`bento_brands::Check::claimed`]);
/// for links a `punycode`, `mixed_script`, `ip_host` or `userinfo`
/// warning, a host or effective host that is a lookalike of a brand domain
/// ([`Brands::lookalike`]), a text host (reported or read from the input) that names another
/// site than the effective host, or an
/// effective host outside the aligned domain (and not an opaque tracker) in mail from an aligned
/// sender whose primary class is `account.*`; for codes, `Trust::Unverified` with an `account.*`
/// primary class and an origin outside the sender's domain, or, from an aligned sender and unless
/// it is an exempt transaction code, a brand the aligned domain does not belong to named next to
/// it (around it in its block, at the end of the block before and at the start of the block
/// after; for a code in a machine-readable field or the subject, anywhere in the own blocks), read
/// as a claim. A transaction code is exempt (its text names the merchant) only with the evidence
/// `purpose_transaction_near` (a transaction phrase next to the code) and an amount among
/// `entities` beside it: in its own block or the own block right before or after it, or, for a
/// code in the subject, in the subject; an amount the rules after grading drop for an equal
/// structured one does not count, and a code from a machine-readable field is never exempt.
/// Everything else is `Plausible`. Pure; never panics.
pub fn grade(
    input: &MessageInput,
    entity: &Entity,
    entities: &[Entity],
    primary: &ClassResult,
    secondary: &[ClassResult],
    language_full: bool,
) -> Option<SecurityGrade> {
    grade_with_brands(
        input,
        entity,
        entities,
        primary,
        secondary,
        language_full,
        &Brands::empty(),
    )
}

/// [`grade`] with a brands table: impersonation is [`Brands::check`] of the input, and a security
/// link whose effective host is a [`Brands::lookalike`] is `Suspicious`. With the empty table it
/// equals [`grade`]. Pure; never panics.
pub fn grade_with_brands(
    input: &MessageInput,
    entity: &Entity,
    entities: &[Entity],
    primary: &ClassResult,
    secondary: &[ClassResult],
    language_full: bool,
    brands: &Brands,
) -> Option<SecurityGrade> {
    assess(
        Context::for_input(input, brands),
        input,
        entity,
        entities,
        primary,
        secondary,
        language_full,
    )
    .map(|a| a.grade)
}

pub(crate) fn assess(
    ctx: Context,
    input: &MessageInput,
    entity: &Entity,
    entities: &[Entity],
    primary: &ClassResult,
    secondary: &[ClassResult],
    language_full: bool,
) -> Option<Assessment> {
    if !entity.is_security() {
        return None;
    }
    let aligned = input.auth.trust.aligned_domain();
    let mut missing = Vec::new();
    let mut suspicious = Vec::new();

    if input.auth.spam == SpamBucket::Suspicious {
        suspicious.push("spam_suspicious");
    }
    if ctx.impersonation {
        suspicious.push("impersonation");
        missing.push("impersonation");
    }
    if ctx.claims_cut {
        missing.push("claim_cap");
    }
    if input.auth.trust == Trust::Unverified && ctx.claimed {
        suspicious.push("unverified_claim");
    }
    if aligned.is_none() {
        missing.push("aligned");
    }
    if !matches!(input.auth.spam, SpamBucket::Clean | SpamBucket::NotChecked) {
        missing.push("spam_bucket");
    }
    let confident = entity.confidence == Confidence::Certain
        || (entity.confidence == Confidence::Likely && entity.score >= VERIFIED_LIKELY_SCORE);
    if !confident {
        missing.push("confidence");
    }
    if !class_agrees(entity, primary, secondary) {
        missing.push("class");
    }
    if !input.fresh {
        missing.push("fresh");
    }
    if !own_location(input, entity.location) {
        missing.push("location");
    }

    match &entity.value {
        EntityValue::OneTimeCode { purpose, .. } => {
            let exempt = *purpose == CodePurpose::Transaction
                && has_evidence(entity, PURPOSE_TRANSACTION_NEAR)
                && amount_beside(input, entities, entity.location);
            if aligned.is_some() && !exempt {
                match nearby_claim(ctx.brands, input, entity.location) {
                    Nearby::Claim => suspicious.push("nearby_claim"),
                    Nearby::Cut if !missing.contains(&"claim_cap") => missing.push("claim_cap"),
                    Nearby::Cut | Nearby::Clean => {}
                }
            }
            let origin = code_origin(input, entity);
            if origin.is_some_and(|o| aligned.is_none_or(|d| !under(o, d))) {
                missing.push("origin");
            }
            if has_evidence(entity, HIDDEN_CONTENT_NEAR_CODE) || hidden_near(input, entity.location)
            {
                missing.push("hidden_content");
            }
            if has_evidence(entity, LOOKALIKE_PRESENT) {
                missing.push("lookalike");
            }
            if matches!(entity.provenance, Provenance::Text | Provenance::Subject) && !language_full
            {
                missing.push("language");
            }
            if entity.provenance == Provenance::MachineHeader
                && !machine_covered(input, entity.location)
            {
                missing.push("machine_uncovered");
            }
            if input.auth.trust == Trust::Unverified
                && primary.class.family() == "account"
                && origin.is_some_and(|o| !sender_owns(input, o))
            {
                suspicious.push("unverified_origin");
            }
        }
        EntityValue::Link {
            link, destination, ..
        } => {
            let target = input.links.get(*link as usize);
            let link_warnings = target.map(|l| shown_warnings(l, destination));
            let effective = destination.effective_host();
            let shown = target.and_then(|l| shown_host(&l.text));
            let text_hosts = || {
                destination
                    .text_host
                    .as_deref()
                    .into_iter()
                    .chain(shown.as_deref())
            };
            let host_ok =
                effective.is_some_and(|h| aligned.is_some_and(|d| host_aligned(input, h, d)));
            if !host_ok {
                missing.push("destination");
            }
            if !target.is_some_and(https) {
                missing.push("scheme");
            }
            match target {
                Some(l) if l.text_is_alt => missing.push("image_only"),
                Some(l) if l.text.chars().any(char::is_alphanumeric) => {}
                _ => missing.push("label"),
            }
            if !destination.warnings.is_clear()
                || !link_warnings.is_some_and(LinkWarnings::is_clear)
            {
                missing.push("warnings");
            }
            if destination.opaque_tracker {
                missing.push("opaque_tracker");
            }
            if destination
                .host
                .as_deref()
                .into_iter()
                .chain(effective)
                .any(|h| ctx.brands.lookalike(h))
            {
                missing.push("lookalike_destination");
                suspicious.push("lookalike_destination");
            }
            if text_hosts().any(|t| aligned.is_none_or(|d| !under(t, d))) {
                missing.push("text_host");
            }
            if bulk(input) {
                missing.push("bulk");
            }
            suspicious.extend(warning_triggers(destination, link_warnings));
            if text_hosts().any(|t| effective.is_none_or(|h| !same_site(input, t, h))) {
                suspicious.push("text_host_site");
            }
            if aligned.is_some()
                && primary.class.family() == "account"
                && !host_ok
                && !destination.opaque_tracker
            {
                suspicious.push("foreign_destination");
            }
        }
        _ => {}
    }

    let grade = if !suspicious.is_empty() {
        SecurityGrade::Suspicious
    } else if missing.is_empty() {
        SecurityGrade::Verified
    } else {
        SecurityGrade::Plausible
    };
    Some(Assessment {
        grade,
        missing,
        suspicious,
    })
}

/// The link's warnings from the content pipeline, plus those the input shows by itself whatever
/// the pipeline set: a host or unwrapped host with a punycode (`xn--`) label, a host that is no
/// domain (an IP literal), user information in the `href`.
fn shown_warnings(link: &Link, destination: &Destination) -> LinkWarnings {
    let mut w = link.warnings;
    let punycode = |h: &str| {
        h.split('.').any(|label| {
            label
                .get(..4)
                .is_some_and(|p| p.eq_ignore_ascii_case("xn--"))
        })
    };
    w.punycode |= link
        .host
        .as_deref()
        .into_iter()
        .chain(destination.unwrapped_host.as_deref())
        .any(punycode);
    w.ip_host |= link
        .host
        .as_deref()
        .is_some_and(|h| !is_valid_domain(&h.to_ascii_lowercase()));
    w.userinfo |= link.href.as_deref().is_some_and(userinfo);
    w
}

fn userinfo(href: &str) -> bool {
    let rest = ["https://", "http://"].iter().find_map(|scheme| {
        href.get(..scheme.len())
            .filter(|p| p.eq_ignore_ascii_case(scheme))
            .and_then(|_| href.get(scheme.len()..))
    });
    rest.is_some_and(|r| {
        let end = r.find(['/', '\\', '?', '#']).unwrap_or(r.len());
        r.get(..end)
            .is_some_and(|authority| authority.contains('@'))
    })
}

fn warning_triggers(
    destination: &Destination,
    link: Option<LinkWarnings>,
) -> impl Iterator<Item = &'static str> {
    let w = link.unwrap_or_default();
    let d = destination.warnings;
    [
        (d.punycode || w.punycode, "punycode"),
        (d.mixed_script || w.mixed_script, "mixed_script"),
        (d.ip_host || w.ip_host, "ip_host"),
        (d.userinfo || w.userinfo, "userinfo"),
    ]
    .into_iter()
    .filter_map(|(on, name)| on.then_some(name))
}

/// Bulk mail: `List-Unsubscribe` with `Precedence: bulk` (or `list`, `junk`), `Feedback-ID`, a mail
/// service provider header, or `List-Id` without `List-Post`; the condition under which
/// extract-links returns no security link.
fn bulk(input: &MessageInput) -> bool {
    let h = input.header;
    h.contains(HeaderSignal::Unsubscribe)
        && (h.contains(HeaderSignal::PrecedenceBulk)
            || h.contains(HeaderSignal::FeedbackId)
            || h.contains(HeaderSignal::Esp)
            || (h.contains(HeaderSignal::ListId) && !h.contains(HeaderSignal::ListPost)))
}

/// An amount the analysis keeps stands beside a code at `location`: in the code's own block or the
/// own block right before or after it, or, for a code in the subject, in the subject. A code from
/// a machine-readable field has no place, so nothing stands beside it.
fn amount_beside(input: &MessageInput, entities: &[Entity], location: Location) -> bool {
    entities
        .iter()
        .filter(|e| matches!(e.value, EntityValue::Amount { .. }) && !text_twin(entities, e))
        .any(|e| match (location, e.location) {
            (Location::Block { block, .. }, Location::Block { block: at, .. }) => {
                at.abs_diff(block) <= 1 && own_location(input, e.location)
            }
            (Location::Subject { .. }, Location::Subject { .. }) => true,
            _ => false,
        })
}

fn class_agrees(entity: &Entity, primary: &ClassResult, secondary: &[ClassResult]) -> bool {
    let transaction = matches!(
        entity.value,
        EntityValue::OneTimeCode {
            purpose: CodePurpose::Transaction,
            ..
        }
    );
    std::iter::once(primary).chain(secondary).any(|c| {
        c.confidence >= Confidence::Possible
            && (c.class.family() == "account"
                || (transaction && c.class.as_str() == "finance.transaction"))
    })
}

/// The location is the message's own visible content: not below a forward marker, not in the
/// footer, not quoted.
pub(crate) fn own_location(input: &MessageInput, location: Location) -> bool {
    let block_ok = |b: u32| input.blocks.get(b as usize).is_some_and(own_block);
    match location {
        Location::Block { block, .. } => block_ok(block),
        Location::Link { link } => input
            .links
            .get(link as usize)
            .is_some_and(|l| !l.below_forward && !l.in_footer && l.block.is_none_or(block_ok)),
        Location::Structured { index } => input
            .structured
            .get(index as usize)
            .is_some_and(|h| !h.below_forward),
        Location::Subject { .. } | Location::MachineCode { .. } | Location::ListHeader => true,
    }
}

/// The block is the message's own visible content: not below a forward marker, not in the footer,
/// not quoted.
fn own_block(block: &TextBlock) -> bool {
    !block.below_forward && !block.in_footer && block.role != BlockRole::Quote
}

/// The origin a code is bound to, decided by the input wherever it can be: for a machine-readable
/// field the field's own origin; for a code in a block right after `@host #` on its line, with
/// `host` a domain, that host; else the origin the entity names.
pub(crate) fn code_origin<'a>(input: &'a MessageInput, entity: &'a Entity) -> Option<&'a str> {
    let named = match &entity.value {
        EntityValue::OneTimeCode { origin, .. } => origin.as_deref(),
        _ => None,
    };
    match entity.location {
        Location::MachineCode { index } => input
            .machine_codes
            .get(index as usize)
            .and_then(|m| m.origin.as_deref())
            .or(named),
        Location::Block { block, start, .. } => input
            .blocks
            .get(block as usize)
            .and_then(|b| line_origin(&b.text, start))
            .filter(|host| is_valid_domain(&host.to_ascii_lowercase()))
            .or(named),
        _ => named,
    }
}

/// The word after `@` that precedes, with whitespace in between, the `#` right before character
/// `start` of `text`: the origin of a WICG origin-bound line `@host #code`. `None` when the
/// character before `start` is not `#`, no whitespace separates it from the word, or the word
/// does not start with `@`.
pub(crate) fn line_origin(text: &str, start: u32) -> Option<&str> {
    let cut = text
        .char_indices()
        .nth(start as usize)
        .map_or(text.len(), |(i, _)| i);
    let rest = text.get(..cut)?.strip_suffix('#')?;
    let trimmed = rest.trim_end_matches(char::is_whitespace);
    if trimmed.len() == rest.len() {
        return None;
    }
    let begin = trimmed
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_whitespace())
        .map_or(0, |(i, c)| i + c.len_utf8());
    trimmed.get(begin..)?.strip_prefix('@')
}

fn https(link: &Link) -> bool {
    link.href
        .as_deref()
        .and_then(|h| h.get(..8))
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
}

/// What the text next to a code says about brands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Nearby {
    /// No brand the sender does not belong to is named there.
    Clean,
    /// A brand the sender does not belong to is named there.
    Claim,
    /// The text was longer than the brands check reads, so a claim may have gone unseen.
    Cut,
}

/// Whether a brand the sender does not belong to is named next to a code, read as a claim
/// channel by [`Brands::check`], in the message's own blocks only. For a code in a block: the
/// text around it in its block, the end of the block before and the start of the block after.
/// For a code outside the body (a machine-readable field or the subject), whose visible copy and
/// explanation can sit anywhere: every own block.
fn nearby_claim(brands: &Brands, input: &MessageInput, location: Location) -> Nearby {
    if brands.is_empty() {
        return Nearby::Clean;
    }
    let own = |b: u32| input.blocks.get(b as usize).filter(|blk| own_block(blk));
    let mut text = String::new();
    match location {
        Location::Block { block, start, end } => {
            if let Some(before) = block.checked_sub(1).and_then(own) {
                let count = before.text.chars().count();
                text.extend(
                    before
                        .text
                        .chars()
                        .skip(count.saturating_sub(NEARBY_CLAIM_CHARS)),
                );
                text.push('\n');
            }
            if let Some(here) = own(block) {
                let from = (start as usize).saturating_sub(NEARBY_CLAIM_CHARS);
                let to = (end as usize).saturating_add(NEARBY_CLAIM_CHARS);
                text.extend(here.text.chars().skip(from).take(to.saturating_sub(from)));
            }
            if let Some(after) = block.checked_add(1).and_then(own) {
                text.push('\n');
                text.extend(after.text.chars().take(NEARBY_CLAIM_CHARS));
            }
        }
        Location::MachineCode { .. } | Location::Subject { .. } => {
            let budget = bento_brands::MAX_CLAIM_CHARS + 1;
            text.extend(
                input
                    .blocks
                    .iter()
                    .filter(|blk| own_block(blk))
                    .flat_map(|blk| blk.text.chars().chain(std::iter::once('\n')))
                    .take(budget),
            );
        }
        _ => return Nearby::Clean,
    }
    if text.trim().is_empty() {
        return Nearby::Clean;
    }
    let probe = MessageInput {
        subject: text,
        sender: Sender {
            display_name: None,
            reply_to_domain: None,
            ..input.sender.clone()
        },
        auth: input.auth.clone(),
        ..MessageInput::default()
    };
    let check = brands.check(&probe);
    if check.rules.contains(&"claim_subject") {
        Nearby::Claim
    } else if check.truncated {
        Nearby::Cut
    } else {
        Nearby::Clean
    }
}

/// The host the visible text of a link reads as, whatever an extractor reported: the whole text,
/// folded, without invisible characters and combining marks and without the spaces, punctuation
/// and symbols around it, read as an optional `http(s)://`, a host with a dot (ideographic full
/// stops read as dots), an optional port, then optionally a path, query or fragment; no spaces
/// inside, no user information, not a number. The host is lowercase and may hold non-ASCII
/// letters (it is then never under an ASCII domain's other labels). `None` when the text does not
/// read as a host.
fn shown_host(text: &str) -> Option<String> {
    let folded: String = fold_str(text)
        .chars()
        .filter(|&c| !is_invisible(c) && !is_mark(c))
        .map(|c| if c == '\u{3002}' { '.' } else { c })
        .collect();
    let text = folded.trim_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '/' | '[' | ']'));
    let bare = ["https://", "http://"]
        .iter()
        .find_map(|s| text.strip_prefix(s))
        .unwrap_or(text);
    if bare.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let end = bare.find(['/', '?', '#', '\\']).unwrap_or(bare.len());
    let authority = bare.get(..end)?;
    let authority = match authority.rsplit_once(':') {
        Some((host, port))
            if !port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit()) =>
        {
            host
        }
        _ => authority,
    };
    let host = authority.strip_suffix('.').unwrap_or(authority);
    let labels_ok = host
        .split('.')
        .all(|l| !l.is_empty() && l.chars().all(|c| c.is_alphanumeric() || c == '-'));
    let last = host.rsplit('.').next()?;
    if host.chars().count() > MAX_SHOWN_HOST_CHARS
        || !host.contains('.')
        || !labels_ok
        || last.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    Some(host.to_string())
}

fn machine_covered(input: &MessageInput, location: Location) -> bool {
    match location {
        Location::MachineCode { index } => input
            .machine_codes
            .get(index as usize)
            .is_some_and(|m| m.covered),
        _ => false,
    }
}

fn has_evidence(entity: &Entity, name: &str) -> bool {
    entity.evidence.iter().any(|e| e == name)
}

/// Hidden content was removed right before or right after the block of `location`.
pub(crate) fn hidden_near(input: &MessageInput, location: Location) -> bool {
    let Location::Block { block, .. } = location else {
        return false;
    };
    let marks = &input.findings.hidden_after;
    marks.contains(&block) || block.checked_sub(1).is_some_and(|b| marks.contains(&b))
}

/// `host` is `domain` or a subdomain of it, ASCII case ignored.
pub(crate) fn under(host: &str, domain: &str) -> bool {
    if domain.is_empty() || host.len() < domain.len() {
        return false;
    }
    let cut = host.len() - domain.len();
    let (Some(head), Some(tail)) = (host.get(..cut), host.get(cut..)) else {
        return false;
    };
    tail.eq_ignore_ascii_case(domain) && (head.is_empty() || head.ends_with('.'))
}

fn host_aligned(input: &MessageInput, host: &str, aligned: &str) -> bool {
    under(host, aligned)
        || input
            .sender
            .registrable_domain
            .as_deref()
            .is_some_and(|r| under(aligned, r) && under(host, r))
}

fn sender_owns(input: &MessageInput, host: &str) -> bool {
    input
        .sender
        .registrable_domain
        .as_deref()
        .or(input.sender.domain.as_deref())
        .is_some_and(|s| under(host, s))
}

/// Without a public suffix list for arbitrary hosts, two hosts are the same site only when one
/// is the other or under it, or both are under the aligned domain or the sender's registrable
/// domain.
fn same_site(input: &MessageInput, a: &str, b: &str) -> bool {
    let both_under = |d: &str| under(a, d) && under(b, d);
    under(a, b)
        || under(b, a)
        || input.auth.trust.aligned_domain().is_some_and(both_under)
        || input
            .sender
            .registrable_domain
            .as_deref()
            .is_some_and(both_under)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bento_extract::testing::aligned;
    use bento_taxonomy::ClassId;

    fn class(id: &str) -> ClassResult {
        ClassResult {
            class: ClassId::new(id).unwrap(),
            confidence: Confidence::Likely,
            score: 700,
            reasons: Vec::new(),
        }
    }

    fn code() -> Entity {
        Entity {
            value: EntityValue::OneTimeCode {
                code: "482913".into(),
                purpose: CodePurpose::SignIn,
                origin: None,
                expires_in_secs: None,
            },
            confidence: Confidence::Likely,
            score: 850,
            grade: None,
            provenance: Provenance::Text,
            location: Location::Block {
                block: 0,
                start: 13,
                end: 19,
            },
            evidence: vec!["keyword".into()],
            extractor: "code".into(),
        }
    }

    #[test]
    fn under_respects_label_boundaries() {
        assert!(under("bank.example", "bank.example"));
        assert!(under("a.bank.example", "bank.example"));
        assert!(under("A.Bank.Example", "bank.example"));
        assert!(!under("evilbank.example", "bank.example"));
        assert!(!under("bank.example.evil.example", "bank.example"));
        assert!(!under("example", "bank.example"));
        assert!(!under("bank.example", ""));
    }

    #[test]
    fn impersonation_is_suspicious_and_blocks_verified() {
        let input = aligned("bank.example", "Your code", "Your code is 482913");
        let primary = class("account.otp");
        let brands = Brands::empty();
        let plain = assess(
            Context::for_input(&input, &brands),
            &input,
            &code(),
            &[],
            &primary,
            &[],
            true,
        )
        .unwrap();
        assert_eq!(plain.grade, SecurityGrade::Verified);
        let ctx = Context {
            impersonation: true,
            sender_impersonation: true,
            claimed: true,
            claims_cut: false,
            brands: &brands,
        };
        let flagged = assess(ctx, &input, &code(), &[], &primary, &[], true).unwrap();
        assert_eq!(flagged.grade, SecurityGrade::Suspicious);
        assert!(flagged.missing.contains(&"impersonation"));
        assert!(flagged.suspicious.contains(&"impersonation"));
    }

    #[test]
    fn context_has_no_impersonation_without_brand_tables() {
        let input = aligned(
            "bank.example",
            "Northwind Bank",
            "Northwind Bank code 482913",
        );
        assert!(!Context::for_input(&input, &Brands::empty()).impersonation);
    }

    #[test]
    fn same_site_rules() {
        let input = aligned("bank.example", "s", "b");
        assert!(same_site(&input, "bank.example", "accounts.bank.example"));
        assert!(same_site(&input, "a.bank.example", "b.bank.example"));
        assert!(!same_site(&input, "bank.example", "evil.example"));
        assert!(!same_site(&input, "a.shop.example", "b.shop.example"));
    }

    #[test]
    fn hidden_near_looks_one_block_each_way() {
        let mut input = aligned("bank.example", "s", "a\nb\nc\nd");
        let at = |block| Location::Block {
            block,
            start: 0,
            end: 1,
        };
        input.findings.hidden_after = vec![1];
        assert!(hidden_near(&input, at(1)));
        assert!(hidden_near(&input, at(2)));
        assert!(!hidden_near(&input, at(0)));
        assert!(!hidden_near(&input, at(3)));
        assert!(!hidden_near(&input, Location::Subject { start: 0, end: 1 }));
    }

    #[test]
    fn line_origin_reads_the_word_before_the_hash() {
        assert_eq!(
            line_origin("@bank.example #482913", 15),
            Some("bank.example")
        );
        assert_eq!(line_origin("x\n@a.example  #1", 15), Some("a.example"));
        assert_eq!(line_origin("@bank.example#482913", 14), None);
        assert_eq!(line_origin("bank.example #482913", 13), None);
        assert_eq!(line_origin("#482913", 1), None);
        assert_eq!(line_origin("ab", 9), None);
    }

    #[test]
    fn malformed_locations_never_panic() {
        let brands = Brands::parse(
            "format = \"bento-brands/1\"\n[[brand]]\nid = \"northwind-bank\"\nnames = [\"Northwind Bank\"]\ndomains = [\"northwind-bank.example\"]\n",
        )
        .unwrap();
        let input = aligned("bank.example", "s", "Northwind Bank code\n482913");
        let primary = class("account.otp");
        for (block, start, end) in [(1, 5000, 0), (1, 6, 2), (9, 0, 1), (1, u32::MAX, u32::MAX)] {
            let mut entity = code();
            entity.location = Location::Block { block, start, end };
            let _ = grade_with_brands(&input, &entity, &[], &primary, &[], true, &brands);
        }
    }
}
