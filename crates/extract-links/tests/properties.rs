//! The extractor never panics, is deterministic, and keeps its guarantees on generated input.

use bento_extract::testing::{CANARY, message};
use bento_extract::{EntityValue, Extractor, Location, Prepared, verify_entities};
use bento_extract_links::LinksExtractor;
use bento_input::{BlockRole, HeaderSignal, Link, LinkWarnings, MessageInput, TextBlock, verify};
use bento_lexicon::Lexicon;
use proptest::prelude::*;

fn label() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("Verify your email".to_string()),
        Just("Reset password".to_string()),
        Just("Сбросить пароль".to_string()),
        Just("Sign in with this link".to_string()),
        Just("Yes, it was me".to_string()),
        Just("No, secure my account".to_string()),
        Just("Track your parcel".to_string()),
        Just("Add to Google Wallet".to_string()),
        Just("Unsubscribe".to_string()),
        Just("accounts.example.com".to_string()),
        Just(format!("Verify {CANARY}")),
        Just(String::new()),
        Just("→".to_string()),
        Just("Begin forwarded message:".to_string()),
        "[a-zA-Z :.]{0,24}",
        "\\PC{0,24}",
    ]
}

fn host() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("example.com".to_string()),
        Just("accounts.example.com".to_string()),
        Just("www.google.com".to_string()),
        Just("eur01.safelinks.protection.outlook.com".to_string()),
        Just("urldefense.com".to_string()),
        Just("urldefense.proofpoint.com".to_string()),
        Just("u1.ct.sendgrid.net".to_string()),
        Just("www.facebook.com".to_string()),
        Just("pay.google.com".to_string()),
        Just("canary7q3z.example.net".to_string()),
        Just("t.me".to_string()),
    ]
}

fn path() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("verify?t=1".to_string()),
        Just("reset?token=2".to_string()),
        Just("url?q=https%3A%2F%2Faccounts.example.com%2Freset".to_string()),
        Just("?url=https%253A%252F%252Fexample.org%252Flogin&data=1".to_string()),
        Just("v2/url?u=https-3A__example.com_login".to_string()),
        Just("v3/__https://example.com/v*rify__;ZQ!!x".to_string()),
        Just("gp/v/save/eyJ0".to_string()),
        Just("unsubscribe?u=1".to_string()),
        Just(format!("p/{CANARY}")),
        "[a-zA-Z0-9/?=&%._~*!;$-]{0,48}",
    ]
}

fn href() -> impl Strategy<Value = (Option<String>, Option<String>)> {
    prop_oneof![
        1 => Just((None, None)),
        1 => Just((Some("mailto:help@example.com".to_string()), None)),
        8 => (host(), path()).prop_map(|(h, p)| (Some(format!("https://{h}/{p}")), Some(h))),
    ]
}

fn link(blocks: usize) -> impl Strategy<Value = Link> {
    (
        href(),
        label(),
        proptest::option::of(label()),
        proptest::bits::u8::ANY,
        0..blocks.max(1),
    )
        .prop_map(move |((href, host), text, aria, flags, block)| Link {
            href,
            host,
            text,
            text_is_alt: flags & 1 != 0,
            aria_label: aria,
            block: (blocks > 0).then_some(block as u32),
            button_like: flags & 2 != 0,
            in_footer: flags & 4 != 0,
            below_forward: flags & 8 != 0,
            from_plain_text: flags & 16 != 0,
            warnings: LinkWarnings {
                punycode: flags & 32 != 0,
                ..LinkWarnings::default()
            },
        })
}

fn subject() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("New sign-in to your account".to_string()),
        Just("Reset your password".to_string()),
        Just("Verify your email".to_string()),
        Just("Hello".to_string()),
        "[a-zA-Z ]{0,24}",
    ]
}

fn input() -> impl Strategy<Value = MessageInput> {
    (
        subject(),
        proptest::collection::vec((label(), any::<bool>(), any::<bool>()), 0..5),
    )
        .prop_flat_map(|(subject, blocks)| {
            let n = blocks.len();
            proptest::collection::vec(link(n), 0..12).prop_map(move |links| {
                let mut input = message(&subject, "");
                input.blocks = blocks
                    .iter()
                    .map(|(text, footer, quote)| TextBlock {
                        text: format!("{text}: https://example.com/reset?t=1"),
                        in_footer: *footer,
                        role: if *quote {
                            BlockRole::Quote
                        } else {
                            BlockRole::Paragraph
                        },
                        ..TextBlock::default()
                    })
                    .collect();
                input.links = links.clone();
                input
            })
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn never_panics_and_keeps_the_contract(input in input()) {
        prop_assume!(verify(&input).is_ok());
        let lexicon = Lexicon::embedded().unwrap();
        let prepared = Prepared::new(&input, lexicon);
        let extractor = LinksExtractor::new();
        let first = extractor.extract(&prepared);
        let second = extractor.extract(&prepared);
        prop_assert_eq!(&first, &second);
        prop_assert!(verify_entities(&input, &first).is_ok());
        prop_assert!(first.len() <= 3);
        prop_assert!(first.iter().filter(|e| e.is_security()).count() <= 1);
        prop_assert!(first.iter().filter(|e| !e.is_security()).count() <= 2);
        let mut hrefs = Vec::new();
        for entity in &first {
            prop_assert!(entity.score >= 600 && entity.score <= 1000);
            prop_assert!(entity.grade.is_none());
            let EntityValue::Link { action, link, .. } = &entity.value else {
                return Err(TestCaseError::fail("not a link"));
            };
            prop_assert_eq!(entity.location, Location::Link { link: *link });
            let l = &input.links[*link as usize];
            prop_assert!(!l.below_forward && !l.in_footer);
            prop_assert!(!(l.text_is_alt && action.is_security()));
            prop_assert!(
                !action.is_security() || l.from_plain_text || l.text.chars().any(char::is_alphanumeric)
            );
            prop_assert!(!entity.evidence.iter().any(|e| e == "social"));
            prop_assert!(l.href.as_deref().is_some_and(|h| !h.starts_with("mailto:")));
            hrefs.push(l.href.clone());
        }
        let before = hrefs.len();
        hrefs.sort();
        hrefs.dedup();
        prop_assert_eq!(hrefs.len(), before);
        let scores: Vec<u16> = first.iter().map(|e| e.score).collect();
        prop_assert!(scores.windows(2).all(|w| w[0] >= w[1]));
        let explained = format!("{:?}", extractor.explain(&prepared));
        prop_assert!(!explained.contains(CANARY));
        prop_assert!(!explained.contains("canary7q3z"));
    }

    #[test]
    fn skipped_links_appended_change_nothing_but_the_forward_mark(input in input(), kind in 0..3u8) {
        prop_assume!(verify(&input).is_ok() && input.links.len() < 12);
        let lexicon = Lexicon::embedded().unwrap();
        let mut expected = input.clone();
        if kind == 2 {
            expected.header.insert(HeaderSignal::ForwardMarker);
        }
        let a = LinksExtractor::new().extract(&Prepared::new(&expected, lexicon));
        let mut more = input.clone();
        let skipped = match kind {
            0 => Link { href: None, text: "Reset password".into(), button_like: true, ..Link::default() },
            1 => Link { href: Some("mailto:reset@example.com".into()), text: "Reset password".into(), ..Link::default() },
            _ => Link {
                href: Some("https://example.com/reset".into()),
                host: Some("example.com".into()),
                text: "Reset password".into(),
                below_forward: true,
                ..Link::default()
            },
        };
        more.links.push(skipped);
        let b = LinksExtractor::new().extract(&Prepared::new(&more, lexicon));
        prop_assert_eq!(a, b);
    }
}

#[test]
fn every_input_cap_at_once_is_bounded() {
    let lexicon = Lexicon::embedded().unwrap();
    let mut input = message("Reset your password", "");
    let block = format!(
        "Reset your password: {}",
        "https://example.com/reset?t=1 ".repeat(2_000)
    );
    input.blocks = (0..4)
        .map(|_| TextBlock {
            text: block.clone(),
            ..TextBlock::default()
        })
        .collect();
    let long = format!("https://example.com/reset?t={}", "a".repeat(4_000));
    input.links = (0..500u32)
        .map(|i| Link {
            href: Some(if i % 2 == 0 {
                long.clone()
            } else {
                "https://example.com/reset?t=1".to_string()
            }),
            host: Some("example.com".into()),
            text: if i % 2 == 0 {
                "Reset password ".repeat(53).trim().to_string()
            } else {
                "https://example.com/reset?t=1".into()
            },
            aria_label: Some("Reset password".into()),
            block: Some(i % 4),
            from_plain_text: i % 2 == 1,
            button_like: true,
            ..Link::default()
        })
        .collect();
    assert_eq!(verify(&input), Ok(()));
    let prepared = Prepared::new(&input, lexicon);
    let entities = LinksExtractor::new().extract(&prepared);
    assert!(entities.len() <= 3);
    assert_eq!(verify_entities(&input, &entities), Ok(()));
}
