use std::collections::{BTreeMap, BTreeSet};

use aho_corasick::{AhoCorasickBuilder, MatchKind};
use bento_extract::{
    Confidence, Entity, EntityValue, Explanation, Location, Prepared, Provenance, verify_entities,
};
use bento_input::{BlockRole, Link, MAX_LINKS, MessageInput};
use bento_lexicon::{Concept, Lexicon};
use bento_text::{fold_chars, is_word_char, skeleton};

use crate::ID;
use crate::data::{Data, Keyword};

/// Most entities one run returns.
pub(crate) const MAX_ENTITIES: usize = 4;
/// Most shape-matching candidates examined per message.
pub(crate) const MAX_CANDIDATES: usize = 64;
const MAX_STEPS: usize = 2_048;
const MAX_URL_CHARS: usize = 8 * 1024;

/// Concepts that make a number just after them something other than a parcel.
const NEGATIVE: [Concept; 4] = [
    Concept::ParcelNegative,
    Concept::Phone,
    Concept::OrderRef,
    Concept::InvoiceRef,
];
/// Concepts a link label must hold to vouch for the number in its target.
const LABEL: [Concept; 2] = [Concept::LinkTrack, Concept::Tracking];

/// The steps of one run, recorded only when explaining. Never holds message content.
pub(crate) struct Log {
    on: bool,
    steps: Vec<Explanation>,
    truncated: bool,
}

impl Log {
    pub(crate) fn off() -> Self {
        Self {
            on: false,
            steps: Vec::new(),
            truncated: false,
        }
    }

    pub(crate) fn on() -> Self {
        Self {
            on: true,
            steps: Vec::new(),
            truncated: false,
        }
    }

    fn push(&mut self, step: impl FnOnce() -> Explanation) {
        if !self.on {
            return;
        }
        if self.steps.len() >= MAX_STEPS {
            self.truncated = true;
            return;
        }
        self.steps.push(step());
    }

    pub(crate) fn into_steps(mut self) -> Vec<Explanation> {
        if self.truncated {
            self.steps.push(Explanation::rule("log_truncated"));
        }
        self.steps
    }
}

fn step(rule: &str, at: Location, number: &str) -> Explanation {
    Explanation {
        at: Some(at),
        skeleton: Some(skeleton(number)),
        ..Explanation::rule(rule)
    }
}

fn at(chars: &[char], i: usize) -> char {
    chars.get(i).copied().unwrap_or('\0')
}

#[derive(Debug, Clone, Copy)]
struct Word {
    start: usize,
    end: usize,
    digit: bool,
}

/// Maximal runs of ASCII letters and digits in the NFKC text.
fn words(norm: &[char]) -> Vec<Word> {
    let mut out = Vec::new();
    let mut open: Option<Word> = None;
    for (i, c) in norm.iter().enumerate() {
        if c.is_ascii_alphanumeric() {
            let word = open.get_or_insert(Word {
                start: i,
                end: i,
                digit: false,
            });
            word.end = i + 1;
            word.digit |= c.is_ascii_digit();
        } else if let Some(word) = open.take() {
            out.push(word);
        }
    }
    out.extend(open);
    out
}

fn joined(norm: &[char], left: &Word, right: &Word) -> bool {
    left.end + 1 == right.start && at(norm, left.end) == ' '
}

/// The number stands alone: no leading `+`, no bracket before it, no digits across a joining
/// mark, no letter or digit of a spaced script next to it.
fn bounded(norm: &[char], start: usize, end: usize) -> bool {
    let before = start.checked_sub(1).map_or('\0', |i| at(norm, i));
    let before2 = start.checked_sub(2).map_or('\0', |i| at(norm, i));
    let after = at(norm, end);
    let after2 = at(norm, end + 1);
    let joins = |c: char| {
        matches!(
            c,
            '-' | '/' | '.' | ',' | '+' | '\u{2010}' | '\u{2012}' | '\u{2013}' | '\u{2212}'
        )
    };
    !(before == '+'
        || matches!(before, '(' | ')')
        || (joins(before) && before2.is_ascii_digit())
        || (joins(after) && after2.is_ascii_digit())
        || is_word_char(before)
        || is_word_char(after))
}

#[derive(Debug, Clone)]
struct Candidate {
    carrier: usize,
    number: String,
    start: usize,
    end: usize,
    location: Location,
}

fn candidates(data: &Data, p: &Prepared<'_>, log: &mut Log) -> Vec<Candidate> {
    let norm = p.body.norm.as_slice();
    let words = words(norm);
    let mut out = Vec::new();
    for (i, first) in words.iter().enumerate() {
        let mut number = String::new();
        let mut last = *first;
        for k in 0..data.context.max_group_words {
            let Some(word) = words.get(i + k) else {
                break;
            };
            if k > 0 && !joined(norm, &last, word) {
                break;
            }
            if number.len() + (word.end - word.start) > data.max_len {
                break;
            }
            last = *word;
            number.extend(
                norm.get(word.start..word.end)
                    .unwrap_or_default()
                    .iter()
                    .map(char::to_ascii_uppercase),
            );
            if !data.has_length(number.len()) {
                continue;
            }
            let matching: Vec<usize> = data
                .carriers
                .iter()
                .enumerate()
                .filter(|(_, carrier)| carrier.fits(&number))
                .map(|(index, _)| index)
                .collect();
            if matching.is_empty() {
                continue;
            }
            let (start, end) = (first.start, word.end);
            let Some(location) = p.body_location(start, end) else {
                continue;
            };
            let grouped = i
                .checked_sub(1)
                .and_then(|j| words.get(j))
                .is_some_and(|prev| prev.digit && joined(norm, prev, first))
                || words
                    .get(i + k + 1)
                    .is_some_and(|next| next.digit && joined(norm, word, next));
            if grouped || !bounded(norm, start, end) {
                log.push(|| step("boundary", location, &number));
                continue;
            }
            let plain = (start..end).all(|j| at(norm, j) == ' ' || p.body.is_plain(j, j + 1));
            if !plain {
                log.push(|| step("confusable", location, &number));
                continue;
            }
            for carrier in matching {
                if out.len() >= MAX_CANDIDATES {
                    log.push(|| Explanation {
                        score: i32::try_from(MAX_CANDIDATES).ok(),
                        ..Explanation::rule("candidates_capped")
                    });
                    return out;
                }
                out.push(Candidate {
                    carrier,
                    number: number.clone(),
                    start,
                    end,
                    location,
                });
            }
        }
    }
    out
}

/// A phrase near a number: its distance in folded characters and the phrase as the table
/// writes it.
#[derive(Debug, Clone, Copy)]
struct Near<'r> {
    distance: usize,
    phrase: &'r str,
}

/// The gap between `[s, e)` and the number `[start, end)`, and whether it lies before; `None`
/// when they overlap.
fn gap(s: usize, e: usize, start: usize, end: usize) -> Option<(usize, bool)> {
    if e <= start {
        Some((start - e, true))
    } else if s >= end {
        Some((s - end, false))
    } else {
        None
    }
}

/// Where forwarded content starts by a text marker, when the content pipeline flagged no block
/// as forwarded: the first lexicon forward marker line of the body.
fn text_forward(p: &Prepared<'_>) -> Option<usize> {
    if p.input.blocks.iter().any(|b| b.below_forward) {
        return None;
    }
    p.lexicon.forward_marker_line(&p.body.fold)
}

/// Position `at` is in a block below a forward marker, or at or after the text forward marker.
fn forwarded(p: &Prepared<'_>, forward: Option<usize>, at: usize) -> bool {
    p.block_of(at).is_some_and(|b| b.below_forward) || forward.is_some_and(|f| at >= f)
}

fn nearest_hit<'l>(
    p: &Prepared<'l>,
    forward: Option<usize>,
    concept: Concept,
    (start, end): (usize, usize),
    window: usize,
    before_only: bool,
) -> Option<Near<'l>> {
    let hits = p.body_hits.of(concept);
    let low = start.saturating_sub(window.saturating_add(p.lexicon.max_phrase_chars()));
    let skip = hits.partition_point(|h| (h.start as usize) < low);
    let mut best: Option<Near<'l>> = None;
    for hit in hits.get(skip..).unwrap_or_default() {
        let (s, e) = (hit.start as usize, hit.end as usize);
        if s > end.saturating_add(window) {
            break;
        }
        let Some((distance, before)) = gap(s, e, start, end) else {
            continue;
        };
        if (before_only && !before) || distance > window || forwarded(p, forward, s) {
            continue;
        }
        if best.is_none_or(|b| distance < b.distance) {
            best = Some(Near {
                distance,
                phrase: p.lexicon.phrase(hit.phrase),
            });
        }
    }
    best
}

/// `keyword` sits at `at` in `hay` as a whole word: an edge that is a letter or digit of a
/// spaced script must not touch another one; CJK edges need no boundary.
fn keyword_at(hay: &[char], at: usize, keyword: &[char]) -> bool {
    if keyword.is_empty() || hay.get(at..at.saturating_add(keyword.len())) != Some(keyword) {
        return false;
    }
    let open = |edge: Option<&char>, outside: Option<&char>| {
        edge.is_none_or(|e| !is_word_char(*e)) || outside.is_none_or(|c| !is_word_char(*c))
    };
    let before = at.checked_sub(1).and_then(|i| hay.get(i));
    open(keyword.first(), before) && open(keyword.last(), hay.get(at + keyword.len()))
}

fn contains_keyword(hay: &[char], keyword: &[char]) -> bool {
    (0..hay.len()).any(|at| keyword_at(hay, at, keyword))
}

fn nearest_own<'d>(
    p: &Prepared<'_>,
    forward: Option<usize>,
    keywords: &'d [Keyword],
    (start, end): (usize, usize),
    window: usize,
    before_only: bool,
) -> Option<Near<'d>> {
    let hay = p.body.fold.as_slice();
    let mut best: Option<Near<'d>> = None;
    for keyword in keywords {
        let len = keyword.folded.len();
        let from = start.saturating_sub(window.saturating_add(len));
        let to = end.saturating_add(window).min(hay.len());
        for at in from..to {
            if !keyword_at(hay, at, &keyword.folded) {
                continue;
            }
            let Some((distance, before)) = gap(at, at + len, start, end) else {
                continue;
            };
            if (before_only && !before) || distance > window || forwarded(p, forward, at) {
                continue;
            }
            if best.is_none_or(|b| distance < b.distance) {
                best = Some(Near {
                    distance,
                    phrase: &keyword.written,
                });
            }
        }
    }
    best
}

/// The nearer of a tracking phrase and a carrier word; the carrier word wins a tie.
fn closest<'r>(generic: Option<Near<'r>>, own: Option<Near<'r>>) -> Option<Near<'r>> {
    match (generic, own) {
        (Some(g), Some(o)) => Some(if o.distance <= g.distance { o } else { g }),
        (g, o) => g.or(o),
    }
}

fn under(domain: &str, parent: &str) -> bool {
    domain == parent
        || domain
            .strip_suffix(parent)
            .is_some_and(|rest| rest.ends_with('.'))
}

/// The `From` domain, when the DMARC-aligned domain covers it.
fn aligned_sender(input: &MessageInput) -> Option<&str> {
    let domain = input.sender.domain.as_deref()?;
    let aligned = input.auth.trust.aligned_domain()?;
    under(domain, aligned).then_some(domain)
}

/// Marks every character inside a URL or a markup attribute written in the text.
fn mark_urls(fold: &[char]) -> Vec<bool> {
    const OPENERS: [&str; 7] = [
        "https://", "http://", "www.", "mailto:", "href=", "src=", "style=",
    ];
    let openers: Vec<Vec<char>> = OPENERS.iter().map(|o| o.chars().collect()).collect();
    let mut marks = vec![false; fold.len()];
    let mut i = 0;
    while i < fold.len() {
        let c = at(fold, i);
        let previous = i.checked_sub(1).map_or('\0', |j| at(fold, j));
        if !matches!(c, 'h' | 'w' | 'm' | 's') || previous.is_alphanumeric() {
            i += 1;
            continue;
        }
        let Some(opener) = openers
            .iter()
            .find(|o| fold.get(i..i + o.len()) == Some(o.as_slice()))
        else {
            i += 1;
            continue;
        };
        let mut j = i + opener.len();
        let quote = at(fold, j);
        let quoted = opener.last() == Some(&'=') && matches!(quote, '"' | '\'');
        if quoted {
            j += 1;
        }
        let limit = j.saturating_add(MAX_URL_CHARS).min(fold.len());
        while j < limit {
            let c = at(fold, j);
            let stop = if quoted {
                c == quote
            } else {
                c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'')
            };
            if stop {
                break;
            }
            j += 1;
        }
        for mark in marks.get_mut(i..j).into_iter().flatten() {
            *mark = true;
        }
        i = j.max(i + 1);
    }
    marks
}

struct Pending<'r> {
    candidate: Candidate,
    generic: Option<Near<'r>>,
    own: Option<Near<'r>>,
    host: bool,
}

#[derive(Default)]
struct Label {
    generic: Option<String>,
    own: BTreeMap<usize, String>,
}

impl Label {
    fn of(data: &Data, lexicon: &Lexicon, link: &Link, carriers: &BTreeSet<usize>) -> Self {
        let mut label = Self::default();
        for text in std::iter::once(link.text.as_str()).chain(link.aria_label.as_deref()) {
            if text.is_empty() {
                continue;
            }
            let folded = fold_chars(text);
            if label.generic.is_none() {
                let hits = lexicon.scan(&folded);
                label.generic = LABEL
                    .iter()
                    .find_map(|&c| hits.first(c))
                    .map(|h| lexicon.phrase(h.phrase).to_string());
            }
            for &index in carriers {
                if label.own.contains_key(&index) {
                    continue;
                }
                let Some(carrier) = data.carriers.get(index) else {
                    continue;
                };
                if let Some(keyword) = carrier
                    .keywords
                    .iter()
                    .find(|k| contains_keyword(&folded, &k.folded))
                {
                    label.own.insert(index, keyword.written.clone());
                }
            }
        }
        label
    }
}

/// For each pending number: the first link outside the footer and forwarded content whose target
/// holds the number (ASCII case ignored) and whose text or `aria-label` holds a tracking phrase or
/// one of the carrier's words, with that phrase. A link in the block of the text forward marker
/// or after it is forwarded. One pass over each such target.
fn link_evidence(
    data: &Data,
    p: &Prepared<'_>,
    forward: Option<usize>,
    pending: &[Pending<'_>],
) -> Vec<Option<(u32, String)>> {
    let mut evidence: Vec<Option<(u32, String)>> = vec![None; pending.len()];
    if pending.is_empty() || p.input.links.is_empty() {
        return evidence;
    }
    let mut ids: BTreeMap<&str, usize> = BTreeMap::new();
    for item in pending {
        let next = ids.len();
        ids.entry(item.candidate.number.as_str()).or_insert(next);
    }
    let mut patterns = vec![""; ids.len()];
    for (number, &id) in &ids {
        if let Some(slot) = patterns.get_mut(id) {
            *slot = number;
        }
    }
    let Ok(matcher) = AhoCorasickBuilder::new()
        .ascii_case_insensitive(true)
        .match_kind(MatchKind::Standard)
        .build(&patterns)
    else {
        return evidence;
    };
    let carriers: BTreeSet<usize> = pending.iter().map(|x| x.candidate.carrier).collect();
    let marker_block = forward.and_then(|f| p.block_at(f));
    let mut found = vec![false; patterns.len()];
    for (index, link) in p.input.links.iter().enumerate().take(MAX_LINKS) {
        if evidence.iter().all(Option::is_some) {
            break;
        }
        let (Some(href), Ok(index)) = (link.href.as_deref(), u32::try_from(index)) else {
            continue;
        };
        let below_marker = link
            .block
            .zip(marker_block)
            .is_some_and(|(block, marker)| block >= marker);
        if link.below_forward || link.in_footer || below_marker {
            continue;
        }
        found.fill(false);
        for m in matcher.find_overlapping_iter(href) {
            if let Some(f) = found.get_mut(m.pattern().as_usize()) {
                *f = true;
            }
        }
        if !found.contains(&true) {
            continue;
        }
        let label = Label::of(data, p.lexicon, link, &carriers);
        for (slot, item) in evidence.iter_mut().zip(pending) {
            let in_href = ids
                .get(item.candidate.number.as_str())
                .and_then(|&id| found.get(id))
                .copied()
                .unwrap_or(false);
            if slot.is_some() || !in_href {
                continue;
            }
            let phrase = label
                .generic
                .clone()
                .or_else(|| label.own.get(&item.candidate.carrier).cloned());
            if let Some(phrase) = phrase {
                *slot = Some((index, phrase));
            }
        }
    }
    evidence
}

struct Found {
    candidate: Candidate,
    score: u16,
    host: bool,
    own_keyword: bool,
    evidence: Vec<String>,
}

pub(crate) fn run(data: &Data, p: &Prepared<'_>, log: &mut Log) -> Vec<Entity> {
    let candidates = candidates(data, p, log);
    if candidates.is_empty() {
        return Vec::new();
    }
    let urls = mark_urls(&p.body.fold);
    let forward = text_forward(p);
    let sender = aligned_sender(p.input);
    let window = data.context.keyword_window;

    let mut pending: Vec<Pending<'_>> = Vec::new();
    for candidate in candidates {
        let Some(carrier) = data.carriers.get(candidate.carrier) else {
            continue;
        };
        let (location, number) = (candidate.location, candidate.number.as_str());
        log.push(|| step("pattern", location, number));
        if carrier.scheme.check(number) != Some(true) {
            log.push(|| Explanation {
                score: Some(0),
                ..step("check_digit", location, number)
            });
            continue;
        }
        log.push(|| Explanation {
            score: Some(1),
            ..step("check_digit", location, number)
        });
        let Some(block) = p.block_of(candidate.start) else {
            continue;
        };
        let range = (candidate.start, candidate.end);
        let refusal = if forwarded(p, forward, candidate.start) {
            Some("forwarded")
        } else if block.in_footer {
            Some("footer")
        } else if block.role == BlockRole::Quote {
            Some("quoted")
        } else if urls
            .get(range.0..range.1)
            .is_some_and(|m| m.iter().any(|&u| u))
        {
            Some("in_url")
        } else {
            None
        };
        if let Some(rule) = refusal {
            log.push(|| step(rule, location, number));
            continue;
        }
        let negative = NEGATIVE
            .iter()
            .filter_map(|&c| nearest_hit(p, forward, c, range, data.context.negative_window, true))
            .min_by_key(|n| n.distance);
        if let Some(negative) = negative {
            let before = closest(
                nearest_hit(p, forward, Concept::Tracking, range, window, true),
                nearest_own(p, forward, &carrier.keywords, range, window, true),
            );
            if before.is_none_or(|k| k.distance > negative.distance) {
                log.push(|| Explanation {
                    keyword: Some(negative.phrase.to_string()),
                    ..step("negative", location, number)
                });
                continue;
            }
        }
        let host = sender.is_some_and(|d| carrier.hosts.iter().any(|h| under(d, h)));
        pending.push(Pending {
            generic: nearest_hit(p, forward, Concept::Tracking, range, window, false),
            own: nearest_own(p, forward, &carrier.keywords, range, window, false),
            host,
            candidate,
        });
    }

    let links = link_evidence(data, p, forward, &pending);
    let mut found: Vec<Found> = Vec::new();
    for (item, link) in pending.into_iter().zip(links) {
        let Pending {
            candidate,
            generic,
            own,
            host,
        } = item;
        let (location, number) = (candidate.location, candidate.number.as_str());
        let keyword = closest(generic, own);
        if let Some(keyword) = keyword {
            log.push(|| Explanation {
                score: i32::try_from(keyword.distance).ok(),
                keyword: Some(keyword.phrase.to_string()),
                ..step("keyword", location, number)
            });
        }
        if let Some((index, phrase)) = &link {
            log.push(|| Explanation {
                at: Some(Location::Link { link: *index }),
                keyword: Some(phrase.clone()),
                ..step("link", location, number)
            });
        }
        if host {
            log.push(|| step("host_hint", location, number));
        }
        let context = keyword.is_some() || link.is_some();
        let score = match (context, host) {
            (true, true) => data.scores.keyword_and_host,
            (false, true) => data.scores.host,
            (true, false) => data.scores.keyword,
            (false, false) => {
                log.push(|| step("no_evidence", location, number));
                continue;
            }
        };
        let evidence = [
            (true, "check_digit"),
            (generic.is_some(), "keyword"),
            (own.is_some(), "carrier_keyword"),
            (link.is_some(), "link"),
            (host, "host_hint"),
        ]
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, name)| name.to_string())
        .collect();
        found.push(Found {
            candidate,
            score,
            host,
            own_keyword: own.is_some(),
            evidence,
        });
    }

    let mut by_place: BTreeMap<(usize, String), Vec<Found>> = BTreeMap::new();
    for item in found {
        by_place
            .entry((item.candidate.start, item.candidate.number.clone()))
            .or_default()
            .push(item);
    }
    let mut kept: Vec<Found> = Vec::new();
    for ((_, number), mut group) in by_place {
        if group.len() > 1 {
            let strength = |f: &Found| (f.host, f.own_keyword);
            let best = group.iter().map(strength).max();
            group.retain(|f| Some(strength(f)) == best);
            if group.len() != 1 {
                if let Some(first) = group.first() {
                    let location = first.candidate.location;
                    let count = i32::try_from(group.len()).ok();
                    log.push(|| Explanation {
                        score: count,
                        ..step("ambiguous", location, &number)
                    });
                }
                continue;
            }
        }
        kept.extend(group);
    }
    kept.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then(a.candidate.start.cmp(&b.candidate.start))
    });

    let mut entities: Vec<Entity> = Vec::new();
    let mut seen: BTreeSet<(usize, String)> = BTreeSet::new();
    for item in kept {
        if entities.len() >= MAX_ENTITIES {
            log.push(|| Explanation {
                score: i32::try_from(MAX_ENTITIES).ok(),
                ..Explanation::rule("entities_capped")
            });
            break;
        }
        let Found {
            candidate,
            score,
            evidence,
            ..
        } = item;
        let Some(carrier) = data.carriers.get(candidate.carrier) else {
            continue;
        };
        let location = candidate.location;
        if !seen.insert((candidate.carrier, candidate.number.clone())) {
            log.push(|| step("duplicate", location, &candidate.number));
            continue;
        }
        let entity = Entity {
            value: EntityValue::Tracking {
                carrier: carrier.id.clone(),
                track_url: carrier.track_url(&candidate.number),
                number: candidate.number.clone(),
            },
            confidence: if score >= data.scores.likely {
                Confidence::Likely
            } else {
                Confidence::Possible
            },
            score,
            grade: None,
            provenance: Provenance::Text,
            location,
            evidence,
            extractor: ID.to_string(),
        };
        if verify_entities(p.input, std::slice::from_ref(&entity)).is_err() {
            log.push(|| step("unverifiable", location, &candidate.number));
            continue;
        }
        log.push(|| Explanation {
            score: Some(i32::from(score)),
            ..step("chosen", location, &candidate.number)
        });
        entities.push(entity);
    }
    entities
}

#[cfg(test)]
mod tests;
