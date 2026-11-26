//! The contract's conformance suite over built inputs: positives for every kind in English and
//! Russian and in every other language the lexicon has prefixes for, hard negatives (phones,
//! dates, prices, promo codes, tracking numbers, one-time codes, card tails, support tickets,
//! forwarded, quoted and footer text, URLs), table changes, the version, and the shared
//! personal-mail and hostile corpora.

mod common;

use bento_extract::testing::{Case, aligned, conformance, message};
use bento_extract::{Confidence, ExtractError, Extractor, Prepared};
use bento_extract_refs::{ALGORITHM, ID, RefsExtractor};
use bento_input::{BlockRole, TextBlock};
use common::*;

fn positives() -> Vec<Case> {
    let case = |name, text: &str, expected| Case {
        name,
        input: shop(text),
        expected,
    };
    vec![
        case("order-en", "Order number: A-10442", vec![order("A-10442")]),
        case(
            "order-en-hash",
            "Order #48213907 is confirmed.",
            vec![order("48213907")],
        ),
        case(
            "order-en-is",
            "Your order ID is 48213907.",
            vec![order("48213907")],
        ),
        case(
            "order-ru",
            "Номер вашего заказа: 48213907",
            vec![order("48213907")],
        ),
        case(
            "order-ru-sign",
            "Заказ № 4821-3907 оформлен.",
            vec![order("4821-3907")],
        ),
        case(
            "order-de",
            "Bestellnummer: 4711-2027",
            vec![order("4711-2027")],
        ),
        case(
            "order-fr",
            "N° de commande : 7731-2027",
            vec![order("7731-2027")],
        ),
        case("order-es", "Número de pedido: 55120", vec![order("55120")]),
        case("order-pt", "Número do pedido: 55120", vec![order("55120")]),
        case("order-it", "Numero d'ordine 55120", vec![order("55120")]),
        case("order-nl", "Bestelnummer: 55120", vec![order("55120")]),
        case("order-pl", "Numer zamówienia: 55120", vec![order("55120")]),
        case("order-tr", "Sipariş numarası: 55120", vec![order("55120")]),
        case(
            "order-zh",
            "您的订单号：１２３４５６",
            vec![order("123456")],
        ),
        case("order-ja", "ご注文番号は12345です", vec![order("12345")]),
        case("order-ko", "주문번호: 12345", vec![order("12345")]),
        case(
            "invoice-en",
            "Invoice no. INV-2027-0042",
            vec![invoice("INV-2027-0042")],
        ),
        case(
            "invoice-ru",
            "Счёт № 2027-0042 на оплату",
            vec![invoice("2027-0042")],
        ),
        case(
            "invoice-de",
            "Rechnungsnummer: RE-55813",
            vec![invoice("RE-55813")],
        ),
        case(
            "invoice-fr",
            "Numéro de facture : F2027-118",
            vec![invoice("F2027-118")],
        ),
        case(
            "invoice-es",
            "Número de factura: F-2027-118",
            vec![invoice("F-2027-118")],
        ),
        case(
            "invoice-it",
            "Numero fattura 2027-118",
            vec![invoice("2027-118")],
        ),
        case(
            "invoice-nl",
            "Factuurnummer: 2027-118",
            vec![invoice("2027-118")],
        ),
        case(
            "invoice-pl",
            "Numer faktury: FV-2027-118",
            vec![invoice("FV-2027-118")],
        ),
        case(
            "invoice-ja",
            "請求書番号：INV-0042",
            vec![invoice("INV-0042")],
        ),
        case("pnr-en", "Booking reference: QX7T2B", vec![pnr("QX7T2B")]),
        case("pnr-en-pnr", "PNR QX7T2B", vec![pnr("QX7T2B")]),
        case(
            "pnr-en-locator",
            "Record locator: QX7T2B",
            vec![pnr("QX7T2B")],
        ),
        case("pnr-ru", "Код бронирования: QX7T2B", vec![pnr("QX7T2B")]),
        case(
            "pnr-de",
            "Ihr Buchungscode lautet QX7T2B.",
            vec![pnr("QX7T2B")],
        ),
        case(
            "pnr-fr",
            "Référence de réservation : QX7T2B",
            vec![pnr("QX7T2B")],
        ),
        case("pnr-es", "Localizador: QX7T2B", vec![pnr("QX7T2B")]),
        case("pnr-pt", "Código da reserva: QX7T2B", vec![pnr("QX7T2B")]),
        case(
            "pnr-it",
            "Codice di prenotazione: QX7T2B",
            vec![pnr("QX7T2B")],
        ),
        case(
            "booking-en-hotel",
            "Confirmation number: 84736291",
            vec![booking("84736291")],
        ),
        case(
            "booking-ru",
            "Номер бронирования: 84736291",
            vec![booking("84736291")],
        ),
        case(
            "ticket-en",
            "E-ticket number: 555-2345678901",
            vec![ticket("5552345678901")],
        ),
        case(
            "ticket-ru",
            "Номер билета: 555 2345678901",
            vec![ticket("5552345678901")],
        ),
        case(
            "ticket-de",
            "Ticketnummer: 5552345678901",
            vec![ticket("5552345678901")],
        ),
        case(
            "ticket-fr",
            "Numéro de billet : 5552345678901",
            vec![ticket("5552345678901")],
        ),
        case(
            "ticket-es",
            "Número de billete: 5552345678901",
            vec![ticket("5552345678901")],
        ),
        case(
            "ticket-it",
            "Numero del biglietto 5552345678901",
            vec![ticket("5552345678901")],
        ),
        Case {
            name: "order-subject",
            input: aligned(
                "shop.example.com",
                "Your order #A1234 has shipped",
                "Thanks!",
            ),
            expected: vec![order("A1234")],
        },
        Case {
            name: "order-unaligned",
            input: message("Order confirmed", "Order number: 48213907"),
            expected: vec![order("48213907")],
        },
    ]
}

fn negatives() -> Vec<Case> {
    let case = |name, text: &str| Case {
        name,
        input: shop(text),
        expected: vec![],
    };
    let mut cases = vec![
        case("phone-after-order", "Order number or phone: 5550100123"),
        case("phone-plus", "Order number: +7 900 000-00-00"),
        case("phone-ru", "Номер заказа уточняйте по телефону 88005553535"),
        case("date-after-booking", "Booking number 2027-03-14"),
        case("date-dotted", "Booking reference: 14.03.2027"),
        case("date-month", "Order number 2027 March"),
        case("date-weekday", "Booking reference Friday 2027"),
        case("price-currency", "Order number 4500 EUR"),
        case("price-decimal", "Invoice no. 45.00"),
        case("price-symbol", "Order #: €45"),
        case("price-total", "Invoice number total 4500"),
        case("promo-code", "Use promo code SPRING25 at checkout"),
        case("promo-after-order", "Order number promo code SPRING25"),
        case(
            "tracking-between",
            "Order number and tracking 1Z999AA10123456784",
        ),
        case("tracking-only", "Tracking number: 1Z999AA10123456784"),
        case("card-tail", "Invoice number ending in 4242"),
        case("support-ticket", "Your ticket number is 48213."),
        case("ticket-zero-prefix", "Ticket number: 000-2345678901"),
        case("stop-word", "BOOKING REFERENCE: PLEASE SEE BELOW"),
        case(
            "window",
            "Booking reference for your trip to Example City: QX7T2B",
        ),
        case("punctuation", "Order number, 48213907"),
        case("grouped", "Order number 1234 5678"),
        case("short", "Order number 123"),
        case("letters", "Order number ABCDEFG"),
        case("lowercase", "Order number a1234"),
        case("lookalike-math", "Order number 𝟒𝟖𝟐𝟏𝟑𝟗𝟎𝟕"),
        case("lookalike-cyrillic", "Order number 48213З"),
        case("lookalike-arabic", "Order number ٤٨٢١٣٩٠٧"),
        case("url", "Order number www.4821.example"),
        case("umbrella-only", "Reference 48213907, item 77, ref #4821"),
        case(
            "confirmation-code-is-otp",
            "Your confirmation code is QX7T2B",
        ),
        case("plain-order-word", "Your order 48213907 has shipped"),
        Case {
            name: "otp-echo",
            input: aligned(
                "air.example.com",
                "Your code: QX7T2B",
                "Booking reference QX7T2B",
            ),
            expected: vec![],
        },
    ];
    for (name, role, forward, footer) in [
        ("quoted", BlockRole::Quote, false, false),
        ("forwarded", BlockRole::Paragraph, true, false),
        ("footer", BlockRole::Paragraph, false, true),
    ] {
        let mut input = shop("");
        input.blocks = vec![TextBlock {
            text: "Order number: 48213907".into(),
            role,
            below_forward: forward,
            in_footer: footer,
            ..TextBlock::default()
        }];
        cases.push(Case {
            name,
            input,
            expected: vec![],
        });
    }
    cases
}

#[test]
fn built_cases_keep_the_contract() {
    let mut cases = positives();
    cases.extend(negatives());
    conformance(&extractor(), &cases);
}

#[test]
fn text_values_are_never_certain() {
    for case in positives() {
        for entity in run(&case.input) {
            assert!(entity.confidence <= Confidence::Likely, "{}", case.name);
            assert!(entity.grade.is_none());
            assert_eq!(entity.extractor, ID);
        }
    }
}

#[test]
fn a_lower_table_score_gives_possible() {
    let table = TABLE.replace("same_block = 750", "same_block = 550");
    let extractor = RefsExtractor::with_table(&table, lexicon()).unwrap();
    let found = extractor.extract(&Prepared::new(&shop("Order number: A-10442"), lexicon()));
    assert_eq!(found[0].score, 550);
    assert_eq!(found[0].confidence, Confidence::Possible);
}

#[test]
fn a_smaller_window_and_cap_apply() {
    let table = TABLE
        .replace("window_tokens = 3", "window_tokens = 1")
        .replace("max_per_kind = 4", "max_per_kind = 1");
    let extractor = RefsExtractor::with_table(&table, lexicon()).unwrap();
    let run = |text: &str| extractor.extract(&Prepared::new(&shop(text), lexicon()));
    assert!(run("Your order number is 48213907").is_empty());
    assert_eq!(run("Order number 48213907").len(), 1);
    assert_eq!(run("Order number 48213907\nOrder number 77713907").len(), 1);
}

#[test]
fn version_names_algorithm_table_and_lexicon() {
    let version = extractor().version();
    let parts: Vec<&str> = version.split('+').collect();
    assert_eq!(parts.len(), 3, "{version}");
    assert_eq!(parts[0], ALGORITHM.to_string());
    assert_eq!(parts[1].len(), 12);
    assert!(parts[1].bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(parts[2], lexicon().version());
    assert_eq!(RefsExtractor::new(lexicon()).unwrap().version(), version);
    let other = RefsExtractor::with_table(&TABLE.replace("\"PLEASE\", ", ""), lexicon()).unwrap();
    assert_ne!(other.version(), version);
    assert_eq!(
        RefsExtractor::with_table("[weights]", lexicon()).err(),
        Some(ExtractError::Data("refs_syntax"))
    );
}
