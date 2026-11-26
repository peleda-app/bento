#![no_main]

use bento_insight_view::MessageView;
use bento_insight_view::testing::MessageBuilder;
use libfuzzer_sys::fuzz_target;

#[path = "common.rs"]
mod common;

fuzz_target!(|data: &[u8]| {
    let Ok(rendered) = postcard::from_bytes::<rinse_mail::Rendered>(data) else {
        return;
    };
    let base = MessageBuilder::new().build();
    let view = MessageView::new(&rendered, &base.spam, &base.arrival);
    let runner = common::runner();
    let stage_a = runner.run(&view);
    assert!(bento_insight::validate_items(&stage_a.items).is_ok());
    let _ = runner.explain(&view);
});
