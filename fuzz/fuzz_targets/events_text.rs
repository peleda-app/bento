#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "events_shared.rs"]
mod shared;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let _ = bento_events::parse_clock(text);
    let _ = bento_events::parse_zone(text);
    let (subject, body) = text.split_at(text.char_indices().nth(24).map_or(text.len(), |(i, _)| i));
    let input = shared::aligned(subject, body);
    if bento_input::verify(&input).is_err() {
        return;
    }
    let Ok(analyzer) = bento::standard() else {
        return;
    };
    let Ok(planner) = bento_events::Planner::new() else {
        return;
    };
    let analysis = analyzer.analyze(&input);
    let context = bento_events::Context {
        message: "fuzz".into(),
        received: Some(1_800_000_000),
    };
    let out = planner.propose(&context, &input, &analysis);
    shared::check(&out);
    assert_eq!(planner.propose(&context, &input, &analysis), out);
});
