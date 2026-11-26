#![allow(clippy::indexing_slicing)]

use bento_extract::testing::message;
use bento_extract::{
    Confidence, DateRole, Entity, EntityValue, Extractor, LocalDateTime, Location, Prepared,
};
use bento_input::{BlockRole, MessageInput, TextBlock};
use bento_lexicon::{Concept, Lang, Lexicon};

use crate::data::{Data, SOURCE};
use crate::{DateExtractor, SCORE_PLAIN, SCORE_ROLE};

type Value = (LocalDateTime, Option<String>, DateRole);

fn lexicon() -> &'static Lexicon {
    Lexicon::embedded().unwrap()
}

fn extractor() -> DateExtractor {
    DateExtractor::new(lexicon()).unwrap()
}

fn run(input: &MessageInput) -> Vec<Entity> {
    extractor().extract(&Prepared::new(input, lexicon()))
}

fn dates(input: &MessageInput) -> Vec<Value> {
    run(input)
        .into_iter()
        .filter_map(|e| match e.value {
            EntityValue::DateTime { value, zone, role } => Some((value, zone, role)),
            _ => None,
        })
        .collect()
}

fn body(text: &str) -> Vec<Value> {
    dates(&message("", text))
}

fn d(year: u16, month: u8, day: u8) -> LocalDateTime {
    LocalDateTime {
        year,
        month,
        day,
        time: None,
    }
}

fn dt(year: u16, month: u8, day: u8, hour: u8, minute: u8) -> LocalDateTime {
    LocalDateTime {
        time: Some((hour, minute)),
        ..d(year, month, day)
    }
}

fn one(value: LocalDateTime) -> Vec<Value> {
    vec![(value, None, DateRole::Unknown)]
}

fn zoned(value: LocalDateTime, zone: &str) -> Vec<Value> {
    vec![(value, Some(zone.to_string()), DateRole::Unknown)]
}

fn none() -> Vec<Value> {
    Vec::new()
}

#[test]
fn embedded_table_parses() {
    let data = Data::parse(SOURCE).unwrap();
    assert_eq!(data.hash.len(), 12);
    assert_eq!(data.months.get(&(Lang::En, "sept".into())), Some(&9));
    assert_eq!(data.weekdays.get(&(Lang::Ru, "пт".into())), Some(&5));
    assert!(data.zones.contains("MSK"));
    assert!(data.offsets.contains("UTC"));
}

#[test]
fn every_lexicon_month_and_weekday_is_numbered() {
    let data = Data::parse(SOURCE).unwrap();
    for &lang in Lang::ALL {
        for phrase in lexicon().phrases(Concept::Month, lang) {
            if matches!(phrase, "年" | "月" | "년" | "월") {
                continue;
            }
            assert!(
                data.months.contains_key(&(lang, phrase.to_string())),
                "a month phrase of {} has no number",
                lang.code()
            );
        }
        for phrase in lexicon().phrases(Concept::Weekday, lang) {
            assert!(
                data.weekdays.contains_key(&(lang, phrase.to_string())),
                "a weekday phrase of {} has no number",
                lang.code()
            );
        }
    }
    for (lang, phrase) in data.months.keys() {
        assert!(
            lexicon()
                .phrases(Concept::Month, *lang)
                .any(|p| p == phrase),
            "a numbered month is not a lexicon phrase"
        );
    }
    for (lang, phrase) in data.weekdays.keys() {
        assert!(
            lexicon()
                .phrases(Concept::Weekday, *lang)
                .any(|p| p == phrase),
            "a numbered weekday is not a lexicon phrase"
        );
    }
}

#[test]
fn broken_tables_are_refused_by_rule() {
    let good = SOURCE;
    let cases: Vec<(String, &str)> = vec![
        ("x".into(), "dates_syntax"),
        (
            good.replace("bento-dates/2", "bento-dates/9"),
            "dates_format",
        ),
        (good.replace("\"may\" = 5", "\"may\" = 13"), "month"),
        (good.replace("\"may\" = 5", "\"May\" = 5"), "month"),
        (good.replace("\"sun\" = 7", "\"sun\" = 8"), "weekday"),
        (good.replace("[months.tr]", "[months.xx]"), "language"),
        (
            good.replace("\"UTC\", \"GMT\", \"CET\"", "\"utc\", \"GMT\", \"CET\""),
            "zone",
        ),
        (
            good.replace("offsets = [\"UTC\", \"GMT\"]", "offsets = [\"XYZ\"]"),
            "zone_offset",
        ),
        (
            good.replace("\"мск\" = \"MSK\"", "\"мск\" = \"XXX\""),
            "zone_alias",
        ),
        (
            good.replace("en = [\"at\"]", "en = [\"at 1\"]"),
            "connector",
        ),
        (good.replace("\"wrote:\", ", "\"\", "), "attribution"),
        (
            format!("{good}\n[forward]\nmarkers = [\"original message\"]\n"),
            "dates_syntax",
        ),
    ];
    for (table, rule) in cases {
        let err = Data::parse(&table).unwrap_err();
        assert_eq!(err.to_string(), format!("extractor table: {rule}"));
    }
}

#[test]
fn version_names_algorithm_table_and_lexicon() {
    let version = extractor().version();
    let parts: Vec<&str> = version.split('+').collect();
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0], crate::ALGORITHM.to_string());
    assert_eq!(parts[1].len(), 12);
    assert_eq!(parts[2], lexicon().version());
    let other = DateExtractor::with_table(
        &SOURCE.replace("en = [\"at\"]", "en = [\"at\", \"on\"]"),
        lexicon(),
    )
    .unwrap();
    assert_ne!(other.version(), version);
}

#[test]
fn year_first_numeric_dates() {
    assert_eq!(body("Created 2027-03-05."), one(d(2027, 3, 5)));
    assert_eq!(body("Created 2027/03/05."), one(d(2027, 3, 5)));
    assert_eq!(body("Created 2027.03.05."), one(d(2027, 3, 5)));
    assert_eq!(body("Created 2027-3-5."), none());
    assert_eq!(body("Created 2027-02-30."), none());
    assert_eq!(body("Created 2028-02-29."), one(d(2028, 2, 29)));
    assert_eq!(body("Created 2027-13-01."), none());
    assert_eq!(body("Created 2427-03-05."), none());
}

#[test]
fn dotted_dates_are_day_first() {
    assert_eq!(body("Termin am 05.03.2027"), one(d(2027, 3, 5)));
    assert_eq!(body("Termin am 5.3.2027"), one(d(2027, 3, 5)));
    assert_eq!(body("Termin am 05.13.2027"), none());
    assert_eq!(body("Termin am 31.04.2027"), none());
}

#[test]
fn slash_dates_settled_by_shape() {
    assert_eq!(body("Due 25/03/2027"), one(d(2027, 3, 25)));
    assert_eq!(body("Due 03/25/2027"), one(d(2027, 3, 25)));
    assert_eq!(body("Due 05/05/2027"), one(d(2027, 5, 5)));
    assert_eq!(body("Due 13/13/2027"), none());
}

#[test]
fn ambiguous_slash_dates_give_nothing_without_a_hint() {
    assert_eq!(body("See you 03/04/2027"), none());
    assert_eq!(body("See you 03-04-2027"), none());
}

#[test]
fn a_weekday_settles_the_order() {
    assert_eq!(body("Thursday, 03/04/2027"), one(d(2027, 3, 4)));
    assert_eq!(body("Saturday, 03/04/2027"), one(d(2027, 4, 3)));
    assert_eq!(body("Sunday, 03/04/2027"), none());
    assert_eq!(body("Thu 01/07/2027"), none());
}

#[test]
fn another_date_settles_the_order() {
    assert_eq!(
        body("Booked 12/25/2026, travel 03/04/2027"),
        vec![
            (d(2026, 12, 25), None, DateRole::Unknown),
            (d(2027, 3, 4), None, DateRole::Unknown)
        ]
    );
    assert_eq!(
        body("Booked 25/12/2026, travel 03/04/2027"),
        vec![
            (d(2026, 12, 25), None, DateRole::Unknown),
            (d(2027, 4, 3), None, DateRole::Unknown)
        ]
    );
    assert_eq!(
        body("Booked 25/12/2026 and 12/26/2026, travel 03/04/2027"),
        vec![
            (d(2026, 12, 25), None, DateRole::Unknown),
            (d(2026, 12, 26), None, DateRole::Unknown)
        ]
    );
}

#[test]
fn a_day_first_language_settles_the_order() {
    assert_eq!(
        dates(&message(
            "Ваш заказ",
            "Спасибо за заказ\nДоставка 03/04/2027"
        )),
        one(d(2027, 4, 3))
    );
    assert_eq!(
        dates(&message(
            "Your order",
            "Thank you for your order\nDelivery 03/04/2027"
        )),
        none()
    );
}

#[test]
fn month_names_day_first() {
    assert_eq!(body("Departs 5 March 2027"), one(d(2027, 3, 5)));
    assert_eq!(body("Departs 5th March 2027"), one(d(2027, 3, 5)));
    assert_eq!(body("Departs 5th of March, 2027"), one(d(2027, 3, 5)));
    assert_eq!(body("Departs 05 Mar 2027"), one(d(2027, 3, 5)));
    assert_eq!(body("Departs 05-Mar-2027"), one(d(2027, 3, 5)));
    assert_eq!(body("Вылет 5 марта 2027 г."), one(d(2027, 3, 5)));
    assert_eq!(body("Вылет 5 марта 2027г."), one(d(2027, 3, 5)));
    assert_eq!(body("Abflug am 5. März 2027"), one(d(2027, 3, 5)));
    assert_eq!(body("Départ le 1er mars 2027"), one(d(2027, 3, 1)));
    assert_eq!(body("Salida el 5 de marzo de 2027"), one(d(2027, 3, 5)));
    assert_eq!(body("Partenza il 5 marzo 2027"), one(d(2027, 3, 5)));
    assert_eq!(body("Wylot 5 marca 2027"), one(d(2027, 3, 5)));
    assert_eq!(body("Kalkış 5 Mart 2027"), one(d(2027, 3, 5)));
}

#[test]
fn month_names_month_first() {
    assert_eq!(body("Departs March 5, 2027"), one(d(2027, 3, 5)));
    assert_eq!(body("Departs Mar. 5, 2027"), one(d(2027, 3, 5)));
    assert_eq!(body("Departs March 5th, 2027"), one(d(2027, 3, 5)));
    assert_eq!(body("Departs Mar 5 2027"), one(d(2027, 3, 5)));
}

#[test]
fn month_names_need_a_day_and_a_year() {
    assert_eq!(body("Departs 5 March"), none());
    assert_eq!(body("Departs March 2027"), none());
    assert_eq!(body("Departs March 5"), none());
    assert_eq!(body("You may 2027"), none());
    assert_eq!(body("Departs 31 April 2027"), none());
    assert_eq!(body("Departs 29 February 2027"), none());
}

#[test]
fn ranges_give_only_full_dates() {
    assert_eq!(body("Stay 5–7 March 2027"), none());
    assert_eq!(body("Stay 5 - 7 March 2027"), none());
    assert_eq!(
        body("Stay 5 March 2027 – 7 March 2027"),
        vec![
            (d(2027, 3, 5), None, DateRole::Unknown),
            (d(2027, 3, 7), None, DateRole::Unknown)
        ]
    );
    assert_eq!(
        body("Stay 05.03.2027–07.03.2027"),
        vec![
            (d(2027, 3, 5), None, DateRole::Unknown),
            (d(2027, 3, 7), None, DateRole::Unknown)
        ]
    );
}

#[test]
fn cjk_dates() {
    assert_eq!(body("出发日期：2027年3月5日"), one(d(2027, 3, 5)));
    assert_eq!(body("出発 ２０２７年３月５日"), one(d(2027, 3, 5)));
    assert_eq!(body("출발 2027년 3월 5일"), one(d(2027, 3, 5)));
    assert_eq!(body("出发 3月5日"), none());
    assert_eq!(body("出发 2027年2月30日"), none());
}

#[test]
fn times_next_to_dates() {
    assert_eq!(
        body("Departs 5 March 2027 at 14:30"),
        one(dt(2027, 3, 5, 14, 30))
    );
    assert_eq!(
        body("Departs 5 March 2027, 14:30"),
        one(dt(2027, 3, 5, 14, 30))
    );
    assert_eq!(
        body("Departs 05.03.2027 14:30"),
        one(dt(2027, 3, 5, 14, 30))
    );
    assert_eq!(
        body("Departs 2027-03-05T14:30:00"),
        one(dt(2027, 3, 5, 14, 30))
    );
    assert_eq!(
        body("Departs March 5, 2027 at 2:30 PM"),
        one(dt(2027, 3, 5, 14, 30))
    );
    assert_eq!(
        body("Departs March 5, 2027 at 12 a.m."),
        one(dt(2027, 3, 5, 0, 0))
    );
    assert_eq!(
        body("Departs March 5, 2027 at 2 pm"),
        one(dt(2027, 3, 5, 14, 0))
    );
    assert_eq!(
        body("Вылет 5 марта 2027 г. в 14:30"),
        one(dt(2027, 3, 5, 14, 30))
    );
    assert_eq!(
        body("Abflug 5. März 2027 um 9:05 Uhr"),
        one(dt(2027, 3, 5, 9, 5))
    );
    assert_eq!(
        body("Departs 14:30, 5 March 2027"),
        one(dt(2027, 3, 5, 14, 30))
    );
    assert_eq!(body("Fri, 5 Mar 2027 10:00"), one(dt(2027, 3, 5, 10, 0)));
    assert_eq!(
        body("Delivery 05.03.2027 between 14:00 and 18:00"),
        one(d(2027, 3, 5))
    );
    assert_eq!(body("Departs 5 March 2027 at 25:30"), one(d(2027, 3, 5)));
    assert_eq!(body("Departs 5 March 2027 at 13:30 pm"), one(d(2027, 3, 5)));
    assert_eq!(
        body("Departs 5 March 2027.\n14:30 is boarding"),
        one(d(2027, 3, 5))
    );
}

#[test]
fn zones_only_when_written() {
    assert_eq!(
        body("Starts 2027-03-05T14:30Z"),
        zoned(dt(2027, 3, 5, 14, 30), "UTC")
    );
    assert_eq!(
        body("Starts 2027-03-05T14:30+03:00"),
        zoned(dt(2027, 3, 5, 14, 30), "+03:00")
    );
    assert_eq!(
        body("Starts 5 March 2027 14:30 UTC"),
        zoned(dt(2027, 3, 5, 14, 30), "UTC")
    );
    assert_eq!(
        body("Starts 5 March 2027 14:30 UTC+3"),
        zoned(dt(2027, 3, 5, 14, 30), "UTC+3")
    );
    assert_eq!(
        body("Starts 5 March 2027 14:30 (GMT-05:00)"),
        zoned(dt(2027, 3, 5, 14, 30), "GMT-05:00")
    );
    assert_eq!(
        body("Starts 5 March 2027 14:30 CET"),
        zoned(dt(2027, 3, 5, 14, 30), "CET")
    );
    assert_eq!(
        body("Начало 5 марта 2027 в 14:30 мск"),
        zoned(dt(2027, 3, 5, 14, 30), "MSK")
    );
    assert_eq!(
        body("Начало 5 марта 2027 в 14:30 по мск"),
        zoned(dt(2027, 3, 5, 14, 30), "MSK")
    );
    assert_eq!(
        body("Sun, 07 Mar 2027 10:00 +0300"),
        zoned(dt(2027, 3, 7, 10, 0), "+0300")
    );
    assert_eq!(
        body("Starts 5 March 2027 14:30-18:00"),
        one(dt(2027, 3, 5, 14, 30))
    );
    assert_eq!(
        body("Starts 5 March 2027 14:30 XYZ"),
        one(dt(2027, 3, 5, 14, 30))
    );
    assert_eq!(
        body("Starts 5 March 2027 14:30 utc"),
        one(dt(2027, 3, 5, 14, 30))
    );
    assert_eq!(body("Starts 5 March 2027 UTC"), one(d(2027, 3, 5)));
}

#[test]
fn weekday_must_agree() {
    assert_eq!(body("Friday, 5 March 2027"), one(d(2027, 3, 5)));
    assert_eq!(body("Monday, 5 March 2027"), none());
    assert_eq!(body("5 March 2027 (Friday)"), one(d(2027, 3, 5)));
    assert_eq!(body("5 March 2027 (Sunday)"), none());
    assert_eq!(body("пятница, 5 марта 2027"), one(d(2027, 3, 5)));
    assert_eq!(body("вт, 05.03.2027"), none());
    assert_eq!(
        body("Friday we meet, and on 6 March 2027 we fly"),
        one(d(2027, 3, 6))
    );
}

#[test]
fn roles_from_the_nearest_phrase() {
    let expiry = |v| vec![(v, None, DateRole::Expiry)];
    let due = |v| vec![(v, None, DateRole::Due)];
    assert_eq!(body("Valid until 5 March 2027"), expiry(d(2027, 3, 5)));
    assert_eq!(body("Действителен до 05.03.2027"), expiry(d(2027, 3, 5)));
    assert_eq!(body("Срок действия до 05.03.2027"), expiry(d(2027, 3, 5)));
    assert_eq!(body("Оплатить до 05.03.2027"), due(d(2027, 3, 5)));
    assert_eq!(body("Zahlbar bis 05.03.2027"), due(d(2027, 3, 5)));
    assert_eq!(body("Please pay by March 5, 2027"), due(d(2027, 3, 5)));
    assert_eq!(
        body("Valid for 10 minutes from 5 March 2027"),
        one(d(2027, 3, 5))
    );
    assert_eq!(body("Valid until:\n05.03.2027"), expiry(d(2027, 3, 5)));
    assert_eq!(
        body("Valid until we say so\n05.03.2027"),
        one(d(2027, 3, 5))
    );
}

#[test]
fn confidence_and_score_follow_the_role() {
    let found = run(&message("", "Valid until 5 March 2027\nSent 6 March 2027"));
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].confidence, Confidence::Likely);
    assert_eq!(found[0].score, SCORE_ROLE);
    assert_eq!(found[1].confidence, Confidence::Possible);
    assert_eq!(found[1].score, SCORE_PLAIN);
    assert!(found[0].evidence.iter().any(|e| e == "role:expiry"));
    assert!(found[0].evidence.iter().any(|e| e == "month_name"));
    assert!(
        found
            .iter()
            .all(|e| e.extractor == "dates" && e.grade.is_none())
    );
}

#[test]
fn locations_cover_date_time_and_zone() {
    let found = run(&message("", "Starts 5 March 2027 14:30 UTC now"));
    assert_eq!(
        found[0].location,
        Location::Block {
            block: 0,
            start: 7,
            end: 29
        }
    );
    let found = run(&message("Trip on 05.03.2027", ""));
    assert_eq!(found[0].location, Location::Subject { start: 8, end: 18 });
    assert_eq!(found[0].provenance, bento_extract::Provenance::Subject);
}

#[test]
fn hard_negatives() {
    for text in [
        "Version 1.2.3 is out",
        "Version 2027.3.5 is out",
        "Version v2027.03.05 is out",
        "Call +7 495 123-45-67",
        "Call 8-800-555-3535",
        "Fraction 12/13 of 1/2",
        "Server 192.168.10.12 is down",
        "Server 10.12.2027.1 is down",
        "Order 2027-0512 shipped",
        "Order number: 2027-03-05",
        "Order #05.03.2027",
        "File report-2027-03-05.pdf",
        "Path example.com/2027/03/05/post",
        "Lunch on Friday at 13:00",
        "See you tomorrow at 10:00",
        "Short year 05.03.27",
        "Card expires 03/2027",
        "Build 2027-03-05-1234",
        "Ratio 2027-03-05:1",
    ] {
        assert_eq!(body(text), none(), "a hard negative gave a date");
    }
}

#[test]
fn lookalike_digits_are_refused() {
    assert_eq!(body("On 𝟎𝟓.𝟎𝟑.𝟐𝟎𝟐𝟕"), none());
    assert_eq!(body("On 05.03.2𝟎27"), none());
    assert_eq!(body("On ٠٥.٠٣.٢٠٢٧"), none());
    assert_eq!(body("On ０５.０３.２０２７"), one(d(2027, 3, 5)));
}

#[test]
fn only_own_text() {
    let block = |text: &str, f: fn(&mut TextBlock)| {
        let mut b = TextBlock {
            text: text.into(),
            ..TextBlock::default()
        };
        f(&mut b);
        b
    };
    let input = MessageInput {
        blocks: vec![
            block("Departs 1 March 2027", |_| {}),
            block("Departs 2 March 2027", |b| b.below_forward = true),
            block("Departs 3 March 2027", |b| b.in_footer = true),
            block("Departs 4 March 2027", |b| b.role = BlockRole::Quote),
            block("See https://example.com/t?d=2027-03-05 here", |_| {}),
            block("On 6 March 2027, Alex wrote:", |_| {}),
        ],
        ..MessageInput::default()
    };
    assert_eq!(dates(&input), one(d(2027, 3, 1)));
}

#[test]
fn a_text_forward_marker_line_ends_own_text() {
    for (i, marker) in [
        "---------- Forwarded message ---------",
        "> -----Original Message-----",
        "~~~ Forwarded message ~~~",
        "—— Пересылаемое сообщение ——",
        "-------- Message dʼorigine --------",
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            body(&format!(
                "Departs 1 March 2027\n{marker}\nDeparts 2 March 2027"
            )),
            one(d(2027, 3, 1)),
            "marker {i}"
        );
    }
    assert_eq!(
        body("Departs 1 March 2027\nSee the original message below\nDeparts 2 March 2027").len(),
        2
    );
    let mut flagged = message(
        "",
        "Departs 1 March 2027\n-----Original Message-----\nDeparts 2 March 2027",
    );
    flagged.blocks[0].below_forward = true;
    assert_eq!(dates(&flagged), one(d(2027, 3, 2)));
}

#[test]
fn text_markers_end_own_text() {
    assert_eq!(
        body("Departs 1 March 2027\n-----Original Message-----\nSent: 2 March 2027"),
        one(d(2027, 3, 1))
    );
    assert_eq!(
        body("Departs 1 March 2027\n© 2027 Example Air\nUpdated 2 March 2027"),
        one(d(2027, 3, 1))
    );
}

#[test]
fn duplicates_keep_the_best() {
    let input = message("Trip on 5 March 2027", "Valid until 5 March 2027");
    let found = dates(&input);
    assert_eq!(found, vec![(d(2027, 3, 5), None, DateRole::Expiry)]);
}

#[test]
fn at_most_four_with_roles_first() {
    let text = "1 March 2027\n2 March 2027\n3 March 2027\n4 March 2027\n5 March 2027\nValid until 6 March 2027";
    let found = body(text);
    assert_eq!(found.len(), 4);
    assert_eq!(found[0], (d(2027, 3, 6), None, DateRole::Expiry));
    assert_eq!(found[1].0, d(2027, 3, 1));
    assert_eq!(found[3].0, d(2027, 3, 3));
}

#[test]
fn candidate_cap_bounds_the_work() {
    let text = "2027-03-05 ".repeat(crate::MAX_CANDIDATES + 10);
    let input = message("", &text);
    assert!(run(&input).len() <= crate::MAX_ENTITIES);
    let steps = extractor().explain(&Prepared::new(&input, lexicon()));
    assert!(steps.iter().any(|s| s.rule == "candidates_capped"));
}

#[test]
fn explain_carries_no_dates() {
    let input = message(
        "Trip 17.09.2031",
        "Valid until 17 September 2031 at 18:47 UTC\nThursday, 09/17/2031",
    );
    let steps = extractor().explain(&Prepared::new(&input, lexicon()));
    let text = format!("{steps:?}");
    assert!(!text.contains("2031"));
    assert!(!text.contains("18:47"));
    assert!(!text.contains("Trip"));
    assert!(steps.iter().any(|s| s.rule == "chosen"));
    assert!(
        steps
            .iter()
            .any(|s| s.rule == "role" && s.keyword.as_deref() == Some("valid until"))
    );
    assert!(
        steps
            .iter()
            .any(|s| s.skeleton.as_deref() == Some("ddxddxdddd"))
    );
}
