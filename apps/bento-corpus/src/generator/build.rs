//! Message builder, sender profiles and the grade the corpus author intends.

use bento_input::{
    BlockRole, HeaderSignal, Link, LinkWarnings, MessageInput, SpamBucket, TextBlock, Trust,
    UnsubscribeTarget, href_host,
};

use super::brands::registrable;
use crate::check::under;

/// A message under construction.
pub(crate) struct Msg {
    pub input: MessageInput,
    below_forward: bool,
    in_footer: bool,
}

impl Msg {
    pub(crate) fn new(subject: impl Into<String>) -> Self {
        Self {
            input: MessageInput {
                subject: subject.into(),
                fresh: true,
                ..MessageInput::default()
            },
            below_forward: false,
            in_footer: false,
        }
    }

    pub(crate) fn push(
        &mut self,
        text: impl Into<String>,
        role: BlockRole,
        emphasis: bool,
        alone: bool,
    ) -> u32 {
        let i = u32::try_from(self.input.blocks.len()).unwrap_or(u32::MAX);
        self.input.blocks.push(TextBlock {
            text: text.into(),
            role,
            emphasis,
            alone,
            below_forward: self.below_forward,
            in_footer: self.in_footer,
        });
        i
    }

    pub(crate) fn p(&mut self, text: impl Into<String>) -> u32 {
        self.push(text, BlockRole::Paragraph, false, false)
    }

    pub(crate) fn h(&mut self, text: impl Into<String>) -> u32 {
        self.push(text, BlockRole::Heading, false, true)
    }

    pub(crate) fn strong(&mut self, text: impl Into<String>) -> u32 {
        self.push(text, BlockRole::Paragraph, true, true)
    }

    pub(crate) fn cell(&mut self, text: impl Into<String>) -> u32 {
        self.push(text, BlockRole::TableCell, false, false)
    }

    pub(crate) fn li(&mut self, text: impl Into<String>) -> u32 {
        self.push(text, BlockRole::ListItem, false, false)
    }

    pub(crate) fn quote(&mut self, text: impl Into<String>) -> u32 {
        self.push(text, BlockRole::Quote, false, false)
    }

    /// Every later block and link is in the footer.
    pub(crate) fn footer(&mut self) {
        self.in_footer = true;
    }

    /// Adds the forward marker line; every later block and link is below it.
    pub(crate) fn forward(&mut self, marker: &str) -> u32 {
        self.signal(HeaderSignal::ForwardMarker);
        let i = self.p(marker);
        self.below_forward = true;
        i
    }

    pub(crate) fn signal(&mut self, s: HeaderSignal) {
        self.input.header.insert(s);
    }

    /// A link in block `block`. The host is read from `url` exactly as `verify` reads it.
    pub(crate) fn link(&mut self, block: u32, text: &str, url: &str, button: bool) -> u32 {
        let (below_forward, in_footer) = self
            .input
            .blocks
            .get(block as usize)
            .map_or((false, false), |b| (b.below_forward, b.in_footer));
        let i = u32::try_from(self.input.links.len()).unwrap_or(u32::MAX);
        self.input.links.push(Link {
            href: Some(url.to_string()),
            host: href_host(url).map(str::to_ascii_lowercase),
            text: text.to_string(),
            block: Some(block),
            button_like: button,
            in_footer,
            below_forward,
            ..Link::default()
        });
        i
    }

    /// A bare URL written in the text of block `block`, found by the content pipeline.
    pub(crate) fn plain_link(&mut self, block: u32, url: &str) -> u32 {
        let i = self.link(block, url, url, false);
        if let Some(l) = self.input.links.get_mut(i as usize) {
            l.from_plain_text = true;
        }
        i
    }

    /// An image-only link whose alternative text is `alt`.
    pub(crate) fn image_link(&mut self, block: u32, alt: &str, url: &str) -> u32 {
        let i = self.link(block, alt, url, false);
        if let Some(l) = self.input.links.get_mut(i as usize) {
            l.text_is_alt = true;
        }
        i
    }

    pub(crate) fn warn(&mut self, link: u32, warnings: LinkWarnings) {
        if let Some(l) = self.input.links.get_mut(link as usize) {
            l.warnings = warnings;
        }
    }

    /// `List-Unsubscribe` with an https target (and `mailto` sometimes), optionally one-click
    /// covered by an aligned signature.
    pub(crate) fn unsubscribe_header(
        &mut self,
        host: &str,
        token: &str,
        mailto: bool,
        one_click: bool,
    ) {
        self.signal(HeaderSignal::Unsubscribe);
        self.input.list.unsubscribe.push(UnsubscribeTarget::Https {
            url: format!("https://{host}/unsubscribe/{token}"),
        });
        if mailto {
            self.input.list.unsubscribe.push(UnsubscribeTarget::Mailto {
                address: format!("unsubscribe@{host}"),
                subject: Some("unsubscribe".to_string()),
            });
        }
        if one_click {
            self.signal(HeaderSignal::UnsubscribePost);
            self.input.list.one_click = true;
            self.input.list.one_click_covered = true;
        }
    }
}

/// How authentication went for a sender.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Auth {
    /// DMARC aligned with the sender's registrable domain.
    Aligned,
    /// A check ran and failed.
    Unverified,
    /// Nothing could be checked.
    Unknown,
    /// Through an alias service.
    Relayed,
}

/// The relay service of `Auth::Relayed`.
pub(crate) const RELAY: &str = "relay-alias.example";

/// Sets the sender facts consistently: address, domain, registrable domain, trust, trusted DKIM
/// domains, spam bucket and the no-reply signal.
pub(crate) fn sender(
    msg: &mut Msg,
    local: &str,
    host: &str,
    display: Option<&str>,
    auth: Auth,
    spam: SpamBucket,
) {
    let reg = registrable(host);
    let s = &mut msg.input.sender;
    s.address = Some(format!("{local}@{host}"));
    s.display_name = display.map(str::to_string);
    s.domain = Some(host.to_string());
    s.registrable_domain = Some(reg.clone());
    s.return_path_domain = Some(reg.clone());
    let a = &mut msg.input.auth;
    a.spam = spam;
    match auth {
        Auth::Aligned => {
            a.trust = Trust::Aligned {
                domain: reg.clone(),
            };
            a.dkim_pass_domains = vec![reg];
        }
        Auth::Unverified => a.trust = Trust::Unverified,
        Auth::Unknown => a.trust = Trust::Unknown,
        Auth::Relayed => {
            a.trust = Trust::Relayed {
                provider: RELAY.to_string(),
            };
            a.dkim_pass_domains = vec![RELAY.to_string()];
            s.return_path_domain = Some(RELAY.to_string());
        }
    }
    if local.contains("no-reply") || local.contains("noreply") {
        msg.signal(HeaderSignal::Noreply);
    }
}

/// What lowers a security grade beyond the sender facts.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Risk {
    /// The display name, subject or text claims a brand.
    pub claim: bool,
    /// The claimed brand is not the aligned domain's brand.
    pub impersonation: bool,
    /// A lookalike of a brand domain in the sender or the destination.
    pub lookalike: bool,
    /// Something else refuses `Verified` (hidden content near the code, forwarded, an image).
    pub blocked: bool,
    /// The class does not agree with the entity (not `account.*`, nor a transaction code in
    /// `finance.transaction`).
    pub class_disagrees: bool,
}

/// The grade the corpus author intends for a code, after EXTRACTION "Security grades".
pub(crate) fn code_grade(input: &MessageInput, r: Risk) -> &'static str {
    if r.impersonation || r.lookalike || input.auth.spam == SpamBucket::Suspicious {
        return "suspicious";
    }
    if input.auth.trust == Trust::Unverified && r.claim {
        return "suspicious";
    }
    let aligned = matches!(input.auth.trust, Trust::Aligned { .. });
    let clean = matches!(input.auth.spam, SpamBucket::Clean | SpamBucket::NotChecked);
    if aligned && clean && input.fresh && !r.blocked && !r.class_disagrees {
        "verified"
    } else {
        "plausible"
    }
}

/// The grade the corpus author intends for a security link: the code rules plus a clear
/// destination under the aligned domain, outside footer and forwarded text.
pub(crate) fn link_grade(input: &MessageInput, link: u32, r: Risk) -> &'static str {
    let base = code_grade(input, r);
    if base != "verified" {
        return base;
    }
    let aligned = input.auth.trust.aligned_domain().unwrap_or_default();
    match input.links.get(link as usize) {
        Some(l)
            if l.host.as_deref().is_some_and(|h| under(h, aligned))
                && l.warnings.is_clear()
                && !l.below_forward
                && !l.in_footer
                && !l.text_is_alt =>
        {
            "verified"
        }
        _ => "plausible",
    }
}
