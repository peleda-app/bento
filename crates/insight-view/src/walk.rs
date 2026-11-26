use std::collections::BTreeMap;

use rinse_doc_model::{Block, Inline};

use crate::caps;

/// What kind of block a [`Segment`] comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SegmentKind {
    /// A paragraph.
    Paragraph,
    /// A heading.
    Heading,
    /// Preformatted text, line breaks kept.
    Preformatted,
    /// The alternative text of an image.
    ImageAlt,
}

/// A link inside a [`Segment`]'s text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LinkSpan {
    /// Byte offset of the first character of the link text in [`Segment::text`].
    pub start: usize,
    /// Byte offset just past the link text.
    pub end: usize,
    /// The index of the link in `Rendered::links`, when its destination is listed there.
    pub link: Option<u32>,
}

/// The text of one leaf block of the body, with where it sits.
///
/// Guarantees: `text` is a concatenation of the block's text runs (link texts included) with
/// `\n` for line breaks, cut on a character boundary when [`caps::MAX_TEXT_BYTES`] was reached;
/// every [`LinkSpan`] lies inside `text` on character boundaries.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Segment {
    /// The block index in depth-first pre-order, the numbering of `LayoutFacts`.
    pub block: u32,
    /// The block kind.
    pub kind: SegmentKind,
    /// The text.
    pub text: String,
    /// A heading, or every text run bold or code.
    pub emphasis: bool,
    /// Inside a quote block.
    pub quoted: bool,
    /// Inside a table cell.
    pub in_table: bool,
    /// After the inline-forward marker block.
    pub forwarded: bool,
    /// At or after the first footer block.
    pub footer: bool,
    /// Links in the text.
    pub links: Vec<LinkSpan>,
}

impl Segment {
    /// Whether the segment is the person's correspondent's own new text: not quoted, not
    /// forwarded, not in the footer.
    pub fn is_main(&self) -> bool {
        !self.quoted && !self.forwarded && !self.footer
    }
}

pub(crate) struct Walk {
    pub segments: Vec<Segment>,
    pub text_cut: bool,
    pub blocks_cut: bool,
}

struct Frame<'b> {
    block: &'b Block,
    quoted: bool,
    in_table: bool,
}

pub(crate) fn walk(
    blocks: &[Block],
    forward_at: Option<u32>,
    footer_at: Option<u32>,
    link_index: &BTreeMap<&str, u32>,
) -> Walk {
    let mut out = Walk {
        segments: Vec::new(),
        text_cut: false,
        blocks_cut: false,
    };
    let mut budget = caps::MAX_TEXT_BYTES;
    let mut stack: Vec<Frame<'_>> = blocks
        .iter()
        .rev()
        .map(|block| Frame {
            block,
            quoted: false,
            in_table: false,
        })
        .collect();
    let mut index: u32 = 0;
    while let Some(frame) = stack.pop() {
        if index as usize >= caps::MAX_BLOCKS {
            out.blocks_cut = true;
            break;
        }
        let block = index;
        index = index.saturating_add(1);
        let child = |b, quoted, in_table| Frame {
            block: b,
            quoted,
            in_table,
        };
        let (kind, emphasis_forced, inlines, raw) = match frame.block {
            Block::Paragraph { inlines, .. } => {
                (SegmentKind::Paragraph, false, Some(inlines), None)
            }
            Block::Heading { inlines, .. } => (SegmentKind::Heading, true, Some(inlines), None),
            Block::Preformatted(text) => {
                (SegmentKind::Preformatted, false, None, Some(text.as_str()))
            }
            Block::Image(image) => (SegmentKind::ImageAlt, false, None, Some(image.alt.as_str())),
            Block::Quote(children) => {
                stack.extend(
                    children
                        .iter()
                        .rev()
                        .map(|b| child(b, true, frame.in_table)),
                );
                continue;
            }
            Block::List { items, .. } => {
                for item in items.iter().rev() {
                    stack.extend(
                        item.iter()
                            .rev()
                            .map(|b| child(b, frame.quoted, frame.in_table)),
                    );
                }
                continue;
            }
            Block::Table { rows } => {
                for row in rows.iter().rev() {
                    for cell in row.iter().rev() {
                        stack.extend(
                            cell.blocks
                                .iter()
                                .rev()
                                .map(|b| child(b, frame.quoted, true)),
                        );
                    }
                }
                continue;
            }
            Block::Divider => continue,
        };
        if budget == 0 {
            out.text_cut = true;
            continue;
        }
        let mut text = String::new();
        let mut links = Vec::new();
        let mut styled = (0usize, 0usize);
        if let Some(inlines) = inlines {
            collect(inlines, &mut text, &mut links, &mut styled, link_index, 0);
        }
        if let Some(raw) = raw {
            text.push_str(raw);
        }
        if text.trim().is_empty() {
            continue;
        }
        if text.len() > budget {
            let mut cut = budget;
            while !text.is_char_boundary(cut) {
                cut -= 1;
            }
            text.truncate(cut);
            links.retain(|l: &LinkSpan| l.end <= cut);
            out.text_cut = true;
        }
        budget -= text.len();
        out.segments.push(Segment {
            block,
            kind,
            emphasis: emphasis_forced || (styled.1 > 0 && styled.0 == styled.1),
            quoted: frame.quoted,
            in_table: frame.in_table,
            forwarded: forward_at.is_some_and(|f| block > f),
            footer: footer_at.is_some_and(|f| block >= f),
            links,
            text,
        });
    }
    out
}

fn collect(
    inlines: &[Inline],
    text: &mut String,
    links: &mut Vec<LinkSpan>,
    styled: &mut (usize, usize),
    link_index: &BTreeMap<&str, u32>,
    depth: usize,
) {
    if depth > caps::MAX_INLINE_DEPTH || text.len() > caps::MAX_TEXT_BYTES {
        return;
    }
    for inline in inlines {
        match inline {
            Inline::Text { text: run, style } => {
                if !run.trim().is_empty() {
                    styled.1 += 1;
                    if style.bold || style.code {
                        styled.0 += 1;
                    }
                }
                text.push_str(run);
            }
            Inline::LineBreak => text.push('\n'),
            Inline::Link { href, inlines } => {
                let start = text.len();
                collect(inlines, text, links, styled, link_index, depth + 1);
                links.push(LinkSpan {
                    start,
                    end: text.len(),
                    link: link_index.get(href.as_str()).copied(),
                });
            }
        }
    }
}
