//! The extractor never panics, is deterministic, keeps its caps and reports only values present
//! at their location, on random pieces, arbitrary text, the hostile corpus and every cap at once.

mod common;

use bento_extract::testing::{CANARY, hostile_corpus};
use bento_extract::{
    Confidence, EntityKind, Extractor, MAX_EXTRACTOR_ENTITIES, Prepared, verify_entities,
};
use bento_extract_refs::{MAX_ANCHORS, MAX_PER_KIND};
use bento_input::{BlockRole, MessageInput, TextBlock, verify};
use common::{extractor, lexicon};
use proptest::prelude::*;
use unicode_normalization::UnicodeNormalization;

const PIECES: &[&str] = &[
    "Order number",
    "order #",
    "Номер заказа",
    "заказ №",
    "Bestellnummer",
    "订单号",
    "Booking reference",
    "PNR",
    "Код бронирования",
    "E-ticket number",
    "Ticket number",
    "Invoice no.",
    "Счёт №",
    "phone",
    "tracking",
    "promo code",
    "verification code",
    "EUR",
    "March",
    "ending in",
    "QX7T2B",
    "PLEASE",
    "48213907",
    "A-10442",
    "2027-03-14",
    "555",
    "2345678901",
    "1Z999AA10123456784",
    "４８２",
    "𝟒",
    "З",
    "https://",
    "www.",
    " ",
    " ",
    " ",
    "\n",
    ":",
    "#",
    "-",
    "+",
    ".",
    ",",
    "/",
    "(",
    "\u{a0}",
    "は",
    "is",
];

fn piece_text() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::sample::select(PIECES), 0..40).prop_map(|p| p.concat())
}

fn any_text() -> impl Strategy<Value = String> {
    "\\PC{0,200}".prop_map(|s| s.nfc().collect())
}

fn input_of(subject: String, texts: Vec<String>, flags: Vec<u8>) -> MessageInput {
    let blocks = texts
        .into_iter()
        .zip(flags.into_iter().chain(std::iter::repeat(0)))
        .map(|(text, flag)| TextBlock {
            text,
            role: if flag == 3 {
                BlockRole::Quote
            } else {
                BlockRole::TableCell
            },
            below_forward: flag == 1,
            in_footer: flag == 2,
            ..TextBlock::default()
        })
        .collect();
    MessageInput {
        subject,
        blocks,
        ..MessageInput::default()
    }
}

fn check(input: &MessageInput) -> Result<(), TestCaseError> {
    prop_assume!(verify(input).is_ok());
    let prepared = Prepared::new(input, lexicon());
    let first = extractor().extract(&prepared);
    prop_assert_eq!(&first, &extractor().extract(&prepared));
    prop_assert!(first.len() <= MAX_EXTRACTOR_ENTITIES);
    prop_assert_eq!(verify_entities(input, &first), Ok(()));
    for kind in [
        EntityKind::OrderRef,
        EntityKind::BookingRef,
        EntityKind::TicketNumber,
        EntityKind::InvoiceRef,
    ] {
        prop_assert!(first.iter().filter(|e| e.kind() == kind).count() <= MAX_PER_KIND);
    }
    for entity in &first {
        prop_assert!(entity.confidence <= Confidence::Likely);
        prop_assert!(entity.grade.is_none());
        prop_assert!(entity.extractor == "refs");
    }
    prop_assert_eq!(
        extractor().explain(&prepared),
        extractor().explain(&prepared)
    );
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(384))]

    #[test]
    fn pieces_never_panic(
        subject in piece_text(),
        texts in proptest::collection::vec(piece_text(), 0..6),
        flags in proptest::collection::vec(0u8..5, 0..6),
    ) {
        let subject: String = subject.replace('\n', " ");
        check(&input_of(subject, texts, flags))?;
    }

    #[test]
    fn arbitrary_text_never_panics(
        subject in "\\PC{0,80}",
        texts in proptest::collection::vec(any_text(), 0..4),
    ) {
        let subject: String = subject.nfc().collect();
        check(&input_of(subject, texts, Vec::new()))?;
    }
}

#[test]
fn hostile_corpus_runs_and_explains_nothing_of_it() {
    for input in hostile_corpus() {
        let prepared = Prepared::new(&input, lexicon());
        let found = extractor().extract(&prepared);
        assert_eq!(verify_entities(&input, &found), Ok(()));
        let printed = format!("{:?}", extractor().explain(&prepared));
        assert!(!printed.contains(CANARY));
        assert!(!printed.contains("482913"));
    }
}

#[test]
fn every_cap_at_once_stays_bounded() {
    let unit = "Order number 48213907 Booking reference QX7T2B code QX7T2B Ticket number 555 2345678901 www.x ";
    let block: String = unit.repeat(bento_input::MAX_BLOCK_BYTES / unit.len());
    let blocks: Vec<TextBlock> = (0..bento_input::MAX_TEXT_BYTES / block.len())
        .map(|_| TextBlock {
            text: block.clone(),
            ..TextBlock::default()
        })
        .collect();
    let input = MessageInput {
        subject: "Order number 1 ".repeat(60).trim_end().to_string(),
        blocks,
        ..MessageInput::default()
    };
    assert_eq!(verify(&input), Ok(()));
    let prepared = Prepared::new(&input, lexicon());
    let found = extractor().extract(&prepared);
    assert!(found.len() <= MAX_EXTRACTOR_ENTITIES);
    assert_eq!(verify_entities(&input, &found), Ok(()));
    let steps = extractor().explain(&prepared);
    assert!(steps.iter().any(|s| s.rule == "anchors_capped"));
    assert!(steps.iter().filter(|s| s.rule == "anchor").count() <= MAX_ANCHORS);
}

#[test]
fn distinct_values_up_to_the_kind_cap() {
    let text = (0..40)
        .map(|i| format!("Order number {:08}", 10_000_000 + i))
        .collect::<Vec<_>>()
        .join("\n");
    let input = MessageInput {
        blocks: text
            .lines()
            .map(|l| TextBlock {
                text: l.to_string(),
                ..TextBlock::default()
            })
            .collect(),
        ..MessageInput::default()
    };
    let found = extractor().extract(&Prepared::new(&input, lexicon()));
    assert_eq!(found.len(), MAX_PER_KIND);
}
