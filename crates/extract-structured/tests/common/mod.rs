//! Builders shared by the structured extractor's tests. Invented senders, brands and values only.

#![allow(dead_code)]

use bento_extract::testing::{aligned, message};
use bento_extract::{
    AmountRole, BookingScheme, DateRole, Destination, Entity, EntityValue, Extractor, LinkAction,
    LocalDateTime, Prepared,
};
use bento_extract_structured::StructuredExtractor;
use bento_input::{
    Link, LinkWarnings, MessageInput, Money, ReservationKind, StructuredAction, StructuredHint,
    StructuredItem, Trust,
};
use bento_lexicon::Lexicon;

pub const TABLE: &str = include_str!("../../data/structured.toml");

pub fn extractor() -> StructuredExtractor {
    StructuredExtractor::embedded().unwrap()
}

pub fn run(input: &MessageInput) -> Vec<Entity> {
    let lexicon = Lexicon::embedded().unwrap();
    extractor().extract(&Prepared::new(input, lexicon))
}

pub fn hint(item: StructuredItem) -> StructuredHint {
    StructuredHint {
        item,
        below_forward: false,
    }
}

pub fn money(minor: i64, currency: &str) -> Money {
    Money {
        minor,
        currency: currency.to_string(),
    }
}

pub fn order(number: Option<&str>, total: Option<Money>) -> StructuredItem {
    StructuredItem::Order {
        number: number.map(str::to_string),
        merchant: Some("Fabrikam Shop".into()),
        total,
    }
}

pub fn invoice(number: Option<&str>, total: Option<Money>, due: Option<i64>) -> StructuredItem {
    StructuredItem::Invoice {
        number: number.map(str::to_string),
        provider: Some("Northwind Utilities".into()),
        total,
        due,
    }
}

pub fn parcel(carrier: Option<&str>, number: Option<&str>) -> StructuredItem {
    StructuredItem::Parcel {
        carrier: carrier.map(str::to_string),
        tracking_number: number.map(str::to_string),
    }
}

pub fn reservation(
    kind: ReservationKind,
    reference: Option<&str>,
    start: Option<i64>,
) -> StructuredItem {
    StructuredItem::Reservation {
        kind,
        reference: reference.map(str::to_string),
        provider: Some("Example Air".into()),
        start,
    }
}

pub fn action(kind: StructuredAction, link: u32) -> StructuredItem {
    StructuredItem::Action { kind, link }
}

/// A link to `url` whose host is read from it.
pub fn link(url: &str, text: &str) -> Link {
    Link {
        href: Some(url.to_string()),
        host: bento_input::href_host(url).map(str::to_string),
        text: text.to_string(),
        block: Some(0),
        button_like: true,
        ..Link::default()
    }
}

/// An aligned message from `domain` with these hints and links.
pub fn from_aligned(
    domain: &str,
    subject: &str,
    body: &str,
    items: Vec<StructuredItem>,
    links: Vec<Link>,
) -> MessageInput {
    let mut input = aligned(domain, subject, body);
    input.structured = items.into_iter().map(hint).collect();
    input.links = links;
    input
}

/// The same message with the trust state replaced.
pub fn with_trust(mut input: MessageInput, trust: Trust) -> MessageInput {
    input.auth.trust = trust;
    input
}

/// A message with no sender facts at all.
pub fn anonymous(subject: &str, body: &str, items: Vec<StructuredItem>) -> MessageInput {
    let mut input = message(subject, body);
    input.structured = items.into_iter().map(hint).collect();
    input
}

pub fn order_ref(number: &str) -> EntityValue {
    EntityValue::OrderRef {
        number: number.to_string(),
    }
}

pub fn invoice_ref(number: &str) -> EntityValue {
    EntityValue::InvoiceRef {
        number: number.to_string(),
    }
}

pub fn booking(reference: &str, scheme: BookingScheme) -> EntityValue {
    EntityValue::BookingRef {
        reference: reference.to_string(),
        scheme,
    }
}

pub fn amount(minor: i64, currency: &str, role: AmountRole) -> EntityValue {
    EntityValue::Amount {
        minor,
        currency: currency.to_string(),
        role,
    }
}

pub fn date(
    (year, month, day): (u16, u8, u8),
    time: Option<(u8, u8)>,
    role: DateRole,
) -> EntityValue {
    EntityValue::DateTime {
        value: LocalDateTime {
            year,
            month,
            day,
            time,
        },
        zone: Some("UTC".into()),
        role,
    }
}

pub fn tracking(carrier: &str, number: &str) -> EntityValue {
    EntityValue::Tracking {
        carrier: carrier.to_string(),
        number: number.to_string(),
        track_url: None,
    }
}

pub fn link_entity(action: LinkAction, index: u32, link: &Link) -> EntityValue {
    EntityValue::Link {
        action,
        link: index,
        destination: Destination {
            host: link.host.clone(),
            unwrapped_host: None,
            opaque_tracker: false,
            text_host: None,
            warnings: link.warnings,
        },
    }
}

pub fn warned(mut link: Link, warnings: LinkWarnings) -> Link {
    link.warnings = warnings;
    link
}

/// 2027-01-15 00:00 UTC.
pub const JAN_15: i64 = 1_799_971_200;
/// 2027-02-02 02:00 UTC.
pub const FEB_02_0200: i64 = 1_801_533_600;
/// 2027-03-14 09:30 UTC.
pub const MAR_14_0930: i64 = 1_805_016_600;
/// 2027-02-14 19:30 UTC.
pub const FEB_14_1930: i64 = 1_802_633_400;
/// 2027-04-10 00:00 UTC.
pub const APR_10: i64 = 1_807_315_200;
