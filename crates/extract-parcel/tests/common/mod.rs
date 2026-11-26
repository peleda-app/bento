//! Inputs shared by the fixture and conformance tests: every Holtmail `insight-parcel` fixture of
//! INSIGHTS §15 recreated by hand as a `MessageInput` from the visible text of its `.eml`, and the
//! helpers to build more. Invented senders, brands and numbers only.

#![allow(dead_code)]

use bento_extract::EntityValue;
use bento_extract::testing::Case;
use bento_input::{BlockRole, Link, MessageInput, Sender, TextBlock};

pub const TABLE: &str = include_str!("../../data/carriers.toml");

/// One block per non-empty line.
pub fn blocks(lines: &[&str]) -> Vec<TextBlock> {
    lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| TextBlock {
            text: (*l).to_string(),
            alone: true,
            ..TextBlock::default()
        })
        .collect()
}

/// The sender facts of a `From` address, with no authentication result.
pub fn sender(address: &str) -> Sender {
    let domain = address.rsplit_once('@').map(|(_, d)| d.to_string());
    let registrable = domain.as_deref().map(|d| {
        let labels: Vec<&str> = d.split('.').collect();
        labels[labels.len().saturating_sub(2)..].join(".")
    });
    Sender {
        address: Some(address.to_string()),
        display_name: Some("Example".into()),
        domain,
        registrable_domain: registrable,
        reply_to_domain: None,
        return_path_domain: None,
    }
}

/// A plain-text message from `address` with one block per non-empty line.
pub fn plain(address: &str, subject: &str, lines: &[&str]) -> MessageInput {
    MessageInput {
        subject: subject.to_string(),
        blocks: blocks(lines),
        sender: sender(address),
        ..MessageInput::default()
    }
}

/// A plain-text message from the invented shop.
pub fn shop(text: &str) -> MessageInput {
    plain("orders@shop.example.com", "Your order", &[text])
}

pub fn tracking(carrier: &str, number: &str, url: Option<&str>) -> EntityValue {
    EntityValue::Tracking {
        carrier: carrier.to_string(),
        number: number.to_string(),
        track_url: url.map(str::to_string),
    }
}

pub const UPS_URL: &str = "https://www.ups.com/track?tracknum=";
pub const USPS_URL: &str = "https://tools.usps.com/go/TrackConfirmAction?tLabels=";
pub const FEDEX_URL: &str = "https://www.fedex.com/fedextrack/?trknbr=";
pub const DHL_URL: &str =
    "https://www.dhl.com/global-en/home/tracking/tracking-express.html?submit=1&tracking-id=";
pub const POCHTA_URL: &str = "https://www.pochta.ru/tracking?barcode=";
pub const DEUTSCHEPOST_URL: &str =
    "https://www.deutschepost.de/de/s/sendungsverfolgung.html?piececode=";
pub const EMS_CN_URL: &str = "https://yjcx.ems.com.cn/qps/yjcx?mailNum=";

pub fn found(carrier: &str, number: &str, url_prefix: Option<&str>) -> Option<EntityValue> {
    let url = url_prefix.map(|p| format!("{p}{number}"));
    Some(tracking(carrier, number, url.as_deref()))
}

pub struct Fixture {
    pub name: &'static str,
    pub input: MessageInput,
    pub expected: Option<EntityValue>,
}

impl Fixture {
    pub fn case(&self) -> Case {
        Case {
            name: self.name,
            input: self.input.clone(),
            expected: self.expected.clone().into_iter().collect(),
        }
    }
}

fn ups_html() -> MessageInput {
    let mut input = plain("shipping@store.example.com", "Shipped: your order", &[]);
    input.blocks = vec![
        TextBlock {
            text: "Good news, Ada: your order has shipped with UPS.".into(),
            alone: true,
            ..TextBlock::default()
        },
        TextBlock {
            text: "Tracking number".into(),
            role: BlockRole::TableCell,
            ..TextBlock::default()
        },
        TextBlock {
            text: "1Z 4E8 752 A03 8192 654".into(),
            role: BlockRole::TableCell,
            emphasis: true,
            ..TextBlock::default()
        },
        TextBlock {
            text: "View your order".into(),
            alone: true,
            ..TextBlock::default()
        },
        TextBlock {
            text: "© 2026 Example Store. Unsubscribe".into(),
            alone: true,
            in_footer: true,
            ..TextBlock::default()
        },
    ];
    input.links = vec![
        Link {
            href: Some("https://store.example.com/orders/7731".into()),
            host: Some("store.example.com".into()),
            text: "View your order".into(),
            block: Some(3),
            ..Link::default()
        },
        Link {
            href: Some("https://store.example.com/unsubscribe".into()),
            host: Some("store.example.com".into()),
            text: "Unsubscribe".into(),
            block: Some(4),
            in_footer: true,
            ..Link::default()
        },
    ];
    input
}

fn forwarded() -> MessageInput {
    let mut input = plain(
        "ben@example.org",
        "Fwd: Your parcel is on its way",
        &[
            "Ada, this is the one I told you about.",
            "---------- Forwarded message ---------",
            "From: Example Shop <orders@shop.example.com>",
            "Subject: Your parcel is on its way",
            "Tracking number: RA123456785RU",
        ],
    );
    for block in input.blocks.iter_mut().skip(1) {
        block.below_forward = true;
    }
    input
}

/// The eleven Holtmail `insight-parcel` fixtures with Holtmail's expected outcome.
pub fn holtmail_fixtures() -> Vec<Fixture> {
    vec![
        Fixture {
            name: "parcel-s10-valid",
            input: plain(
                "orders@shop.example.com",
                "Your parcel is on its way",
                &[
                    "Hi Ada,",
                    "Your order has been handed to the post office.",
                    "Tracking number: RA 123 456 785 RU",
                    "It usually arrives within 10 days.",
                    "Example Shop",
                ],
            ),
            expected: found("s10", "RA123456785RU", Some(POCHTA_URL)),
        },
        Fixture {
            name: "parcel-s10-bad-check",
            input: plain(
                "orders@shop.example.com",
                "Your parcel is on its way",
                &[
                    "Hi Ada,",
                    "Your order has been handed to the post office.",
                    "Tracking number: RA 123 456 784 RU",
                    "Example Shop",
                ],
            ),
            expected: None,
        },
        Fixture {
            name: "parcel-ups-valid",
            input: ups_html(),
            expected: found("ups", "1Z4E8752A038192654", Some(UPS_URL)),
        },
        Fixture {
            name: "parcel-usps-valid",
            input: plain(
                "hello@market.example.org",
                "Your package shipped",
                &[
                    "Hello Ada,",
                    "Your package left our warehouse today with USPS.",
                    "Tracking number:",
                    "9400 1118 9922 3197 4284 97",
                    "Example Market",
                ],
            ),
            expected: found("usps", "9400111899223197428497", Some(USPS_URL)),
        },
        Fixture {
            name: "parcel-fedex-12-valid",
            input: plain(
                "dispatch@parts.example.com",
                "Dispatched",
                &[
                    "Hi Ada,",
                    "Order 5512 was dispatched by FedEx Express.",
                    "Tracking ID: 7985 3018 4721",
                    "Example Parts",
                ],
            ),
            expected: found("fedex", "798530184721", Some(FEDEX_URL)),
        },
        Fixture {
            name: "parcel-fedex-15-valid",
            input: plain(
                "dispatch@parts.example.com",
                "Dispatched",
                &[
                    "Hi Ada,",
                    "Your ground shipment is on its way. Track your package with number 612900348571028.",
                    "Example Parts",
                ],
            ),
            expected: found("fedex", "612900348571028", Some(FEDEX_URL)),
        },
        Fixture {
            name: "parcel-dhl-express-valid",
            input: plain(
                "versand@example.org",
                "Ihre Sendung ist unterwegs",
                &[
                    "Hallo Ada,",
                    "Ihre Sendung wurde an DHL Express übergeben.",
                    "Sendungsnummer: 4738291051",
                    "Beispiel Versand",
                ],
            ),
            expected: found("dhl_express", "4738291051", Some(DHL_URL)),
        },
        Fixture {
            name: "parcel-russian-post-valid",
            input: plain(
                "info@shop.example.org",
                "Order shipped",
                &[
                    "Здравствуйте, Ада!",
                    "Ваша посылка отправлена Почтой России.",
                    "Почтовый идентификатор: 14102081078442",
                    "Пример Магазин",
                ],
            ),
            expected: found("russian_post", "14102081078442", Some(POCHTA_URL)),
        },
        Fixture {
            name: "parcel-no-context",
            input: plain(
                "shipping@store.example.com",
                "Your receipt",
                &[
                    "Thanks for shopping with us, Ada.",
                    "Reference 798530184721 was charged on 6 November 2026.",
                    "Example Store",
                ],
            ),
            expected: None,
        },
        Fixture {
            name: "parcel-phone-number",
            input: plain(
                "support@store.example.com",
                "We are here to help",
                &[
                    "Hi Ada,",
                    "Questions about tracking your order? Call 312 555 0186 or +1 718 555 0120.",
                    "Our fax: 3055550190.",
                    "Example Store",
                ],
            ),
            expected: None,
        },
        Fixture {
            name: "parcel-forwarded",
            input: forwarded(),
            expected: None,
        },
    ]
}

/// The cases bento adds to the Holtmail fixtures.
pub fn bento_fixtures() -> Vec<Fixture> {
    vec![
        Fixture {
            name: "parcel-russian-track-number",
            input: plain(
                "info@shop.example.org",
                "Заказ отправлен",
                &[
                    "Здравствуйте!",
                    "Трек-номер вашей посылки: RA 123 456 785 RU",
                ],
            ),
            expected: found("s10", "RA123456785RU", Some(POCHTA_URL)),
        },
        Fixture {
            name: "parcel-card-number-near-card",
            input: plain(
                "billing@store.example.com",
                "Payment received",
                &[
                    "Tracking fee charged to card 4111 1111 1111 1111.",
                    "Paid with card 4738291051, tracking to follow.",
                ],
            ),
            expected: None,
        },
        Fixture {
            name: "parcel-iban",
            input: plain(
                "billing@store.example.com",
                "Refund",
                &[
                    "Tracking refunds go to IBAN DE89 3704 0044 0532 0130 00.",
                    "Tracking refunds go to IBAN DE89370400440532013000.",
                ],
            ),
            expected: None,
        },
        Fixture {
            name: "parcel-order-number",
            input: plain(
                "orders@store.example.com",
                "Order confirmed",
                &["Order 798530184721 has shipped, tracking number follows."],
            ),
            expected: None,
        },
    ]
}
