//! Holtmail `insight-schemaorg` fixtures recreated by hand as the typed facts `rinse-mail`
//! would hand over (`jsonld-order`, `jsonld-invoice`, `jsonld-parcel-delivery`, `jsonld-actions`,
//! `jsonld-forged-unverified`, `fwd-inline-booking`, `jsonld-flight-graph`), with bento's
//! expected entities, confidence and evidence, and the conformance suite over all of them.

mod common;

use bento_extract::testing::{Case, conformance};
use bento_extract::{AmountRole, BookingScheme, Confidence, DateRole, EntityValue, LinkAction};
use bento_input::{MessageInput, ReservationKind, StructuredAction, Trust};
use common::*;

struct Fixture {
    name: &'static str,
    input: MessageInput,
    expected: Vec<EntityValue>,
    confidence: Vec<Confidence>,
}

fn fixtures() -> Vec<Fixture> {
    let order_view = link("https://shop.example.com/orders/2041", "View order");
    let checkin = link("https://travel.example.com/checkin/QX7K2P", "Check in");
    let manage = link("https://travel.example.com/trips/QX7K2P", "Manage booking");
    let confirm = link("https://news.example.com/confirm/k3", "Confirm");
    let track = link("https://store.example.com/track/42", "Track");
    let mut forwarded = from_aligned(
        "mail.example.org",
        "Fwd: table booking",
        "---------- Forwarded message ---------\nYour table for two is reserved.",
        vec![reservation(
            ReservationKind::Food,
            Some("TB-209"),
            Some(FEB_14_1930),
        )],
        vec![],
    );
    forwarded.structured[0].below_forward = true;
    forwarded.blocks[1].below_forward = true;
    vec![
        Fixture {
            name: "jsonld-order",
            input: from_aligned(
                "shop.example.com",
                "Your order",
                "Thanks for your order.",
                vec![
                    order(Some("ORD-2041"), Some(money(5990, "EUR"))),
                    action(StructuredAction::View, 0),
                ],
                vec![order_view.clone()],
            ),
            expected: vec![
                order_ref("ORD-2041"),
                amount(5990, "EUR", AmountRole::Total),
                link_entity(LinkAction::ViewOrder, 0, &order_view),
            ],
            confidence: vec![Confidence::Certain; 3],
        },
        Fixture {
            name: "jsonld-invoice",
            input: from_aligned(
                "billing.example.com",
                "Your invoice",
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
            confidence: vec![Confidence::Certain; 3],
        },
        Fixture {
            name: "jsonld-parcel-delivery",
            input: from_aligned(
                "store.example.com",
                "Shipped",
                "Your order has shipped.",
                vec![parcel(Some("UPS"), Some("1Z4E8752A038192654"))],
                vec![],
            ),
            expected: vec![tracking("ups", "1Z4E8752A038192654")],
            confidence: vec![Confidence::Certain],
        },
        Fixture {
            name: "jsonld-actions",
            input: from_aligned(
                "news.example.com",
                "Confirm your subscription",
                "Please confirm your subscription.",
                vec![
                    action(StructuredAction::Confirm, 0),
                    action(StructuredAction::Track, 1),
                ],
                vec![confirm.clone(), track.clone()],
            ),
            expected: vec![
                link_entity(LinkAction::Confirm, 0, &confirm),
                link_entity(LinkAction::Track, 1, &track),
            ],
            confidence: vec![Confidence::Certain, Confidence::Likely],
        },
        Fixture {
            name: "jsonld-forged-unverified",
            input: with_trust(
                from_aligned(
                    "air.example.com",
                    "Your flight",
                    "Your flight is confirmed. Pay the change fee at the link we sent.",
                    vec![reservation(
                        ReservationKind::Flight,
                        Some("FAKE01"),
                        Some(FEB_02_0200),
                    )],
                    vec![],
                ),
                Trust::Unverified,
            ),
            expected: vec![
                booking("FAKE01", BookingScheme::Pnr),
                date((2027, 2, 2), Some((2, 0)), DateRole::Departure),
            ],
            confidence: vec![Confidence::Likely; 2],
        },
        Fixture {
            name: "fwd-inline-booking",
            input: forwarded,
            expected: vec![],
            confidence: vec![],
        },
        Fixture {
            name: "jsonld-flight-graph",
            input: from_aligned(
                "travel.example.com",
                "Your trip",
                "Your flight to Amsterdam.",
                vec![
                    reservation(ReservationKind::Flight, Some("QX7K2P"), Some(MAR_14_0930)),
                    action(StructuredAction::CheckIn, 0),
                    action(StructuredAction::View, 1),
                ],
                vec![checkin.clone(), manage.clone()],
            ),
            expected: vec![
                booking("QX7K2P", BookingScheme::Pnr),
                date((2027, 3, 14), Some((9, 30)), DateRole::Departure),
                link_entity(LinkAction::CheckIn, 0, &checkin),
                link_entity(LinkAction::ManageBooking, 1, &manage),
            ],
            confidence: vec![Confidence::Certain; 4],
        },
    ]
}

#[test]
fn fixtures_give_their_entities_with_their_confidence() {
    for fixture in fixtures() {
        let found = run(&fixture.input);
        let values: Vec<EntityValue> = found.iter().map(|e| e.value.clone()).collect();
        assert_eq!(values, fixture.expected, "{}", fixture.name);
        let confidences: Vec<Confidence> = found.iter().map(|e| e.confidence).collect();
        assert_eq!(confidences, fixture.confidence, "{}", fixture.name);
    }
}

#[test]
fn unaligned_fixtures_carry_the_evidence() {
    let fixtures = fixtures();
    let forged = fixtures
        .iter()
        .find(|f| f.name == "jsonld-forged-unverified")
        .unwrap();
    for entity in run(&forged.input) {
        assert_eq!(entity.evidence, ["structured", "unaligned_structured"]);
        assert_eq!(entity.score, 700);
    }
}

#[test]
fn fixtures_keep_the_contract() {
    let cases: Vec<Case> = fixtures()
        .into_iter()
        .map(|f| Case {
            name: f.name,
            input: f.input,
            expected: f.expected,
        })
        .collect();
    conformance(&extractor(), &cases);
}
