#![no_main]

use bento_brands::Brands;
use bento_contacts::{NameCount, Observation, ReplyLink, candidates, read_signature, reply_link};
use libfuzzer_sys::fuzz_target;

#[path = "events_shared.rs"]
mod shared;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let input = shared::aligned("Contract", text);
    let brands = Brands::empty();
    if let Some(h) = read_signature(&input, &brands) {
        for v in [h.role, h.organization].into_iter().flatten() {
            assert!(v.chars().count() <= bento_contacts::MAX_HINT_CHARS);
            assert!(!v.contains('@'));
        }
    }
    let _ = reply_link(&input, text);
    let lines: Vec<&str> = text.lines().take(64).collect();
    let observations: Vec<Observation> = lines
        .chunks(2)
        .map(|pair| Observation {
            address: pair.first().copied().unwrap_or_default().to_string(),
            names: vec![NameCount {
                name: pair.get(1).copied().unwrap_or_default().to_string(),
                count: 1,
            }],
            aligned: 1,
            ..Default::default()
        })
        .collect();
    let replies: Vec<ReplyLink> = lines
        .windows(2)
        .map(|w| ReplyLink {
            from: w[0].to_string(),
            reply_to: w[1].to_string(),
        })
        .collect();
    let out = candidates(&observations, &replies, &[], &[], &brands);
    for c in &out {
        assert!(c.addresses.len() >= 2);
        assert!(c.addresses.len() <= bento_contacts::MAX_CANDIDATE_ADDRESSES);
        assert_eq!(c.links.len(), c.addresses.len() - 1);
        assert!(c.confidence < bento_contacts::Confidence::Certain);
    }
    let mut reversed = observations.clone();
    reversed.reverse();
    assert_eq!(candidates(&reversed, &replies, &[], &[], &brands), out);
});
