//! Hand-written messages in the shapes real mail takes (HTML table rows split into cells,
//! headings, plain-text receipts, forwarded copies), invented brands and values: what each gives,
//! with confidence and location, and the conformance suite over all of them.

mod common;

use bento_extract::testing::{Case, aligned, conformance};
use bento_extract::{Confidence, EntityValue, Location, Provenance};
use bento_input::{BlockRole, MessageInput, TextBlock};
use common::*;

struct Fixture {
    name: &'static str,
    input: MessageInput,
    expected: Vec<(EntityValue, Confidence)>,
}

fn with_blocks(domain: &str, subject: &str, blocks: Vec<TextBlock>) -> MessageInput {
    let mut input = aligned(domain, subject, "");
    input.blocks = blocks;
    input
}

fn para(text: &str) -> TextBlock {
    cell(text, BlockRole::Paragraph)
}

fn td(text: &str) -> TextBlock {
    cell(text, BlockRole::TableCell)
}

fn fixtures() -> Vec<Fixture> {
    let mut forwarded = with_blocks(
        "mail.example.org",
        "Fwd: your trip",
        vec![
            para("See my booking below."),
            para("---------- Forwarded message ---------"),
            para("Booking reference: QX7T2B"),
            para("E-ticket number: 555-2345678901"),
        ],
    );
    for block in forwarded.blocks.iter_mut().skip(1) {
        block.below_forward = true;
    }
    let reply = with_blocks(
        "mail.example.org",
        "Re: order",
        vec![
            para("Thanks, got it."),
            cell("Order number: 48213907", BlockRole::Quote),
        ],
    );
    vec![
        Fixture {
            name: "airline-itinerary-en",
            input: with_blocks(
                "air.example.com",
                "Your Example Air itinerary",
                vec![
                    cell("Your trip is booked", BlockRole::Heading),
                    td("Booking reference"),
                    td("QX7T2B"),
                    td("E-ticket number"),
                    td("555 2345678901"),
                    para("Departure 14 March 2027, 09:30, gate 12."),
                    para("Total paid: 249.00 EUR"),
                ],
            ),
            expected: vec![
                (pnr("QX7T2B"), Confidence::Possible),
                (ticket("5552345678901"), Confidence::Possible),
            ],
        },
        Fixture {
            name: "airline-itinerary-ru",
            input: with_blocks(
                "air.example.ru",
                "Маршрутная квитанция",
                vec![
                    para("Код бронирования: QX7T2B"),
                    para("Номер электронного билета: 555-2345678901"),
                    para("Вылет 14 марта 2027 в 09:30."),
                    para("Если у вас есть вопросы, позвоните по телефону 8 800 000-00-00."),
                ],
            ),
            expected: vec![
                (pnr("QX7T2B"), Confidence::Likely),
                (ticket("5552345678901"), Confidence::Likely),
            ],
        },
        Fixture {
            name: "shop-order-en",
            input: with_blocks(
                "shop.example.com",
                "Fabrikam Shop: order #A-10442 confirmed",
                vec![
                    para("Thanks for shopping with Fabrikam Shop!"),
                    para("Order number: A-10442"),
                    para("Questions about your order? Call 555 0100 123."),
                    para("Subtotal 45.00 USD, total 49.90 USD."),
                    para("Use promo code SPRING25 on your next order."),
                ],
            ),
            expected: vec![(order("A-10442"), Confidence::Likely)],
        },
        Fixture {
            name: "shop-order-ru",
            input: with_blocks(
                "shop.example.ru",
                "Заказ оформлен",
                vec![
                    para("Спасибо за покупку!"),
                    para("Номер заказа: 4821-3907"),
                    para("Итого: 4 590 ₽"),
                    para("Трек-номер появится позже."),
                ],
            ),
            expected: vec![(order("4821-3907"), Confidence::Likely)],
        },
        Fixture {
            name: "invoice-de",
            input: with_blocks(
                "billing.example.de",
                "Ihre Rechnung",
                vec![
                    para("Guten Tag,"),
                    para("anbei Ihre Rechnung. Rechnungsnummer: RE-2027-0042"),
                    para("Bestellnummer 4711-2027"),
                    para("Zahlbar bis 14.03.2027."),
                ],
            ),
            expected: vec![
                (order("4711-2027"), Confidence::Likely),
                (invoice("RE-2027-0042"), Confidence::Likely),
            ],
        },
        Fixture {
            name: "hotel-fr",
            input: with_blocks(
                "hotel.example.fr",
                "Confirmation de réservation",
                vec![
                    para("Merci pour votre réservation."),
                    para("Numéro de réservation : 84736291"),
                    para("Arrivée le 14 mars 2027."),
                ],
            ),
            expected: vec![(booking("84736291"), Confidence::Likely)],
        },
        Fixture {
            name: "rail-es",
            input: with_blocks(
                "tren.example.es",
                "Tu billete",
                vec![
                    para("Localizador: QX7T2B"),
                    para("Salida: 14/03/2027 09:30"),
                ],
            ),
            expected: vec![(pnr("QX7T2B"), Confidence::Likely)],
        },
        Fixture {
            name: "helpdesk-ticket",
            input: with_blocks(
                "support.example.com",
                "Ticket #48213 updated",
                vec![
                    para("Your ticket number is 48213."),
                    para("Reply to this email to add a comment."),
                ],
            ),
            expected: vec![],
        },
        Fixture {
            name: "otp-message",
            input: with_blocks(
                "bank.example.com",
                "Your verification code",
                vec![
                    para("Your verification code is 482913."),
                    para("It expires in 10 minutes. We will never call you to ask for it."),
                ],
            ),
            expected: vec![],
        },
        Fixture {
            name: "newsletter-promo",
            input: with_blocks(
                "news.example.com",
                "Spring sale: 20% off",
                vec![
                    para("Use code SPRING25 for 20% off your next order."),
                    para("Offer valid until 2027-03-14."),
                ],
            ),
            expected: vec![],
        },
        Fixture {
            name: "shipping-notice",
            input: with_blocks(
                "shop.example.com",
                "Your order has shipped",
                vec![
                    para("Order number 48213907 has shipped."),
                    para("Tracking number: 1Z999AA10123456784"),
                ],
            ),
            expected: vec![(order("48213907"), Confidence::Likely)],
        },
        Fixture {
            name: "forwarded-booking",
            input: forwarded,
            expected: vec![],
        },
        Fixture {
            name: "quoted-reply",
            input: reply,
            expected: vec![],
        },
    ]
}

#[test]
fn fixtures_give_their_values_and_confidence() {
    for fixture in fixtures() {
        let found: Vec<(EntityValue, Confidence)> = run(&fixture.input)
            .into_iter()
            .map(|e| (e.value, e.confidence))
            .collect();
        assert_eq!(found, fixture.expected, "{}", fixture.name);
    }
}

#[test]
fn table_cells_are_located_in_their_own_block() {
    let fixtures = fixtures();
    let itinerary = &fixtures[0].input;
    let found = run(itinerary);
    assert_eq!(
        found[0].location,
        Location::Block {
            block: 2,
            start: 0,
            end: 6
        }
    );
    assert_eq!(
        found[1].location,
        Location::Block {
            block: 4,
            start: 0,
            end: 14
        }
    );
    assert!(found.iter().all(|e| e.provenance == Provenance::Text));
}

#[test]
fn subject_and_body_values_merge() {
    let fixtures = fixtures();
    let shop = fixtures.iter().find(|f| f.name == "shop-order-en").unwrap();
    let found = run(&shop.input);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].provenance, Provenance::Subject);
}

#[test]
fn fixtures_keep_the_contract() {
    let cases: Vec<Case> = fixtures()
        .into_iter()
        .map(|f| Case {
            name: f.name,
            input: f.input,
            expected: f.expected.into_iter().map(|(v, _)| v).collect(),
        })
        .collect();
    conformance(&extractor(), &cases);
}
