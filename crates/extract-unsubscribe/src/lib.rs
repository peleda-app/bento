//! The unsubscribe extractor of bento (id `unsubscribe`).
//!
//! [`UnsubscribeExtractor`] reports at most one [`EntityValue::Unsubscribe`]: the RFC 2369
//! `List-Unsubscribe` targets the host accepted, whether RFC 8058 one-click may be offered, and an
//! unsubscribe link of the footer, as a fallback when the header gives nothing and as a companion
//! when it does. It never sends anything: the host sends the one-click POST after the person
//! confirms.
//!
//! Ported from Holtmail `crates/insight-unsubscribe` (the one-click rules) and the `[skip]` URL
//! tokens of Holtmail `crates/insight-links`. Header parsing is not here: bento receives
//! already-parsed [`bento_input::ListInfo`].

#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::sync::OnceLock;

use aho_corasick::{AhoCorasick, AhoCorasickBuilder, MatchKind};
use bento_extract::{
    Confidence, Entity, EntityValue, Explanation, ExtractError, Extractor, Location, Prepared,
    Provenance,
};
use bento_input::{Link, ListInfo, MAX_LINKS, MAX_UNSUBSCRIBE_TARGETS, UnsubscribeTarget};
use bento_lexicon::{Concept, Group, Hits, Lexicon};
use bento_text::fold_chars;
use serde::Deserialize;

#[cfg(test)]
mod tests;

/// The extractor's stable id.
pub const ID: &str = "unsubscribe";

/// The algorithm number, the first part of [`Extractor::version`]; raised whenever a rule changes
/// the output for some input.
pub const ALGORITHM: u32 = 1;

/// Most tokens the URL token table may hold.
pub const MAX_TOKENS: usize = 64;

/// Most bytes in one URL token.
pub const MAX_TOKEN_BYTES: usize = 48;

const TOKENS_TOML: &str = include_str!("../data/tokens.toml");
const TOKENS_FORMAT: &str = "bento-unsubscribe-tokens/1";

const SCORE_HEADER_ALIGNED: u16 = 1000;
const SCORE_HEADER: u16 = 800;
const SCORE_FOOTER_BOTH: u16 = 650;
const SCORE_FOOTER_LABEL: u16 = 600;
const SCORE_FOOTER_URL: u16 = 450;

/// Finds the unsubscribe options of a message.
///
/// Guarantees, on top of the [`Extractor`] contract:
///
/// - at most one entity, an [`EntityValue::Unsubscribe`];
/// - with `List-Unsubscribe` targets in the input: `targets` are the input's own targets, `https`
///   ones first and then `mailto` ones, each group in header order, exact duplicates dropped;
///   location [`Location::ListHeader`], provenance [`Provenance::Header`], confidence
///   [`Confidence::Certain`] when the sender is DMARC-aligned and [`Confidence::Likely`]
///   otherwise;
/// - `one_click` only when the input declares one-click, reports both list fields covered by an
///   aligned signature, the sender's trust is [`bento_input::Trust::Aligned`], and at least
///   one `https` target is kept;
/// - `footer_link` is the index of a link that sits in the footer, is not below a forward marker,
///   has a target that is an `https` URL with a host or a `mailto` URL with one address and no
///   field other than `subject` (never a body), has no content warning, and whose text or
///   `aria-label` holds a `link_unsubscribe` phrase or whose target holds a URL token of the
///   embedded table; without header targets such a link alone gives an entity with no targets,
///   location [`Location::Link`], provenance [`Provenance::Link`] and confidence
///   [`Confidence::Likely`];
/// - nothing from links outside the footer, from the body text, or from below a forward marker;
/// - `explain` names rules, the list header or link index they applied to, scores and table
///   phrases or tokens, never a target, address, host or text of the message.
#[derive(Debug, Clone)]
pub struct UnsubscribeExtractor {
    version: String,
    tokens: &'static Tokens,
}

impl UnsubscribeExtractor {
    /// The extractor for `lexicon`: its version names the algorithm, the hash of the embedded URL
    /// token table and the lexicon's version. Run it on [`Prepared`] inputs built with the same
    /// lexicon. Fails only if the embedded token table broke a rule, naming the rule.
    pub fn new(lexicon: &Lexicon) -> Result<Self, ExtractError> {
        let tokens = Tokens::embedded()?;
        let version = format!(
            "{ALGORITHM}+tokens.{}+lexicon.{}",
            tokens.hash,
            lexicon.version()
        );
        Ok(Self { version, tokens })
    }

    /// The extractor for [`Lexicon::embedded`]. Fails with [`ExtractError::Unavailable`] when the
    /// embedded lexicon does not compile, and as [`UnsubscribeExtractor::new`] otherwise.
    pub fn embedded() -> Result<Self, ExtractError> {
        let lexicon = Lexicon::embedded().map_err(|_| ExtractError::Unavailable)?;
        Self::new(lexicon)
    }

    fn run(&self, p: &Prepared<'_>, log: &mut Log) -> Option<Entity> {
        let input = p.input;
        let targets = header_targets(&input.list, log);
        let footer = self.footer_link(p, log);

        if targets.is_empty() {
            let Some(found) = footer else {
                log.push(|| Explanation::rule("outcome:none"));
                return None;
            };
            let location = Location::Link { link: found.index };
            let score = found.rank.score();
            log.push(|| step("outcome:footer", location, Some(score)));
            let mut evidence = Vec::new();
            found.rank.evidence(&mut evidence);
            return Some(Entity {
                value: EntityValue::Unsubscribe {
                    targets: Vec::new(),
                    one_click: false,
                    footer_link: Some(found.index),
                },
                confidence: Confidence::Likely,
                score,
                grade: None,
                provenance: Provenance::Link,
                location,
                evidence,
                extractor: ID.to_string(),
            });
        }

        let list = &input.list;
        let aligned = input.auth.trust.aligned_domain().is_some();
        let has_https = targets
            .iter()
            .any(|t| matches!(t, UnsubscribeTarget::Https { .. }));
        let one_click = list.one_click && list.one_click_covered && aligned && has_https;

        log.push(|| {
            step(
                if aligned {
                    "sender:aligned"
                } else {
                    "sender:unaligned"
                },
                Location::ListHeader,
                None,
            )
        });
        if !list.one_click {
            log.push(|| step("one_click:not_declared", Location::ListHeader, None));
        } else if one_click {
            log.push(|| step("one_click:offered", Location::ListHeader, None));
        } else {
            for (withheld, rule) in [
                (!list.one_click_covered, "one_click:uncovered"),
                (!aligned, "one_click:unaligned"),
                (!has_https, "one_click:no_https"),
            ] {
                if withheld {
                    log.push(|| step(rule, Location::ListHeader, None));
                }
            }
        }

        let mut evidence = vec!["list_unsubscribe".to_string()];
        if one_click {
            evidence.push("one_click".to_string());
        } else if list.one_click {
            if !list.one_click_covered {
                evidence.push("one_click_uncovered".to_string());
            }
            if !has_https {
                evidence.push("one_click_no_https".to_string());
            }
        }
        if !aligned {
            evidence.push("unaligned".to_string());
        }
        if let Some(found) = footer {
            found.rank.evidence(&mut evidence);
        }

        let score = if aligned {
            SCORE_HEADER_ALIGNED
        } else {
            SCORE_HEADER
        };
        log.push(|| step("outcome:header", Location::ListHeader, Some(score)));
        Some(Entity {
            value: EntityValue::Unsubscribe {
                targets,
                one_click,
                footer_link: footer.map(|f| f.index),
            },
            confidence: if aligned {
                Confidence::Certain
            } else {
                Confidence::Likely
            },
            score,
            grade: None,
            provenance: Provenance::Header,
            location: Location::ListHeader,
            evidence,
            extractor: ID.to_string(),
        })
    }

    fn footer_link(&self, p: &Prepared<'_>, log: &mut Log) -> Option<FooterLink> {
        let mut best: Option<FooterLink> = None;
        for (i, link) in p.input.links.iter().enumerate().take(MAX_LINKS) {
            if !link.in_footer {
                continue;
            }
            let Ok(index) = u32::try_from(i) else { break };
            let at = Location::Link { link: index };
            if link.below_forward {
                log.push(|| step("footer:below_forward", at, None));
                continue;
            }
            let label = Label::of(p.lexicon, link);
            let token = link.href.as_deref().and_then(|href| self.tokens.find(href));
            let rank = match (label.unsubscribe, token) {
                (Some(_), Some(_)) => Rank::Both,
                (Some(_), None) => Rank::Label,
                (None, Some(_)) => Rank::Url,
                (None, None) => continue,
            };
            if let Some(phrase) = label.unsubscribe {
                log.push(|| Explanation {
                    keyword: Some(phrase.to_string()),
                    ..step("footer:label", at, None)
                });
            }
            if let Some(token) = token {
                log.push(|| Explanation {
                    keyword: Some(token.to_string()),
                    ..step("footer:url_token", at, None)
                });
            }
            let Some(href) = link.href.as_deref() else {
                log.push(|| step("footer:no_href", at, None));
                continue;
            };
            if rank == Rank::Url && label.other_action {
                log.push(|| step("footer:other_action_label", at, None));
                continue;
            }
            if let Some(rule) = href_refusal(href, link) {
                log.push(|| step(rule, at, None));
                continue;
            }
            if !link.warnings.is_clear() {
                log.push(|| step("footer:link_warning", at, None));
                continue;
            }
            log.push(|| step("footer:candidate", at, Some(rank.score())));
            if best.is_none_or(|b| rank >= b.rank) {
                best = Some(FooterLink { index, rank });
            }
        }
        best
    }
}

impl Extractor for UnsubscribeExtractor {
    fn id(&self) -> &'static str {
        ID
    }

    fn version(&self) -> String {
        self.version.clone()
    }

    fn extract(&self, input: &Prepared<'_>) -> Vec<Entity> {
        self.run(input, &mut Log(None)).into_iter().collect()
    }

    /// Each list target by header position (`target:https`, `target:mailto`, `target:duplicate`,
    /// `target:refused`), the sender's alignment, whether one-click is offered or why not, each
    /// footer link that names unsubscribing with its lexicon phrase or URL token and why it was
    /// refused or kept, and the outcome.
    fn explain(&self, input: &Prepared<'_>) -> Vec<Explanation> {
        let mut log = Log(Some(Vec::new()));
        self.run(input, &mut log);
        log.0.unwrap_or_default()
    }
}

struct Log(Option<Vec<Explanation>>);

impl Log {
    fn push(&mut self, make: impl FnOnce() -> Explanation) {
        if let Some(steps) = &mut self.0 {
            steps.push(make());
        }
    }
}

fn step(rule: &str, at: Location, score: Option<u16>) -> Explanation {
    Explanation {
        at: Some(at),
        score: score.map(i32::from),
        ..Explanation::rule(rule)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    Url,
    Label,
    Both,
}

impl Rank {
    fn score(self) -> u16 {
        match self {
            Self::Url => SCORE_FOOTER_URL,
            Self::Label => SCORE_FOOTER_LABEL,
            Self::Both => SCORE_FOOTER_BOTH,
        }
    }

    fn evidence(self, out: &mut Vec<String>) {
        out.push("footer_link".to_string());
        if matches!(self, Self::Label | Self::Both) {
            out.push("footer_label".to_string());
        }
        if matches!(self, Self::Url | Self::Both) {
            out.push("footer_url_token".to_string());
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct FooterLink {
    index: u32,
    rank: Rank,
}

struct Label<'l> {
    unsubscribe: Option<&'l str>,
    other_action: bool,
}

impl<'l> Label<'l> {
    fn of(lexicon: &'l Lexicon, link: &Link) -> Self {
        let mut label = Self {
            unsubscribe: None,
            other_action: false,
        };
        for text in std::iter::once(link.text.as_str()).chain(link.aria_label.as_deref()) {
            if text.is_empty() {
                continue;
            }
            let hits = lexicon.scan(&fold_chars(text));
            if label.unsubscribe.is_none() {
                label.unsubscribe = hits
                    .first(Concept::LinkUnsubscribe)
                    .map(|h| lexicon.phrase(h.phrase));
            }
            label.other_action |= other_action(&hits);
        }
        label
    }
}

fn other_action(hits: &Hits) -> bool {
    Concept::ALL
        .iter()
        .any(|&c| c != Concept::LinkUnsubscribe && c.group() == Group::Links && hits.any(c))
}

fn header_targets(list: &ListInfo, log: &mut Log) -> Vec<UnsubscribeTarget> {
    let mut https: Vec<UnsubscribeTarget> = Vec::new();
    let mut mailto: Vec<UnsubscribeTarget> = Vec::new();
    for target in list.unsubscribe.iter().take(MAX_UNSUBSCRIBE_TARGETS) {
        let rule = if !target_ok(target) {
            "target:refused"
        } else if https.contains(target) || mailto.contains(target) {
            "target:duplicate"
        } else if matches!(target, UnsubscribeTarget::Https { .. }) {
            https.push(target.clone());
            "target:https"
        } else {
            mailto.push(target.clone());
            "target:mailto"
        };
        log.push(|| step(rule, Location::ListHeader, None));
    }
    https.extend(mailto);
    https
}

fn target_ok(target: &UnsubscribeTarget) -> bool {
    match target {
        UnsubscribeTarget::Https { url } => {
            url.strip_prefix("https://")
                .is_some_and(|rest| !rest.is_empty())
                && url.bytes().all(|b| (0x21..=0x7e).contains(&b))
        }
        UnsubscribeTarget::Mailto { address, .. } => address_ok(address),
    }
}

fn address_ok(address: &str) -> bool {
    let Some((local, domain)) = address.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && !domain.contains('@')
        && address
            .bytes()
            .all(|b| (0x21..=0x7e).contains(&b) || b >= 0x80)
        && !address
            .bytes()
            .any(|b| matches!(b, b',' | b';' | b'?' | b'&' | b'%' | b'<' | b'>' | b'"'))
}

fn mailto_ok(href: &str) -> bool {
    let Some(rest) = href.strip_prefix("mailto:") else {
        return false;
    };
    let (address, query) = match rest.split_once('?') {
        Some((address, query)) => (address, Some(query)),
        None => (rest, None),
    };
    address_ok(address)
        && query.is_none_or(|q| {
            q.split('&').all(|field| {
                field
                    .split_once('=')
                    .map_or(field, |(name, _)| name)
                    .eq_ignore_ascii_case("subject")
            })
        })
}

fn href_refusal(href: &str, link: &Link) -> Option<&'static str> {
    if href
        .strip_prefix("https://")
        .is_some_and(|rest| !rest.is_empty())
    {
        if link.host.is_some() {
            None
        } else {
            Some("footer:no_host")
        }
    } else if href.starts_with("mailto:") {
        if mailto_ok(href) {
            None
        } else {
            Some("footer:mailto_fields")
        }
    } else {
        Some("footer:not_https")
    }
}

/// The URL token table, parsed and checked once.
#[derive(Debug)]
struct Tokens {
    tokens: Vec<String>,
    matcher: AhoCorasick,
    hash: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TokensFile {
    format: String,
    url: UrlTable,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UrlTable {
    tokens: Vec<String>,
}

impl Tokens {
    fn embedded() -> Result<&'static Self, ExtractError> {
        static CELL: OnceLock<Result<Tokens, ExtractError>> = OnceLock::new();
        CELL.get_or_init(|| Self::parse(TOKENS_TOML))
            .as_ref()
            .map_err(Clone::clone)
    }

    fn parse(text: &str) -> Result<Self, ExtractError> {
        let file: TokensFile =
            toml::from_str(text).map_err(|_| ExtractError::Data("tokens_syntax"))?;
        if file.format != TOKENS_FORMAT {
            return Err(ExtractError::Data("tokens_format"));
        }
        let tokens = file.url.tokens;
        if tokens.is_empty() || tokens.len() > MAX_TOKENS {
            return Err(ExtractError::Data("tokens_count"));
        }
        for (i, token) in tokens.iter().enumerate() {
            let shape = (2..=MAX_TOKEN_BYTES).contains(&token.len())
                && token.bytes().all(|b| {
                    b.is_ascii_lowercase()
                        || b.is_ascii_digit()
                        || matches!(b, b'-' | b'_' | b'.' | b'%')
                });
            if !shape {
                return Err(ExtractError::Data("token_shape"));
            }
            if tokens.iter().take(i).any(|t| t == token) {
                return Err(ExtractError::Data("token_duplicate"));
            }
        }
        let matcher = AhoCorasickBuilder::new()
            .ascii_case_insensitive(true)
            .match_kind(MatchKind::LeftmostLongest)
            .build(&tokens)
            .map_err(|_| ExtractError::Data("tokens_matcher"))?;
        let hash = blake3::hash(text.as_bytes()).to_hex();
        let hash = hash.as_str().get(..12).unwrap_or_default().to_string();
        Ok(Self {
            tokens,
            matcher,
            hash,
        })
    }

    fn find(&self, href: &str) -> Option<&str> {
        let found = self.matcher.find(href)?;
        self.tokens
            .get(found.pattern().as_usize())
            .map(String::as_str)
    }
}
