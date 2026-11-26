//! The contract's conformance suite over built inputs: positives per carrier and language, hard
//! negatives, sender domains from an invented table, ambiguity, and the shared personal-mail and
//! hostile corpora the suite runs on its own.

mod common;

use bento_extract::testing::{Case, aligned, conformance};
use bento_extract::{Confidence, Entity, EntityValue, ExtractError, Extractor, Prepared};
use bento_extract_parcel::{ALGORITHM, ID, ParcelExtractor};
use bento_input::{Link, MessageInput, TextBlock, Trust};
use bento_lexicon::Lexicon;
use common::{
    DEUTSCHEPOST_URL, DHL_URL, EMS_CN_URL, FEDEX_URL, POCHTA_URL, TABLE, UPS_URL, USPS_URL, found,
    plain, shop,
};

fn lexicon() -> &'static Lexicon {
    Lexicon::embedded().unwrap()
}

fn run(extractor: &ParcelExtractor, input: &MessageInput) -> Vec<Entity> {
    extractor.extract(&Prepared::new(input, lexicon()))
}

fn with_blocks(texts: &[&str], footer_from: Option<usize>) -> MessageInput {
    let mut input = shop("");
    input.blocks = texts
        .iter()
        .enumerate()
        .map(|(i, t)| TextBlock {
            text: (*t).to_string(),
            alone: true,
            in_footer: footer_from.is_some_and(|f| i >= f),
            ..TextBlock::default()
        })
        .collect();
    input
}

fn positives() -> Vec<(&'static str, MessageInput, Option<EntityValue>)> {
    vec![
        (
            "s10-ru",
            shop("Трек-номер вашей посылки: RA123456785RU"),
            found("s10", "RA123456785RU", Some(POCHTA_URL)),
        ),
        (
            "s10-de",
            shop("Ihre Sendungsnummer lautet CP 473 829 103 DE."),
            found("s10", "CP473829103DE", Some(DEUTSCHEPOST_URL)),
        ),
        (
            "s10-cn",
            shop("您的运单号：EE582039171CN"),
            found("s10", "EE582039171CN", Some(EMS_CN_URL)),
        ),
        (
            "s10-us-spaced",
            shop("Tracking number: LX 908 172 638 US"),
            found("s10", "LX908172638US", Some(USPS_URL)),
        ),
        (
            "s10-unknown-country",
            shop("Tracking number: RA123456785ZZ"),
            found("s10", "RA123456785ZZ", None),
        ),
        (
            "ups-grouped",
            shop("UPS tracking: 1Z 999 AA1 01 2345 6784"),
            found("ups", "1Z999AA10123456784", Some(UPS_URL)),
        ),
        (
            "usps",
            shop("USPS tracking number 9205590164917312751089"),
            found("usps", "9205590164917312751089", Some(USPS_URL)),
        ),
        (
            "fedex-12-fr",
            shop("Numéro de suivi : 612900348578"),
            found("fedex", "612900348578", Some(FEDEX_URL)),
        ),
        (
            "fedex-15-es",
            shop("Número de seguimiento: 041441760228964"),
            found("fedex", "041441760228964", Some(FEDEX_URL)),
        ),
        (
            "dhl-ja",
            shop("追跡番号: 1283904753"),
            found("dhl_express", "1283904753", Some(DHL_URL)),
        ),
        (
            "russian-post",
            shop("Почтовый идентификатор 63001204567893"),
            found("russian_post", "63001204567893", Some(POCHTA_URL)),
        ),
        (
            "ru-track-number",
            shop("Ваш трек-номер: 14102081078442"),
            found("russian_post", "14102081078442", Some(POCHTA_URL)),
        ),
        (
            "ko",
            shop("운송장 번호: 4738291051"),
            found("dhl_express", "4738291051", Some(DHL_URL)),
        ),
        (
            "tr",
            shop("Kargo takip numarası: 798530184721"),
            found("fedex", "798530184721", Some(FEDEX_URL)),
        ),
        (
            "pl",
            shop("Numer przesyłki: RA123456785RU"),
            found("s10", "RA123456785RU", Some(POCHTA_URL)),
        ),
        (
            "html-strong",
            with_blocks(
                &[
                    "Your parcel is on its way",
                    "Tracking number",
                    "1Z4E8752A038192654",
                ],
                None,
            ),
            found("ups", "1Z4E8752A038192654", Some(UPS_URL)),
        ),
    ]
}

fn negatives() -> Vec<(&'static str, MessageInput)> {
    let mut forwarded = plain(
        "orders@shop.example.com",
        "Fwd: parcel",
        &[
            "See below.",
            "-- Forwarded message --",
            "Tracking number: RA123456785RU",
        ],
    );
    for block in forwarded.blocks.iter_mut().skip(1) {
        block.below_forward = true;
    }
    let mut href_only = with_blocks(&["Your parcel is on its way"], None);
    href_only.links = vec![Link {
        href: Some("https://shop.example.com/track/RA123456785RU".into()),
        host: Some("shop.example.com".into()),
        text: "Track your parcel".into(),
        block: Some(0),
        ..Link::default()
    }];
    vec![
        ("bad-check", shop("Tracking number: RA123456784RU")),
        ("no-keyword", shop("Your parcel left today: 798530184721")),
        (
            "order-number",
            shop("Order number 798530184721 is confirmed."),
        ),
        (
            "order-before",
            shop("Order 798530184721 has shipped, tracking number follows."),
        ),
        (
            "invoice",
            shop("Invoice 4738291051, tracking to follow by email."),
        ),
        ("phone", shop("Tracking questions? Call 312 555 0186.")),
        ("phone-plus", shop("Tracking help: +1 718 555 0120")),
        (
            "iban",
            shop("Tracking refunds go to IBAN DE89 3704 0044 0532 0130 00."),
        ),
        (
            "card",
            shop("Tracking fee charged to card 4111 1111 1111 1111."),
        ),
        (
            "card-word",
            shop("Paid with card 4738291051, tracking to follow."),
        ),
        ("card-grouped-12", shop("Tracking fee: 1234 7985 3018 4721")),
        (
            "date",
            shop("Tracking starts 2026-11-06 10:30, 06.11.2026."),
        ),
        ("digit-run", shop("Tracking reference 12-798530184721-7")),
        ("too-long-run", shop("Tracking 94001118992231974284971")),
        (
            "in-url",
            shop("Tracking: https://shop.example.com/t/798530184721"),
        ),
        (
            "footer",
            with_blocks(
                &[
                    "Thanks for your order",
                    "© 2026 Example",
                    "Tracking number RA123456785RU",
                ],
                Some(1),
            ),
        ),
        ("forwarded", forwarded),
        ("href-only", href_only),
        (
            "subject-only",
            plain(
                "orders@shop.example.com",
                "Tracking number RA123456785RU",
                &["Your parcel is on its way."],
            ),
        ),
    ]
}

const INVENTED_HOST: &str = "parcels.example.com";

fn hinted() -> ParcelExtractor {
    let table = TABLE.replace(
        "hosts = [\"ups.com\"]",
        &format!("hosts = [\"{INVENTED_HOST}\"]"),
    );
    assert_ne!(table, TABLE);
    ParcelExtractor::with_table(&table, lexicon()).expect("invented table parses")
}

fn scores(extractor: &ParcelExtractor, input: &MessageInput) -> Vec<u16> {
    run(extractor, input).iter().map(|e| e.score).collect()
}

#[test]
fn every_positive_is_found_and_every_negative_is_not() {
    let extractor = ParcelExtractor::embedded().unwrap();
    for (name, input, expected) in positives() {
        let entities = run(&extractor, &input);
        let values: Vec<_> = entities.iter().map(|e| e.value.clone()).collect();
        assert_eq!(values, expected.into_iter().collect::<Vec<_>>(), "{name}");
        assert_eq!(entities[0].score, 850, "{name}");
        assert_eq!(entities[0].confidence, Confidence::Likely, "{name}");
    }
    for (name, input) in negatives() {
        assert!(run(&extractor, &input).is_empty(), "{name}");
    }
}

#[test]
fn host_hints_match_on_a_label_boundary_for_aligned_senders() {
    let extractor = hinted();
    let body = "Your shipment 1Z4E8752A038192654 left the depot.";
    assert_eq!(
        scores(&extractor, &aligned(INVENTED_HOST, "Shipped", body)),
        [900]
    );
    assert_eq!(
        scores(
            &extractor,
            &aligned("eu.parcels.example.com", "Shipped", body)
        ),
        [900]
    );
    for domain in [
        "otherparcels.example.com",
        "parcels.example.com.example.org",
        "example.com",
    ] {
        assert!(
            run(&extractor, &aligned(domain, "Shipped", body)).is_empty(),
            "{domain}"
        );
    }
    let mut unaligned = aligned(INVENTED_HOST, "Shipped", body);
    unaligned.auth.trust = Trust::Unknown;
    assert!(
        run(&extractor, &unaligned).is_empty(),
        "a From alone is no evidence"
    );
    let mut relayed = aligned(INVENTED_HOST, "Shipped", body);
    relayed.auth.trust = Trust::Relayed {
        provider: "relay.example.net".into(),
    };
    assert!(run(&extractor, &relayed).is_empty());

    let both = aligned(
        INVENTED_HOST,
        "Shipped",
        "UPS tracking number 1Z4E8752A038192654.",
    );
    let entities = run(&extractor, &both);
    assert_eq!(entities[0].score, 950);
    assert_eq!(entities[0].confidence, Confidence::Likely);
    assert_eq!(
        entities[0].evidence,
        ["check_digit", "keyword", "carrier_keyword", "host_hint"]
    );
    assert!(
        run(
            &ParcelExtractor::embedded().unwrap(),
            &aligned(INVENTED_HOST, "Shipped", body)
        )
        .is_empty(),
        "the embedded table knows no invented host"
    );
}

#[test]
fn ambiguous_numbers_need_carrier_evidence() {
    let table = TABLE.replace(
        "[carriers.dhl_express]",
        "[carriers.other_express]\ncheck = \"dhl_express\"\npatterns = [\"DDDDDDDDDD\"]\nkeywords = [\"other express\"]\nhosts = [\"other.example.org\"]\n\n[carriers.dhl_express]",
    );
    let extractor = ParcelExtractor::with_table(&table, lexicon()).unwrap();
    assert!(run(&extractor, &shop("Tracking number 4738291051")).is_empty());
    let carrier_of = |input: &MessageInput| match run(&extractor, input).first().map(|e| &e.value) {
        Some(EntityValue::Tracking { carrier, .. }) => carrier.clone(),
        _ => String::new(),
    };
    assert_eq!(
        carrier_of(&shop("Other Express tracking number 4738291051")),
        "other_express"
    );
    assert_eq!(
        carrier_of(&shop("DHL tracking number 4738291051")),
        "dhl_express"
    );
    assert_eq!(
        carrier_of(&aligned("other.example.org", "s", "Tracking 4738291051")),
        "other_express"
    );
}

#[test]
fn low_scores_give_possible() {
    let table = TABLE.replace("keyword = 850", "keyword = 650");
    let extractor = ParcelExtractor::with_table(&table, lexicon()).unwrap();
    let entities = run(&extractor, &shop("Tracking number: RA123456785RU"));
    assert_eq!(entities[0].score, 650);
    assert_eq!(entities[0].confidence, Confidence::Possible);
}

#[test]
fn version_names_algorithm_table_and_lexicon() {
    let embedded = ParcelExtractor::embedded().unwrap();
    assert_eq!(embedded.id(), ID);
    let version = embedded.version();
    let parts: Vec<&str> = version.split('+').collect();
    assert_eq!(parts.len(), 3, "{version}");
    assert_eq!(parts[0], ALGORITHM.to_string());
    assert_eq!(parts[1].len(), 12);
    assert!(parts[1].bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(parts[2], lexicon().version());
    assert_ne!(hinted().version(), version);
    assert_eq!(ParcelExtractor::new(lexicon()).unwrap().version(), version);
    assert_eq!(
        ParcelExtractor::with_table("[scores]", lexicon()).err(),
        Some(ExtractError::Data("carriers_syntax"))
    );
}

#[test]
fn built_cases_keep_the_contract() {
    let mut cases: Vec<Case> = positives()
        .into_iter()
        .map(|(name, input, expected)| Case {
            name,
            input,
            expected: expected.into_iter().collect(),
        })
        .collect();
    cases.extend(negatives().into_iter().map(|(name, input)| Case {
        name,
        input,
        expected: Vec::new(),
    }));
    conformance(&ParcelExtractor::embedded().unwrap(), &cases);

    let hinted_cases = vec![
        Case {
            name: "host-hint",
            input: aligned(INVENTED_HOST, "Shipped", "Shipment 1Z4E8752A038192654"),
            expected: found("ups", "1Z4E8752A038192654", Some(UPS_URL))
                .into_iter()
                .collect(),
        },
        Case {
            name: "host-hint-unaligned",
            input: {
                let mut input = aligned(INVENTED_HOST, "Shipped", "Shipment 1Z4E8752A038192654");
                input.auth.trust = Trust::Unverified;
                input
            },
            expected: Vec::new(),
        },
    ];
    conformance(&hinted(), &hinted_cases);
}
