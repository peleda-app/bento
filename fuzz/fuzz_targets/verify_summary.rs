#![no_main]

use bento_insight_view::testing::MessageBuilder;
use bento_summary::{Reach, RedactionPolicy, SummaryStyle, redact, verify_summary};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let mid = text
        .char_indices()
        .nth(text.chars().count() / 2)
        .map_or(text.len(), |(i, _)| i);
    let (body, raw) = text.split_at(mid);
    let m = MessageBuilder::new().paragraph(body).build();
    for reach in [Reach::Device, Reach::External] {
        let input = redact(&m.view(), &[], &RedactionPolicy::for_reach(reach));
        for style in [SummaryStyle::OneLine, SummaryStyle::Short] {
            if let Ok(s) = verify_summary(&input, raw, style) {
                assert!(s.text.chars().count() <= style.max_chars());
                assert_eq!(
                    verify_summary(&input, &s.text, style).map(|x| x.text),
                    Ok(s.text)
                );
            }
        }
    }
});
