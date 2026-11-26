#![allow(clippy::indexing_slicing)]

use bento_extract::testing::{aligned, message};
use bento_extract::{Entity, EntityValue, Location, Prepared, verify_entities};
use bento_input::{BlockRole, Link, MessageInput};
use bento_lexicon::Lexicon;

use super::*;
use crate::data::{Data, SOURCE};

fn data() -> Data {
    Data::parse(SOURCE).unwrap()
}

fn lexicon() -> &'static Lexicon {
    Lexicon::embedded().unwrap()
}

fn entities(input: &MessageInput) -> Vec<Entity> {
    let p = Prepared::new(input, lexicon());
    let found = run(&data(), &p, &mut Log::off());
    assert_eq!(verify_entities(input, &found), Ok(()));
    found
}

fn steps(input: &MessageInput) -> Vec<Explanation> {
    let p = Prepared::new(input, lexicon());
    let mut log = Log::on();
    run(&data(), &p, &mut log);
    log.into_steps()
}

fn pairs(input: &MessageInput) -> Vec<(String, String)> {
    entities(input)
        .into_iter()
        .filter_map(|e| match e.value {
            EntityValue::Tracking {
                carrier, number, ..
            } => Some((carrier, number)),
            _ => None,
        })
        .collect()
}

fn numbers(body: &str) -> Vec<(String, String)> {
    pairs(&message("Your parcel", body))
}

fn one(carrier: &str, number: &str) -> Vec<(String, String)> {
    vec![(carrier.to_string(), number.to_string())]
}

#[test]
fn groupings_are_joined_and_uppercased() {
    assert_eq!(
        numbers("Tracking number: 1Z 999 AA1 01 2345 6784"),
        one("ups", "1Z999AA10123456784")
    );
    assert_eq!(
        numbers("Трек-номер: ra 123 456 785 ru"),
        one("s10", "RA123456785RU")
    );
    assert_eq!(
        numbers("Tracking: 7985 3018 4721."),
        one("fedex", "798530184721")
    );
    assert_eq!(
        numbers("Tracking:\u{a0}7985\u{a0}3018\u{a0}4721"),
        one("fedex", "798530184721"),
        "no-break spaces fold to spaces"
    );
}

#[test]
fn location_covers_the_number_as_written() {
    let input = message("s", "Hello\nTracking number: RA 123 456 785 RU, thanks");
    let found = entities(&input);
    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0].location,
        Location::Block {
            block: 1,
            start: 17,
            end: 34
        }
    );
    assert_eq!(found[0].provenance, Provenance::Text);
    assert_eq!(found[0].confidence, Confidence::Likely);
    assert_eq!(found[0].score, 850);
    assert_eq!(found[0].evidence, ["check_digit", "keyword"]);
    assert!(found[0].grade.is_none());
    assert_eq!(found[0].extractor, "parcel");
}

#[test]
fn runs_longer_than_the_number_give_nothing() {
    assert_eq!(
        numbers("Tracking number: 1234567891"),
        one("dhl_express", "1234567891")
    );
    for body in [
        "Tracking: 1234 7985 3018 4721",
        "Tracking: 7985 3018 4721 1234",
        "Tracking: 12-798530184721",
        "Tracking: 12\u{2013}798530184721",
        "Tracking: 798530184721.5",
        "Tracking: 798530184721/7",
        "Tracking: +798530184721",
        "Tracking: (798530184721",
        "Tracking: 47382910512",
        "Tracking number: 55 1234567891",
        "Tracking number: 1234567891 55",
        "Tracking number: 1234567891 5A",
        "Tracking: 0172 798530184721",
        "Your parcel trackingnumber1Z999AA10123456784",
        "Tracking: ЖRA123456785RU",
        "Tracking: RA123456785RUж",
    ] {
        assert!(numbers(body).is_empty(), "{body:?}");
    }
    assert_eq!(
        numbers("运单号：EE582039171CN"),
        one("s10", "EE582039171CN"),
        "CJK next to a number is a boundary"
    );
    assert_eq!(
        numbers("您的运单号EE582039171CN已发货"),
        one("s10", "EE582039171CN")
    );
}

#[test]
fn look_alike_digits_are_refused_and_full_width_is_read() {
    assert!(numbers("Tracking: 𝟒𝟕𝟑𝟖𝟐𝟗𝟏𝟎𝟓𝟏").is_empty());
    assert!(numbers("Tracking: 473829105𝟏").is_empty());
    let rules: Vec<String> = steps(&message("s", "Tracking: 𝟒𝟕𝟑𝟖𝟐𝟗𝟏𝟎𝟓𝟏"))
        .into_iter()
        .map(|s| s.rule)
        .collect();
    assert!(rules.contains(&"confusable".to_string()), "{rules:?}");
    let input = message("s", "追跡番号：４７３８２９１０５１");
    let found = entities(&input);
    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0].value,
        EntityValue::Tracking {
            carrier: "dhl_express".into(),
            number: "4738291051".into(),
            track_url: Some(
                "https://www.dhl.com/global-en/home/tracking/tracking-express.html?submit=1&tracking-id=4738291051".into()
            ),
        }
    );
}

#[test]
fn a_bad_check_digit_gives_nothing() {
    assert!(numbers("Tracking number: RA 123 456 784 RU").is_empty());
    assert!(numbers("Tracking number: 1Z999AA10123456785").is_empty());
    assert!(numbers("Tracking number: 798530184722").is_empty());
}

#[test]
fn keyword_must_be_near() {
    let far = format!("Tracking.{}1Z999AA10123456784", " filler".repeat(20));
    assert!(numbers(&far).is_empty());
    let edge = format!("Tracking{}1Z999AA10123456784", " ".repeat(64));
    assert_eq!(numbers(&edge), one("ups", "1Z999AA10123456784"));
    let past = format!("Tracking{}1Z999AA10123456784", " ".repeat(65));
    assert!(numbers(&past).is_empty());
    assert_eq!(
        numbers("1Z999AA10123456784 is your tracking number"),
        one("ups", "1Z999AA10123456784")
    );
    assert_eq!(
        numbers("Shipped with UPS: 1Z999AA10123456784"),
        one("ups", "1Z999AA10123456784"),
        "a carrier word is evidence"
    );
    assert!(numbers("Shipped with FedEx: 1Z999AA10123456784").is_empty());
}

#[test]
fn keywords_cross_blocks_but_not_into_forwarded_content() {
    assert_eq!(
        numbers("Tracking number:\n4738291051"),
        one("dhl_express", "4738291051")
    );
    let mut input = message("s", "4738291051\nTracking number below");
    input.blocks[1].below_forward = true;
    assert!(pairs(&input).is_empty());
}

#[test]
fn a_text_forward_marker_line_ends_own_text() {
    for (i, text) in [
        "Tracking number RA123456785RU\n-----Original Message-----\nTracking number 798530184721",
        "Трек-номер RA123456785RU\n-----Original Message-----\nТрек-номер 798530184721",
        "Трек-номер RA123456785RU\n-------- Пересланное сообщение --------\nТрек-номер 798530184721",
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(numbers(text), one("s10", "RA123456785RU"), "case {i}");
    }
    for (i, text) in [
        "Hello\n-----Original Message-----\nTracking number 798530184721",
        "Привет\n-----Original Message-----\nТрек-номер 798530184721",
    ]
    .into_iter()
    .enumerate()
    {
        let input = message("s", text);
        assert!(pairs(&input).is_empty(), "case {i}");
        assert!(
            steps(&input).iter().any(|s| s.rule == "forwarded"),
            "case {i}"
        );
    }

    let mut input = message("s", "");
    input.blocks = vec![bento_input::TextBlock {
        text: "Hello\n-----Original Message-----\nTracking number 798530184721".into(),
        ..Default::default()
    }];
    assert!(pairs(&input).is_empty(), "a marker line inside a block");
    assert!(
        numbers("4738291051\n-----Original Message-----\nTracking number").is_empty(),
        "a tracking phrase below the marker is no evidence"
    );
    let mut input = message(
        "s",
        "Your parcel 798530184721 is on its way\n-----Original Message-----\nHi",
    );
    input.links = vec![Link {
        block: Some(2),
        ..link("https://shop.example.com/t/798530184721", "Track package")
    }];
    assert!(pairs(&input).is_empty(), "a link below the marker");
    input.links = vec![link(
        "https://shop.example.com/t/798530184721",
        "Track package",
    )];
    assert_eq!(pairs(&input).len(), 1, "a link above the marker");

    assert_eq!(
        numbers("Tracking number RA123456785RU\nSee the original message below\nTracking number 798530184721")
            .len(),
        2
    );
    let mut flagged = message(
        "s",
        "Tracking number RA123456785RU\n-----Original Message-----\nTracking number 798530184721",
    );
    flagged.blocks[0].below_forward = true;
    assert_eq!(
        pairs(&flagged),
        one("fedex", "798530184721"),
        "the pipeline's flag wins"
    );
}

#[test]
fn negative_words_win_when_closer() {
    assert!(numbers("Order number 798530184721, tracking follows.").is_empty());
    assert_eq!(
        numbers("Your order shipped. Tracking number 798530184721."),
        one("fedex", "798530184721")
    );
    assert!(numbers("Tracking questions? Call 4738291051").is_empty());
    assert_eq!(
        numbers("Your order shipped.\nTracking: 798530184721\nTrack your parcel"),
        one("fedex", "798530184721")
    );
    assert!(numbers("Tracking: номер заказа 4738291051").is_empty());
    assert!(numbers("Tracking: invoice no. 4738291051").is_empty());
    assert!(
        numbers("Трек: номер вашего заказа 4738291051").is_empty(),
        "order_ref phrases are negatives"
    );
    assert!(
        numbers("Трек: номер телефона 4738291051").is_empty(),
        "phone phrases are negatives"
    );
    let rules: Vec<(String, Option<String>)> = steps(&message("s", "Tracking: card 4738291051"))
        .into_iter()
        .map(|s| (s.rule, s.keyword))
        .collect();
    assert!(
        rules.contains(&("negative".to_string(), Some("card".to_string()))),
        "{rules:?}"
    );
}

#[test]
fn forwarded_footer_quoted_and_urls_give_nothing() {
    for flag in 0..3 {
        let mut input = message("s", "Hello\nTracking number RA123456785RU");
        match flag {
            0 => input.blocks[1].below_forward = true,
            1 => input.blocks[1].in_footer = true,
            _ => input.blocks[1].role = BlockRole::Quote,
        }
        assert!(pairs(&input).is_empty(), "{flag}");
    }
    for body in [
        "Tracking: https://parcels.example.com/t/798530184721",
        "Tracking: www.parcels.example.com/798530184721",
        "Tracking <a href=\"https://parcels.example.com/798530184721\">here</a>",
    ] {
        assert!(numbers(body).is_empty(), "{body:?}");
    }
    let rules: Vec<String> = steps(&message(
        "s",
        "Tracking: https://parcels.example.com/t/798530184721",
    ))
    .into_iter()
    .map(|s| s.rule)
    .collect();
    assert!(rules.contains(&"in_url".to_string()), "{rules:?}");
}

fn link(href: &str, text: &str) -> Link {
    Link {
        href: Some(href.into()),
        host: Some("shop.example.com".into()),
        text: text.into(),
        block: Some(0),
        ..Link::default()
    }
}

#[test]
fn links_add_evidence_but_never_numbers() {
    let mut input = message("s", "Your parcel 798530184721 is on its way");
    input.links = vec![link(
        "https://shop.example.com/t/798530184721",
        "Track package",
    )];
    let found = entities(&input);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].score, 850);
    assert_eq!(found[0].evidence, ["check_digit", "link"]);

    input.links = vec![link("https://shop.example.com/t/798530184721", "Open")];
    assert!(
        pairs(&input).is_empty(),
        "a label without a tracking phrase"
    );
    input.links = vec![Link {
        aria_label: Some("Track your parcel".into()),
        ..link("https://shop.example.com/t/798530184721", "Open")
    }];
    assert_eq!(pairs(&input).len(), 1, "the aria-label counts");
    input.links = vec![link("https://shop.example.com/t/798530184721", "FedEx")];
    assert_eq!(pairs(&input).len(), 1, "a carrier word in the label counts");
    input.links = vec![link("https://shop.example.com/t/798530184721", "UPS")];
    assert!(pairs(&input).is_empty(), "another carrier's word does not");
    input.links = vec![link(
        "https://shop.example.com/t/111111111111",
        "Track package",
    )];
    assert!(pairs(&input).is_empty(), "the target must hold the number");
    for (footer, forward) in [(true, false), (false, true)] {
        input.links = vec![Link {
            in_footer: footer,
            below_forward: forward,
            ..link("https://shop.example.com/t/798530184721", "Track package")
        }];
        assert!(pairs(&input).is_empty(), "{footer} {forward}");
    }

    let mut only_href = message("s", "Your parcel is on its way");
    only_href.links = vec![link(
        "https://shop.example.com/t/798530184721",
        "Track package",
    )];
    assert!(pairs(&only_href).is_empty());
}

#[test]
fn link_steps_name_the_link_and_the_phrase() {
    let mut input = message("s", "Your parcel 798530184721 is on its way");
    input.links = vec![
        link("https://shop.example.com/a", "Track package"),
        link("https://shop.example.com/T/798530184721", "Track package"),
    ];
    let link_step = steps(&input)
        .into_iter()
        .find(|s| s.rule == "link")
        .unwrap();
    assert_eq!(link_step.at, Some(Location::Link { link: 1 }));
    assert_eq!(link_step.keyword.as_deref(), Some("track package"));
}

#[test]
fn at_most_four_entities_best_first() {
    let body = "Tracking RA123456785RU\nTracking CP473829103DE\nTracking EE582039171CN\n\
                Tracking LX908172638US\nTracking 798530184721\nTracking 4738291051\n\
                Tracking RA123456785RU";
    let found = entities(&message("s", body));
    assert_eq!(found.len(), MAX_ENTITIES);
    let blocks: Vec<u32> = found
        .iter()
        .map(|e| match e.location {
            Location::Block { block, .. } => block,
            _ => u32::MAX,
        })
        .collect();
    assert_eq!(blocks, [0, 1, 2, 3]);

    let mut input = message("s", body);
    input.sender.domain = Some("mail.dhl.com".into());
    input.auth.trust = bento_input::Trust::Aligned {
        domain: "dhl.com".into(),
    };
    let found = entities(&input);
    assert_eq!(found[0].score, 950, "the host-hinted number ranks first");
    assert!(matches!(
        &found[0].value,
        EntityValue::Tracking { carrier, .. } if carrier == "dhl_express"
    ));
}

#[test]
fn one_entity_per_carrier_and_number() {
    let found = numbers("Tracking RA123456785RU\nTracking RA 123 456 785 RU");
    assert_eq!(found, one("s10", "RA123456785RU"));
}

#[test]
fn host_hints_need_an_aligned_sender() {
    let body = "Your shipment 1Z4E8752A038192654 left the depot.";
    let input = aligned("ups.com", "Shipped", body);
    let found = entities(&input);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].score, 900);
    assert_eq!(found[0].evidence, ["check_digit", "host_hint"]);

    let mut unaligned = input.clone();
    unaligned.auth.trust = bento_input::Trust::Unverified;
    assert!(pairs(&unaligned).is_empty(), "a bare From proves nothing");
    let mut other = input.clone();
    other.auth.trust = bento_input::Trust::Aligned {
        domain: "example.com".into(),
    };
    assert!(pairs(&other).is_empty(), "alignment of another domain");
}

#[test]
fn ambiguous_numbers_need_carrier_evidence() {
    let table = SOURCE.replace(
        "[carriers.dhl_express]",
        "[carriers.other_express]\ncheck = \"dhl_express\"\npatterns = [\"DDDDDDDDDD\"]\nkeywords = [\"other express\"]\nhosts = [\"other.example.org\"]\n\n[carriers.dhl_express]",
    );
    let data = Data::parse(&table).unwrap();
    let run_with = |input: &MessageInput| {
        let p = Prepared::new(input, lexicon());
        run(&data, &p, &mut Log::off())
    };
    let input = message("s", "Tracking number 4738291051");
    assert!(run_with(&input).is_empty());
    let p = Prepared::new(&input, lexicon());
    let mut log = Log::on();
    run(&data, &p, &mut log);
    assert!(log.into_steps().iter().any(|s| s.rule == "ambiguous"));

    let found = run_with(&message("s", "Other Express tracking number 4738291051"));
    assert_eq!(found.len(), 1);
    assert!(matches!(
        &found[0].value,
        EntityValue::Tracking { carrier, .. } if carrier == "other_express"
    ));
    let found = run_with(&aligned("other.example.org", "s", "Tracking 4738291051"));
    assert!(matches!(
        &found[0].value,
        EntityValue::Tracking { carrier, .. } if carrier == "other_express"
    ));
}

#[test]
fn explain_carries_skeletons_not_values() {
    let input = aligned(
        "shop.example.com",
        "Shipped",
        "Tracking number: RA 123 456 785 RU",
    );
    let all = steps(&input);
    let printed = format!("{all:?}");
    for value in ["RA123456785RU", "123 456", "785", "pochta", "example.com"] {
        assert!(!printed.contains(value), "a value in the explanation");
    }
    assert!(printed.contains("AAdddddddddAA"));
    let rules: Vec<&str> = all.iter().map(|s| s.rule.as_str()).collect();
    for rule in ["pattern", "check_digit", "keyword", "chosen"] {
        assert!(rules.contains(&rule), "{rule} missing in {rules:?}");
    }
}

#[test]
fn candidates_are_capped() {
    let body = "Tracking 4738291051 ".repeat(MAX_CANDIDATES + 10);
    let all = steps(&message("s", &body));
    assert!(all.iter().any(|s| s.rule == "candidates_capped"));
    let found = entities(&message("s", &body));
    assert_eq!(found.len(), 1, "one entity per carrier and number");
}

#[test]
fn helpers() {
    let marks = mark_urls(&fold_chars("go https://example.com/v?c=1 now"));
    assert!(marks[10] && marks[27] && !marks[29]);
    let hay = fold_chars("dhl expressway, dhl.");
    assert!(!keyword_at(&hay, 0, &fold_chars("dhl express")));
    assert!(keyword_at(&hay, 16, &fold_chars("dhl")));
    assert!(contains_keyword(
        &fold_chars("运单号123"),
        &fold_chars("运单号")
    ));
    let norm: Vec<char> = "a 123 b".chars().collect();
    assert!(bounded(&norm, 2, 5));
    let norm: Vec<char> = "+123".chars().collect();
    assert!(!bounded(&norm, 1, 4));
    assert!(under("eu.parcels.example.com", "parcels.example.com"));
    assert!(!under("otherparcels.example.com", "parcels.example.com"));
    assert_eq!(gap(0, 3, 5, 8), Some((2, true)));
    assert_eq!(gap(9, 10, 5, 8), Some((1, false)));
    assert_eq!(gap(4, 6, 5, 8), None);
}

#[test]
fn nothing_without_candidates_or_in_empty_input() {
    assert!(entities(&MessageInput::default()).is_empty());
    assert!(numbers("Hello, your tracking page is ready.").is_empty());
}
