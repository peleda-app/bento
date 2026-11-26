//! The contract's conformance suite over built inputs: every structured kind from aligned and
//! unaligned senders in English and Russian messages, forwarded data, actions and their links, the
//! security rules (`vuln_*`) and the shared personal-mail and hostile corpora.

mod common;

use bento_extract::testing::{Case, conformance};
use bento_extract::{
    AmountRole, BookingScheme, Confidence, DateRole, EntityValue, ExtractError, Extractor,
    LinkAction, Location, Prepared, Provenance,
};
use bento_extract_structured::{ALGORITHM, ID, StructuredExtractor, UNKNOWN_CARRIER};
use bento_input::{LinkWarnings, ReservationKind, StructuredAction, Trust};
use bento_lexicon::Lexicon;
use common::*;

fn shop_order() -> bento_input::MessageInput {
    from_aligned(
        "shop.example.com",
        "Your order ORD-2041",
        "Thanks for your order.",
        vec![
            order(Some("ORD-2041"), Some(money(5990, "EUR"))),
            action(StructuredAction::View, 0),
        ],
        vec![link("https://shop.example.com/orders/2041", "View order")],
    )
}

fn positives() -> Vec<Case> {
    let order_input = shop_order();
    let view = order_input.links[0].clone();
    let confirm_link = link("https://news.example.com/confirm/k3", "Confirm");
    let track_link = link("https://store.example.com/track/42", "Track");
    vec![
        Case {
            name: "order-en",
            input: order_input,
            expected: vec![
                order_ref("ORD-2041"),
                amount(5990, "EUR", AmountRole::Total),
                link_entity(LinkAction::ViewOrder, 0, &view),
            ],
        },
        Case {
            name: "order-ru",
            input: from_aligned(
                "shop.example.ru",
                "Ваш заказ оформлен",
                "Спасибо за заказ!",
                vec![order(Some("ЗК-7731"), Some(money(459_000, "RUB")))],
                vec![],
            ),
            expected: vec![
                order_ref("ЗК-7731"),
                amount(459_000, "RUB", AmountRole::Total),
            ],
        },
        Case {
            name: "order-total-only",
            input: from_aligned(
                "shop.example.com",
                "Receipt",
                "Thank you.",
                vec![order(None, Some(money(1200, "USD")))],
                vec![],
            ),
            expected: vec![amount(1200, "USD", AmountRole::Total)],
        },
        Case {
            name: "invoice-en",
            input: from_aligned(
                "billing.example.org",
                "Your invoice is ready",
                "Your invoice is ready.",
                vec![invoice(
                    Some("INV-0091"),
                    Some(money(8420, "EUR")),
                    Some(JAN_15),
                )],
                vec![],
            ),
            expected: vec![
                invoice_ref("INV-0091"),
                amount(8420, "EUR", AmountRole::Due),
                date((2027, 1, 15), None, DateRole::Due),
            ],
        },
        Case {
            name: "invoice-ru-due-with-time",
            input: from_aligned(
                "billing.example.ru",
                "Счёт на оплату",
                "Счёт во вложении.",
                vec![invoice(Some("2027/0042"), None, Some(MAR_14_0930))],
                vec![],
            ),
            expected: vec![
                invoice_ref("2027/0042"),
                date((2027, 3, 14), Some((9, 30)), DateRole::Due),
            ],
        },
        Case {
            name: "parcel-known-carrier",
            input: from_aligned(
                "store.example.com",
                "Your order has shipped",
                "Your order has shipped.",
                vec![parcel(Some("UPS"), Some("1z 4e8 752 a03 8192 654"))],
                vec![],
            ),
            expected: vec![tracking("ups", "1Z4E8752A038192654")],
        },
        Case {
            name: "parcel-ru-carrier",
            input: from_aligned(
                "store.example.ru",
                "Заказ отправлен",
                "Посылка в пути.",
                vec![parcel(Some("Почта России"), Some("RA123456785RU"))],
                vec![],
            ),
            expected: vec![tracking("russian_post", "RA123456785RU")],
        },
        Case {
            name: "parcel-invented-carrier",
            input: from_aligned(
                "store.example.com",
                "Shipped",
                "Shipped.",
                vec![parcel(Some("Contoso Parcels"), Some("CP-4471-0093"))],
                vec![],
            ),
            expected: vec![tracking("contoso_parcels", "CP44710093")],
        },
        Case {
            name: "parcel-no-carrier",
            input: from_aligned(
                "store.example.com",
                "Shipped",
                "Shipped.",
                vec![parcel(None, Some("CP44710093"))],
                vec![],
            ),
            expected: vec![tracking(UNKNOWN_CARRIER, "CP44710093")],
        },
        Case {
            name: "flight-en",
            input: from_aligned(
                "air.example.com",
                "Your flight is confirmed",
                "Booking confirmed.",
                vec![reservation(
                    ReservationKind::Flight,
                    Some("qx7k2p"),
                    Some(FEB_02_0200),
                )],
                vec![],
            ),
            expected: vec![
                booking("QX7K2P", BookingScheme::Pnr),
                date((2027, 2, 2), Some((2, 0)), DateRole::Departure),
            ],
        },
        Case {
            name: "hotel-ru",
            input: from_aligned(
                "hotel.example.ru",
                "Бронирование подтверждено",
                "Ждём вас!",
                vec![reservation(
                    ReservationKind::Lodging,
                    Some("бр-5521"),
                    Some(APR_10),
                )],
                vec![],
            ),
            expected: vec![
                booking("БР-5521", BookingScheme::Hotel),
                date((2027, 4, 10), None, DateRole::CheckIn),
            ],
        },
        Case {
            name: "table-reservation",
            input: from_aligned(
                "bistro.example.net",
                "Your table is reserved",
                "Your table for two is reserved.",
                vec![reservation(
                    ReservationKind::Food,
                    Some("TB-209"),
                    Some(FEB_14_1930),
                )],
                vec![],
            ),
            expected: vec![
                booking("TB-209", BookingScheme::Generic),
                date((2027, 2, 14), Some((19, 30)), DateRole::Event),
            ],
        },
        Case {
            name: "actions-confirm-track",
            input: from_aligned(
                "news.example.com",
                "Confirm your subscription",
                "Please confirm your subscription.",
                vec![
                    action(StructuredAction::Confirm, 0),
                    action(StructuredAction::Track, 1),
                ],
                vec![confirm_link.clone(), track_link.clone()],
            ),
            expected: vec![
                link_entity(LinkAction::Confirm, 0, &confirm_link),
                link_entity(LinkAction::Track, 1, &track_link),
            ],
        },
    ]
}

fn negatives() -> Vec<Case> {
    let mut forwarded = shop_order();
    for hint in &mut forwarded.structured {
        hint.below_forward = true;
    }
    let mut forwarded_link = from_aligned(
        "shop.example.com",
        "Fwd: confirm",
        "See below.",
        vec![action(StructuredAction::Confirm, 0)],
        vec![link("https://shop.example.com/confirm/9", "Confirm")],
    );
    forwarded_link.links[0].below_forward = true;
    let mut no_href = from_aligned(
        "shop.example.com",
        "Confirm",
        "Confirm.",
        vec![action(StructuredAction::Confirm, 0)],
        vec![link("https://shop.example.com/confirm/9", "Confirm")],
    );
    no_href.links[0].href = None;
    no_href.links[0].host = None;
    let mut mailto = no_href.clone();
    mailto.links[0].href = Some("mailto:help@example.com".into());
    vec![
        Case {
            name: "forwarded-hints",
            input: forwarded,
            expected: vec![],
        },
        Case {
            name: "forwarded-link",
            input: forwarded_link,
            expected: vec![],
        },
        Case {
            name: "link-without-target",
            input: no_href,
            expected: vec![],
        },
        Case {
            name: "mailto-link",
            input: mailto,
            expected: vec![],
        },
        Case {
            name: "pass-only",
            input: from_aligned(
                "air.example.com",
                "Boarding pass",
                "Your boarding pass is attached.",
                vec![bento_input::StructuredItem::Pass {
                    kind: bento_input::PassKind::Boarding,
                    organization: Some("Example Air".into()),
                }],
                vec![],
            ),
            expected: vec![],
        },
        Case {
            name: "rsvp-unmapped",
            input: from_aligned(
                "events.example.com",
                "You're invited",
                "Join us.",
                vec![action(StructuredAction::Rsvp, 0)],
                vec![link("https://events.example.com/rsvp/1", "RSVP")],
            ),
            expected: vec![],
        },
        Case {
            name: "view-without-context",
            input: from_aligned(
                "shop.example.com",
                "Hello",
                "Hello.",
                vec![action(StructuredAction::View, 0)],
                vec![link("https://shop.example.com/x", "View")],
            ),
            expected: vec![],
        },
        Case {
            name: "empty-and-bad-fields",
            input: from_aligned(
                "shop.example.com",
                "Order",
                "Order.",
                vec![
                    order(Some("  "), Some(money(-100, "EUR"))),
                    parcel(Some("UPS"), Some("1Z/77")),
                    parcel(Some("UPS"), None),
                    invoice(None, None, Some(i64::MAX)),
                    reservation(ReservationKind::Flight, Some("---"), None),
                ],
                vec![],
            ),
            expected: vec![],
        },
    ]
}

#[test]
fn built_cases_keep_the_contract() {
    let mut cases = positives();
    cases.extend(negatives());
    conformance(&extractor(), &cases);
}

#[test]
fn aligned_entities_are_certain_and_located_at_their_hint() {
    let found = run(&shop_order());
    assert_eq!(found.len(), 3);
    for (entity, location) in found.iter().zip([
        Location::Structured { index: 0 },
        Location::Structured { index: 0 },
        Location::Link { link: 0 },
    ]) {
        assert_eq!(entity.confidence, Confidence::Certain);
        assert_eq!(entity.score, 1000);
        assert_eq!(entity.provenance, Provenance::Structured);
        assert_eq!(entity.location, location);
        assert_eq!(entity.evidence, ["structured", "aligned"]);
        assert_eq!(entity.extractor, ID);
    }
}

#[test]
fn vuln_unaligned_structured_is_never_certain() {
    for trust in [
        Trust::Unverified,
        Trust::Unknown,
        Trust::Relayed {
            provider: "relay.example.net".into(),
        },
    ] {
        let found = run(&with_trust(shop_order(), trust));
        assert_eq!(found.len(), 3);
        for entity in &found {
            assert_eq!(entity.confidence, Confidence::Likely);
            assert_eq!(entity.score, 700);
            assert!(entity.evidence.iter().any(|e| e == "unaligned_structured"));
        }
    }
    let anonymous = anonymous(
        "Your flight",
        "Pay the change fee at the link we sent.",
        vec![reservation(
            ReservationKind::Flight,
            Some("FAKE01"),
            Some(FEB_02_0200),
        )],
    );
    let found = run(&anonymous);
    assert_eq!(found.len(), 2);
    assert!(found.iter().all(|e| e.confidence == Confidence::Likely));
}

#[test]
fn vuln_forwarded_structured_data_gives_nothing() {
    let mut input = shop_order();
    input.structured[1].below_forward = true;
    assert_eq!(
        run(&input).into_iter().map(|e| e.value).collect::<Vec<_>>(),
        [
            order_ref("ORD-2041"),
            amount(5990, "EUR", AmountRole::Total)
        ]
    );
    input.structured[0].below_forward = true;
    assert!(run(&input).is_empty());

    let confirm = link("https://shop.example.com/confirm/9", "Confirm");
    let mut input = from_aligned(
        "shop.example.com",
        "Fwd: your order",
        "See below.",
        vec![
            order(Some("ORD-9"), None),
            action(StructuredAction::Confirm, 0),
        ],
        vec![confirm.clone()],
    );
    input.structured[0].below_forward = true;
    assert_eq!(
        run(&input).into_iter().map(|e| e.value).collect::<Vec<_>>(),
        [link_entity(LinkAction::Confirm, 0, &confirm)]
    );
}

#[test]
fn vuln_structured_confirm_to_a_foreign_host_is_not_certain() {
    let foreign = link("https://login.example.net/confirm/9", "Confirm");
    let input = from_aligned(
        "bank.example.com",
        "Confirm",
        "Confirm your account.",
        vec![action(StructuredAction::Confirm, 0)],
        vec![foreign.clone()],
    );
    let found = run(&input);
    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0].value,
        link_entity(LinkAction::Confirm, 0, &foreign)
    );
    assert_eq!(found[0].confidence, Confidence::Likely);
    assert!(found[0].evidence.iter().any(|e| e == "foreign_destination"));

    let lookalike = link("https://bank.example.com.evil.example/confirm", "Confirm");
    let input = from_aligned(
        "bank.example.com",
        "Confirm",
        "Confirm.",
        vec![action(StructuredAction::Confirm, 0)],
        vec![lookalike],
    );
    assert_eq!(run(&input)[0].confidence, Confidence::Likely);

    let own = link("https://secure.bank.example.com/confirm", "Confirm");
    let input = from_aligned(
        "bank.example.com",
        "Confirm",
        "Confirm.",
        vec![action(StructuredAction::Confirm, 0)],
        vec![own],
    );
    assert_eq!(run(&input)[0].confidence, Confidence::Certain);
}

#[test]
fn vuln_structured_action_link_with_warnings_is_not_certain() {
    for warnings in [
        LinkWarnings {
            punycode: true,
            ..LinkWarnings::default()
        },
        LinkWarnings {
            mixed_script: true,
            ..LinkWarnings::default()
        },
        LinkWarnings {
            text_href_mismatch: true,
            ..LinkWarnings::default()
        },
        LinkWarnings {
            userinfo: true,
            ..LinkWarnings::default()
        },
    ] {
        let target = warned(
            link("https://bank.example.com/confirm", "Confirm"),
            warnings,
        );
        let input = from_aligned(
            "bank.example.com",
            "Confirm",
            "Confirm.",
            vec![action(StructuredAction::Confirm, 0)],
            vec![target.clone()],
        );
        let found = run(&input);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].value, link_entity(LinkAction::Confirm, 0, &target));
        assert_eq!(found[0].confidence, Confidence::Likely);
        assert!(found[0].evidence.iter().any(|e| e == "link_warning"));
    }
}

#[test]
fn vuln_structured_action_in_the_footer_is_not_certain() {
    let mut target = link("https://bank.example.com/confirm", "Confirm");
    target.in_footer = true;
    let input = from_aligned(
        "bank.example.com",
        "Confirm",
        "Confirm.",
        vec![action(StructuredAction::Confirm, 0)],
        vec![target],
    );
    let found = run(&input);
    assert_eq!(found[0].confidence, Confidence::Likely);
    assert!(found[0].evidence.iter().any(|e| e == "footer_link"));
}

#[test]
fn vuln_structured_confirm_on_an_image_only_link_gives_nothing() {
    let mut target = link("https://bank.example.com/confirm", "Confirm your email");
    target.text_is_alt = true;
    let input = from_aligned(
        "bank.example.com",
        "Confirm",
        "Confirm.",
        vec![action(StructuredAction::Confirm, 0)],
        vec![target.clone()],
    );
    assert!(run(&input).is_empty());
    let steps = extractor().explain(&Prepared::new(&input, Lexicon::embedded().unwrap()));
    assert!(steps.iter().any(|s| s.rule == "link_image_only"));

    let wallet = from_aligned(
        "air.example.com",
        "Boarding pass",
        "Boarding pass.",
        vec![action(StructuredAction::Save, 0)],
        vec![target],
    );
    assert_eq!(run(&wallet).len(), 1);
}

#[test]
fn vuln_structured_confirm_on_a_link_without_a_visible_label_gives_nothing() {
    for text in ["", "→", " . "] {
        let input = from_aligned(
            "bank.example.com",
            "Confirm",
            "Confirm.",
            vec![action(StructuredAction::Confirm, 0)],
            vec![link("https://bank.example.com/confirm", text)],
        );
        assert!(run(&input).is_empty(), "label of {} characters", text.len());
        let steps = extractor().explain(&Prepared::new(&input, Lexicon::embedded().unwrap()));
        assert!(steps.iter().any(|s| s.rule == "link_unlabelled"));
    }
}

#[test]
fn vuln_structured_confirm_over_plain_http_is_not_certain() {
    let input = from_aligned(
        "bank.example.com",
        "Confirm",
        "Confirm.",
        vec![action(StructuredAction::Confirm, 0)],
        vec![link("http://bank.example.com/confirm", "Confirm")],
    );
    let found = run(&input);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].confidence, Confidence::Likely);
    assert!(found[0].evidence.iter().any(|e| e == "insecure_scheme"));
    let track = from_aligned(
        "parcels.example.com",
        "Track",
        "Track.",
        vec![action(StructuredAction::Track, 0)],
        vec![link("http://parcels.example.com/track", "Track")],
    );
    assert_eq!(run(&track)[0].confidence, Confidence::Certain);
}

#[test]
fn vuln_lookalike_digits_in_structured_identifiers_are_refused() {
    let input = from_aligned(
        "shop.example.com",
        "Order",
        "Order.",
        vec![
            order(Some("ORD-𝟐𝟎𝟒𝟏"), None),
            invoice(Some("INV-٠٠٩١"), None, None),
            parcel(Some("UPS"), Some("1Z4E8752A03819265𝟒")),
            reservation(ReservationKind::Flight, Some("QX7K2Ⓟ"), None),
        ],
        vec![],
    );
    assert!(run(&input).is_empty());
}

#[test]
fn view_actions_follow_the_one_item_kind_present() {
    let view = link("https://travel.example.com/trips/QX7K2P", "Manage");
    let input = from_aligned(
        "travel.example.com",
        "Trip",
        "Trip.",
        vec![
            reservation(ReservationKind::Flight, Some("QX7K2P"), None),
            action(StructuredAction::View, 0),
        ],
        vec![view.clone()],
    );
    let found = run(&input);
    assert_eq!(
        found.last().map(|e| &e.value),
        Some(&link_entity(LinkAction::ManageBooking, 0, &view))
    );

    let input = from_aligned(
        "travel.example.com",
        "Trip",
        "Trip.",
        vec![
            reservation(ReservationKind::Flight, Some("QX7K2P"), None),
            order(Some("ORD-1"), None),
            action(StructuredAction::View, 0),
        ],
        vec![view.clone()],
    );
    assert!(
        run(&input)
            .iter()
            .all(|e| !matches!(e.value, EntityValue::Link { .. })),
        "two kinds of items make a view action ambiguous"
    );

    let save = link("https://travel.example.com/wallet", "Add to wallet");
    let input = from_aligned(
        "travel.example.com",
        "Pass",
        "Pass.",
        vec![
            action(StructuredAction::Save, 0),
            action(StructuredAction::CheckIn, 0),
        ],
        vec![save.clone()],
    );
    assert_eq!(
        run(&input).into_iter().map(|e| e.value).collect::<Vec<_>>(),
        [
            link_entity(LinkAction::WalletSave, 0, &save),
            link_entity(LinkAction::CheckIn, 0, &save)
        ]
    );
}

#[test]
fn equal_entities_collapse_and_the_cap_holds() {
    let input = from_aligned(
        "shop.example.com",
        "Orders",
        "Orders.",
        (0..16)
            .map(|_| order(Some("ORD-2041"), Some(money(5990, "EUR"))))
            .collect(),
        vec![],
    );
    assert_eq!(
        run(&input).into_iter().map(|e| e.value).collect::<Vec<_>>(),
        [
            order_ref("ORD-2041"),
            amount(5990, "EUR", AmountRole::Total)
        ]
    );

    let input = from_aligned(
        "billing.example.com",
        "Invoices",
        "Invoices.",
        (0..16)
            .map(|i| {
                invoice(
                    Some(&format!("INV-{i:04}")),
                    Some(money(100 + i, "EUR")),
                    Some(JAN_15 + i * 86_400),
                )
            })
            .collect(),
        vec![],
    );
    let found = run(&input);
    assert_eq!(found.len(), 16);
    assert_eq!(found[0].value, invoice_ref("INV-0000"));
    assert_eq!(found[15].location, Location::Structured { index: 5 });
}

#[test]
fn explain_names_rules_and_never_values() {
    let mut input = shop_order();
    input
        .structured
        .push(hint(parcel(Some("Contoso Parcels"), Some("CP-4471-0093"))));
    input.structured.push(hint(order(Some("𝟏𝟐𝟑"), None)));
    let lexicon = Lexicon::embedded().unwrap();
    let steps = extractor().explain(&Prepared::new(&input, lexicon));
    let rules: Vec<&str> = steps.iter().map(|s| s.rule.as_str()).collect();
    assert!(rules.contains(&"order"));
    assert!(rules.contains(&"chosen"));
    assert!(rules.contains(&"identifier_refused"));
    let printed = format!("{steps:?}");
    for secret in [
        "ORD-2041",
        "2041",
        "5990",
        "EUR",
        "shop.example.com",
        "Contoso",
        "contoso",
        "CP44710093",
        "Fabrikam",
    ] {
        assert!(!printed.contains(secret), "explain carries {secret}");
    }
}

#[test]
fn version_names_algorithm_and_table() {
    let version = extractor().version();
    let (algorithm, hash) = version.split_once('+').unwrap();
    assert_eq!(algorithm, ALGORITHM.to_string());
    assert_eq!(hash.len(), 12);
    assert!(hash.bytes().all(|b| b.is_ascii_hexdigit()));
    let other =
        StructuredExtractor::with_table(&TABLE.replace("likely = 700", "likely = 650")).unwrap();
    assert_ne!(other.version(), version);
    assert_eq!(
        StructuredExtractor::with_table("[scores]").err(),
        Some(ExtractError::Data("structured_syntax"))
    );
    let found = other.extract(&Prepared::new(
        &with_trust(shop_order(), Trust::Unverified),
        Lexicon::embedded().unwrap(),
    ));
    assert!(found.iter().all(|e| e.score == 650));
}
