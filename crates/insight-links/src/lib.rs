//! The `links` extractor: links the reader can act on (verify, confirm, activate, reset, sign
//! in, magic link, view order, track, check in, save to wallet), read from the links
//! `rinse-mail` listed with their text, `aria-label`, button-likeness and placement. It
//! never fetches, prefetches or unwraps a link.

use std::collections::BTreeMap;

use bento_insight::{
    Confidence, Explanation, Extractor, Insight, InsightKind, LinkAction, MessageView, Provenance,
    limits::MAX_URL_BYTES, table_digest, truncate_display, web_destination,
};
use bento_insight_view::ViewLink;
use bento_insight_view::text::{Folded, PhraseSet};

mod data;

/// The extractor's id.
pub const ID: &str = "links";
const ALGORITHM: &str = "2";

const W_LABEL: i32 = 400;
const W_ARIA: i32 = 300;
const W_BUTTON: i32 = 150;
const W_PATH: i32 = 150;
const W_FIRST: i32 = 50;
const W_WALLET: i32 = 600;
const LIKELY: i32 = 600;
const POSSIBLE: i32 = 400;
const MAX_LABEL_CHARS: usize = 80;
const WEIGHTS: &str = "400,300,150,150,50,600,600,400,80";

/// The action link extractor.
#[derive(Debug, Clone)]
pub struct LinksExtractor {
    labels: Vec<(LinkAction, PhraseSet)>,
    version: String,
}

impl Default for LinksExtractor {
    fn default() -> Self {
        Self::new()
    }
}

impl LinksExtractor {
    /// The extractor with its embedded tables.
    pub fn new() -> Self {
        let mut parts: Vec<&[&str]> = data::LABELS.iter().map(|(_, l)| *l).collect();
        parts.extend(data::PATHS.iter().map(|(_, p)| *p));
        parts.extend([data::WALLET_PREFIXES, data::SOCIAL, data::SKIP, &[WEIGHTS]]);
        Self {
            labels: data::LABELS
                .iter()
                .map(|(a, l)| (*a, PhraseSet::new(&[l])))
                .collect(),
            version: format!("{ALGORITHM}+{}", table_digest(&parts)),
        }
    }

    fn label_action(&self, text: &str) -> Option<LinkAction> {
        let folded = Folded::new(text);
        if folded.len() > MAX_LABEL_CHARS {
            return None;
        }
        let mut best: Option<(usize, usize, LinkAction)> = None;
        for (action, set) in &self.labels {
            if let Some((pos, len)) = set.find(&folded.lower, 0, folded.len()) {
                let better = match best {
                    None => true,
                    Some((bp, bl, _)) => pos < bp || (pos == bp && len > bl),
                };
                if better {
                    best = Some((pos, len, *action));
                }
            }
        }
        best.map(|(_, _, a)| a)
    }

    fn judge(&self, link: &ViewLink<'_>, first: bool) -> Result<(LinkAction, i32), &'static str> {
        let Some(href) = &link.info.href else {
            return Err("removed");
        };
        let scheme = href.scheme();
        if scheme != "https" && scheme != "http" {
            return Err("scheme");
        }
        if href.as_str().len() > MAX_URL_BYTES {
            return Err("too_long");
        }
        let Some((_, w)) = web_destination(href, Some(&link.info.text), link.info.warnings) else {
            return Err("removed");
        };
        if w.userinfo || w.ip_host {
            return Err("dangerous_destination");
        }
        if link.placement.in_footer || link.placement.below_forward {
            return Err("footer_or_forwarded");
        }
        let lower = href.as_str().to_ascii_lowercase();
        let host = host_of(&lower);
        if data::SOCIAL
            .iter()
            .any(|d| host == *d || host.ends_with(&format!(".{d}")))
        {
            return Err("social");
        }
        if data::SKIP.iter().any(|t| lower.contains(t)) {
            return Err("unsubscribe_or_preferences");
        }
        if data::WALLET_PREFIXES.iter().any(|p| lower.starts_with(p)) {
            return Ok((LinkAction::WalletSave, W_WALLET + W_BUTTON));
        }
        let path_action = path_action(&lower);
        let text_action = self.label_action(&link.info.text);
        let aria_action = link
            .placement
            .aria_label
            .as_deref()
            .and_then(|a| self.label_action(a));
        let (action, mut score) = match (text_action, aria_action, path_action) {
            (Some(a), _, _) => (a, W_LABEL),
            (None, Some(a), _) => (a, W_ARIA),
            (None, None, Some(_)) => return Err("path_only"),
            (None, None, None) => return Err("no_label"),
        };
        if path_action == Some(action) {
            score += W_PATH;
        }
        if link.placement.button_like {
            score += W_BUTTON;
        }
        if first {
            score += W_FIRST;
        }
        if score < POSSIBLE {
            return Err("low_score");
        }
        Ok((action, score))
    }
}

fn host_of(lower_url: &str) -> &str {
    lower_url
        .split_once("://")
        .map(|(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or_default())
        .map(|h| h.rsplit('@').next().unwrap_or(h))
        .map(|h| h.split(':').next().unwrap_or(h))
        .unwrap_or_default()
}

fn path_action(lower_url: &str) -> Option<LinkAction> {
    let path_start = lower_url
        .split_once("://")
        .map(|(scheme, rest)| scheme.len() + 3 + rest.find('/').unwrap_or(rest.len()))?;
    let path = &lower_url[path_start..];
    let path = path.split(['?', '#']).next().unwrap_or_default();
    for (action, tokens) in data::PATHS {
        for token in *tokens {
            let mut from = 0;
            while let Some(found) = path[from..].find(token) {
                let end = from + found + token.len();
                if path[end..]
                    .chars()
                    .next()
                    .is_none_or(|c| !c.is_ascii_alphanumeric())
                {
                    return Some(*action);
                }
                from = end;
            }
        }
    }
    None
}

impl Extractor for LinksExtractor {
    fn id(&self) -> &'static str {
        ID
    }

    fn version(&self) -> String {
        self.version.clone()
    }

    fn extract(&self, view: &MessageView<'_>) -> Vec<Insight> {
        let mut best: BTreeMap<LinkAction, (i32, usize, Insight)> = BTreeMap::new();
        let mut first = true;
        for (order, link) in view.links().iter().enumerate() {
            let Ok((action, score)) = self.judge(link, first) else {
                continue;
            };
            first = false;
            let Some(url) = link.info.href.clone() else {
                continue;
            };
            let Some((host, warnings)) =
                web_destination(&url, Some(&link.info.text), link.info.warnings)
            else {
                continue;
            };
            let confidence = if score >= LIKELY {
                Confidence::Likely
            } else {
                Confidence::Possible
            };
            let item = Insight {
                kind: InsightKind::Action {
                    action,
                    url,
                    link: Some(link.index),
                    host,
                    label: truncate_display(&link.info.text),
                    warnings,
                },
                provenance: Provenance::Link,
                confidence,
                score: u16::try_from(score.clamp(0, 999)).unwrap_or(0),
                forwarded: false,
            };
            let replace = best.get(&action).is_none_or(|(s, _, _)| score > *s);
            if replace {
                best.insert(action, (score, order, item));
            }
        }
        let mut items: Vec<(i32, usize, Insight)> = best.into_values().collect();
        items.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        items
            .into_iter()
            .take(bento_insight::limits::MAX_ITEMS_PER_EXTRACTOR)
            .map(|(_, _, i)| i)
            .collect()
    }

    fn explain(&self, view: &MessageView<'_>) -> Vec<Explanation> {
        let mut out = Vec::new();
        let mut first = true;
        for link in view.links() {
            match self.judge(link, first) {
                Ok((_, score)) => {
                    first = false;
                    out.push(
                        Explanation::rule(ID, "action")
                            .at(link.index as usize)
                            .scored(score),
                    );
                }
                Err(rule) => out.push(Explanation::rule(ID, rule).at(link.index as usize)),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests;
