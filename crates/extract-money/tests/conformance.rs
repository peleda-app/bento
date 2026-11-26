//! The contract's conformance suite over English and Russian receipts, invoices and refunds, hard
//! negatives, and the shared personal-mail and hostile corpora the suite runs on its own.

use bento_extract::testing::{Case, aligned, conformance, message};
use bento_extract::{AmountRole, EntityValue};
use bento_extract_money::MoneyExtractor;

fn amount(minor: i64, currency: &str, role: AmountRole) -> EntityValue {
    EntityValue::Amount {
        minor,
        currency: currency.to_string(),
        role,
    }
}

fn shop(subject: &str, body: &str) -> bento_input::MessageInput {
    aligned("shop.example.com", subject, body)
}

fn cases() -> Vec<Case> {
    use AmountRole::{Charge, Due, Paid, Refund, Total, Unknown};
    vec![
        Case {
            name: "en-receipt",
            input: shop(
                "Your Fabrikam Shop receipt",
                "Thank you for your order.\nSubtotal $1,180.00\nShipping $20.00\nTotal: $1,200.00",
            ),
            expected: vec![
                amount(120_000, "USD", Total),
                amount(118_000, "USD", Unknown),
                amount(2_000, "USD", Unknown),
            ],
        },
        Case {
            name: "en-invoice-due",
            input: shop(
                "Invoice from Northwind Bank",
                "Your statement is ready.\nAmount due: £84.20\nMinimum payment £5.00",
            ),
            expected: vec![amount(8_420, "GBP", Due), amount(500, "GBP", Unknown)],
        },
        Case {
            name: "en-refund",
            input: shop(
                "Refund processed",
                "We have processed your return.\n€42.10 has been refunded to your card.",
            ),
            expected: vec![amount(4_210, "EUR", Refund)],
        },
        Case {
            name: "en-paid-and-charged",
            input: shop(
                "Payment received",
                "Amount paid: USD 19.99\nTotal charged 19.99 USD on the next cycle: USD 21.99",
            ),
            expected: vec![amount(1_999, "USD", Paid), amount(2_199, "USD", Unknown)],
        },
        Case {
            name: "en-charge",
            input: shop("Your trip", "Total charged $64.50"),
            expected: vec![amount(6_450, "USD", Charge)],
        },
        Case {
            name: "en-subject",
            input: shop("Payment of $45.00 received", "Thanks for paying."),
            expected: vec![amount(4_500, "USD", Unknown)],
        },
        Case {
            name: "en-yen",
            input: shop("Order", "Total: ¥12,800"),
            expected: vec![amount(12_800, "JPY", Total)],
        },
        Case {
            name: "ru-receipt",
            input: shop(
                "Ваш заказ в Fabrikam Shop",
                "Спасибо за заказ!\nСтоимость доставки: 350 ₽\nИтого: 12\u{a0}450,50 ₽",
            ),
            expected: vec![
                amount(35_000, "RUB", Total),
                amount(1_245_050, "RUB", Total),
            ],
        },
        Case {
            name: "ru-due",
            input: shop(
                "Счёт на оплату",
                "Сумма к оплате: 1 234,56 руб.\nОплатить до конца месяца.",
            ),
            expected: vec![amount(123_456, "RUB", Due)],
        },
        Case {
            name: "ru-refund",
            input: shop(
                "Возврат средств",
                "Сумма возврата 2 990 рублей поступит на карту.",
            ),
            expected: vec![amount(299_000, "RUB", Refund)],
        },
        Case {
            name: "ru-paid",
            input: shop("Чек", "Оплачено: 499 ₽"),
            expected: vec![amount(49_900, "RUB", Paid)],
        },
        Case {
            name: "de-dots",
            input: shop(
                "Ihre Bestellung",
                "Vielen Dank für Ihre Bestellung.\nGesamtbetrag: 1.234,56 €",
            ),
            expected: vec![amount(123_456, "EUR", Total)],
        },
        Case {
            name: "ch-apostrophe",
            input: shop("Rechnung", "Kosten: 1'234.50 CHF"),
            expected: vec![amount(123_450, "CHF", Unknown)],
        },
        Case {
            name: "ambiguous-separator",
            input: message("", "It is 1,234 €"),
            expected: vec![],
        },
        Case {
            name: "no-currency",
            input: shop(
                "Order 123456",
                "Order number 123456\nVersion 1.2.3\nCall +7 495 123-45-67\nServer 192.168.0.1\nPrice 1,234.56\n12/13",
            ),
            expected: vec![],
        },
        Case {
            name: "phone-with-currency-word",
            input: message("", "Позвоните 8 800 555 35 35 рублей"),
            expected: vec![],
        },
        Case {
            name: "forwarded-footer-quoted",
            input: {
                let mut input = shop("Fwd", "Hi\nTotal: $1.00\nTotal: $2.00\nTotal: $3.00");
                input.blocks[1].below_forward = true;
                input.blocks[2].in_footer = true;
                input.blocks[3].role = bento_input::BlockRole::Quote;
                input
            },
            expected: vec![],
        },
    ]
}

#[test]
fn conforms() {
    conformance(&MoneyExtractor::embedded().unwrap(), &cases());
}

#[test]
fn personal_mail_gives_only_correct_amounts() {
    let lexicon = bento_lexicon::Lexicon::embedded().unwrap();
    let extractor = MoneyExtractor::new(lexicon).unwrap();
    let mut found = Vec::new();
    for input in bento_extract::testing::personal_mail() {
        let prepared = bento_extract::Prepared::new(&input, lexicon);
        found.extend(
            bento_extract::Extractor::extract(&extractor, &prepared)
                .into_iter()
                .map(|e| e.value),
        );
    }
    assert_eq!(found, vec![amount(4_500_000, "RUB", AmountRole::Unknown)]);
}
