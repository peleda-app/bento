#![no_main]

use bento_input::{Invitation, ReservationFact};
use libfuzzer_sys::fuzz_target;

#[path = "events_shared.rs"]
mod shared;

fuzz_target!(|data: &[u8]| {
    let Ok((invitation, reservations)) =
        postcard::from_bytes::<(Option<Invitation>, Vec<ReservationFact>)>(data)
    else {
        return;
    };
    let mut input = shared::aligned("Invitation: planning", "See the attached invitation.");
    input.invitation = invitation;
    input.reservations = reservations;
    let (Ok(analyzer), Ok(planner)) = (bento::standard(), bento_events::Planner::new()) else {
        return;
    };
    let analysis = analyzer.analyze(&input);
    let context = bento_events::Context {
        message: "fuzz".into(),
        received: None,
    };
    let out = planner.propose(&context, &input, &analysis);
    shared::check(&out);
    if bento_input::verify(&input).is_err() {
        assert!(out.withheld.is_some());
    }
});
