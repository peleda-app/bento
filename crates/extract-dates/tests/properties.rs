//! The extractor never panics, is deterministic, keeps its caps and reports only valid dates, on
//! random pieces, arbitrary text, the hostile corpus and every input cap at once; every valid
//! date written in every supported form is read back exactly.

use bento_extract::testing::{CANARY, hostile_corpus, message};
use bento_extract::{EntityValue, Extractor, LocalDateTime, Prepared, verify_entities};
use bento_extract_dates::{DateExtractor, MAX_ENTITIES};
use bento_input::{MAX_BLOCKS, MAX_TEXT_BYTES, MessageInput, TextBlock, verify};
use bento_lexicon::Lexicon;
use proptest::prelude::*;
use unicode_normalization::UnicodeNormalization;

const PIECES: &[&str] = &[
    "2027",
    "1999",
    "03",
    "5",
    "12",
    "31",
    "13",
    "-",
    "/",
    ".",
    ":",
    ",",
    " ",
    "\u{a0}",
    "\n",
    "March",
    "марта",
    "Mar",
    "May",
    "年",
    "月",
    "日",
    "년",
    "월",
    "일",
    "Friday",
    "пт",
    "at",
    "в",
    "14:30",
    "2 pm",
    "UTC",
    "+03:00",
    "Z",
    "T",
    "valid until",
    "оплатить до",
    "order number",
    "#",
    "https://",
    "©",
    "５",
    "𝟓",
    "٥",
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

fn extractor() -> DateExtractor {
    DateExtractor::new(Lexicon::embedded().unwrap()).unwrap()
}

fn values(input: &MessageInput) -> Vec<LocalDateTime> {
    let prepared = Prepared::new(input, Lexicon::embedded().unwrap());
    extractor()
        .extract(&prepared)
        .into_iter()
        .filter_map(|e| match e.value {
            EntityValue::DateTime { value, .. } => Some(value),
            _ => None,
        })
        .collect()
}

fn check(input: &MessageInput) {
    if verify(input).is_err() {
        return;
    }
    let lexicon = Lexicon::embedded().unwrap();
    let extractor = extractor();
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
        let EntityValue::DateTime { value, .. } = &entity.value else {
            panic!("not a date");
        };
        assert!((1900..=2199).contains(&value.year), "year out of range");
    }
    let _ = extractor.explain(&prepared);
}

fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        2 if (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400) => {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const MONTHS_RU: [&str; 12] = [
    "января",
    "февраля",
    "марта",
    "апреля",
    "мая",
    "июня",
    "июля",
    "августа",
    "сентября",
    "октября",
    "ноября",
    "декабря",
];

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
    fn every_valid_date_reads_back(year in 1900u16..=2199, month in 1u8..=12, day_seed in 0u8..31, form in 0usize..6) {
        let day = day_seed % days_in_month(year, month) + 1;
        let i = usize::from(month - 1);
        let text = match form {
            0 => format!("On {year:04}-{month:02}-{day:02} we go"),
            1 => format!("On {day:02}.{month:02}.{year} we go"),
            2 => format!("On {day} {} {year} we go", MONTHS[i]),
            3 => format!("On {} {day}, {year} we go", MONTHS[i]),
            4 => format!("В {day} {} {year} г.", MONTHS_RU[i]),
            _ => format!("于{year}年{month}月{day}日"),
        };
        let expected = LocalDateTime { year, month, day, time: None };
        prop_assert_eq!(values(&message("", &text)), vec![expected]);
    }

    #[test]
    fn invalid_days_give_nothing(year in 1900u16..=2199, month in 1u8..=12) {
        let day = days_in_month(year, month) + 1;
        let text = format!("On {day:02}.{month:02}.{year} and {year:04}-{month:02}-{day:02}");
        prop_assert!(values(&message("", &text)).is_empty());
    }

    #[test]
    fn explain_never_carries_the_date(year in 2030u16..2099, month in 1u8..=12, day in 13u8..=28) {
        let text = format!("Valid until {day} {} {year} at 18:47", MONTHS[usize::from(month - 1)]);
        let input = message(&format!("Trip {day:02}.{month:02}.{year}"), &text);
        let prepared = Prepared::new(&input, Lexicon::embedded().unwrap());
        let explained = format!("{:?}", extractor().explain(&prepared));
        prop_assert!(!explained.contains(&year.to_string()));
        prop_assert!(!explained.contains("18:47"));
    }
}

#[test]
fn hostile_corpus_and_canary() {
    let lexicon = Lexicon::embedded().unwrap();
    for input in hostile_corpus() {
        check(&input);
        let explained = format!("{:?}", extractor().explain(&Prepared::new(&input, lexicon)));
        assert!(!explained.contains(CANARY));
    }
}

#[test]
fn every_cap_at_once() {
    let unit = "Fri, 5 March 2027 at 14:30 UTC+3; 05.03.2027 03/04/2027 2027年3月5日 ";
    let per_block = MAX_TEXT_BYTES / MAX_BLOCKS;
    let text: String = unit.repeat(per_block / unit.len() + 1);
    let mut cut = per_block.min(text.len());
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let block = text.get(..cut).unwrap_or_default().to_string();
    let input = MessageInput {
        subject: "May ".repeat(200),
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
