use bento_extract::{Confidence, Location, Prepared, Provenance};
use bento_input::{MAX_DOMAIN_BYTES, MAX_IDENTIFIER_CHARS, is_valid_domain};
use bento_text::skeleton;

use crate::detail::Near;
use crate::extract::{Found, Log, step};
use crate::scan::{PartKind, folded_range, own_block};

/// The parts of an origin-bound line: the code's byte range in the line, the code and the host.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Bound {
    pub code_at: usize,
    pub code: String,
    pub host: String,
}

/// The whitespace-separated words of `line` with their byte offsets.
fn words(line: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (i, c) in line.char_indices() {
        match (c.is_whitespace(), start) {
            (true, Some(s)) => {
                out.push((s, line.get(s..i).unwrap_or_default()));
                start = None;
            }
            (false, None) => start = Some(i),
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push((s, line.get(s..).unwrap_or_default()));
    }
    out
}

fn host(word: &str) -> Option<String> {
    let host = word.strip_prefix('@')?;
    if !host.is_ascii() || host.len() > MAX_DOMAIN_BYTES {
        return None;
    }
    let host = host.to_ascii_lowercase();
    is_valid_domain(&host).then_some(host)
}

/// Parses `@host #code` with an optional `@embedded-host` (WICG origin-bound one-time codes).
/// The code is 1–64 ASCII letters, digits and `-`; it is returned without `-`. A code with `_`
/// cannot be typed as letters and digits and is refused.
pub(crate) fn parse(line: &str) -> Option<Bound> {
    let words = words(line);
    let [first, second, rest @ ..] = words.as_slice() else {
        return None;
    };
    let host = host(first.1)?;
    let raw = second.1.strip_prefix('#')?;
    match rest {
        [] => {}
        [embedded] => {
            self::host(embedded.1)?;
        }
        _ => return None,
    }
    let ok = !raw.is_empty()
        && raw.len() <= MAX_IDENTIFIER_CHARS
        && raw.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let code: String = raw.chars().filter(|&c| c != '-').collect();
    if !ok || code.is_empty() {
        return None;
    }
    Some(Bound {
        code_at: second.0 + 1,
        code,
        host,
    })
}

/// The origin-bound code on the last non-empty line of the last block of the message's own
/// content (not forwarded, not in the footer, not quoted, and ending above the folded body
/// position `forward` of a text forward marker). `Certain`, score 1000.
pub(crate) fn find(
    prepared: &Prepared<'_>,
    forward: Option<usize>,
    log: &mut Log,
) -> Option<Found> {
    let above =
        |i: usize| forward.is_none_or(|f| prepared.block_range(i).is_some_and(|(_, end)| end <= f));
    let (index, block) = prepared
        .input
        .blocks
        .iter()
        .enumerate()
        .rev()
        .find(|(i, b)| own_block(Some(b)) && above(*i) && !b.text.trim().is_empty())?;
    let text = block.text.as_str();
    let trimmed = text.trim_end();
    let line_start = trimmed.rfind('\n').map_or(0, |at| at + 1);
    let bound = parse(trimmed.get(line_start..)?)?;
    let code_byte = line_start + bound.code_at;
    let code_len = text
        .get(code_byte..)?
        .split_whitespace()
        .next()?
        .chars()
        .count();
    let start = u32::try_from(text.get(..code_byte)?.chars().count()).ok()?;
    let end = start.checked_add(u32::try_from(code_len).ok()?)?;
    let block_index = u32::try_from(index).ok()?;
    let location = Location::Block {
        block: block_index,
        start,
        end,
    };
    let near = folded_range(prepared, index, start, end).map(|(a, b)| Near {
        kind: PartKind::Body,
        start: a,
        end: b,
    });
    log.push(|| {
        step(
            "origin_bound",
            Some(location),
            Some(1000),
            Some(skeleton(&bound.code)),
            None,
        )
    });
    Some(Found {
        code: bound.code,
        origin: Some(bound.host),
        confidence: Confidence::Certain,
        score: 1000,
        provenance: Provenance::OriginBound,
        location,
        near,
        evidence: vec!["origin_bound"],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Option<(String, String)> {
        parse(line).map(|b| (b.code, b.host))
    }

    #[test]
    fn the_line_is_read() {
        assert_eq!(
            parsed("@Example.com #482913"),
            Some(("482913".into(), "example.com".into()))
        );
        assert_eq!(
            parsed("@example.com #A1-b2 @pay.example.org"),
            Some(("A1b2".into(), "example.com".into()))
        );
        assert_eq!(parse("@example.com #482913").map(|b| b.code_at), Some(14));
    }

    #[test]
    fn other_shapes_are_not() {
        assert_eq!(parsed("@bob #42"), None);
        assert_eq!(parsed("@example.com #48 29"), None);
        assert_eq!(parsed("mail @example.com #482913"), None);
        assert_eq!(parsed("@example.com 482913"), None);
        assert_eq!(parsed("@example.com #"), None);
        assert_eq!(parsed("@example.com #-"), None);
        assert_eq!(parsed("@example.com #48_29"), None);
        assert_eq!(
            parsed("@exаmple.com #482913"),
            None,
            "a Cyrillic a in the host"
        );
        assert_eq!(parsed("@example.com #482913 trailing"), None);
        assert_eq!(parsed("@example.com #482913 @bad_host"), None);
        assert_eq!(parsed("@127.0.0.1 #482913"), None);
    }
}
