//! The `parcel` extractor: tracking numbers in the body text, accepted only when the carrier's
//! check digit verifies and a tracking keyword, a carrier name or a carrier host gives context.
//! Tracking URLs are built from fixed carrier templates, never taken from the message.

use std::collections::BTreeSet;

use bento_insight::{
    Carrier, Confidence, Explanation, Extractor, Insight, InsightKind, MessageView, Provenance,
    limits::MAX_ITEMS_PER_EXTRACTOR, table_digest,
};
use bento_insight_view::registrable_domain;
use bento_insight_view::text::{Folded, PhraseSet};
use rinse_doc_model::SafeUrl;

pub mod check;
mod data;

/// The extractor's id.
pub const ID: &str = "parcel";
const ALGORITHM: &str = "1";
const KEYWORD_WINDOW: usize = 64;
const NEGATIVE_WINDOW: usize = 24;
const MAX_GROUPS: usize = 8;
const MAX_GROUP_CHARS: usize = 8;
const MAX_NUMBER_CHARS: usize = 22;
const S_KEYWORD: u16 = 850;
const S_HOST: u16 = 900;
const S_BOTH: u16 = 950;
const MAX_CANDIDATES: usize = 256;
const WEIGHTS: &str = "64,24,8,8,22,850,900,950,256";

/// The tracking number extractor.
#[derive(Debug, Clone)]
pub struct ParcelExtractor {
    keywords: PhraseSet,
    negative: PhraseSet,
    version: String,
}

impl Default for ParcelExtractor {
    fn default() -> Self {
        Self::new()
    }
}

type Check = fn(&[u8]) -> Option<bool>;

/// The carrier whose number format and check digit `number` (compact uppercase) matches, in a
/// fixed order: S10, UPS, USPS, FedEx, Russian Post, DHL Express.
pub fn carrier_of(number: &str) -> Option<Carrier> {
    let n = number.as_bytes();
    let checks: [(Carrier, Check); 6] = [
        (Carrier::UpuS10, check::s10),
        (Carrier::Ups, check::ups),
        (Carrier::Usps, check::usps),
        (Carrier::Fedex, check::fedex),
        (Carrier::RussianPost, check::russian_post),
        (Carrier::DhlExpress, check::dhl_express),
    ];
    checks
        .into_iter()
        .find(|(_, f)| f(n) == Some(true))
        .map(|(c, _)| c)
}

fn key(carrier: Carrier) -> &'static str {
    match carrier {
        Carrier::UpuS10 => "s10",
        Carrier::Ups => "ups",
        Carrier::Usps => "usps",
        Carrier::Fedex => "fedex",
        Carrier::DhlExpress => "dhl_express",
        Carrier::RussianPost => "russian_post",
    }
}

/// The carrier's tracking page for `number`, from the fixed templates.
pub fn track_url(carrier: Carrier, number: &str) -> Option<SafeUrl> {
    let base = match carrier {
        Carrier::UpuS10 => {
            let country = number.get(11..13)?;
            data::S10_URLS.iter().find(|(c, _)| *c == country)?.1
        }
        other => data::URLS.iter().find(|(k, _)| *k == key(other))?.1,
    };
    SafeUrl::new(&format!("{base}{number}"), 2_048)
}

impl ParcelExtractor {
    /// The extractor with its embedded tables.
    pub fn new() -> Self {
        let hosts: Vec<&str> = data::HOSTS
            .iter()
            .flat_map(|(_, h)| h.iter().copied())
            .collect();
        let urls: Vec<&str> = data::URLS
            .iter()
            .chain(data::S10_URLS)
            .map(|(_, u)| *u)
            .collect();
        Self {
            keywords: PhraseSet::new(&[data::KEYWORDS]),
            negative: PhraseSet::new(&[data::NEGATIVE]),
            version: format!(
                "{ALGORITHM}+{}",
                table_digest(&[data::KEYWORDS, data::NEGATIVE, &hosts, &urls, &[WEIGHTS]])
            ),
        }
    }

    fn host_context(view: &MessageView<'_>, carrier: Carrier) -> bool {
        let Some(hosts) = data::HOSTS
            .iter()
            .find(|(k, _)| *k == key(carrier))
            .map(|(_, h)| *h)
        else {
            return false;
        };
        let sender = view.sender().and_then(|s| s.registrable.clone());
        let link_hosts = view
            .links()
            .iter()
            .filter_map(|l| l.info.href.as_ref())
            .filter_map(|href| rinse_mail::link_destination(href.as_str())?.host)
            .filter_map(|h| registrable_domain(&h));
        sender
            .into_iter()
            .chain(link_hosts)
            .any(|h| hosts.contains(&h.as_str()))
    }

    fn scan(&self, view: &MessageView<'_>, mut log: Option<&mut Vec<Explanation>>) -> Vec<Insight> {
        let mut out = Vec::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut candidates = 0usize;
        for segment in view.segments().iter().filter(|s| !s.quoted && !s.footer) {
            let f = Folded::new(&segment.text);
            let n = f.len();
            let mut i = 0;
            while i < n {
                if !f.chars[i].is_ascii_alphanumeric()
                    || (i > 0 && f.chars[i - 1].is_alphanumeric())
                {
                    i += 1;
                    continue;
                }
                candidates += 1;
                if candidates > MAX_CANDIDATES {
                    if let Some(log) = log.as_deref_mut() {
                        log.push(Explanation::rule(ID, "candidate_cap").counted(MAX_CANDIDATES));
                    }
                    return out;
                }
                let mut compact = String::new();
                let mut end = i;
                let mut best: Option<(String, usize, Carrier)> = None;
                for _ in 0..MAX_GROUPS {
                    let start = end;
                    while end < n && f.chars[end].is_ascii_alphanumeric() {
                        end += 1;
                    }
                    if end - start > MAX_NUMBER_CHARS
                        || compact.len() + (end - start) > MAX_NUMBER_CHARS
                    {
                        break;
                    }
                    compact.extend(f.chars[start..end].iter().map(|c| c.to_ascii_uppercase()));
                    if let Some(carrier) = carrier_of(&compact) {
                        best = Some((compact.clone(), end, carrier));
                    }
                    if end - start > MAX_GROUP_CHARS && compact.len() > end - start {
                        break;
                    }
                    if end + 1 < n
                        && f.chars[end] == ' '
                        && f.chars[end + 1].is_ascii_alphanumeric()
                    {
                        end += 1;
                    } else {
                        break;
                    }
                }
                let next = f.chars[i..]
                    .iter()
                    .position(|c| !c.is_ascii_alphanumeric())
                    .map_or(n, |p| i + p);
                let Some((number, stop, carrier)) = best else {
                    i = next.max(i + 1);
                    continue;
                };
                if stop < n && f.chars[stop].is_alphanumeric() {
                    i = next.max(i + 1);
                    continue;
                }
                if i > 0 && f.chars[i - 1] == '+' {
                    i = stop;
                    continue;
                }
                let keyword = self
                    .keywords
                    .rfind(&f.lower, i.saturating_sub(KEYWORD_WINDOW), i);
                let negative = self
                    .negative
                    .rfind(&f.lower, i.saturating_sub(NEGATIVE_WINDOW), i);
                let negative_wins = match (negative, keyword) {
                    (Some((np, _)), Some((kp, _))) => np > kp,
                    (Some(_), None) => true,
                    _ => false,
                };
                let host = Self::host_context(view, carrier);
                let rule = if negative_wins {
                    Err("negative_context")
                } else {
                    match (keyword.is_some(), host) {
                        (true, true) => Ok(S_BOTH),
                        (false, true) => Ok(S_HOST),
                        (true, false) => Ok(S_KEYWORD),
                        (false, false) => Err("no_context"),
                    }
                };
                if let Some(log) = log.as_deref_mut() {
                    let e = Explanation::rule(ID, rule.err().unwrap_or("tracking_number"))
                        .at(i)
                        .shaped(&number);
                    log.push(e);
                }
                if let Ok(score) = rule
                    && seen.insert(number.clone())
                    && out.len() < MAX_ITEMS_PER_EXTRACTOR
                {
                    out.push(build(number.clone(), carrier, score, segment.forwarded));
                }
                i = stop;
            }
        }
        out
    }
}

fn build(number: String, carrier: Carrier, score: u16, forwarded: bool) -> Insight {
    Insight {
        kind: InsightKind::Parcel {
            carrier: Some(carrier),
            carrier_name: None,
            track_url: track_url(carrier, &number),
            number,
            check_digit: true,
            order_number: None,
        },
        provenance: Provenance::Text,
        confidence: Confidence::Likely,
        score,
        forwarded,
    }
}

impl Extractor for ParcelExtractor {
    fn id(&self) -> &'static str {
        ID
    }

    fn version(&self) -> String {
        self.version.clone()
    }

    fn extract(&self, view: &MessageView<'_>) -> Vec<Insight> {
        self.scan(view, None)
    }

    fn explain(&self, view: &MessageView<'_>) -> Vec<Explanation> {
        let mut log = Vec::new();
        self.scan(view, Some(&mut log));
        log
    }
}

#[cfg(test)]
mod tests;
