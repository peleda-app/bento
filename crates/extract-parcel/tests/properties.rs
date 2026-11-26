//! The extractor never panics, is deterministic, keeps its caps and reports only values present
//! at their location, on random and adversarial inputs.

use bento_extract::testing::{CANARY, hostile_corpus};
use bento_extract::{Extractor, Prepared, verify_entities};
use bento_extract_parcel::{MAX_ENTITIES, ParcelExtractor};
use bento_input::{Link, MessageInput, TextBlock, verify};
use bento_lexicon::Lexicon;
use proptest::prelude::*;
use unicode_normalization::UnicodeNormalization;

const PIECES: &[&str] = &[
    "Tracking number",
    "трек-номер",
    "运单号",
    "UPS",
    "FedEx",
    "order",
    "card",
    "Call",
    "IBAN",
    "1Z",
    "999",
    "AA1",
    "01",
    "2345",
    "6784",
    "RA",
    "123",
    "456",
    "785",
    "RU",
    "4738291051",
    "798530184721",
    "14102081078442",
    "9400",
    "1118",
    "４７３８",
    "𝟒",
    "https://",
    "www.",
    " ",
    " ",
    " ",
    "\n",
    "-",
    "+",
    "(",
    ".",
    ",",
    ":",
    "\u{a0}",
    "ж",
    "é",
];

fn piece_text() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::sample::select(PIECES), 0..60).prop_map(|p| p.concat())
}

fn any_text() -> impl Strategy<Value = String> {
    "\\PC{0,200}".prop_map(|s| s.nfc().collect())
}

fn input_of(texts: Vec<String>, flags: Vec<(bool, bool)>, href: String) -> MessageInput {
    let blocks: Vec<TextBlock> = texts
        .into_iter()
        .zip(flags.into_iter().chain(std::iter::repeat((false, false))))
        .map(|(text, (below_forward, in_footer))| TextBlock {
            text,
            below_forward,
            in_footer,
            ..TextBlock::default()
        })
        .collect();
    let link = Link {
        href: Some(format!("https://shop.example.com/t/{href}")),
        host: Some("shop.example.com".into()),
        text: "Track package".into(),
        block: (!blocks.is_empty()).then_some(0),
        ..Link::default()
    };
    MessageInput {
        subject: "Your parcel".into(),
        blocks,
        links: vec![link],
        ..MessageInput::default()
    }
}

fn check(input: &MessageInput) -> Result<(), TestCaseError> {
    prop_assume!(verify(input).is_ok());
    let lexicon = Lexicon::embedded().unwrap();
    let extractor = ParcelExtractor::new(lexicon).unwrap();
    let prepared = Prepared::new(input, lexicon);
    let first = extractor.extract(&prepared);
    let again = ParcelExtractor::embedded()
        .unwrap()
        .extract(&Prepared::new(input, lexicon));
    prop_assert_eq!(&first, &again);
    prop_assert!(first.len() <= MAX_ENTITIES);
    prop_assert!(
        first
            .iter()
            .all(|e| e.grade.is_none() && e.extractor == "parcel")
    );
    prop_assert_eq!(verify_entities(input, &first), Ok(()));
    let explained = extractor.explain(&prepared);
    prop_assert_eq!(&explained, &extractor.explain(&prepared));
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn pieces_never_panic(
        texts in proptest::collection::vec(piece_text(), 0..6),
        flags in proptest::collection::vec(any::<(bool, bool)>(), 0..6),
        href in "[0-9A-Z]{0,24}",
    ) {
        check(&input_of(texts, flags, href))?;
    }

    #[test]
    fn arbitrary_text_never_panics(
        texts in proptest::collection::vec(any_text(), 0..4),
        href in "[0-9A-Za-z]{0,24}",
    ) {
        check(&input_of(texts, Vec::new(), href))?;
    }
}

#[test]
fn hostile_corpus_runs_and_explains_nothing_of_it() {
    let lexicon = Lexicon::embedded().unwrap();
    let extractor = ParcelExtractor::new(lexicon).unwrap();
    for input in hostile_corpus() {
        let prepared = Prepared::new(&input, lexicon);
        let found = extractor.extract(&prepared);
        assert_eq!(verify_entities(&input, &found), Ok(()));
        let printed = format!("{:?}", extractor.explain(&prepared));
        assert!(!printed.contains(CANARY));
        assert!(!printed.contains("1Z999AA10123456784"));
    }
}

#[test]
fn every_cap_at_once_stays_bounded() {
    let unit = "Tracking 4738291051 card +1Z999AA10123456784 RA 123 456 785 RU www.x ";
    let block: String = unit.repeat(bento_input::MAX_BLOCK_BYTES / unit.len());
    let blocks: Vec<TextBlock> = (0..bento_input::MAX_TEXT_BYTES / block.len())
        .map(|_| TextBlock {
            text: block.clone(),
            ..TextBlock::default()
        })
        .collect();
    let long = "4738291051".repeat(bento_input::MAX_URL_BYTES / 10 - 4);
    let links: Vec<Link> = (0..bento_input::MAX_LINKS)
        .map(|i| Link {
            href: Some(format!(
                "https://x.example.com/{}",
                &long[..long.len() - (i % 7)]
            )),
            host: Some("x.example.com".into()),
            text: "Track package".into(),
            ..Link::default()
        })
        .collect();
    let input = MessageInput {
        blocks,
        links,
        ..MessageInput::default()
    };
    assert_eq!(verify(&input), Ok(()));
    let lexicon = Lexicon::embedded().unwrap();
    let extractor = ParcelExtractor::new(lexicon).unwrap();
    let prepared = Prepared::new(&input, lexicon);
    let found = extractor.extract(&prepared);
    assert!(found.len() <= MAX_ENTITIES);
    assert_eq!(verify_entities(&input, &found), Ok(()));
}
