//! Builders shared by the reference extractor's tests. Invented senders, brands and values only.

#![allow(dead_code)]

use bento_extract::testing::aligned;
use bento_extract::{BookingScheme, Entity, EntityValue, Extractor, Prepared};
use bento_extract_refs::RefsExtractor;
use bento_input::{BlockRole, MessageInput, TextBlock};
use bento_lexicon::Lexicon;

pub const TABLE: &str = include_str!("../../data/refs.toml");

pub fn lexicon() -> &'static Lexicon {
    Lexicon::embedded().unwrap()
}

pub fn extractor() -> RefsExtractor {
    RefsExtractor::embedded().unwrap()
}

pub fn run(input: &MessageInput) -> Vec<Entity> {
    extractor().extract(&Prepared::new(input, lexicon()))
}

pub fn values(input: &MessageInput) -> Vec<EntityValue> {
    run(input).into_iter().map(|e| e.value).collect()
}

/// An aligned message from the invented shop with one block per line.
pub fn shop(text: &str) -> MessageInput {
    aligned("shop.example.com", "Your order", text)
}

/// A block with a role, as an HTML table cell or a heading would arrive.
pub fn cell(text: &str, role: BlockRole) -> TextBlock {
    TextBlock {
        text: text.to_string(),
        role,
        ..TextBlock::default()
    }
}

pub fn order(number: &str) -> EntityValue {
    EntityValue::OrderRef {
        number: number.to_string(),
    }
}

pub fn invoice(number: &str) -> EntityValue {
    EntityValue::InvoiceRef {
        number: number.to_string(),
    }
}

pub fn pnr(reference: &str) -> EntityValue {
    EntityValue::BookingRef {
        reference: reference.to_string(),
        scheme: BookingScheme::Pnr,
    }
}

pub fn booking(reference: &str) -> EntityValue {
    EntityValue::BookingRef {
        reference: reference.to_string(),
        scheme: BookingScheme::Generic,
    }
}

pub fn ticket(number: &str) -> EntityValue {
    EntityValue::TicketNumber {
        number: number.to_string(),
    }
}
