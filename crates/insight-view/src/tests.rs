use proptest::prelude::*;
use rinse_doc_model::{Align, Block, Inline, Style};
use rinse_mail::facts::HeaderSignal;

use crate::testing::MessageBuilder;
use crate::{SegmentKind, caps};

#[test]
fn block_indices_follow_layout_numbering() {
    let m = MessageBuilder::new()
        .from(None, "shop@example.com")
        .paragraph("first")
        .quote("quoted text")
        .table_row(&["a", "b"])
        .forward_marker()
        .paragraph("after forward")
        .footer()
        .paragraph("© footer")
        .build();
    let view = m.view();
    let s = view.segments();
    let blocks: Vec<u32> = s.iter().map(|s| s.block).collect();
    assert_eq!(blocks, [0, 2, 4, 5, 6, 7, 8]);
    assert!(s[1].quoted);
    assert!(s[2].in_table && s[3].in_table);
    assert!(!s[4].forwarded, "the marker itself is not forwarded");
    assert!(s[5].forwarded);
    assert!(s[6].footer && !s[5].footer);
    assert!(s[0].is_main());
}

#[test]
fn sender_needs_exactly_one_from() {
    let one = MessageBuilder::new()
        .from(Some("Bank"), "Alerts@Bank.Example.com")
        .build();
    let view = one.view();
    let sender = view.sender().unwrap();
    assert_eq!(sender.address, "alerts@bank.example.com");
    assert_eq!(sender.registrable.as_deref(), Some("example.com"));
    let two_fields = MessageBuilder::new()
        .from(None, "a@example.com")
        .extra_from_field("b@example.org")
        .build();
    assert!(two_fields.view().sender().is_none());
    let two_addresses = MessageBuilder::new()
        .from(None, "a@example.com")
        .extra_from_address("b@example.org")
        .build();
    assert!(two_addresses.view().sender().is_none());
    let none = MessageBuilder::new().build();
    assert!(none.view().sender().is_none());
}

#[test]
fn links_carry_spans_and_placement() {
    let m = MessageBuilder::new()
        .button("Verify email", "https://example.com/verify?t=1")
        .footer()
        .link("Unsubscribe", "https://example.com/u")
        .build();
    let view = m.view();
    assert_eq!(view.links().len(), 2);
    assert!(view.links()[0].placement.button_like);
    assert!(view.links()[1].placement.in_footer);
    let span = view.segments()[0].links[0];
    assert_eq!(span.link, Some(0));
    assert_eq!(
        &view.segments()[0].text[span.start..span.end],
        "Verify email"
    );
}

#[test]
fn emphasis_from_bold_and_headings() {
    let m = MessageBuilder::new()
        .bold("123456")
        .heading("Title")
        .paragraph("plain")
        .build();
    let view = m.view();
    let s = view.segments();
    assert!(s[0].emphasis && s[1].emphasis && !s[2].emphasis);
    assert_eq!(s[1].kind, SegmentKind::Heading);
}

#[test]
fn oversized_text_is_cut_on_a_char_boundary() {
    let big = "ж".repeat(caps::MAX_TEXT_BYTES);
    let m = MessageBuilder::new()
        .paragraph(&big)
        .paragraph("more")
        .build();
    let view = m.view();
    assert!(view.truncation().text);
    assert!(view.text_bytes() <= caps::MAX_TEXT_BYTES);
    assert_eq!(view.segments().len(), 1);
}

#[test]
fn block_walk_stops_at_the_cap() {
    let mut b = MessageBuilder::new();
    for i in 0..(caps::MAX_BLOCKS + 10) {
        b = b.paragraph(&format!("p{i}"));
    }
    let m = b.build();
    let view = m.view();
    assert!(view.truncation().blocks);
    assert_eq!(view.segments().len(), caps::MAX_BLOCKS);
}

#[test]
fn deep_inline_nesting_is_bounded() {
    let mut m = MessageBuilder::new().build();
    let href = rinse_doc_model::SafeUrl::new("https://example.com/", 100).unwrap();
    let mut inline = Inline::Text {
        text: "deep".into(),
        style: Style::default(),
    };
    for _ in 0..500 {
        inline = Inline::Link {
            href: href.clone(),
            inlines: vec![inline],
        };
    }
    m.rendered.body.blocks.push(Block::Paragraph {
        align: Align::Start,
        inlines: vec![inline],
    });
    let view = m.view();
    assert!(view.segments().is_empty() || view.segments()[0].text.len() <= 4);
}

#[test]
fn inconsistent_facts_never_panic() {
    let mut m = MessageBuilder::new()
        .link("a", "https://example.com/a")
        .signals(&[HeaderSignal::ListId])
        .build();
    m.rendered.facts.layout.links.clear();
    m.rendered.facts.layout.forward_at = Some(u32::MAX);
    m.rendered.facts.layout.footer_at = Some(0);
    let view = m.view();
    assert_eq!(view.links()[0].placement, Default::default());
    assert!(view.segments()[0].footer);
}

proptest! {
    #[test]
    fn any_text_builds_a_bounded_view(texts in proptest::collection::vec(".{0,200}", 0..20)) {
        let mut b = MessageBuilder::new();
        for t in &texts {
            b = b.paragraph(t);
        }
        let m = b.build();
        let view = m.view();
        prop_assert!(view.text_bytes() <= caps::MAX_TEXT_BYTES);
        for s in view.segments() {
            for l in &s.links {
                prop_assert!(l.end <= s.text.len());
            }
        }
    }
}
