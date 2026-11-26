//! Builders for invented test messages. Behind the `testing` feature; used by every crate's
//! tests and conformance suites. Fixtures use `example.com` and `example.org` only.

use rinse_doc_model::{Align, Block, Document, Inline, SafeUrl, Style};
use rinse_mail::facts::{
    AuthMethod, AuthMethodResult, AuthOutcome, AuthResult, DkimTags, HeaderSignal, LinkPlacement,
    MailtoTarget, SignedCounts, StructuredItem, UnsubscribeTarget,
};
use rinse_mail::{Findings, Headers, LinkInfo, LinkWarnings, MailAddress, Rendered};

use crate::{AccountRef, Arrival, FolderRole, MessageView, SpamSummary};

/// The account every built message arrives in unless changed.
pub const ACCOUNT: &str = "account-1";
/// The person's own address in built messages.
pub const OWN_ADDRESS: &str = "me@example.org";
/// The arrival time of built messages, Unix milliseconds.
pub const RECEIVED_AT_MS: i64 = 1_790_000_000_000;

/// An owned message: what a host holds before building a [`MessageView`].
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    /// The rendered message.
    pub rendered: Rendered,
    /// The spam summary.
    pub spam: SpamSummary,
    /// The arrival.
    pub arrival: Arrival,
}

impl Message {
    /// The view of this message.
    pub fn view(&self) -> MessageView<'_> {
        MessageView::new(&self.rendered, &self.spam, &self.arrival)
    }
}

/// Builds a [`Message`] block by block, keeping the facts consistent with the body (block
/// indices, link placements, field counts).
#[derive(Debug, Clone)]
pub struct MessageBuilder {
    message: Message,
    next_block: u32,
    text: Vec<String>,
}

impl Default for MessageBuilder {
    fn default() -> Self {
        Self::new()
    }
}

fn plain(text: &str) -> Inline {
    Inline::Text {
        text: text.to_owned(),
        style: Style::default(),
    }
}

impl MessageBuilder {
    /// An empty, fresh inbox message to [`OWN_ADDRESS`] with no sender and no spam check.
    pub fn new() -> Self {
        let rendered = Rendered {
            headers: Headers {
                to: vec![MailAddress {
                    name: None,
                    address: OWN_ADDRESS.to_owned(),
                }],
                ..Headers::default()
            },
            body: Document::new(),
            text: String::new(),
            images: Vec::new(),
            remote_images: Vec::new(),
            attachments: Vec::new(),
            links: Vec::new(),
            original_html: None,
            findings: Findings::default(),
            facts: Default::default(),
        };
        Self {
            message: Message {
                rendered,
                spam: SpamSummary::not_checked(),
                arrival: Arrival::new(
                    AccountRef(ACCOUNT.to_owned()),
                    FolderRole::Inbox,
                    RECEIVED_AT_MS,
                    true,
                    &[OWN_ADDRESS],
                ),
            },
            next_block: 0,
            text: Vec::new(),
        }
    }

    /// Sets the single `From` mailbox.
    pub fn from(mut self, name: Option<&str>, address: &str) -> Self {
        let r = &mut self.message.rendered;
        r.headers.from = vec![MailAddress {
            name: name.map(str::to_owned),
            address: address.to_owned(),
        }];
        r.facts.header.from_fields = 1;
        r.facts.header.from_addresses = 1;
        r.facts.auth.field_counts.from = 1;
        self
    }

    /// Adds another `From` field with one mailbox (a header trick).
    pub fn extra_from_field(mut self, address: &str) -> Self {
        let r = &mut self.message.rendered;
        r.headers.from.push(MailAddress {
            name: None,
            address: address.to_owned(),
        });
        r.facts.header.from_fields = r.facts.header.from_fields.saturating_add(1);
        r.facts.auth.field_counts.from = r.facts.header.from_fields;
        self
    }

    /// Adds another mailbox to the first `From` field (a header trick).
    pub fn extra_from_address(mut self, address: &str) -> Self {
        let r = &mut self.message.rendered;
        r.headers.from.push(MailAddress {
            name: None,
            address: address.to_owned(),
        });
        r.facts.header.from_addresses = r.facts.header.from_addresses.saturating_add(1);
        self
    }

    /// Sets the subject.
    pub fn subject(mut self, subject: &str) -> Self {
        self.message.rendered.headers.subject = Some(subject.to_owned());
        self
    }

    /// Sets the `To` mailboxes.
    pub fn to(mut self, addresses: &[&str]) -> Self {
        self.message.rendered.headers.to = addresses
            .iter()
            .map(|a| MailAddress {
                name: None,
                address: (*a).to_owned(),
            })
            .collect();
        self
    }

    fn push(&mut self, block: Block, text: String) -> u32 {
        let index = self.next_block;
        self.next_block += 1;
        self.message.rendered.body.blocks.push(block);
        self.text.push(text);
        index
    }

    /// Adds a paragraph of plain text; line breaks become `LineBreak` runs.
    pub fn paragraph(mut self, text: &str) -> Self {
        let mut inlines = Vec::new();
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                inlines.push(Inline::LineBreak);
            }
            inlines.push(plain(line));
        }
        self.push(
            Block::Paragraph {
                align: Align::Start,
                inlines,
            },
            text.to_owned(),
        );
        self
    }

    /// Adds a paragraph whose text is bold.
    pub fn bold(mut self, text: &str) -> Self {
        self.push(
            Block::Paragraph {
                align: Align::Start,
                inlines: vec![Inline::Text {
                    text: text.to_owned(),
                    style: Style {
                        bold: true,
                        ..Style::default()
                    },
                }],
            },
            text.to_owned(),
        );
        self
    }

    /// Adds a heading.
    pub fn heading(mut self, text: &str) -> Self {
        self.push(
            Block::Heading {
                level: 2,
                align: Align::Start,
                inlines: vec![plain(text)],
            },
            text.to_owned(),
        );
        self
    }

    /// Adds preformatted text.
    pub fn preformatted(mut self, text: &str) -> Self {
        self.push(Block::Preformatted(text.to_owned()), text.to_owned());
        self
    }

    /// Adds a quote holding one paragraph.
    pub fn quote(mut self, text: &str) -> Self {
        let index = self.next_block;
        self.message
            .rendered
            .body
            .blocks
            .push(Block::Quote(vec![Block::Paragraph {
                align: Align::Start,
                inlines: vec![plain(text)],
            }]));
        self.next_block = index + 2;
        self.text.push(format!("> {text}"));
        self
    }

    /// Adds a table with one row of paragraph cells.
    pub fn table_row(mut self, cells: &[&str]) -> Self {
        let row = cells
            .iter()
            .map(|c| rinse_doc_model::Cell {
                header: false,
                blocks: vec![Block::Paragraph {
                    align: Align::Start,
                    inlines: vec![plain(c)],
                }],
            })
            .collect();
        self.message
            .rendered
            .body
            .blocks
            .push(Block::Table { rows: vec![row] });
        self.next_block += 1 + u32::try_from(cells.len()).unwrap_or(0);
        self.text.push(cells.join(" "));
        self
    }

    /// Adds the inline-forward marker paragraph and records it as `forward_at`.
    pub fn forward_marker(mut self) -> Self {
        let marker = "---------- Forwarded message ---------";
        let index = self.push(
            Block::Paragraph {
                align: Align::Start,
                inlines: vec![plain(marker)],
            },
            marker.to_owned(),
        );
        self.message
            .rendered
            .facts
            .layout
            .forward_at
            .get_or_insert(index);
        self
    }

    /// Marks the next block as the first block of the footer.
    pub fn footer(mut self) -> Self {
        let next = self.next_block;
        self.message
            .rendered
            .facts
            .layout
            .footer_at
            .get_or_insert(next);
        self
    }

    fn add_link(&mut self, text: &str, href: &str, button: bool, aria: Option<&str>) {
        let url = SafeUrl::new(href, 2_048).expect("test link must be a SafeUrl");
        let host = href.split_once("://").map(|(_, rest)| {
            rest.split(['/', '?', '#'])
                .next()
                .unwrap_or_default()
                .to_owned()
        });
        let r = &mut self.message.rendered;
        let block = self.next_block;
        let facts = &r.facts.layout;
        let placement = LinkPlacement {
            button_like: button,
            in_footer: facts.footer_at.is_some_and(|f| block >= f),
            below_forward: facts.forward_at.is_some_and(|f| block > f),
            aria_label: aria.map(str::to_owned),
        };
        if !r.links.iter().any(|l| l.href.as_ref() == Some(&url)) {
            r.links.push(LinkInfo {
                href: Some(url.clone()),
                display_host: host,
                text: text.to_owned(),
                warnings: LinkWarnings::default(),
            });
            r.facts.layout.links.push(placement);
        }
        self.push(
            Block::Paragraph {
                align: Align::Start,
                inlines: vec![Inline::Link {
                    href: url,
                    inlines: vec![plain(text)],
                }],
            },
            text.to_owned(),
        );
    }

    /// Adds a paragraph holding one link.
    pub fn link(mut self, text: &str, href: &str) -> Self {
        self.add_link(text, href, false, None);
        self
    }

    /// Adds a paragraph holding one button-like link.
    pub fn button(mut self, text: &str, href: &str) -> Self {
        self.add_link(text, href, true, None);
        self
    }

    /// Adds a link with an `aria-label`.
    pub fn labelled_link(mut self, text: &str, aria: &str, href: &str) -> Self {
        self.add_link(text, href, false, Some(aria));
        self
    }

    /// Sets the warnings of the last added link.
    pub fn link_warnings(mut self, warnings: LinkWarnings) -> Self {
        if let Some(last) = self.message.rendered.links.last_mut() {
            last.warnings = warnings;
        }
        self
    }

    /// Adds header signals.
    pub fn signals(mut self, signals: &[HeaderSignal]) -> Self {
        for s in signals {
            self.message.rendered.facts.header.signals.insert(*s);
        }
        self
    }

    /// Sets `List-Id`.
    pub fn list_id(mut self, id: &str) -> Self {
        self.message.rendered.facts.header.list_id = Some(id.to_owned());
        self.signals(&[HeaderSignal::ListId])
    }

    /// Adds an `https` `List-Unsubscribe` target.
    pub fn unsubscribe_https(mut self, url: &str) -> Self {
        let url = SafeUrl::new(url, 2_048).expect("test URL must be a SafeUrl");
        let r = &mut self.message.rendered;
        r.facts.list.unsubscribe.push(UnsubscribeTarget::Https(url));
        r.facts.auth.field_counts.list_unsubscribe = 1;
        self.signals(&[HeaderSignal::Unsubscribe])
    }

    /// Adds a `mailto` `List-Unsubscribe` target.
    pub fn unsubscribe_mailto(mut self, address: &str, subject: Option<&str>) -> Self {
        let r = &mut self.message.rendered;
        r.facts
            .list
            .unsubscribe
            .push(UnsubscribeTarget::Mailto(MailtoTarget {
                address: address.to_owned(),
                subject: subject.map(str::to_owned),
                body: None,
            }));
        r.facts.auth.field_counts.list_unsubscribe = 1;
        self.signals(&[HeaderSignal::Unsubscribe])
    }

    /// Declares RFC 8058 one-click.
    pub fn one_click(mut self) -> Self {
        let r = &mut self.message.rendered;
        r.facts.list.one_click = true;
        r.facts.auth.field_counts.list_unsubscribe_post = 1;
        self.signals(&[HeaderSignal::UnsubscribePost])
    }

    /// Adds a DKIM signature for `domain` covering `From` (and the list fields when
    /// `covers_list`), with or without `l=`.
    pub fn dkim_signature(mut self, domain: &str, covers_list: bool, body_length: bool) -> Self {
        let a = &mut self.message.rendered.facts.auth;
        a.signatures.push(DkimTags {
            d: Some(domain.to_owned()),
            s: Some("s1".to_owned()),
            b_prefix: Some("AbCdEf01".to_owned()),
            signed: SignedCounts {
                from: 1,
                list_unsubscribe: u8::from(covers_list),
                list_unsubscribe_post: u8::from(covers_list),
            },
            signed_fields: 6,
            body_length,
        });
        a.field_counts.dkim_signature = a.field_counts.dkim_signature.saturating_add(1);
        self
    }

    /// Adds an `Authentication-Results` field at the next position with one result.
    pub fn auth_result(
        mut self,
        authserv_id: &str,
        method: AuthMethod,
        result: AuthOutcome,
        domain: Option<&str>,
    ) -> Self {
        let a = &mut self.message.rendered.facts.auth;
        let position = a.field_counts.authentication_results;
        a.results.push(AuthResult {
            authserv_id: authserv_id.to_owned(),
            position,
            methods: vec![AuthMethodResult {
                method,
                result,
                domain: domain.map(str::to_owned),
                identity: None,
            }],
        });
        a.field_counts.authentication_results = position.saturating_add(1);
        self
    }

    /// Adds a structured item.
    pub fn structured(mut self, item: StructuredItem) -> Self {
        self.message.rendered.facts.structured.push(item);
        self
    }

    /// Sets the spam summary.
    pub fn spam(mut self, spam: SpamSummary) -> Self {
        self.message.spam = spam;
        self
    }

    /// Sets the arrival.
    pub fn arrival(mut self, arrival: Arrival) -> Self {
        self.message.arrival = arrival;
        self
    }

    /// Sets the folder role.
    pub fn folder(mut self, folder: FolderRole) -> Self {
        self.message.arrival.folder = folder;
        self
    }

    /// Marks the message as backfill (`fresh == false`).
    pub fn backfill(mut self) -> Self {
        self.message.arrival.fresh = false;
        self
    }

    /// Sets the `Date` header, Unix seconds.
    pub fn date(mut self, unix_seconds: i64) -> Self {
        self.message.rendered.headers.date = Some(unix_seconds);
        self
    }

    /// The message.
    pub fn build(mut self) -> Message {
        self.message.rendered.text = self.text.join("\n");
        self.message
    }
}
