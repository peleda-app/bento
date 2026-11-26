//! The `code` extractor: one-time codes (verification, sign-in, confirmation) from the subject
//! and the main body text, never from quoted, forwarded or footer text.
//!
//! Candidates are runs of 4 to 8 digits, uppercase alphanumeric runs of 6 to 10 with at least
//! two digits, and digit groups like `123 456` or `123-456`. A candidate scores from a base
//! plus a code keyword nearby, a keyword in the subject, emphasis, standing alone on its line
//! and appearing early; hard negatives (promo keywords, money, phone numbers, references such
//! as order numbers, decimals and dates, URLs, years next to month names) drop it. WICG
//! origin-bound lines (`@example.com #123456`) are certain. All matching is linear-time over
//! the view's capped text.

use std::collections::{BTreeMap, BTreeSet};

use bento_insight::{
    Confidence, Explanation, Extractor, Insight, InsightKind, MessageView, Provenance, table_digest,
};
use bento_insight_view::text::{Folded, PhraseSet};

mod data;

/// The extractor's id.
pub const ID: &str = "code";
const ALGORITHM: &str = "1";

const W_BASE: i32 = 300;
const W_KEYWORD: i32 = 300;
const KEYWORD_BEFORE: usize = 80;
const KEYWORD_AFTER: usize = 40;
const W_SUBJECT: i32 = 150;
const W_EMPHASIS: i32 = 150;
const W_ALONE: i32 = 100;
const W_EARLY: i32 = 50;
const EARLY_CHARS: usize = 1_024;
const W_ALPHANUMERIC: i32 = -100;
const W_EXTRA: i32 = 25;
const EXTRA_CAP: i32 = 75;
const W_YEAR: i32 = -150;
const LIKELY: i32 = 600;
const POSSIBLE: i32 = 450;
const MARGIN: i32 = 150;
const GATE_CHARS: usize = 4_096;
const PROMO_WINDOW: usize = 40;
const REFERENCE_WINDOW: usize = 24;
const MONTH_WINDOW: usize = 16;
const PHONE_REACH: usize = 20;
const PHONE_DIGITS: usize = 9;
const MAX_CANDIDATES: usize = 64;
const MAX_ITEMS: usize = 3;
const WEIGHTS: &str =
    "300,300,80,40,150,150,100,50,1024,-100,25,75,-150,600,450,150,4096,40,24,16,20,9,64,3";

/// The one-time code extractor.
#[derive(Debug, Clone)]
pub struct CodeExtractor {
    keywords: PhraseSet,
    promo: PhraseSet,
    reference: PhraseSet,
    months: PhraseSet,
    money: PhraseSet,
    never: BTreeSet<String>,
    version: String,
}

impl Default for CodeExtractor {
    fn default() -> Self {
        Self::new()
    }
}

impl CodeExtractor {
    /// The extractor with its embedded tables.
    pub fn new() -> Self {
        let version = format!(
            "{ALGORITHM}+{}",
            table_digest(&[
                data::KEYWORDS,
                data::PROMO,
                data::REFERENCE,
                data::MONTHS,
                data::MONEY,
                data::NEVER,
                &[WEIGHTS],
            ])
        );
        Self {
            keywords: PhraseSet::new(&[data::KEYWORDS]),
            promo: PhraseSet::new(&[data::PROMO]),
            reference: PhraseSet::new(&[data::REFERENCE]),
            months: PhraseSet::new(&[data::MONTHS]),
            money: PhraseSet::new(&[data::MONEY]),
            never: data::NEVER.iter().map(|s| (*s).to_owned()).collect(),
            version,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reject {
    Length,
    Never,
    InUrl,
    Money,
    Decimal,
    Phone,
    Promo,
    Reference,
    YearNearMonth,
    YearInProse,
    Attached,
}

impl Reject {
    fn name(self) -> &'static str {
        match self {
            Self::Length => "reject_shape",
            Self::Never => "reject_never_word",
            Self::InUrl => "reject_in_url",
            Self::Money => "reject_money",
            Self::Decimal => "reject_decimal_or_date",
            Self::Phone => "reject_phone",
            Self::Promo => "reject_promo",
            Self::Reference => "reject_reference",
            Self::YearNearMonth => "reject_year_near_month",
            Self::YearInProse => "reject_year_in_prose",
            Self::Attached => "reject_attached_to_word",
        }
    }
}

struct Source {
    folded: Folded,
    emphasis: bool,
    subject: bool,
    offset: usize,
    prev_keyword_tail: bool,
}

#[derive(Default)]
struct Group {
    best: i32,
    first: usize,
    count: i32,
}

struct Run<'e> {
    ex: &'e CodeExtractor,
    log: Option<Vec<Explanation>>,
}

impl Run<'_> {
    fn note(&mut self, e: impl FnOnce() -> Explanation) {
        if let Some(log) = &mut self.log {
            log.push(e());
        }
    }

    fn extract(&mut self, view: &MessageView<'_>) -> Vec<Insight> {
        let ex = self.ex;
        let subject = Folded::new(view.subject());
        let subject_keyword = ex.keywords.any(&subject.lower, 0, subject.len());
        let mut sources = vec![Source {
            folded: subject,
            emphasis: false,
            subject: true,
            offset: 0,
            prev_keyword_tail: false,
        }];
        let mut offset = 0usize;
        let mut gate = subject_keyword;
        let mut prev_tail = false;
        let mut origin_bound = Vec::new();
        for segment in view.segments().iter().filter(|s| s.is_main()) {
            let folded = Folded::new(&segment.text);
            if !gate && offset < GATE_CHARS {
                let end = folded.len().min(GATE_CHARS - offset);
                gate = ex.keywords.any(&folded.lower, 0, end);
            }
            for line in segment.text.lines() {
                if let Some(item) = origin_bound_line(line)
                    && origin_bound.len() < MAX_ITEMS
                    && !origin_bound.contains(&item)
                {
                    origin_bound.push(item);
                }
            }
            let tail_start = folded.len().saturating_sub(KEYWORD_BEFORE);
            let tail = ex.keywords.any(&folded.lower, tail_start, folded.len());
            let len = folded.len();
            sources.push(Source {
                folded,
                emphasis: segment.emphasis,
                subject: false,
                offset,
                prev_keyword_tail: prev_tail,
            });
            prev_tail = tail;
            offset += len + 1;
        }
        if !origin_bound.is_empty() {
            self.note(|| Explanation::rule(ID, "origin_bound").counted(origin_bound.len()));
            return origin_bound
                .into_iter()
                .map(|(origin, value)| Insight {
                    kind: InsightKind::Code {
                        value,
                        origin_bound: Some(origin),
                    },
                    provenance: Provenance::Text,
                    confidence: Confidence::Certain,
                    score: 1000,
                    forwarded: false,
                })
                .collect();
        }
        if !gate {
            self.note(|| Explanation::rule(ID, "no_keyword"));
            return Vec::new();
        }
        let mut groups: BTreeMap<String, Group> = BTreeMap::new();
        let mut seen = 0usize;
        'sources: for source in &sources {
            let f = &source.folded;
            let n = f.len();
            let mut i = 0;
            while i < n {
                if !f.chars[i].is_ascii_alphanumeric() {
                    i += 1;
                    continue;
                }
                let mut end = i;
                while end < n && f.chars[end].is_ascii_alphanumeric() {
                    end += 1;
                }
                let (value, stop) = grouped(&f.chars, i, end);
                let next = stop.max(end);
                if value.chars().any(|c| c.is_ascii_digit()) {
                    seen += 1;
                    if seen > MAX_CANDIDATES {
                        self.note(|| {
                            Explanation::rule(ID, "candidate_cap").counted(MAX_CANDIDATES)
                        });
                        break 'sources;
                    }
                    match self.score(source, i, stop, &value, subject_keyword) {
                        Ok(score) => {
                            self.note(|| {
                                Explanation::rule(ID, "candidate")
                                    .at(source.offset + i)
                                    .scored(score)
                                    .shaped(&value)
                            });
                            let pos = source.offset + i;
                            let g = groups.entry(value.clone()).or_insert_with(|| Group {
                                best: i32::MIN,
                                first: pos,
                                ..Group::default()
                            });
                            g.count += 1;
                            g.best = g.best.max(score);
                        }
                        Err(reason) => {
                            self.note(|| {
                                Explanation::rule(ID, reason.name())
                                    .at(source.offset + i)
                                    .shaped(&value)
                            });
                        }
                    }
                }
                i = next;
            }
        }
        let mut ranked: Vec<(String, i32, usize)> = groups
            .into_iter()
            .map(|(value, g)| {
                let extra = (W_EXTRA * (g.count - 1)).min(EXTRA_CAP);
                (value, g.best + extra, g.first)
            })
            .filter(|(_, score, _)| *score >= POSSIBLE)
            .collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)));
        ranked.truncate(MAX_ITEMS);
        let top_clear = match (ranked.first(), ranked.get(1)) {
            (Some(a), Some(b)) => a.1 - b.1 >= MARGIN,
            (Some(_), None) => true,
            _ => false,
        };
        ranked
            .into_iter()
            .enumerate()
            .map(|(i, (value, score, _))| {
                let confidence = if i == 0 && top_clear && score >= LIKELY {
                    Confidence::Likely
                } else {
                    Confidence::Possible
                };
                Insight {
                    kind: InsightKind::Code {
                        value,
                        origin_bound: None,
                    },
                    provenance: Provenance::Text,
                    confidence,
                    score: u16::try_from(score.clamp(0, 999)).unwrap_or(0),
                    forwarded: false,
                }
            })
            .collect()
    }

    fn score(
        &self,
        source: &Source,
        start: usize,
        end: usize,
        value: &str,
        subject_keyword: bool,
    ) -> Result<i32, Reject> {
        let ex = self.ex;
        let f = &source.folded;
        let chars = &f.chars;
        let lower = &f.lower;
        let n = chars.len();
        let digits = value.chars().filter(char::is_ascii_digit).count();
        let letters = value.chars().filter(char::is_ascii_alphabetic).count();
        let alphanumeric = letters > 0;
        let len = value.chars().count();
        let shape_ok = if alphanumeric {
            (6..=10).contains(&len)
                && digits >= 2
                && value
                    .chars()
                    .all(|c| c.is_ascii_digit() || c.is_ascii_uppercase())
        } else {
            (4..=8).contains(&len)
        };
        if !shape_ok {
            return Err(Reject::Length);
        }
        if ex.never.contains(&value.to_ascii_lowercase()) {
            return Err(Reject::Never);
        }
        if start > 0 && chars[start - 1].is_alphanumeric()
            || end < n && chars[end].is_alphanumeric()
        {
            return Err(Reject::Attached);
        }
        let word_start = (0..start)
            .rev()
            .find(|&k| chars[k].is_whitespace())
            .map_or(0, |k| k + 1);
        let word_end = (end..n).find(|&k| chars[k].is_whitespace()).unwrap_or(n);
        let word: String = lower[word_start..word_end].iter().collect();
        if word.contains("://")
            || word.starts_with("www.")
            || word.contains(['/', '@', '=', '?', '&'])
        {
            return Err(Reject::InUrl);
        }
        let near = |from: usize, to: usize| ex.money.any(lower, from, to);
        if near(start.saturating_sub(6), start) || near(end, (end + 6).min(n)) {
            return Err(Reject::Money);
        }
        let sep = |c: char| matches!(c, '.' | ',' | ':' | '/');
        if (end + 1 < n && sep(chars[end]) && chars[end + 1].is_ascii_digit())
            || (start >= 2 && sep(chars[start - 1]) && chars[start - 2].is_ascii_digit())
        {
            return Err(Reject::Decimal);
        }
        if !alphanumeric {
            let phoneish =
                |c: char| c.is_ascii_digit() || matches!(c, ' ' | '-' | '(' | ')' | '+' | '.');
            let mut left = start;
            while left > 0 && start - left < PHONE_REACH && phoneish(chars[left - 1]) {
                left -= 1;
            }
            let mut right = end;
            while right < n && right - end < PHONE_REACH && phoneish(chars[right]) {
                right += 1;
            }
            let run = &chars[left..right];
            let run_digits = run.iter().filter(|c| c.is_ascii_digit()).count();
            if run.contains(&'+') || run_digits >= PHONE_DIGITS {
                return Err(Reject::Phone);
            }
        }
        if ex
            .promo
            .any(lower, start.saturating_sub(PROMO_WINDOW), start)
        {
            return Err(Reject::Promo);
        }
        if let Some((pos, len)) =
            ex.reference
                .rfind(lower, start.saturating_sub(REFERENCE_WINDOW), start)
            && !ex.keywords.any(lower, pos + len, start)
            && !ex.keywords.any(lower, pos, pos + len)
        {
            return Err(Reject::Reference);
        }
        let year_like =
            !alphanumeric && len == 4 && (value.starts_with("19") || value.starts_with("20"));
        if year_like
            && ex.months.any(
                lower,
                start.saturating_sub(MONTH_WINDOW),
                (end + MONTH_WINDOW).min(n),
            )
        {
            return Err(Reject::YearNearMonth);
        }
        let mut score = W_BASE;
        let keyword = ex
            .keywords
            .any(lower, start.saturating_sub(KEYWORD_BEFORE), start)
            || ex.keywords.any(lower, end, (end + KEYWORD_AFTER).min(n))
            || (start < KEYWORD_BEFORE && source.prev_keyword_tail);
        if keyword {
            score += W_KEYWORD;
        }
        if subject_keyword && !source.subject {
            score += W_SUBJECT;
        }
        if source.emphasis {
            score += W_EMPHASIS;
        }
        let line_start = (0..start)
            .rev()
            .find(|&k| chars[k] == '\n')
            .map_or(0, |k| k + 1);
        let line_end = (end..n).find(|&k| chars[k] == '\n').unwrap_or(n);
        let trim = |c: &char| {
            c.is_whitespace() || matches!(c, '.' | ':' | '!' | '*' | '"' | '\'' | '«' | '»')
        };
        let before_alone = chars[line_start..start].iter().all(trim);
        let after_alone = chars[end..line_end].iter().all(trim);
        let alone = before_alone && after_alone && !source.subject;
        if year_like && !alone && !source.emphasis {
            return Err(Reject::YearInProse);
        }
        if alone {
            score += W_ALONE;
        }
        if !source.subject && source.offset + start < EARLY_CHARS {
            score += W_EARLY;
        }
        if alphanumeric {
            score += W_ALPHANUMERIC;
        }
        if year_like {
            score += W_YEAR;
        }
        Ok(score)
    }
}

fn grouped(chars: &[char], start: usize, end: usize) -> (String, usize) {
    let first: String = chars[start..end].iter().collect();
    let all_digits = |s: &[char]| s.iter().all(char::is_ascii_digit);
    if !(3..=4).contains(&(end - start)) || !all_digits(&chars[start..end]) {
        return (first, end);
    }
    let mut value = first.clone();
    let mut stop = end;
    let mut groups = 1;
    while groups < 3 && stop + 1 < chars.len() && matches!(chars[stop], ' ' | '-') {
        let g_start = stop + 1;
        let mut g_end = g_start;
        while g_end < chars.len() && chars[g_end].is_ascii_digit() {
            g_end += 1;
        }
        let len = g_end - g_start;
        if !(3..=4).contains(&len) || (g_end < chars.len() && chars[g_end].is_alphanumeric()) {
            break;
        }
        value.extend(&chars[g_start..g_end]);
        stop = g_end;
        groups += 1;
    }
    if groups == 1 || value.len() > 8 {
        (first, end)
    } else {
        (value, stop)
    }
}

fn origin_bound_line(line: &str) -> Option<(String, String)> {
    let mut parts = line.split_whitespace();
    let origin = parts.next()?.strip_prefix('@')?;
    let code = parts.next()?.strip_prefix('#')?;
    if parts.next().is_some_and(|p| !p.starts_with('@')) {
        return None;
    }
    let origin_ok = !origin.is_empty()
        && origin.len() <= 64
        && origin.contains('.')
        && origin
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    let code_ok = (4..=12).contains(&code.len())
        && code.bytes().all(|b| b.is_ascii_alphanumeric())
        && code.bytes().any(|b| b.is_ascii_digit());
    (origin_ok && code_ok).then(|| (origin.to_ascii_lowercase(), code.to_owned()))
}

impl Extractor for CodeExtractor {
    fn id(&self) -> &'static str {
        ID
    }

    fn version(&self) -> String {
        self.version.clone()
    }

    fn extract(&self, view: &MessageView<'_>) -> Vec<Insight> {
        Run {
            ex: self,
            log: None,
        }
        .extract(view)
    }

    fn explain(&self, view: &MessageView<'_>) -> Vec<Explanation> {
        let mut run = Run {
            ex: self,
            log: Some(Vec::new()),
        };
        let items = run.extract(view);
        let mut log = run.log.unwrap_or_default();
        log.push(Explanation::rule(ID, "items").counted(items.len()));
        log
    }
}

#[cfg(test)]
mod tests;
