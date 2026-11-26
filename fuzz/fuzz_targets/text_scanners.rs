#![no_main]

use bento_insight_view::testing::MessageBuilder;
use libfuzzer_sys::fuzz_target;

#[path = "common.rs"]
mod common;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let (subject, body) = text.split_at(text.char_indices().nth(16).map_or(text.len(), |(i, _)| i));
    let m = MessageBuilder::new()
        .subject(&format!("verification code tracking {subject}"))
        .paragraph(body)
        .bold(body)
        .build();
    let stage_a = common::runner().run(&m.view());
    assert!(bento_insight::validate_items(&stage_a.items).is_ok());
});
