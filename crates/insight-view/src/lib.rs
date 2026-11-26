//! The input of `bento-insight`: a [`MessageView`] over a message that `rinse-mail` has
//! already rendered and checked (`verify_rendered`), the host's [`SpamSummary`] of the spam
//! verdict and the provider's [`Arrival`] data.
//!
//! Building a view applies the input caps of [`caps`] once, so no extractor ever walks more
//! than they allow, and never fails: unreadable or inconsistent input gives a smaller view.

use std::collections::BTreeMap;

use rinse_mail::facts::{LinkPlacement, MessageFacts};
use rinse_mail::{LinkInfo, MailAddress, Rendered};

mod address;
mod arrival;
mod skeleton;
mod spam;
#[cfg(feature = "testing")]
pub mod testing;
pub mod text;
mod walk;

pub use address::{
    MAX_ADDRESS_BYTES, MAX_DOMAIN_BYTES, PSL_VERSION, domain_part, local_part, normalize_address,
    registrable_domain,
};
pub use arrival::{AccountRef, Arrival, FolderRole};
pub use skeleton::{MAX_SKELETON_CHARS, Skeleton};
pub use spam::{
    ArcResult, Dmarc, DmarcPolicy, MAX_DKIM_PASS_DOMAINS, ScoreBucket, SpamAction, SpamSummary,
};
pub use walk::{LinkSpan, Segment, SegmentKind};

/// The input caps a [`MessageView`] applies. Extractors never see more than this.
pub mod caps {
    /// Bytes of body text over all segments.
    pub const MAX_TEXT_BYTES: usize = 256 * 1024;
    /// Blocks of the body walked, in depth-first pre-order.
    pub const MAX_BLOCKS: usize = 5_000;
    /// Links of `Rendered::links` considered.
    pub const MAX_LINKS: usize = 500;
    /// Nesting of inline runs followed inside one block.
    pub const MAX_INLINE_DEPTH: usize = 32;
    /// Characters of the subject considered.
    pub const MAX_SUBJECT_CHARS: usize = 1_000;
}

/// One link of the message as an extractor sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewLink<'a> {
    /// The index in `Rendered::links`.
    pub index: u32,
    /// The link as `rinse-mail` reported it.
    pub info: &'a LinkInfo,
    /// Where it sits in the body; the default placement when the facts carry none for it.
    pub placement: LinkPlacement,
}

/// The single sender of a message, present only when the header has exactly one `From` field
/// with exactly one mailbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sender {
    /// The address, normalized.
    pub address: String,
    /// The display name, already normalized by `rinse-mail`. Grants nothing.
    pub name: Option<String>,
    /// The registrable domain of the address, when it has one.
    pub registrable: Option<String>,
}

impl Sender {
    /// The local part of the address.
    pub fn local(&self) -> &str {
        local_part(&self.address)
    }

    /// The domain of the address.
    pub fn domain(&self) -> &str {
        domain_part(&self.address)
    }
}

/// Which input caps a view hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Truncation {
    /// Body text was cut at [`caps::MAX_TEXT_BYTES`].
    pub text: bool,
    /// The walk stopped at [`caps::MAX_BLOCKS`].
    pub blocks: bool,
    /// Links beyond [`caps::MAX_LINKS`] were left out.
    pub links: bool,
}

impl Truncation {
    /// Whether any cap was hit.
    pub fn any(self) -> bool {
        self.text || self.blocks || self.links
    }
}

/// A message as every extractor sees it.
///
/// Guarantees: built only by [`MessageView::new`], which walks the body once within [`caps`];
/// segments are in document order; links are in `Rendered::links` order, at most
/// [`caps::MAX_LINKS`]; the subject is at most [`caps::MAX_SUBJECT_CHARS`] characters.
#[derive(Debug, Clone)]
pub struct MessageView<'a> {
    /// The rendered message, checked by `verify_rendered` before the view was built.
    pub rendered: &'a Rendered,
    /// The message facts, `rendered.facts`.
    pub facts: &'a MessageFacts,
    /// The spam summary.
    pub spam: &'a SpamSummary,
    /// The arrival.
    pub arrival: &'a Arrival,
    segments: Vec<Segment>,
    links: Vec<ViewLink<'a>>,
    sender: Option<Sender>,
    subject: String,
    truncation: Truncation,
}

impl<'a> MessageView<'a> {
    /// The view of `rendered`, applying [`caps`]. Never fails and never panics, whatever the
    /// input.
    pub fn new(rendered: &'a Rendered, spam: &'a SpamSummary, arrival: &'a Arrival) -> Self {
        let facts = &rendered.facts;
        let mut truncation = Truncation::default();
        let mut link_index: BTreeMap<&str, u32> = BTreeMap::new();
        let mut links = Vec::new();
        for (i, info) in rendered.links.iter().enumerate() {
            if i >= caps::MAX_LINKS {
                truncation.links = true;
                break;
            }
            let index = u32::try_from(i).unwrap_or(u32::MAX);
            if let Some(href) = &info.href {
                link_index.entry(href.as_str()).or_insert(index);
            }
            links.push(ViewLink {
                index,
                info,
                placement: facts.layout.links.get(i).cloned().unwrap_or_default(),
            });
        }
        let walked = walk::walk(
            &rendered.body.blocks,
            facts.layout.forward_at,
            facts.layout.footer_at,
            &link_index,
        );
        truncation.text = walked.text_cut;
        truncation.blocks = walked.blocks_cut;
        let single_from = rendered.headers.from.len() == 1
            && facts.header.from_fields == 1
            && facts.header.from_addresses == 1;
        let sender = single_from
            .then(|| rendered.headers.from.first())
            .flatten()
            .and_then(sender_of);
        let subject = rendered
            .headers
            .subject
            .as_deref()
            .unwrap_or_default()
            .chars()
            .take(caps::MAX_SUBJECT_CHARS)
            .collect();
        Self {
            rendered,
            facts,
            spam,
            arrival,
            segments: walked.segments,
            links,
            sender,
            subject,
            truncation,
        }
    }

    /// The text segments of the body in document order.
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// The links considered, in `Rendered::links` order.
    pub fn links(&self) -> &[ViewLink<'a>] {
        &self.links
    }

    /// The single sender, when the header has exactly one `From` field with one mailbox.
    pub fn sender(&self) -> Option<&Sender> {
        self.sender.as_ref()
    }

    /// The subject, possibly empty.
    pub fn subject(&self) -> &str {
        &self.subject
    }

    /// Which caps were hit.
    pub fn truncation(&self) -> Truncation {
        self.truncation
    }

    /// Bytes of segment text, at most [`caps::MAX_TEXT_BYTES`].
    pub fn text_bytes(&self) -> usize {
        self.segments.iter().map(|s| s.text.len()).sum()
    }
}

fn sender_of(from: &MailAddress) -> Option<Sender> {
    let address = normalize_address(&from.address)?;
    let registrable = registrable_domain(domain_part(&address));
    Some(Sender {
        address,
        name: from.name.clone(),
        registrable,
    })
}

#[cfg(all(test, feature = "testing"))]
mod tests;
