//! The action and security link extractor of bento.
//!
//! [`LinksExtractor`] scores every link of a message, anchors and URLs found in plain text alike,
//! and returns at most one security link (verify, confirm, activate, magic sign-in, password
//! reset, approve or deny a sign-in, sign in, pay) and at most two action links (view an order,
//! track, check in, manage a booking, save to a wallet). Labels come from the lexicon's `Links`
//! concepts; weights, URL tokens, wallet prefixes, social hosts, skip tokens, redirect wrappers and
//! ESP click-tracking hosts live in `data/links.toml`, whose hash is part of the version. Each link
//! carries the destination facts the runner grades it by: the host, the target of a known wrapper,
//! whether the host is an opaque click tracker, the host the visible text names, and the content
//! pipeline's warnings.

mod data;
mod extract;
mod host;
mod href;
mod unwrap;

use bento_extract::{Entity, EntityValue, Explanation, ExtractError, Extractor, Prepared};
use bento_lexicon::Lexicon;

/// The [`Extractor::id`] of [`LinksExtractor`].
pub const ID: &str = "links";

/// The algorithm number, the first part of [`Extractor::version`]. Bumped whenever the code
/// changes behaviour.
pub const ALGORITHM: &str = "7";

/// Finds the links a reader can act on.
///
/// Besides the [`Extractor`] guarantees:
///
/// - **At most three entities**, each an [`EntityValue::Link`] with provenance `Link`, location
///   `Link { link }` of the same link, confidence `Likely` and a score of at least 600: at most
///   one whose action [`is_security`](bento_extract::LinkAction::is_security) and at most
///   two others, no two with the same href, ordered by score, then link index.
/// - **Scored per link** from the embedded table: a lexicon label in the link text (400), in the
///   text before a plain-text URL or at the end of the previous block (300; also for an anchor
///   whose visible text is a URL and labels nothing), in the `aria-label` (300), a button look
///   (150), a plain URL (or a URL-text anchor that is no button) alone on its line or after a
///   colon (150), a URL token (150), being the first link with an action (50); a Google Wallet save URL
///   raises the sum to at least 600; a footer link loses 400 and a social host 300. Clamped to
///   `0..=1000`.
/// - **Action choice.** A wallet save URL is `WalletSave`; otherwise the link text's label, then
///   the plain-text context's, then the `aria-label`'s, then the URL token's. A link without an
///   action is never returned. An `aria-label` that names a security action the visible label
///   contradicts refuses the link; one that contradicts a visible security label adds nothing; a
///   URL token naming a different security action adds nothing to a security label. A plain URL
///   reads the previous line or block only when nothing is written before it on its own line.
/// - **Never an action:** links whose href was removed, `mailto` links, links without a host,
///   links whose href names another host than `Link::host` (as a browser reads the authority:
///   user information dropped, a backslash ends it), links below a forward marker (the content
///   pipeline's, or a forward marker line of the text when the pipeline marked none), in a
///   quoted block, in the footer or on a social host, unsubscribe, preference and privacy URLs
///   (also when wrapped), links labelled as unsubscribing, and image-only links (`text_is_alt`,
///   or visible text without a letter or digit) whose action is a security action.
/// - **Security ties.** Equal top scores of different security actions keep the earliest link
///   only when the subject is the message's own (nothing forwarded, no reply, no quoted block, no
///   reply or forward subject prefix of the lexicon) and its class concept agrees with the
///   link's action (`password_reset`; `magic_link` or `signin_alert` for sign-in actions;
///   `verify_email` for verify, confirm and activate), and none otherwise.
/// - **Subject agreement.** The chosen security link gains the table's `subject_agrees` (50)
///   when that own subject agrees with its action, unless the subject already broke a tie; it
///   never decides which link is returned or whether one is.
/// - **Destination.** `host` and `warnings` repeat the link's; `unwrapped_host` is the target host
///   of a wrapper from the table's closed list, only when it decodes to a valid lowercase A-label
///   domain and every target parameter present carries the same value (fail closed);
///   `opaque_tracker` is set when the host or the unwrapped host is or is under a listed ESP
///   click-tracking host; `text_host` is the A-label host the whole visible text reads as once
///   the spaces, punctuation and symbols around it are removed, if it does.
#[derive(Debug, Clone, Copy, Default)]
pub struct LinksExtractor;

impl LinksExtractor {
    /// The extractor with the embedded table.
    pub fn new() -> Self {
        Self
    }

    /// The extractor, after checking that the embedded table parses. Fails with
    /// [`ExtractError::Data`] naming the table rule otherwise; a test keeps that from shipping.
    pub fn try_new() -> Result<Self, ExtractError> {
        data::embedded().map(|_| Self).map_err(ExtractError::Data)
    }
}

impl Extractor for LinksExtractor {
    fn id(&self) -> &'static str {
        ID
    }

    /// `<ALGORITHM>+<first 12 hex characters of BLAKE3(data/links.toml)>+<embedded lexicon
    /// version>`; the table part is `unreadable` if the embedded table failed to parse, the lexicon
    /// part `unavailable` if the embedded lexicon failed to build.
    fn version(&self) -> String {
        let table = data::embedded().map_or("unreadable", |d| d.hash.as_str());
        let lexicon = Lexicon::embedded().map_or("unavailable", Lexicon::version);
        format!("{ALGORITHM}+{table}+{lexicon}")
    }

    fn extract(&self, input: &Prepared<'_>) -> Vec<Entity> {
        data::embedded()
            .map(|data| extract::run(data, input, &mut extract::Log::off()))
            .unwrap_or_default()
    }

    /// Per link (as `at`): why it was skipped (`removed`, `mailto`, `forwarded`, `quoted`,
    /// `no_host`, `host_mismatch`, `unsubscribe` with the skip token, `unsubscribe_label` with the
    /// lexicon phrase, `no_action`, `image_only`, `label_conflict`), or each rule that fired with
    /// its weight (`label`, `context_label`, `aria_label` with the lexicon phrase, `button_like`,
    /// `standalone`, `path_token` with the token, `first`, `wallet`, `footer`, `social`) and the
    /// `score`; then `footer_never` and `social_never`, the number of `candidates`, `tie_subject`
    /// or `tie_dropped`, and one `chosen` step per entity with its action name. Keywords come only
    /// from the tables, and one that happens to contain a returned link's href, host, text or
    /// aria-label is left out.
    fn explain(&self, input: &Prepared<'_>) -> Vec<Explanation> {
        let Ok(data) = data::embedded() else {
            return vec![Explanation::rule("data_unreadable")];
        };
        let mut log = extract::Log::on();
        let entities = extract::run(data, input, &mut log);
        let mut secrets: Vec<&str> = Vec::new();
        for entity in &entities {
            let EntityValue::Link {
                link, destination, ..
            } = &entity.value
            else {
                continue;
            };
            if let Some(l) = input.input.links.get(*link as usize) {
                secrets.extend(l.href.as_deref());
                secrets.extend(l.host.as_deref());
                secrets.push(l.text.trim());
                secrets.extend(l.aria_label.as_deref().map(str::trim));
            }
            secrets.extend(destination.unwrapped_host.as_deref());
            secrets.extend(destination.text_host.as_deref());
        }
        secrets.retain(|s| !s.is_empty());
        let mut steps = log.into_steps();
        for step in &mut steps {
            if step
                .keyword
                .as_deref()
                .is_some_and(|k| secrets.iter().any(|s| k.contains(s)))
            {
                step.keyword = None;
            }
        }
        steps
    }
}
