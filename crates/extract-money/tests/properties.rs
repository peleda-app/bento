//! The extractor never panics, is deterministic, keeps its caps and reports only amounts inside the
//! input, on random pieces, arbitrary text, the hostile corpus and every input cap at once.

use bento_extract::testing::{CANARY, hostile_corpus};
use bento_extract::{EntityValue, Extractor, Prepared, verify_entities};
use bento_extract_money::{MAX_ENTITIES, MoneyExtractor};
use bento_input::{MAX_BLOCKS, MAX_TEXT_BYTES, MessageInput, TextBlock, verify};
use bento_lexicon::Lexicon;
use proptest::prelude::*;
use unicode_normalization::UnicodeNormalization;

const PIECES: &[&str] = &[
    "Total",
    "Итого",
    "к оплате",
    "refund",
    "amount paid",
    "$",
    "€",
    "₽",
    "¥",
    "円",
    "US$",
    "C$",
    "EUR",
    "USD",
    "рублей",
    "dollars",
    "1",
    "12",
    "234",
    "1234",
    "007",
    "50",
    "５",
    "𝟒",
    "٤",
    ".",
    ",",
    "'",
    "\u{2019}",
    " ",
    "\u{a0}",
    "\u{202f}",
    "\n",
    "-",
    "−",
    "+",
    "#",
    "/",
    ":",
    "%",
    "https://",
    "©",
    "x",
    "ж",
];

fn piece_text() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::sample::select(PIECES), 0..60).prop_map(|p| p.concat())
}

fn any_text() -> impl Strategy<Value = String> {
    "\\PC{0,200}".prop_map(|s| s.nfc().collect())
}

fn input_of(subject: String, texts: Vec<String>) -> MessageInput {
    MessageInput {
        subject: subject.replace(['\n', '\r', '\t'], " "),
        blocks: texts
            .into_iter()
            .map(|text| TextBlock {
                text,
                ..TextBlock::default()
            })
            .collect(),
        ..MessageInput::default()
    }
}

fn check(input: &MessageInput) {
    if verify(input).is_err() {
        return;
    }
    let lexicon = Lexicon::embedded().unwrap();
    let extractor = MoneyExtractor::new(lexicon).unwrap();
    let prepared = Prepared::new(input, lexicon);
    let first = extractor.extract(&prepared);
    let second = extractor.extract(&prepared);
    assert!(first == second, "not deterministic");
    assert!(first.len() <= MAX_ENTITIES, "too many entities");
    assert!(
        verify_entities(input, &first).is_ok(),
        "entities do not verify"
    );
    for entity in &first {
        assert!(entity.grade.is_none(), "grade set");
        assert!(
            matches!(entity.value, EntityValue::Amount { .. }),
            "not an amount"
        );
    }
    let mut keys: Vec<(i64, String)> = first
        .iter()
        .filter_map(|e| match &e.value {
            EntityValue::Amount {
                minor, currency, ..
            } => Some((*minor, currency.clone())),
            _ => None,
        })
        .collect();
    let n = keys.len();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), n, "duplicate amounts");
    let _ = extractor.explain(&prepared);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn pieces_never_panic(subject in piece_text(), texts in proptest::collection::vec(piece_text(), 0..6)) {
        check(&input_of(subject, texts));
    }

    #[test]
    fn arbitrary_text_never_panics(subject in any_text(), texts in proptest::collection::vec(any_text(), 0..4)) {
        check(&input_of(subject, texts));
    }

    #[test]
    fn explain_never_carries_the_amount(whole in 1000u32..9999, cents in 10u32..99) {
        let text = format!("Total: ${whole}.{cents}\nRefund {whole},{cents} €");
        let input = input_of(String::new(), text.lines().map(str::to_string).collect());
        let lexicon = Lexicon::embedded().unwrap();
        let extractor = MoneyExtractor::new(lexicon).unwrap();
        let explained = format!("{:?}", extractor.explain(&Prepared::new(&input, lexicon)));
        prop_assert!(!explained.contains(&whole.to_string()));
    }
}

#[test]
fn hostile_corpus_and_canary() {
    let lexicon = Lexicon::embedded().unwrap();
    let extractor = MoneyExtractor::new(lexicon).unwrap();
    for input in hostile_corpus() {
        check(&input);
        let explained = format!("{:?}", extractor.explain(&Prepared::new(&input, lexicon)));
        assert!(!explained.contains(CANARY));
    }
}

#[test]
fn every_cap_at_once() {
    let unit = "Total: $1,234.56 € 12 ₽ 1.234,56 ";
    let per_block = MAX_TEXT_BYTES / MAX_BLOCKS;
    let text: String = unit.repeat(per_block / unit.len() + 1);
    let mut cut = per_block.min(text.len());
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let block = text.get(..cut).unwrap_or_default().to_string();
    let input = MessageInput {
        subject: "$1 ".repeat(300),
        blocks: (0..MAX_BLOCKS)
            .map(|_| TextBlock {
                text: block.clone(),
                ..TextBlock::default()
            })
            .collect(),
        ..MessageInput::default()
    };
    assert_eq!(verify(&input), Ok(()));
    check(&input);
}
