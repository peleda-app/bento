//! The extractor never panics, is deterministic, keeps its cap and reports only values present
//! at their location, on random structured facts, random links and the hostile corpus.

mod common;

use bento_extract::testing::hostile_corpus;
use bento_extract::{Confidence, Extractor, MAX_EXTRACTOR_ENTITIES, Prepared, verify_entities};
use bento_input::{
    Link, LinkWarnings, MessageInput, Money, ReservationKind, SenderAuth, StructuredAction,
    StructuredHint, StructuredItem, Trust, verify,
};
use bento_lexicon::Lexicon;
use common::extractor;
use proptest::prelude::*;

const TEXTS: &[&str] = &[
    "ORD-2041",
    " qx7k2p ",
    "ЗК-7731",
    "１０４２",
    "𝟏𝟐𝟑",
    "١٢٣",
    "1Z 4E8 752",
    "RA123456785RU",
    "---",
    "",
    "UPS",
    "Почта России",
    "Contoso Parcels",
    "straße",
    "Ⓟ7",
    "a\u{a0}b",
];

fn text() -> impl Strategy<Value = Option<String>> {
    proptest::option::of(prop_oneof![
        proptest::sample::select(TEXTS).prop_map(str::to_string),
        "[A-Za-z0-9 \\-/#]{0,60}",
    ])
}

fn money() -> impl Strategy<Value = Option<Money>> {
    proptest::option::of(
        (
            any::<i64>(),
            proptest::sample::select(&["EUR", "USD", "RUB", "JPY"][..]),
        )
            .prop_map(|(minor, currency)| Money {
                minor,
                currency: currency.to_string(),
            }),
    )
}

fn kind() -> impl Strategy<Value = ReservationKind> {
    proptest::sample::select(
        &[
            ReservationKind::Flight,
            ReservationKind::Lodging,
            ReservationKind::Train,
            ReservationKind::Bus,
            ReservationKind::RentalCar,
            ReservationKind::Event,
            ReservationKind::Food,
            ReservationKind::Taxi,
        ][..],
    )
}

fn action() -> impl Strategy<Value = StructuredAction> {
    proptest::sample::select(
        &[
            StructuredAction::Confirm,
            StructuredAction::Track,
            StructuredAction::View,
            StructuredAction::Save,
            StructuredAction::Rsvp,
            StructuredAction::CheckIn,
        ][..],
    )
}

fn item(links: u32) -> impl Strategy<Value = StructuredItem> {
    prop_oneof![
        (text(), money()).prop_map(|(number, total)| StructuredItem::Order {
            number,
            merchant: None,
            total,
        }),
        (text(), money(), proptest::option::of(any::<i64>())).prop_map(|(number, total, due)| {
            StructuredItem::Invoice {
                number,
                provider: None,
                total,
                due,
            }
        }),
        (text(), text()).prop_map(|(carrier, tracking_number)| StructuredItem::Parcel {
            carrier,
            tracking_number,
        }),
        (kind(), text(), proptest::option::of(any::<i64>())).prop_map(
            |(kind, reference, start)| StructuredItem::Reservation {
                kind,
                reference,
                provider: None,
                start,
            }
        ),
        (action(), 0..links).prop_map(|(kind, link)| StructuredItem::Action { kind, link }),
    ]
}

fn link() -> impl Strategy<Value = Link> {
    (
        proptest::sample::select(
            &[
                "https://shop.example.com/a",
                "https://login.example.net/b",
                "http://192.0.2.1/c",
                "mailto:help@example.com",
            ][..],
        ),
        any::<(bool, bool, bool, bool)>(),
    )
        .prop_map(|(url, (removed, footer, forward, punycode))| Link {
            href: (!removed).then(|| url.to_string()),
            host: if removed {
                None
            } else {
                bento_input::href_host(url).map(str::to_string)
            },
            text: "Open".into(),
            in_footer: footer,
            below_forward: forward,
            warnings: LinkWarnings {
                punycode,
                ..LinkWarnings::default()
            },
            ..Link::default()
        })
}

fn input() -> impl Strategy<Value = MessageInput> {
    (
        proptest::collection::vec(link(), 1..4),
        any::<bool>(),
        proptest::collection::vec(any::<bool>(), 0..16),
    )
        .prop_flat_map(|(links, aligned, forwarded)| {
            let count = u32::try_from(links.len()).unwrap();
            (
                Just(links),
                Just(aligned),
                proptest::collection::vec(item(count), forwarded.len()),
                Just(forwarded),
            )
        })
        .prop_map(|(links, aligned, items, forwarded)| MessageInput {
            subject: "Your order".into(),
            links,
            structured: items
                .into_iter()
                .zip(forwarded)
                .map(|(item, below_forward)| StructuredHint {
                    item,
                    below_forward,
                })
                .collect(),
            auth: SenderAuth {
                trust: if aligned {
                    Trust::Aligned {
                        domain: "shop.example.com".into(),
                    }
                } else {
                    Trust::Unverified
                },
                ..SenderAuth::default()
            },
            ..MessageInput::default()
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn random_facts_keep_the_contract(input in input()) {
        prop_assume!(verify(&input).is_ok());
        let lexicon = Lexicon::embedded().unwrap();
        let prepared = Prepared::new(&input, lexicon);
        let first = extractor().extract(&prepared);
        prop_assert_eq!(&first, &extractor().extract(&prepared));
        prop_assert!(first.len() <= MAX_EXTRACTOR_ENTITIES);
        prop_assert_eq!(verify_entities(&input, &first), Ok(()));
        let aligned = input.auth.trust.aligned_domain().is_some();
        for entity in &first {
            prop_assert!(entity.grade.is_none());
            prop_assert!(aligned || entity.confidence == Confidence::Likely);
        }
        let explained = extractor().explain(&prepared);
        prop_assert_eq!(&explained, &extractor().explain(&prepared));
    }
}

#[test]
fn hostile_corpus_gives_nothing() {
    let lexicon = Lexicon::embedded().unwrap();
    for input in hostile_corpus() {
        let prepared = Prepared::new(&input, lexicon);
        assert!(extractor().extract(&prepared).is_empty());
    }
}

#[test]
fn every_cap_at_once_stays_bounded() {
    let links: Vec<Link> = (0..bento_input::MAX_LINKS)
        .map(|i| Link {
            href: Some(format!("https://shop.example.com/{i}")),
            host: Some("shop.example.com".into()),
            text: "Open".into(),
            ..Link::default()
        })
        .collect();
    let long = "7".repeat(bento_input::MAX_IDENTIFIER_CHARS);
    let structured: Vec<StructuredHint> = (0..bento_input::MAX_STRUCTURED)
        .map(|i| StructuredHint {
            item: if i % 2 == 0 {
                StructuredItem::Invoice {
                    number: Some(format!("{}{i:02}", &long[..62])),
                    provider: Some("N".repeat(bento_input::MAX_NAME_CHARS)),
                    total: Some(Money {
                        minor: i64::MAX,
                        currency: "EUR".into(),
                    }),
                    due: Some(253_402_300_799),
                }
            } else {
                StructuredItem::Action {
                    kind: StructuredAction::Confirm,
                    link: u32::try_from(i).unwrap(),
                }
            },
            below_forward: false,
        })
        .collect();
    let input = MessageInput {
        links,
        structured,
        auth: SenderAuth {
            trust: Trust::Aligned {
                domain: "shop.example.com".into(),
            },
            ..SenderAuth::default()
        },
        ..MessageInput::default()
    };
    assert_eq!(verify(&input), Ok(()));
    let found = extractor().extract(&Prepared::new(&input, Lexicon::embedded().unwrap()));
    assert_eq!(found.len(), MAX_EXTRACTOR_ENTITIES);
    assert_eq!(verify_entities(&input, &found), Ok(()));
}
