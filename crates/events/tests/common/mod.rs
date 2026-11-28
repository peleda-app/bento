#![allow(dead_code, missing_docs)]

use std::sync::Arc;

use bento::{Analyzer, Brands};
use bento_events::{Context, Planner, Proposals};
use bento_input::{
    CalendarDate, CalendarMethod, HeaderSignal, HeaderSignals, Invitation, LocalDateTime,
    MessageInput, Organizer, ReservationFact, ReservationKind, Sender, SenderAuth, SpamBucket,
    TextBlock, Trust, When,
};

pub const BRANDS: &str = r#"
format = "bento-brands/1"

[[brand]]
id = "example-air"
names = ["Example Air"]
domains = ["example-air.test"]

[[brand]]
id = "tailspin-hotels"
names = ["Tailspin Hotels"]
domains = ["tailspin-hotels.test"]
"#;

pub fn brands() -> Arc<Brands> {
    Arc::new(Brands::parse(BRANDS).unwrap())
}

pub fn analyzer() -> Analyzer {
    bento::standard_with_brands(brands()).unwrap()
}

pub fn planner() -> Planner {
    Planner::new().unwrap().with_brands(brands())
}

pub fn context() -> Context {
    Context {
        message: "msg-1".into(),
        received: None,
    }
}

pub fn propose(input: &MessageInput) -> Proposals {
    propose_with(input, &context())
}

pub fn propose_with(input: &MessageInput, context: &Context) -> Proposals {
    let analysis = analyzer().analyze(input);
    planner().propose(context, input, &analysis)
}

pub fn from(address: &str, name: &str) -> MessageInput {
    let domain = address.rsplit('@').next().unwrap_or_default().to_string();
    let parts: Vec<&str> = domain.split('.').collect();
    let registrable = parts[parts.len().saturating_sub(2)..].join(".");
    MessageInput {
        sender: Sender {
            address: Some(address.into()),
            display_name: Some(name.into()),
            domain: Some(domain),
            registrable_domain: Some(registrable.clone()),
            ..Default::default()
        },
        auth: SenderAuth {
            trust: Trust::Aligned {
                domain: registrable.clone(),
            },
            dkim_pass_domains: vec![registrable],
            spam: SpamBucket::Clean,
        },
        fresh: true,
        ..Default::default()
    }
}

pub fn body(input: &mut MessageInput, subject: &str, blocks: &[&str]) {
    input.subject = subject.into();
    input.blocks = blocks
        .iter()
        .map(|t| TextBlock {
            text: (*t).into(),
            ..Default::default()
        })
        .collect();
}

pub fn date(year: u16, month: u8, day: u8) -> CalendarDate {
    CalendarDate { year, month, day }
}

pub fn at(year: u16, month: u8, day: u8, hour: u8, minute: u8) -> When {
    When::Local(LocalDateTime {
        date: date(year, month, day),
        hour,
        minute,
        second: 0,
    })
}

pub fn invite(organizer: &str) -> Invitation {
    Invitation {
        method: CalendarMethod::Request,
        uid: Some("plan-2027@example.com".into()),
        sequence: Some(0),
        summary: Some("Quarterly planning".into()),
        organizer: Some(Organizer {
            address: organizer.into(),
            name: Some("Anna Petrova".into()),
        }),
        start: Some(at(2027, 3, 14, 10, 0)),
        end: Some(at(2027, 3, 14, 11, 30)),
        time_zone: Some("Europe/Berlin".into()),
        end_time_zone: None,
        location: Some("Room 4".into()),
        status: None,
        attendees: 4,
        below_forward: false,
    }
}

pub fn invitation_mail() -> MessageInput {
    let mut input = from("anna@example.com", "Anna Petrova");
    body(
        &mut input,
        "Invitation: Quarterly planning",
        &["Anna Petrova invited you to Quarterly planning."],
    );
    input.attachments.total = 1;
    input.attachments.calendar = true;
    input.invitation = Some(invite("anna@example.com"));
    input
}

pub fn flight() -> ReservationFact {
    ReservationFact {
        kind: ReservationKind::Flight,
        status: None,
        reference: Some("K7QX2M".into()),
        name: Some("EA 101".into()),
        provider: Some("Example Air".into()),
        start: Some(at(2027, 4, 2, 7, 40)),
        end: Some(at(2027, 4, 2, 11, 5)),
        time_zone: Some("Europe/Berlin".into()),
        end_time_zone: Some("Europe/Lisbon".into()),
        from: Some("Berlin (BER)".into()),
        to: Some("Lisbon (LIS)".into()),
        below_forward: false,
    }
}

pub fn flight_mail() -> MessageInput {
    let mut input = from("bookings@mail.example-air.test", "Example Air");
    body(
        &mut input,
        "Your Example Air booking K7QX2M",
        &[
            "Thank you for flying with Example Air.",
            "Booking reference: K7QX2M",
            "Flight EA 101 from Berlin to Lisbon on 2 April 2027.",
        ],
    );
    input.header = HeaderSignals::EMPTY.with(HeaderSignal::Noreply);
    input.reservations = vec![flight()];
    input
}
