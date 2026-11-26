#![allow(clippy::indexing_slicing)]

use bento_extract::testing::{aligned, message};
use bento_extract::{
    BookingScheme, Confidence, Entity, EntityValue, Extractor, Location, Prepared, Provenance,
    verify_entities,
};
use bento_input::{BlockRole, MessageInput, TextBlock};
use bento_lexicon::Lexicon;

use crate::RefsExtractor;

fn extractor() -> RefsExtractor {
    RefsExtractor::embedded().unwrap()
}

fn run(input: &MessageInput) -> Vec<Entity> {
    let found = extractor().extract(&Prepared::new(input, Lexicon::embedded().unwrap()));
    assert_eq!(verify_entities(input, &found), Ok(()));
    found
}

fn values(input: &MessageInput) -> Vec<EntityValue> {
    run(input).into_iter().map(|e| e.value).collect()
}

fn body(text: &str) -> Vec<EntityValue> {
    values(&aligned("shop.example.com", "Hello", text))
}

fn rules(input: &MessageInput) -> Vec<String> {
    extractor()
        .explain(&Prepared::new(input, Lexicon::embedded().unwrap()))
        .into_iter()
        .map(|s| s.rule)
        .collect()
}

fn refused_by(text: &str, rule: &str) {
    let input = aligned("shop.example.com", "Hello", text);
    assert!(values(&input).is_empty(), "{rule}: a value was found");
    assert!(
        rules(&input).iter().any(|r| r == rule),
        "{rule}: not the refusing rule, got {:?}",
        rules(&input)
    );
}

fn order(number: &str) -> EntityValue {
    EntityValue::OrderRef {
        number: number.into(),
    }
}

fn invoice(number: &str) -> EntityValue {
    EntityValue::InvoiceRef {
        number: number.into(),
    }
}

fn booking(reference: &str, scheme: BookingScheme) -> EntityValue {
    EntityValue::BookingRef {
        reference: reference.into(),
        scheme,
    }
}

fn ticket(number: &str) -> EntityValue {
    EntityValue::TicketNumber {
        number: number.into(),
    }
}

fn block(text: &str) -> TextBlock {
    TextBlock {
        text: text.into(),
        ..TextBlock::default()
    }
}

#[test]
fn order_numbers_after_their_prefix() {
    assert_eq!(body("Order number: A-10442"), [order("A-10442")]);
    assert_eq!(body("Your order number is 48213907."), [order("48213907")]);
    assert_eq!(body("Order #48213907 is confirmed"), [order("48213907")]);
    assert_eq!(body("Order no. 48213907"), [order("48213907")]);
    assert_eq!(body("Номер заказа: 48213907"), [order("48213907")]);
    assert_eq!(body("Заказ №4821-3907 оформлен"), [order("4821-3907")]);
    assert_eq!(
        body("Ihre Bestellnummer lautet 4711-2027."),
        [order("4711-2027")]
    );
    assert_eq!(body("Numéro de commande : 7731-2027"), [order("7731-2027")]);
    assert_eq!(body("Número de pedido: 55120"), [order("55120")]);
    assert_eq!(body("订单号：１２３４５６"), [order("123456")]);
    assert_eq!(body("ご注文番号は12345です"), [order("12345")]);
}

#[test]
fn invoice_numbers_after_their_prefix() {
    assert_eq!(
        body("Invoice no. INV-2027-0042"),
        [invoice("INV-2027-0042")]
    );
    assert_eq!(body("Счёт № 2027-0042 на оплату"), [invoice("2027-0042")]);
    assert_eq!(body("Счет № 2027-0042"), [invoice("2027-0042")]);
    assert_eq!(body("Rechnungsnummer: RE-55813"), [invoice("RE-55813")]);
    assert_eq!(
        body("Número de factura: F-2027-118"),
        [invoice("F-2027-118")]
    );
}

#[test]
fn booking_references_by_shape() {
    assert_eq!(
        body("Booking reference: QX7T2B"),
        [booking("QX7T2B", BookingScheme::Pnr)]
    );
    assert_eq!(
        body("Код бронирования: QX7T2B"),
        [booking("QX7T2B", BookingScheme::Pnr)]
    );
    assert_eq!(
        body("Buchungscode: QX7T2B"),
        [booking("QX7T2B", BookingScheme::Pnr)]
    );
    assert_eq!(
        body("Localizador: QX7T2B"),
        [booking("QX7T2B", BookingScheme::Pnr)]
    );
    assert_eq!(
        body("Reservation number: 84736291"),
        [booking("84736291", BookingScheme::Generic)]
    );
    assert_eq!(
        body("Booking number HB-1182-77"),
        [booking("HB-1182-77", BookingScheme::Generic)]
    );
}

#[test]
fn e_ticket_numbers_are_thirteen_digits() {
    assert_eq!(
        body("E-ticket number: 555-2345678901"),
        [ticket("5552345678901")]
    );
    assert_eq!(
        body("Ticket number 555 2345678901"),
        [ticket("5552345678901")]
    );
    assert_eq!(
        body("Номер билета: 5552345678901"),
        [ticket("5552345678901")]
    );
    refused_by("Your ticket number is 48213.", "ticket_shape");
    refused_by("Ticket number: 000-2345678901", "ticket_shape");
    refused_by("Ticket number 55-52345678901", "ticket_shape");
    refused_by("Ticket number 555 2345678901 2", "grouped");
}

#[test]
fn spaced_ticket_numbers_are_located_whole() {
    let input = aligned("air.example.com", "Ticket", "Ticket number 555 2345678901");
    let found = run(&input);
    assert_eq!(
        found[0].location,
        Location::Block {
            block: 0,
            start: 14,
            end: 28
        }
    );
}

#[test]
fn confidence_location_and_evidence() {
    let found = run(&aligned(
        "shop.example.com",
        "Hello",
        "Order number: A-10442",
    ));
    assert_eq!(found.len(), 1);
    let e = &found[0];
    assert_eq!(e.confidence, Confidence::Likely);
    assert_eq!(e.score, 750);
    assert_eq!(e.provenance, Provenance::Text);
    assert_eq!(
        e.location,
        Location::Block {
            block: 0,
            start: 14,
            end: 21
        }
    );
    assert_eq!(e.evidence, ["order_ref", "same_block", "reference_shape"]);
    assert_eq!(e.extractor, "refs");
    assert!(e.grade.is_none());
}

#[test]
fn draft_languages_and_letters_only_score_lower() {
    let found = run(&aligned(
        "shop.example.com",
        "Hi",
        "Numéro de commande : 7731-2027",
    ));
    assert_eq!(found[0].score, 700);
    assert!(found[0].evidence.iter().any(|e| e == "draft_language"));
    let found = run(&aligned(
        "air.example.com",
        "Hi",
        "Booking reference: QXWTRB",
    ));
    assert_eq!(found[0].value, booking("QXWTRB", BookingScheme::Pnr));
    assert_eq!(found[0].score, 650);
    assert_eq!(found[0].confidence, Confidence::Likely);
    assert!(found[0].evidence.iter().any(|e| e == "letters_only"));
}

#[test]
fn subject_values_have_subject_locations() {
    let input = aligned(
        "shop.example.com",
        "Your order #A1234 has shipped",
        "Thanks!",
    );
    let found = run(&input);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].value, order("A1234"));
    assert_eq!(found[0].provenance, Provenance::Subject);
    assert_eq!(found[0].location, Location::Subject { start: 12, end: 17 });
}

#[test]
fn next_block_values_are_possible() {
    let mut input = aligned("shop.example.com", "Hello", "");
    input.blocks = vec![block("Order number"), block("48213907"), block("Total")];
    let found = run(&input);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].value, order("48213907"));
    assert_eq!(found[0].confidence, Confidence::Possible);
    assert_eq!(found[0].score, 450);
    assert!(found[0].evidence.iter().any(|e| e == "next_block"));

    input.blocks = vec![block("Order number is"), block("48213907")];
    assert!(values(&input).is_empty());

    let mut footer = block("48213907");
    footer.in_footer = true;
    input.blocks = vec![block("Order number"), footer];
    assert!(values(&input).is_empty());
}

#[test]
fn the_window_is_three_tokens() {
    assert_eq!(
        body("Booking reference for you: QX7T2B"),
        [booking("QX7T2B", BookingScheme::Pnr)]
    );
    refused_by(
        "Booking reference for your trip to Example City: QX7T2B",
        "window",
    );
    refused_by("Order number, 48213907", "punctuation");
}

#[test]
fn stop_words_are_no_record_locators() {
    refused_by("BOOKING REFERENCE: PLEASE SEE BELOW", "stop_word");
    refused_by("Booking reference: TICKET", "stop_word");
    refused_by("Buchungscode: NUMMER", "stop_word");
}

#[test]
fn vuln_one_time_code_echoed_as_a_booking_reference() {
    let input = aligned(
        "air.example.com",
        "Your code: QX7T2B",
        "Booking reference QX7T2B",
    );
    assert!(values(&input).is_empty());
    assert!(rules(&input).iter().any(|r| r == "otp_echo"));
    let input = aligned(
        "air.example.com",
        "Your trip",
        "Your verification code is 482913\nReservation number 482913",
    );
    assert!(values(&input).is_empty());
    let input = aligned(
        "air.example.com",
        "Your trip",
        "Your verification code is 482913\nReservation number 84736291",
    );
    assert_eq!(
        values(&input),
        [booking("84736291", BookingScheme::Generic)]
    );
}

#[test]
fn vuln_phone_number_after_an_order_prefix() {
    refused_by("Order number or phone: 5550100123", "phone");
    refused_by(
        "Questions about your order number? Call 5550100123",
        "punctuation",
    );
    refused_by("Номер заказа или телефон 89000000000", "phone");
    let input = aligned("shop.example.com", "Hi", "Order number: +7 900 000-00-00");
    assert!(values(&input).is_empty());
}

#[test]
fn vuln_date_after_a_booking_prefix() {
    refused_by("Booking number 2027-03-14", "date");
    refused_by("Booking reference: 14.03.2027", "boundary");
    refused_by("Order number 2027 March", "date");
    refused_by("Номер брони 14 марта", "date");
    refused_by("Booking reference Friday 2027", "date");
}

#[test]
fn vuln_price_after_an_order_prefix() {
    refused_by("Order number 4500 EUR", "amount");
    refused_by("Invoice no. 45.00", "boundary");
    refused_by("Order number 4,500", "boundary");
    refused_by("Invoice number total 4500", "amount");
    let input = aligned("shop.example.com", "Hi", "Order #: €45");
    assert!(values(&input).is_empty());
}

#[test]
fn vuln_promo_code_after_an_order_prefix() {
    refused_by("Order number promo code SPRING25", "promo");
    let input = aligned("shop.example.com", "Sale", "Use promo code SPRING25 today");
    assert!(values(&input).is_empty());
}

#[test]
fn vuln_tracking_number_between_prefix_and_value() {
    refused_by("Order number and tracking 1Z999AA10123456784", "tracking");
}

#[test]
fn a_tracking_shaped_value_right_after_an_order_prefix_is_the_order_number() {
    assert_eq!(
        body("Order number: 1Z999AA10123456784"),
        [order("1Z999AA10123456784")]
    );
}

#[test]
fn vuln_card_tail_after_an_invoice_prefix() {
    refused_by("Invoice number ending in 4242", "card_tail");
}

#[test]
fn the_nearer_prefix_owns_the_value() {
    let input = aligned(
        "shop.example.com",
        "Hi",
        "Order number invoice number 2027-0042",
    );
    assert_eq!(values(&input), [invoice("2027-0042")]);
    assert!(rules(&input).iter().any(|r| r == "nearer_reference"));
}

#[test]
fn grouped_and_joined_digits_are_refused() {
    refused_by("Order number 1234 5678", "grouped");
    refused_by("Order number 1234/5678", "boundary");
    refused_by("Order number 12:30", "boundary");
}

#[test]
fn vuln_lookalike_digits_are_refused() {
    refused_by("Order number 𝟒𝟖𝟐𝟏𝟑𝟗𝟎𝟕", "confusable");
    refused_by("Order number 48213З", "shape");
    refused_by("Order number ٤٨٢١٣٩٠٧", "shape");
    assert_eq!(body("Order number 4821390７"), [order("48213907")]);
}

#[test]
fn shapes_and_lengths() {
    refused_by("Order number 123", "length");
    refused_by(&format!("Order number {}", "7".repeat(25)), "length");
    assert_eq!(
        body(&format!("Order number {}", "7".repeat(24))),
        [order(&"7".repeat(24))]
    );
    refused_by("Order number ABCDEFG", "shape");
    refused_by("Order number a1234", "shape");
}

#[test]
fn only_the_messages_own_text() {
    for (role, forward, footer) in [
        (BlockRole::Quote, false, false),
        (BlockRole::Paragraph, true, false),
        (BlockRole::Paragraph, false, true),
    ] {
        let mut input = aligned("shop.example.com", "Hi", "");
        input.blocks = vec![TextBlock {
            text: "Order number: 48213907".into(),
            role,
            below_forward: forward,
            in_footer: footer,
            ..TextBlock::default()
        }];
        assert!(values(&input).is_empty());
    }
    refused_by("Order number www.4821.example", "in_url");
    let input = aligned(
        "shop.example.com",
        "Hi",
        "www.shop.example.com/invoice no. 12345",
    );
    assert!(values(&input).is_empty());
    assert!(rules(&input).iter().any(|r| r == "in_url"));
}

#[test]
fn a_text_forward_marker_line_ends_own_text() {
    for (i, text) in [
        "Order number: 48213907\n-----Original Message-----\nOrder number: 77713907",
        "Номер заказа: 48213907\n-----Original Message-----\nНомер заказа: 77713907",
        "Номер заказа: 48213907\n-------- Пересланное сообщение --------\nНомер заказа: 77713907",
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(body(text), [order("48213907")], "case {i}");
    }
    for (i, text) in [
        "Hi\n-----Original Message-----\nOrder number: 77713907",
        "Привет\n-----Original Message-----\nНомер заказа: 77713907",
    ]
    .into_iter()
    .enumerate()
    {
        let input = aligned("shop.example.com", "Hello", text);
        assert!(values(&input).is_empty(), "case {i}");
        assert!(rules(&input).iter().any(|r| r == "forwarded"), "case {i}");
    }

    let mut input = aligned("shop.example.com", "Hello", "");
    input.blocks = vec![block(
        "Hi\n-----Original Message-----\nOrder number: 77713907",
    )];
    assert!(values(&input).is_empty(), "a marker line inside a block");
    input.blocks = vec![block("Номер заказа\nПересланное сообщение\n77713907")];
    assert!(values(&input).is_empty(), "no value past the marker");
    input.blocks = vec![
        block("Номер заказа\nПересланное сообщение"),
        block("77713907"),
    ];
    assert!(
        values(&input).is_empty(),
        "no next-block value past the marker"
    );
    input.blocks = vec![
        block("Booking reference QX7T2B"),
        block("-----Original Message-----"),
        block("Your verification code is QX7T2B"),
    ];
    assert_eq!(
        values(&input),
        [booking("QX7T2B", BookingScheme::Pnr)],
        "a forwarded code is no echo"
    );

    assert_eq!(
        body("Order number: 48213907\nSee the original message below\nOrder number: 77713907"),
        [order("48213907"), order("77713907")]
    );
    let mut flagged = aligned(
        "shop.example.com",
        "Hello",
        "Order number: 48213907\n-----Original Message-----\nOrder number: 77713907",
    );
    flagged.blocks[0].below_forward = true;
    assert_eq!(
        values(&flagged),
        [order("77713907")],
        "the pipeline's flag wins"
    );
}

#[test]
fn one_entity_per_value_and_at_most_four_per_kind() {
    assert_eq!(
        body("Order number 48213907\nOrder number 48213907"),
        [order("48213907")]
    );
    assert_eq!(
        body("Order number 48213907\nOrder number 77713907"),
        [order("48213907"), order("77713907")]
    );
    let text = (1..=6)
        .map(|i| format!("Order number 4821390{i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let found = body(&text);
    assert_eq!(found.len(), 4);
    assert_eq!(found[3], order("48213904"));
    let input = aligned("shop.example.com", "Hi", &text);
    assert!(rules(&input).iter().any(|r| r == "kind_capped"));
}

#[test]
fn kinds_come_in_order() {
    let found = body(
        "Invoice number INV-0042\nTicket number 5552345678901\nBooking reference QX7T2B\nOrder number 48213907",
    );
    assert_eq!(
        found,
        [
            order("48213907"),
            booking("QX7T2B", BookingScheme::Pnr),
            ticket("5552345678901"),
            invoice("INV-0042"),
        ]
    );
}

#[test]
fn personal_mail_and_plain_numbers_give_nothing() {
    for text in [
        "Call me at 5550100123 about the order",
        "We took 1200 pictures, I picked 48.",
        "The booking was fun, see you in 2027!",
        "Your code is 482913",
        "Tracking number: 1Z999AA10123456784",
    ] {
        assert!(values(&message("Hi", text)).is_empty(), "{text}");
    }
}

#[test]
fn explain_carries_no_values() {
    let input = aligned(
        "shop.example.com",
        "Your order #A1234",
        "Order number: CANARY7Q3Z1\nBooking reference QX7T2B\nInvoice no. 45.00\nTicket number 5552345678901",
    );
    let steps = extractor().explain(&Prepared::new(&input, Lexicon::embedded().unwrap()));
    let printed = format!("{steps:?}");
    for secret in [
        "CANARY7Q3Z1",
        "A1234",
        "QX7T2B",
        "45.00",
        "5552345678901",
        "2345678901",
    ] {
        assert!(!printed.contains(secret), "explain carries {secret}");
    }
    assert!(steps.iter().any(|s| s.rule == "chosen"));
    assert!(
        steps
            .iter()
            .any(|s| s.rule == "anchor" && s.keyword.is_some())
    );
}
