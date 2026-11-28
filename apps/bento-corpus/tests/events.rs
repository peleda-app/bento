//! The events cases: calendar facts and event and signature labels round-trip, load beside the
//! split and pass `check`.

use std::path::Path;

use bento_corpus::{
    EventLabel, SignatureLabel, check, load_events, load_split, parse_file, render_file,
};
use bento_input::{CalendarMethod, ReservationKind, When};

fn corpus() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../corpus"))
}

#[test]
fn committed_events_cases_load_and_pass_check() {
    let split = load_split(corpus()).unwrap();
    let events = load_events(corpus(), &split).unwrap();
    assert!(events.len() >= 20);
    for case in &events {
        check(case).unwrap_or_else(|e| panic!("{e}"));
    }
    assert!(events.iter().any(|c| c.input.invitation.is_some()));
    assert!(events.iter().any(|c| !c.input.reservations.is_empty()));
    assert!(events.iter().any(|c| c.labels.signature.is_some()));
    assert!(events.iter().any(|c| c.labels.events_withheld.is_some()));
    assert!(events.iter().any(|c| c.lang == "ru"));
}

#[test]
fn calendar_facts_and_labels_round_trip() {
    let split = load_split(corpus()).unwrap();
    let events = load_events(corpus(), &split).unwrap();
    let text = render_file(&["round trip"], &events);
    let back = parse_file(&text, "round-trip.toml").unwrap();
    assert_eq!(back, events);
    let invite = events
        .iter()
        .find(|c| c.id == "events-en-invite-update")
        .and_then(|c| c.input.invitation.clone())
        .unwrap();
    assert_eq!(invite.method, CalendarMethod::Request);
    assert!(matches!(invite.start, Some(When::Instant(_))));
    let flight = events.iter().find(|c| c.id == "events-en-flight").unwrap();
    assert_eq!(flight.input.reservations[0].kind, ReservationKind::Flight);
    assert_eq!(
        flight.input.reservations[0].end_time_zone.as_deref(),
        Some("Europe/Lisbon")
    );
}

#[test]
fn broken_event_labels_are_refused() {
    let split = load_split(corpus()).unwrap();
    let events = load_events(corpus(), &split).unwrap();
    let base = events
        .iter()
        .find(|c| c.id == "events-en-flight")
        .unwrap()
        .clone();
    let good: EventLabel = base.labels.events.clone().unwrap()[0].clone();
    type Mutation = (fn(&mut EventLabel), &'static str);
    let bad: [Mutation; 5] = [
        (|l| l.kind = "spaceship".into(), "event_kind"),
        (|l| l.source = "rumour".into(), "event_source"),
        (|l| l.start = "2027-4-2".into(), "event_time"),
        (|l| l.confidence = "sure".into(), "event_confidence"),
        (|l| l.change = Some("move".into()), "event_change"),
    ];
    for (mutate, rule) in bad {
        let mut case = base.clone();
        let mut label = good.clone();
        mutate(&mut label);
        case.labels.events = Some(vec![label]);
        assert_eq!(check(&case).map_err(|e| e.rule), Err(rule));
    }
    let mut both = base.clone();
    both.labels.events_withheld = Some("untrusted".into());
    assert_eq!(
        check(&both).map_err(|e| e.rule),
        Err("events_withheld_with_events")
    );
    let mut empty = base.clone();
    empty.labels.signature = Some(SignatureLabel::default());
    assert_eq!(check(&empty).map_err(|e| e.rule), Err("signature_empty"));
    let mut foreign = events
        .iter()
        .find(|c| c.id == "events-en-invite-organizer")
        .unwrap()
        .clone();
    if let Some(o) = foreign
        .input
        .invitation
        .as_mut()
        .and_then(|i| i.organizer.as_mut())
    {
        o.address = "anna@realcompany.com".into();
    }
    assert_eq!(check(&foreign).map_err(|e| e.rule), Err("real_domain"));
}

#[test]
fn malformed_times_are_refused_by_the_reader() {
    let text = r#"format = "bento-corpus/1"

[[case]]
id = "x"
lang = "en"
family = "events"
template = "t"
invitation = { method = "request", start = "14.03.2027" }

[case.labels]
primary = "events.invitation"
"#;
    assert!(parse_file(text, "x.toml").is_err());
}
