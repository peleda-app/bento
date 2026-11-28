#![allow(dead_code)]

use bento_input::{MessageInput, Sender, SenderAuth, SpamBucket, TextBlock, Trust};

pub fn aligned(subject: &str, text: &str) -> MessageInput {
    MessageInput {
        subject: subject
            .chars()
            .filter(|c| !c.is_control())
            .take(200)
            .collect(),
        blocks: vec![TextBlock {
            text: text.to_string(),
            ..Default::default()
        }],
        sender: Sender {
            address: Some("anna@example.com".into()),
            display_name: Some("Anna Petrova".into()),
            domain: Some("example.com".into()),
            registrable_domain: Some("example.com".into()),
            ..Default::default()
        },
        auth: SenderAuth {
            trust: Trust::Aligned {
                domain: "example.com".into(),
            },
            dkim_pass_domains: vec!["example.com".into()],
            spam: SpamBucket::Clean,
        },
        fresh: true,
        ..Default::default()
    }
}

pub fn check(out: &bento_events::Proposals) {
    assert!(out.proposals.len() <= bento_events::MAX_PROPOSALS);
    if out.withheld.is_some() {
        assert!(out.proposals.is_empty());
    }
    for p in &out.proposals {
        assert!(!p.title.is_empty());
        assert!(p.title.chars().count() <= bento_events::MAX_TITLE_CHARS);
        assert_eq!(p.key.len(), 16);
        if p.source == bento_events::Source::Text {
            assert!(p.confidence <= bento_events::Confidence::Likely);
        }
    }
}
