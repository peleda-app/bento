//! Helpers shared by the integration tests: invented senders, header sets, hand-built entities
//! and one call that classifies and combines. Invented brands and numbers only.

#![allow(dead_code)]

use bento_classify::{ClassVote, Classifier, Combined, Gates, combine};
use bento_classify_rules::RulesClassifier;
use bento_extract::testing::message;
use bento_extract::{Confidence, Entity, EntityValue, Location, Prepared, Provenance};
use bento_input::{HeaderSignal, MessageInput, Sender, TextBlock};
use bento_lexicon::Lexicon;
use bento_taxonomy::Taxonomy;

pub fn lexicon() -> &'static Lexicon {
    Lexicon::embedded().unwrap()
}

pub fn taxonomy() -> &'static Taxonomy {
    Taxonomy::embedded().unwrap()
}

pub fn classifier() -> RulesClassifier {
    RulesClassifier::embedded().unwrap()
}

pub fn votes(input: &MessageInput, entities: &[Entity]) -> Vec<ClassVote> {
    classifier().classify(&Prepared::new(input, lexicon()), entities)
}

/// Classifies and combines with the gates the input itself establishes (no impersonation).
pub fn combined(input: &MessageInput, entities: &[Entity]) -> Combined {
    combine(
        taxonomy(),
        &votes(input, entities),
        Gates::for_input(input, false),
    )
}

/// The primary class id after [`combined`].
pub fn primary(input: &MessageInput, entities: &[Entity]) -> String {
    combined(input, entities).primary.class.as_str().to_string()
}

/// Every class of the combined result, primary first.
pub fn classes(c: &Combined) -> Vec<String> {
    std::iter::once(&c.primary)
        .chain(&c.secondary)
        .map(|r| r.class.as_str().to_string())
        .collect()
}

/// Adds header signals.
pub fn with(mut input: MessageInput, signals: &[HeaderSignal]) -> MessageInput {
    for s in signals {
        input.header.insert(*s);
    }
    input
}

/// The headers of a bulk sender through a mail service provider.
pub const BULK: &[HeaderSignal] = &[
    HeaderSignal::Unsubscribe,
    HeaderSignal::UnsubscribePost,
    HeaderSignal::Esp,
    HeaderSignal::FeedbackId,
];

/// The headers of a discussion mailing list.
pub const LIST: &[HeaderSignal] = &[
    HeaderSignal::ListId,
    HeaderSignal::ListPost,
    HeaderSignal::Unsubscribe,
    HeaderSignal::PrecedenceBulk,
];

/// A message from a person at `example.org`: no headers, no trust established.
pub fn person(subject: &str, body: &str) -> MessageInput {
    let mut input = message(subject, body);
    input.sender = Sender {
        address: Some("alex@example.org".into()),
        display_name: Some("Alex".into()),
        domain: Some("example.org".into()),
        registrable_domain: Some("example.org".into()),
        reply_to_domain: None,
        return_path_domain: None,
    };
    input
}

/// A person's reply: `In-Reply-To` present.
pub fn reply(subject: &str, body: &str) -> MessageInput {
    with(person(subject, body), &[HeaderSignal::Reply])
}

/// Sets the flags of blocks `from..` to footer.
pub fn footer_from(mut input: MessageInput, from: usize) -> MessageInput {
    for block in input.blocks.iter_mut().skip(from) {
        block.in_footer = true;
    }
    input
}

/// Appends blocks below a forward marker and sets the marker header.
pub fn forward(mut input: MessageInput, lines: &[&str]) -> MessageInput {
    for line in lines {
        input.blocks.push(TextBlock {
            text: (*line).to_string(),
            below_forward: true,
            ..TextBlock::default()
        });
    }
    input.header.insert(HeaderSignal::ForwardMarker);
    input
}

/// An entity found in block `block`, characters `start..end` (the caller keeps the value there).
pub fn in_block(
    value: EntityValue,
    confidence: Confidence,
    block: u32,
    start: u32,
    end: u32,
) -> Entity {
    Entity {
        value,
        confidence,
        score: match confidence {
            Confidence::Possible => 400,
            Confidence::Likely => 800,
            Confidence::Certain => 950,
        },
        grade: None,
        provenance: Provenance::Text,
        location: Location::Block { block, start, end },
        evidence: vec!["test".into()],
        extractor: "test".into(),
    }
}

/// A one-time code entity in block `block`.
pub fn code(
    code: &str,
    purpose: bento_extract::CodePurpose,
    confidence: Confidence,
    block: u32,
    start: u32,
) -> Entity {
    let end = start + code.chars().count() as u32;
    in_block(
        EntityValue::OneTimeCode {
            code: code.into(),
            purpose,
            origin: None,
            expires_in_secs: None,
        },
        confidence,
        block,
        start,
        end,
    )
}
