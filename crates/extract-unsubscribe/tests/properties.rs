//! The extractor never panics, is deterministic, and keeps its guarantees on generated input.

use bento_extract::testing::{CANARY, message};
use bento_extract::{EntityValue, Extractor, Location, Prepared, verify_entities};
use bento_extract_unsubscribe::UnsubscribeExtractor;
use bento_input::{Link, LinkWarnings, ListInfo, MessageInput, Trust, UnsubscribeTarget, verify};
use bento_lexicon::Lexicon;
use proptest::prelude::*;

fn label() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("Unsubscribe".to_string()),
        Just("Отписаться".to_string()),
        Just("Manage preferences".to_string()),
        Just("Shop now".to_string()),
        Just("Track your package".to_string()),
        Just(format!("Unsubscribe {CANARY}")),
        Just(String::new()),
        "[a-zA-Z ]{0,24}",
        "\\PC{0,24}",
    ]
}

fn href() -> impl Strategy<Value = (Option<String>, Option<String>)> {
    let host = prop_oneof![
        Just("news.example.com"),
        Just("shop.example.org"),
        Just("canary7q3z.example.net")
    ];
    let path = prop_oneof![
        Just("unsubscribe?u=1".to_string()),
        Just("optout".to_string()),
        Just("sale?utm_source=newsletter".to_string()),
        Just(format!("p/{CANARY}")),
        "[a-zA-Z0-9/?=&%-]{0,30}",
    ];
    prop_oneof![
        Just((None, None)),
        (host.clone(), path.clone())
            .prop_map(|(h, p)| (Some(format!("https://{h}/{p}")), Some(h.to_string()))),
        (host.clone(), path)
            .prop_map(|(h, p)| (Some(format!("http://{h}/{p}")), Some(h.to_string()))),
        host.prop_map(|h| (Some(format!("https://{h}/x")), None)),
        prop_oneof![
            Just("mailto:leave@news.example.com".to_string()),
            Just("mailto:leave@news.example.com?subject=stop".to_string()),
            Just(format!(
                "mailto:leave@news.example.com?subject=stop&body={CANARY}"
            )),
            Just("mailto:a@example.org,b@example.org".to_string()),
            "mailto:[ -~]{0,30}",
        ]
        .prop_map(|m| (Some(m), None)),
        "[ -~]{0,40}".prop_map(|s| (Some(s), None)),
    ]
}

fn link(blocks: u32) -> impl Strategy<Value = Link> {
    (
        label(),
        proptest::option::of(label()),
        href(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        0..blocks.max(1),
    )
        .prop_map(
            move |(text, aria_label, (href, host), in_footer, below_forward, warned, block)| Link {
                href,
                host,
                text,
                aria_label,
                block: (blocks > 0).then_some(block),
                in_footer,
                below_forward,
                warnings: LinkWarnings {
                    userinfo: warned,
                    ..LinkWarnings::default()
                },
                ..Link::default()
            },
        )
}

fn target() -> impl Strategy<Value = UnsubscribeTarget> {
    prop_oneof![
        Just(UnsubscribeTarget::Https {
            url: "https://news.example.com/u/1".into()
        }),
        Just(UnsubscribeTarget::Https {
            url: format!("https://news.example.com/u/{CANARY}")
        }),
        Just(UnsubscribeTarget::Https {
            url: "http://news.example.com/u/1".into()
        }),
        Just(UnsubscribeTarget::Mailto {
            address: "leave@news.example.com".into(),
            subject: None
        }),
        Just(UnsubscribeTarget::Mailto {
            address: "leave@news.example.com".into(),
            subject: Some("stop".into())
        }),
        "[ -~]{0,30}".prop_map(|url| UnsubscribeTarget::Https { url }),
    ]
}

fn is_mailto(target: &UnsubscribeTarget) -> bool {
    matches!(target, UnsubscribeTarget::Mailto { .. })
}

fn trust() -> impl Strategy<Value = Trust> {
    prop_oneof![
        Just(Trust::Aligned {
            domain: "news.example.com".into()
        }),
        Just(Trust::Relayed {
            provider: "relay.example.net".into()
        }),
        Just(Trust::Unverified),
        Just(Trust::Unknown),
    ]
}

fn input() -> impl Strategy<Value = MessageInput> {
    (
        "\\PC{0,40}",
        proptest::collection::vec("\\PC{0,60}", 0..4),
        proptest::collection::vec(any::<bool>(), 4),
        proptest::collection::vec(target(), 0..6),
        any::<bool>(),
        any::<bool>(),
        trust(),
    )
        .prop_flat_map(
            |(subject, lines, footers, targets, one_click, covered, trust)| {
                let blocks = u32::try_from(lines.len()).unwrap_or(0);
                proptest::collection::vec(link(blocks), 0..8).prop_map(move |links| {
                    let mut input = message(&subject, &lines.join("\n"));
                    for (block, &footer) in input.blocks.iter_mut().zip(&footers) {
                        block.in_footer = footer;
                    }
                    input.links = links;
                    input.list = ListInfo {
                        unsubscribe: targets.clone(),
                        one_click,
                        one_click_covered: covered,
                    };
                    input.auth.trust = trust.clone();
                    input
                })
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1_024))]

    #[test]
    fn never_panics_and_keeps_its_guarantees(input in input()) {
        let extractor = UnsubscribeExtractor::embedded().expect("embedded tables");
        let lexicon = Lexicon::embedded().expect("embedded lexicon");
        let prepared = Prepared::new(&input, lexicon);
        let first = extractor.extract(&prepared);
        let second = extractor.extract(&prepared);
        prop_assert_eq!(&first, &second);
        prop_assert!(first.len() <= 1);

        let explained = format!("{:?}", extractor.explain(&prepared));
        prop_assert!(!explained.contains(CANARY));
        prop_assert!(!explained.contains("canary7q3z"));
        prop_assert!(!explained.contains("news.example.com"));

        if verify(&input).is_ok() {
            prop_assert_eq!(verify_entities(&input, &first), Ok(()));
        }
        for entity in &first {
            prop_assert!(entity.grade.is_none());
            prop_assert_eq!(entity.extractor.as_str(), "unsubscribe");
            let EntityValue::Unsubscribe { targets, one_click, footer_link } = &entity.value else {
                return Err(TestCaseError::fail("not an unsubscribe entity"));
            };
            prop_assert!(targets.iter().all(|t| input.list.unsubscribe.contains(t)));
            let first_mailto = targets.iter().position(is_mailto).unwrap_or(targets.len());
            prop_assert!(targets.iter().skip(first_mailto).all(is_mailto), "https after mailto");
            for t in targets {
                if let UnsubscribeTarget::Https { url } = t {
                    prop_assert!(url.starts_with("https://"));
                }
            }
            if *one_click {
                prop_assert!(input.list.one_click && input.list.one_click_covered);
                prop_assert!(input.auth.trust.aligned_domain().is_some());
                prop_assert!(!targets.iter().all(is_mailto), "one-click without https");
            }
            if let Some(i) = footer_link {
                let link = &input.links[*i as usize];
                prop_assert!(link.in_footer && !link.below_forward && link.warnings.is_clear());
                let href = link.href.as_deref().unwrap_or_default();
                prop_assert!(href.starts_with("https://") || href.starts_with("mailto:"));
                prop_assert!(!href.to_ascii_lowercase().contains("body="));
            }
            if targets.is_empty() {
                prop_assert!(footer_link.is_some());
                prop_assert_eq!(entity.location, Location::Link { link: footer_link.unwrap_or_default() });
            } else {
                prop_assert_eq!(entity.location, Location::ListHeader);
            }
        }
    }
}
