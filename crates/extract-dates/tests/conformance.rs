//! The contract's conformance suite over English and Russian bookings, invoices and codes, hard
//! negatives, and the shared personal-mail and hostile corpora the suite runs on its own.

use bento_extract::testing::{Case, aligned, conformance, message};
use bento_extract::{DateRole, EntityValue, Extractor, LocalDateTime, Prepared};
use bento_extract_dates::DateExtractor;

fn date(
    year: u16,
    month: u8,
    day: u8,
    time: Option<(u8, u8)>,
    zone: Option<&str>,
    role: DateRole,
) -> EntityValue {
    EntityValue::DateTime {
        value: LocalDateTime {
            year,
            month,
            day,
            time,
        },
        zone: zone.map(str::to_string),
        role,
    }
}

fn air(subject: &str, body: &str) -> bento_input::MessageInput {
    aligned("air.example.com", subject, body)
}

fn cases() -> Vec<Case> {
    use DateRole::{Due, Expiry, Unknown};
    vec![
        Case {
            name: "en-flight",
            input: air(
                "Your Example Air booking",
                "Thank you for booking with Example Air.\nDeparture: Friday, 5 March 2027 at 14:30\nReturn: March 12, 2027, 9:15 AM",
            ),
            expected: vec![
                date(2027, 3, 5, Some((14, 30)), None, Unknown),
                date(2027, 3, 12, Some((9, 15)), None, Unknown),
            ],
        },
        Case {
            name: "en-invoice-due",
            input: aligned(
                "bank.example.com",
                "Your Northwind Bank statement",
                "Statement date 2027-02-28\nPlease pay by 03/25/2027.",
            ),
            expected: vec![
                date(2027, 3, 25, None, None, Due),
                date(2027, 2, 28, None, None, Unknown),
            ],
        },
        Case {
            name: "en-voucher-expiry",
            input: air(
                "Your voucher",
                "This voucher is valid until 31 December 2027.",
            ),
            expected: vec![date(2027, 12, 31, None, None, Expiry)],
        },
        Case {
            name: "en-webinar-zone",
            input: air(
                "Webinar",
                "Join us on 2027-04-01T16:00Z.\nDoors open 2027-04-01 15:45 UTC+1",
            ),
            expected: vec![
                date(2027, 4, 1, Some((16, 0)), Some("UTC"), Unknown),
                date(2027, 4, 1, Some((15, 45)), Some("UTC+1"), Unknown),
            ],
        },
        Case {
            name: "en-ambiguous",
            input: message("", "See you on 03/04/2027"),
            expected: vec![],
        },
        Case {
            name: "en-weekday-mismatch",
            input: message("", "Monday, 5 March 2027"),
            expected: vec![],
        },
        Case {
            name: "ru-flight",
            input: air(
                "Ваше бронирование",
                "Спасибо за бронирование!\nВылет: пятница, 5 марта 2027 г. в 14:30 мск\nОбратно 12.03.2027 в 09:15",
            ),
            expected: vec![
                date(2027, 3, 5, Some((14, 30)), Some("MSK"), Unknown),
                date(2027, 3, 12, Some((9, 15)), None, Unknown),
            ],
        },
        Case {
            name: "ru-due",
            input: aligned(
                "bank.example.com",
                "Счёт на оплату",
                "Сумма к оплате 1 200 ₽\nОплатить до 05.04.2027",
            ),
            expected: vec![date(2027, 4, 5, None, None, Due)],
        },
        Case {
            name: "ru-expiry",
            input: air("Сертификат", "Сертификат действителен до 31.12.2027"),
            expected: vec![date(2027, 12, 31, None, None, Expiry)],
        },
        Case {
            name: "ru-slash-day-first",
            input: air("Ваш заказ", "Спасибо за заказ\nДоставка 03/04/2027"),
            expected: vec![date(2027, 4, 3, None, None, Unknown)],
        },
        Case {
            name: "no-dates",
            input: air(
                "Order 2027-0512",
                "Version 1.2.3\nCall +7 495 123-45-67\nServer 192.168.10.12\n12/13\nSee you tomorrow at 10:00\nCard expires 03/2027",
            ),
            expected: vec![],
        },
        Case {
            name: "forwarded-footer-quoted",
            input: {
                let mut input = air(
                    "Fwd",
                    "Hi\nDeparts 1 March 2027\nDeparts 2 March 2027\nDeparts 3 March 2027",
                );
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
    conformance(&DateExtractor::embedded().unwrap(), &cases());
}

#[test]
fn personal_mail_gives_no_dates() {
    let lexicon = bento_lexicon::Lexicon::embedded().unwrap();
    let extractor = DateExtractor::new(lexicon).unwrap();
    for input in bento_extract::testing::personal_mail() {
        let prepared = Prepared::new(&input, lexicon);
        assert!(extractor.extract(&prepared).is_empty());
    }
}
