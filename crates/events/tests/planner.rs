//! What the planner proposes for honest mail: invitations, reservations and plain-text invites.

mod common;

use bento_events::{Change, ClockTime, Confidence, EventKind, Source, Warning, Zone};
use bento_input::{
    CalendarMethod, EventStatus, ReservationKind, ReservationStatus, StructuredHint,
    StructuredItem, When,
};
use common::*;

#[test]
fn an_invitation_from_the_organizer_is_certain() {
    let out = propose(&invitation_mail());
    assert_eq!(out.withheld, None);
    assert_eq!(out.proposals.len(), 1);
    let p = &out.proposals[0];
    assert_eq!(p.kind, EventKind::Meeting);
    assert_eq!(p.change, Change::Add);
    assert_eq!(p.source, Source::Invitation);
    assert_eq!(p.confidence, Confidence::Certain);
    assert_eq!(p.title, "Quarterly planning");
    assert_eq!(p.place.as_deref(), Some("Room 4"));
    assert_eq!(p.message, "msg-1");
    assert_eq!(p.start.date, date(2027, 3, 14));
    assert_eq!(
        p.start.time,
        Some(ClockTime {
            hour: 10,
            minute: 0
        })
    );
    assert_eq!(
        p.start.zone,
        Zone::Named {
            id: "Europe/Berlin".into()
        }
    );
    assert_eq!(p.start.utc, None);
    assert_eq!(
        p.end.as_ref().and_then(|e| e.time),
        Some(ClockTime {
            hour: 11,
            minute: 30
        })
    );
    assert_eq!(p.evidence, ["invitation", "organizer_aligned"]);
    assert!(p.warnings.is_empty());
    assert_eq!(p.key.len(), 16);
    assert_eq!(p.uid.as_deref(), Some("plan-2027@example.com"));
}

#[test]
fn updates_and_cancellations_share_the_key() {
    let first = propose(&invitation_mail()).proposals[0].clone();
    let mut update = invitation_mail();
    if let Some(inv) = update.invitation.as_mut() {
        inv.sequence = Some(2);
        inv.start = Some(at(2027, 3, 15, 9, 0));
        inv.end = Some(at(2027, 3, 15, 10, 0));
    }
    let updated = propose(&update).proposals[0].clone();
    assert_eq!(updated.change, Change::Update);
    assert_eq!(updated.key, first.key);
    let mut cancel = invitation_mail();
    if let Some(inv) = cancel.invitation.as_mut() {
        inv.method = CalendarMethod::Cancel;
    }
    let cancelled = propose(&cancel).proposals[0].clone();
    assert_eq!(cancelled.change, Change::Cancel);
    assert_eq!(cancelled.key, first.key);
    let mut status = invitation_mail();
    if let Some(inv) = status.invitation.as_mut() {
        inv.status = Some(EventStatus::Cancelled);
    }
    assert_eq!(propose(&status).proposals[0].change, Change::Cancel);
}

#[test]
fn answers_are_not_events() {
    for method in [
        CalendarMethod::Reply,
        CalendarMethod::Refresh,
        CalendarMethod::Counter,
        CalendarMethod::DeclineCounter,
        CalendarMethod::Other,
    ] {
        let mut input = invitation_mail();
        if let Some(inv) = input.invitation.as_mut() {
            inv.method = method;
        }
        let out = propose(&input);
        assert_eq!(out.withheld, None);
        assert!(out.proposals.is_empty(), "{method:?}");
    }
}

#[test]
fn an_answer_never_falls_back_to_its_text() {
    let mut input = invitation_mail();
    body(
        &mut input,
        "Accepted: Quarterly planning",
        &["When: 14 March 2027 10:00 UTC\nWhere: Room 4\nWhat: Quarterly planning"],
    );
    if let Some(inv) = input.invitation.as_mut() {
        inv.method = CalendarMethod::Reply;
    }
    assert!(propose(&input).proposals.is_empty());
}

#[test]
fn an_invitation_from_a_calendar_service_is_only_possible() {
    let mut input = invitation_mail();
    input.invitation = Some(invite("boss@example.org"));
    let p = &propose(&input).proposals[0];
    assert_eq!(p.confidence, Confidence::Possible);
    assert_eq!(p.warnings, [Warning::OrganizerNotSender]);
    assert_eq!(p.organizer.as_deref(), Some("boss@example.org"));
}

#[test]
fn a_utc_invitation_carries_the_instant() {
    let mut input = invitation_mail();
    if let Some(inv) = input.invitation.as_mut() {
        inv.start = Some(When::Instant(1_805_011_200));
        inv.end = Some(When::Instant(1_805_016_600));
        inv.time_zone = None;
    }
    let p = &propose(&input).proposals[0];
    assert_eq!(p.start.zone, Zone::Utc);
    assert_eq!(p.start.utc, Some(1_805_011_200));
    assert_eq!(p.confidence, Confidence::Certain);
}

#[test]
fn a_flight_reservation_gives_places_and_the_confirmation() {
    let out = propose(&flight_mail());
    assert_eq!(out.withheld, None);
    let p = &out.proposals[0];
    assert_eq!(p.kind, EventKind::Flight);
    assert_eq!(p.source, Source::Reservation);
    assert_eq!(p.title, "EA 101");
    assert_eq!(p.place.as_deref(), Some("Berlin (BER)"));
    assert_eq!(p.destination.as_deref(), Some("Lisbon (LIS)"));
    assert_eq!(p.confirmation.as_deref(), Some("K7QX2M"));
    assert_eq!(p.provider.as_deref(), Some("Example Air"));
    assert_eq!(p.warnings, [Warning::MixedZones]);
    assert_eq!(p.confidence, Confidence::Likely);
    assert_eq!(
        p.end.as_ref().map(|e| e.zone.clone()),
        Some(Zone::Named {
            id: "Europe/Lisbon".into()
        })
    );
}

#[test]
fn a_stay_is_all_day_and_certain() {
    let mut input = from("stay@tailspin-hotels.test", "Tailspin Hotels");
    body(
        &mut input,
        "Your stay at Tailspin Hotels Lisbon",
        &["Your reservation is confirmed.", "Confirmation: TH-48213"],
    );
    input.reservations = vec![bento_input::ReservationFact {
        kind: ReservationKind::Lodging,
        status: Some(ReservationStatus::Confirmed),
        reference: Some("TH-48213".into()),
        name: Some("Tailspin Hotels Lisbon".into()),
        provider: Some("Tailspin Hotels".into()),
        start: Some(When::Date(date(2027, 4, 2))),
        end: Some(When::Date(date(2027, 4, 5))),
        time_zone: None,
        end_time_zone: None,
        from: Some("Rua Example 1, Lisbon".into()),
        to: None,
        below_forward: false,
    }];
    let p = &propose(&input).proposals[0];
    assert_eq!(p.kind, EventKind::Lodging);
    assert_eq!(p.start.zone, Zone::AllDay);
    assert_eq!(p.start.time, None);
    assert_eq!(p.end.as_ref().map(|e| e.date), Some(date(2027, 4, 5)));
    assert_eq!(p.place.as_deref(), Some("Rua Example 1, Lisbon"));
    assert_eq!(p.confidence, Confidence::Certain);
    assert!(p.warnings.is_empty());
}

#[test]
fn pending_and_cancelled_reservations() {
    let mut input = flight_mail();
    input.reservations[0].status = Some(ReservationStatus::Pending);
    assert!(
        propose(&input).proposals[0]
            .warnings
            .contains(&Warning::Tentative)
    );
    input.reservations[0].status = Some(ReservationStatus::Cancelled);
    assert_eq!(propose(&input).proposals[0].change, Change::Cancel);
}

#[test]
fn a_legacy_structured_reservation_still_proposes() {
    let mut input = flight_mail();
    input.reservations.clear();
    input.structured = vec![StructuredHint {
        item: StructuredItem::Reservation {
            kind: ReservationKind::Flight,
            reference: Some("K7QX2M".into()),
            provider: Some("Example Air".into()),
            start: Some(1_806_644_400),
        },
        below_forward: false,
    }];
    let p = &propose(&input).proposals[0];
    assert_eq!(p.evidence, ["reservation", "structured"]);
    assert_eq!(p.start.utc, Some(1_806_644_400));
    assert_eq!(p.title, "Example Air");
    assert_eq!(p.confidence, Confidence::Certain);
}

#[test]
fn a_plain_text_invite_with_labels() {
    let mut input = from("anna@example.com", "Anna Petrova");
    body(
        &mut input,
        "Re: Project review",
        &[
            "Hi Max,",
            "Let's meet to go through the project.\nWhat: Project review\nWhen: 14 March 2027 10:00–11:30 UTC+1\nWhere: Meeting room 4, Example Tower",
            "Anna",
        ],
    );
    let out = propose(&input);
    assert_eq!(out.withheld, None);
    let p = &out.proposals[0];
    assert_eq!(p.source, Source::Text);
    assert_eq!(p.kind, EventKind::Meeting);
    assert_eq!(p.title, "Project review");
    assert_eq!(p.place.as_deref(), Some("Meeting room 4, Example Tower"));
    assert_eq!(p.start.zone, Zone::Offset { minutes: 60 });
    assert_eq!(p.start.utc, Some(20_891 * 86_400 + 9 * 3_600));
    assert_eq!(
        p.end.as_ref().and_then(|e| e.utc),
        Some(20_891 * 86_400 + 10 * 3_600 + 1_800)
    );
    assert_eq!(p.confidence, Confidence::Likely);
    assert!(p.evidence.iter().any(|e| e == "text_label_when"));
    assert!(p.evidence.iter().any(|e| e == "range_end"));
}

#[test]
fn a_russian_invite_with_a_cue_word() {
    let mut input = from("anna@example.ru", "Анна Петрова");
    body(
        &mut input,
        "Встреча по проекту",
        &[
            "Добрый день!",
            "Предлагаю встречу 14 марта 2027 в 15:00 по Москве, обсудим планы.",
            "Анна",
        ],
    );
    let out = propose(&input);
    assert_eq!(out.withheld, None);
    {
        let p = &out.proposals[0];
        assert_eq!(p.source, Source::Text);
        assert_eq!(p.title, "Встреча по проекту");
        assert!(p.confidence <= Confidence::Likely);
    }
}

#[test]
fn a_meeting_mention_without_a_time_gives_nothing() {
    let mut input = from("anna@example.com", "Anna Petrova");
    body(
        &mut input,
        "Lunch",
        &["Shall we have lunch sometime around 14 March 2027?", "Anna"],
    );
    assert!(propose(&input).proposals.is_empty());
}

#[test]
fn time_ranges_past_midnight_end_the_next_day() {
    let mut input = from("anna@example.com", "Anna Petrova");
    body(
        &mut input,
        "Release night",
        &["When: 14 March 2027 22:00–01:00 UTC\nWhere: Office"],
    );
    let out = propose(&input);
    {
        let p = &out.proposals[0];
        assert_eq!(p.end.as_ref().map(|e| e.date), Some(date(2027, 3, 15)));
        assert!(p.warnings.is_empty());
    }
}
