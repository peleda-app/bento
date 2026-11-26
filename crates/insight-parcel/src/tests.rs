use bento_insight::testing::{MessageBuilder, corpus};
use bento_insight::{Carrier, Extractor, InsightKind};
use proptest::prelude::*;

use super::*;

fn numbers(b: MessageBuilder) -> Vec<(String, Carrier)> {
    let m = b.build();
    ParcelExtractor::new()
        .extract(&m.view())
        .into_iter()
        .map(|i| match i.kind {
            InsightKind::Parcel {
                number, carrier, ..
            } => (number, carrier.unwrap()),
            _ => panic!(),
        })
        .collect()
}

#[test]
fn ups_with_keyword() {
    let out =
        numbers(MessageBuilder::new().paragraph("Your UPS tracking number is 1Z999AA10123456784."));
    assert_eq!(out, [("1Z999AA10123456784".to_owned(), Carrier::Ups)]);
}

#[test]
fn spaced_usps_number_joins() {
    let out = numbers(MessageBuilder::new().paragraph("Tracking: 9400 1118 9922 3197 4284 97"));
    assert_eq!(out, [("9400111899223197428497".to_owned(), Carrier::Usps)]);
}

#[test]
fn s10_with_russian_keyword_and_country_url() {
    let m = MessageBuilder::new()
        .paragraph("Трек-номер отправления: RA123456785RU")
        .build();
    let items = ParcelExtractor::new().extract(&m.view());
    let InsightKind::Parcel { track_url, .. } = &items[0].kind else {
        panic!()
    };
    assert!(
        track_url
            .as_ref()
            .unwrap()
            .as_str()
            .starts_with("https://www.pochta.ru/")
    );
}

#[test]
fn host_context_from_sender() {
    let out = numbers(
        MessageBuilder::new()
            .from(None, "info@fedex.com")
            .paragraph("Shipment 798530184721 left."),
    );
    assert_eq!(out[0].1, Carrier::Fedex);
}

#[test]
fn wrong_check_digit_no_context_and_negatives_give_nothing() {
    assert!(numbers(MessageBuilder::new().paragraph("Tracking 1Z999AA10123456785")).is_empty());
    assert!(numbers(MessageBuilder::new().paragraph("Number 1Z999AA10123456784 here")).is_empty());
    assert!(
        numbers(MessageBuilder::new().paragraph("Tracking soon. Order 798530184721")).is_empty()
    );
    assert!(numbers(MessageBuilder::new().paragraph("Tracking, call +4738291051")).is_empty());
}

#[test]
fn hostile_fake_tracking_numbers() {
    let case = corpus()
        .into_iter()
        .find(|c| c.name == "fake-tracking-numbers")
        .unwrap();
    assert!(
        ParcelExtractor::new()
            .extract(&case.message.view())
            .is_empty()
    );
}

#[test]
fn track_urls_come_from_templates_only() {
    assert!(track_url(Carrier::UpuS10, "RA123456785XX").is_none());
    assert!(
        track_url(Carrier::Ups, "1Z999AA10123456784")
            .unwrap()
            .as_str()
            .starts_with("https://www.ups.com/")
    );
}

proptest! {
    #[test]
    fn never_panics(text in "(tracking |[0-9]{1,6} |1Z[0-9A-Z]{0,16} |RA[0-9]{9}RU |\\+| ){0,60}") {
        let m = MessageBuilder::new().paragraph(&text).build();
        let items = ParcelExtractor::new().extract(&m.view());
        for i in &items {
            prop_assert!(bento_insight::validate_insight(i).is_ok());
        }
    }
}
