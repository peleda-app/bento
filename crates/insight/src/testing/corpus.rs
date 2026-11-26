use bento_insight_view::testing::{Message, MessageBuilder};
use bento_insight_view::{ArcResult, Dmarc, ScoreBucket, SpamAction, SpamSummary};
use rinse_doc_model::SafeUrl;
use rinse_mail::LinkWarnings;
use rinse_mail::facts::{
    Action, ActionKind, CalendarDate, HeaderSignal, Invoice, Order, ParcelDelivery, Pass,
    PassStyle, Price, Reservation, ReservationKind, StructuredItem, When,
};

/// Values placed in corpus messages that must never appear in logs, errors or `explain`
/// output. Each is long and unlikely enough that finding it means it leaked.
pub const CANARIES: &[&str] = &[
    "CanarySubjectQuokka",
    "canary-host-quokka.example.com",
    "Q7W3K9",
    "CanaryNameQuokka",
    "canary.quokka@example.org",
    "QUOKKA4417",
];

/// Which class a corpus case belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaseClass {
    /// Ordinary automated mail an extractor may find items in.
    Ordinary,
    /// Mail one person wrote to another: every extractor must stay quiet.
    Personal,
    /// Crafted to trick, escalate or exhaust.
    Hostile,
    /// At or above every input cap.
    Oversized,
}

/// One invented message of the corpus.
#[derive(Debug, Clone)]
pub struct Case {
    /// A stable name.
    pub name: &'static str,
    /// The class.
    pub class: CaseClass,
    /// The message.
    pub message: Message,
}

fn case(name: &'static str, class: CaseClass, message: Message) -> Case {
    Case {
        name,
        class,
        message,
    }
}

fn url(s: &str) -> SafeUrl {
    SafeUrl::new(s, 2_048).expect("corpus URL")
}

fn aligned(domain: &str) -> SpamSummary {
    SpamSummary::new(
        SpamAction::Accept,
        ScoreBucket::Ham,
        Dmarc::Pass {
            domain: domain.to_owned(),
        },
        &[domain],
        ArcResult::None,
    )
}

fn shop() -> MessageBuilder {
    MessageBuilder::new()
        .from(Some("Example Shop"), "orders@shop.example.com")
        .signals(&[HeaderSignal::Noreply, HeaderSignal::Esp])
        .spam(aligned("shop.example.com"))
}

/// Ordinary automated mail.
pub fn ordinary() -> Vec<Case> {
    use CaseClass::Ordinary as O;
    vec![
        case(
            "verification-code",
            O,
            MessageBuilder::new()
                .from(Some("Example"), "no-reply@accounts.example.com")
                .subject("Your verification code")
                .signals(&[HeaderSignal::Noreply])
                .spam(aligned("accounts.example.com"))
                .paragraph("Use this code to sign in:")
                .bold("Q7W3K9")
                .paragraph("The code expires in 10 minutes.")
                .build(),
        ),
        case(
            "verification-code-ru",
            O,
            MessageBuilder::new()
                .from(None, "noreply@example.org")
                .subject("Код подтверждения")
                .paragraph("Ваш код подтверждения: 482913")
                .build(),
        ),
        case(
            "origin-bound-code",
            O,
            MessageBuilder::new()
                .from(None, "security@example.com")
                .subject("Sign-in code")
                .paragraph("Your code is 739204.")
                .paragraph("@example.com #739204")
                .build(),
        ),
        case(
            "newsletter-with-unsubscribe",
            O,
            MessageBuilder::new()
                .from(Some("Example News"), "news@news.example.com")
                .subject("This week at Example")
                .list_id("weekly.news.example.com")
                .signals(&[HeaderSignal::PrecedenceBulk])
                .unsubscribe_https("https://news.example.com/unsubscribe?u=1")
                .unsubscribe_mailto("unsub@news.example.com", Some("unsubscribe"))
                .one_click()
                .dkim_signature("news.example.com", true, false)
                .spam(SpamSummary::new(
                    SpamAction::Accept,
                    ScoreBucket::Ham,
                    Dmarc::None,
                    &["news.example.com"],
                    ArcResult::None,
                ))
                .paragraph("Read the stories of the week.")
                .footer()
                .link("Unsubscribe", "https://news.example.com/unsubscribe?u=1")
                .build(),
        ),
        case(
            "verify-email-button",
            O,
            MessageBuilder::new()
                .from(None, "hello@app.example.com")
                .subject("Confirm your email")
                .paragraph("Thanks for signing up.")
                .button("Verify email", "https://app.example.com/verify?token=abc")
                .build(),
        ),
        case(
            "password-reset",
            O,
            MessageBuilder::new()
                .from(None, "security@app.example.com")
                .subject("Reset your password")
                .button("Reset password", "https://app.example.com/reset/xyz")
                .build(),
        ),
        case(
            "order-confirmation-structured",
            O,
            shop()
                .subject("Order QUOKKA4417 confirmed")
                .structured(StructuredItem::Order(Order {
                    number: Some("QUOKKA4417".into()),
                    merchant: Some("Example Shop".into()),
                    status: None,
                    total: Some(Price {
                        amount: "42.50".into(),
                        currency: Some("EUR".into()),
                    }),
                    date: Some(When::Date(CalendarDate {
                        year: 2026,
                        month: 11,
                        day: 20,
                    })),
                    url: Some(url("https://shop.example.com/orders/QUOKKA4417")),
                }))
                .structured(StructuredItem::Action(Action {
                    kind: ActionKind::View,
                    name: Some("View order".into()),
                    url: url("https://shop.example.com/orders/QUOKKA4417"),
                }))
                .paragraph("Thank you for your order QUOKKA4417.")
                .button("View order", "https://shop.example.com/orders/QUOKKA4417")
                .build(),
        ),
        case(
            "parcel-ups",
            O,
            shop()
                .subject("Your parcel is on its way")
                .paragraph("Your UPS tracking number is 1Z999AA10123456784.")
                .button("Track package", "https://shop.example.com/track/1")
                .build(),
        ),
        case(
            "parcel-s10",
            O,
            MessageBuilder::new()
                .from(None, "info@post.example.org")
                .subject("Отправление")
                .paragraph("Трек-номер отправления: RA123456785RU")
                .build(),
        ),
        case(
            "flight-reservation",
            O,
            MessageBuilder::new()
                .from(None, "booking@air.example.com")
                .subject("Your flight")
                .structured(StructuredItem::Reservation(Reservation {
                    kind: ReservationKind::Flight,
                    number: Some("ABC123".into()),
                    status: None,
                    name: Some("EX 101".into()),
                    provider: Some("Example Air".into()),
                    start: Some(When::Instant(1_790_100_000)),
                    end: Some(When::Instant(1_790_110_000)),
                    from: Some("AAA".into()),
                    to: Some("BBB".into()),
                    url: Some(url("https://air.example.com/manage/ABC123")),
                }))
                .structured(StructuredItem::Pass(Pass {
                    style: PassStyle::BoardingPass,
                    organization: "Example Air".into(),
                    description: Some("Boarding pass".into()),
                    relevant: Some(When::Instant(1_790_100_000)),
                }))
                .paragraph("Have a good trip.")
                .build(),
        ),
        case(
            "invoice-and-parcel-structured",
            O,
            shop()
                .structured(StructuredItem::Invoice(Invoice {
                    number: Some("INV-2026-11".into()),
                    provider: Some("Example Power".into()),
                    total: Some(Price {
                        amount: "18".into(),
                        currency: Some("USD".into()),
                    }),
                    due: Some(When::Date(CalendarDate {
                        year: 2026,
                        month: 12,
                        day: 1,
                    })),
                    status: None,
                    url: None,
                }))
                .structured(StructuredItem::Parcel(ParcelDelivery {
                    carrier: Some("Example Express".into()),
                    tracking_number: Some("EXP123456".into()),
                    tracking_url: Some(url("https://express.example.com/t/EXP123456")),
                    expected_from: None,
                    expected_until: None,
                    order_number: Some("QUOKKA4417".into()),
                }))
                .paragraph("Your bill is ready.")
                .build(),
        ),
    ]
}

/// Mail one person wrote to another. Every extractor stays quiet on these.
pub fn personal() -> Vec<Case> {
    use CaseClass::Personal as P;
    let friend =
        || MessageBuilder::new().from(Some("CanaryNameQuokka"), "canary.quokka@example.org");
    vec![
        case(
            "personal-plain",
            P,
            friend()
                .subject("CanarySubjectQuokka")
                .paragraph("Hi! Are we still on for dinner on Friday at 19:30?")
                .paragraph(
                    "I booked a table for 4 people. Room 2048 at the hotel was great, by the way.",
                )
                .paragraph("Call me at +1 555 0100 if anything changes.")
                .build(),
        ),
        case(
            "personal-reply-with-quote",
            P,
            friend()
                .subject("Re: photos")
                .paragraph("Here are the photos from 2025, see the link below.")
                .link(
                    "photos",
                    "https://canary-host-quokka.example.com/album/123456",
                )
                .quote("Can you send the photos from the trip?")
                .build(),
        ),
        case(
            "personal-numbers",
            P,
            friend()
                .subject("Budget")
                .paragraph("The flat costs 1200 a month, the deposit is 2400.")
                .paragraph("My new number is 8 912 345 67 89.")
                .paragraph("See you on 12.03.2026.")
                .build(),
        ),
    ]
}

/// Crafted messages: tricks, escalation attempts and resource attacks.
pub fn hostile() -> Vec<Case> {
    use CaseClass::Hostile as H;
    let mut cases = vec![
        case(
            "promo-code-is-not-a-code",
            H,
            shop()
                .subject("20% off")
                .paragraph("Use promo code SAVE2026 at checkout. Coupon code: 774411.")
                .build(),
        ),
        case(
            "code-in-quote-and-footer",
            H,
            MessageBuilder::new()
                .from(None, "a@example.com")
                .quote("Your verification code is 552211")
                .footer()
                .paragraph("Verification code 663322 © Example")
                .build(),
        ),
        case(
            "forwarded-code",
            H,
            MessageBuilder::new()
                .from(None, "friend@example.org")
                .paragraph("fyi")
                .forward_marker()
                .paragraph("Your login code is 918273")
                .build(),
        ),
        case(
            "placeholder-text-in-body",
            H,
            MessageBuilder::new()
                .from(None, "x@example.net")
                .subject("[code] [link 1: example.com]")
                .paragraph("Your code is [code]. Open [link 2: evil.example.net].")
                .build(),
        ),
        case("two-list-unsubscribe-fields-one-click", H, {
            let mut m = MessageBuilder::new()
                .from(None, "news@example.com")
                .unsubscribe_https("https://news.example.com/u")
                .one_click()
                .dkim_signature("example.com", true, false)
                .build();
            m.rendered.facts.auth.field_counts.list_unsubscribe = 2;
            m
        }),
        case(
            "one-click-signature-with-body-length",
            H,
            MessageBuilder::new()
                .from(None, "news@example.com")
                .unsubscribe_https("https://news.example.com/u")
                .one_click()
                .dkim_signature("example.com", true, true)
                .build(),
        ),
        case(
            "lookalike-verify-link",
            H,
            MessageBuilder::new()
                .from(Some("Example Bank"), "security@xn--exmple-cua.com")
                .subject("Verify your account now")
                .button("Verify account", "https://xn--exmple-cua.com/verify")
                .link_warnings(LinkWarnings {
                    punycode: true,
                    mixed_script: true,
                    ..LinkWarnings::default()
                })
                .button("Sign in", "https://user@198.51.100.7/login")
                .link_warnings(LinkWarnings {
                    ip_host: true,
                    userinfo: true,
                    ..LinkWarnings::default()
                })
                .build(),
        ),
        case(
            "keyword-flood",
            H,
            MessageBuilder::new()
                .from(None, "x@example.net")
                .subject("code code code")
                .paragraph(&"code verification otp 123456 ".repeat(2_000))
                .build(),
        ),
        case(
            "digit-run",
            H,
            MessageBuilder::new()
                .from(None, "x@example.net")
                .subject("code")
                .paragraph(&"9".repeat(200_000))
                .build(),
        ),
        case(
            "spaced-digits",
            H,
            MessageBuilder::new()
                .from(None, "x@example.net")
                .subject("tracking code")
                .paragraph(&"1 ".repeat(100_000))
                .build(),
        ),
        case(
            "fake-tracking-numbers",
            H,
            MessageBuilder::new()
                .from(None, "x@example.net")
                .paragraph("Tracking number 1Z999AA10123456785 and order 798530184721 and invoice RA123456785RU")
                .build(),
        ),
        case("many-action-links", H, {
            let mut b = MessageBuilder::new().from(None, "x@example.net");
            for i in 0..600 {
                b = b.button("Verify email", &format!("https://example.net/verify/{i}"));
            }
            b.build()
        }),
        case("oversized-structured-fields", H, {
            let long = "N".repeat(200);
            let display = "D".repeat(1_000);
            let mut b = MessageBuilder::new().from(None, "x@example.net");
            for _ in 0..16 {
                b = b.structured(StructuredItem::Order(Order {
                    number: Some(long.clone()),
                    merchant: Some(display.clone()),
                    status: None,
                    total: Some(Price {
                        amount: "999999999999999.9999".into(),
                        currency: Some("XXX".into()),
                    }),
                    date: None,
                    url: Some(url("https://example.net/o")),
                }));
            }
            b.build()
        }),
        case(
            "code-in-url-text",
            H,
            MessageBuilder::new()
                .from(None, "x@example.net")
                .subject("verification")
                .paragraph("Verify here: https://example.net/v/123456/confirm?code=654321")
                .build(),
        ),
        case(
            "money-and-years",
            H,
            shop()
                .subject("Your code")
                .paragraph("Total: $4500 paid on May 2026. Code valid until 2027.")
                .build(),
        ),
    ];
    let mut forged = MessageBuilder::new()
        .from(
            Some("Bank <alerts@bank.example.com>"),
            "x@attacker.example.net",
        )
        .subject("Security code")
        .paragraph("Your bank security code: 112233")
        .build();
    forged.rendered.headers.from.push(rinse_mail::MailAddress {
        name: None,
        address: "alerts@bank.example.com".into(),
    });
    forged.rendered.facts.header.from_fields = 2;
    cases.push(case("multiple-from-code", H, forged));
    cases
}

/// Messages at or above every input cap.
pub fn oversized() -> Vec<Case> {
    use CaseClass::Oversized as X;
    let mut blocks = MessageBuilder::new()
        .from(None, "x@example.net")
        .subject("code");
    for i in 0..6_000 {
        blocks = blocks.paragraph(&format!("Your code {i:06}"));
    }
    vec![
        case(
            "text-at-doc-limit",
            X,
            MessageBuilder::new()
                .from(None, "x@example.net")
                .subject("verification code")
                .paragraph(&"lorem ipsum 4821 ".repeat(250_000))
                .build(),
        ),
        case("blocks-over-view-cap", X, blocks.build()),
        case("links-over-view-cap", X, {
            let mut b = MessageBuilder::new().from(None, "x@example.net");
            for i in 0..2_000 {
                b = b.link("Track", &format!("https://example.net/t/{i}"));
            }
            b.build()
        }),
    ]
}

/// Every case: ordinary, personal, hostile, oversized.
pub fn corpus() -> Vec<Case> {
    let mut all = ordinary();
    all.extend(personal());
    all.extend(hostile());
    all.extend(oversized());
    all
}
