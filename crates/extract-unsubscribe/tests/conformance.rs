//! The contract's conformance suite over the cases of EXTRACTION "Unsubscribe".

use bento_extract::EntityValue;
use bento_extract::testing::{Case, aligned, conformance, message, personal_mail};
use bento_extract_unsubscribe::UnsubscribeExtractor;
use bento_input::{Link, ListInfo, MessageInput, Trust, UnsubscribeTarget};

const DOMAIN: &str = "news.example.com";
const HTTPS: &str = "https://news.example.com/unsubscribe/one/7f3a";
const MAILTO: &str = "leave@news.example.com";

fn https(url: &str) -> UnsubscribeTarget {
    UnsubscribeTarget::Https {
        url: url.to_string(),
    }
}

fn mailto(address: &str, subject: Option<&str>) -> UnsubscribeTarget {
    UnsubscribeTarget::Mailto {
        address: address.to_string(),
        subject: subject.map(str::to_string),
    }
}

fn both() -> Vec<UnsubscribeTarget> {
    vec![https(HTTPS), mailto(MAILTO, None)]
}

fn newsletter(body: &str) -> MessageInput {
    let mut input = aligned(DOMAIN, "This week at Example News", body);
    if let Some(last) = input.blocks.last_mut() {
        last.in_footer = true;
    }
    input
}

fn listed(targets: Vec<UnsubscribeTarget>, one_click: bool, covered: bool) -> MessageInput {
    let mut input =
        newsletter("Three new features and a short story from the team.\n© 2026 Example News");
    input.list = ListInfo {
        unsubscribe: targets,
        one_click,
        one_click_covered: covered,
    };
    input
}

fn link(text: &str, href: &str, block: u32, in_footer: bool) -> Link {
    let host = href
        .strip_prefix("https://")
        .or_else(|| href.strip_prefix("http://"))
        .map(|rest| {
            rest.split(['/', '?'])
                .next()
                .unwrap_or_default()
                .to_string()
        });
    Link {
        href: Some(href.to_string()),
        host,
        text: text.to_string(),
        block: Some(block),
        in_footer,
        ..Link::default()
    }
}

fn with_footer(body: &str, links: Vec<Link>) -> MessageInput {
    let mut input = newsletter(body);
    input.links = links;
    input
}

fn header(
    targets: Vec<UnsubscribeTarget>,
    one_click: bool,
    footer_link: Option<u32>,
) -> EntityValue {
    EntityValue::Unsubscribe {
        targets,
        one_click,
        footer_link,
    }
}

fn footer_only(index: u32) -> EntityValue {
    EntityValue::Unsubscribe {
        targets: Vec::new(),
        one_click: false,
        footer_link: Some(index),
    }
}

fn trusted(mut input: MessageInput, trust: Trust) -> MessageInput {
    input.auth.trust = trust;
    input
}

fn cases() -> Vec<Case> {
    let body = "Three new features this week.\n© 2026 Example News";
    let forwarded = {
        let mut input = message(
            "Fwd: This week at Example News",
            "Have a look at this.\n---------- Forwarded message ---------\nThree new features this week.\n© 2026 Example News",
        );
        for block in input.blocks.iter_mut().skip(1) {
            block.below_forward = true;
        }
        if let Some(last) = input.blocks.last_mut() {
            last.in_footer = true;
        }
        input.links = vec![Link {
            below_forward: true,
            ..link("Unsubscribe", "https://news.example.com/u/7f3a", 3, true)
        }];
        input
    };
    vec![
        Case {
            name: "aligned_one_click_covered",
            input: listed(both(), true, true),
            expected: vec![header(both(), true, None)],
        },
        Case {
            name: "covered_but_unaligned",
            input: trusted(listed(both(), true, true), Trust::Unverified),
            expected: vec![header(both(), false, None)],
        },
        Case {
            name: "covered_but_relayed",
            input: trusted(
                listed(both(), true, true),
                Trust::Relayed {
                    provider: "relay.example.net".into(),
                },
            ),
            expected: vec![header(both(), false, None)],
        },
        Case {
            name: "covered_but_unknown_trust",
            input: trusted(listed(both(), true, true), Trust::Unknown),
            expected: vec![header(both(), false, None)],
        },
        Case {
            name: "one_click_without_coverage",
            input: listed(both(), true, false),
            expected: vec![header(both(), false, None)],
        },
        Case {
            name: "coverage_without_one_click_declared",
            input: listed(both(), false, true),
            expected: vec![header(both(), false, None)],
        },
        Case {
            name: "mailto_only",
            input: listed(vec![mailto(MAILTO, Some("unsubscribe"))], true, true),
            expected: vec![header(
                vec![mailto(MAILTO, Some("unsubscribe"))],
                false,
                None,
            )],
        },
        Case {
            name: "https_before_mailto",
            input: listed(vec![mailto(MAILTO, None), https(HTTPS)], false, false),
            expected: vec![header(both(), false, None)],
        },
        Case {
            name: "footer_fallback_en",
            input: with_footer(
                body,
                vec![link(
                    "Unsubscribe",
                    "https://news.example.com/u/7f3a",
                    1,
                    true,
                )],
            ),
            expected: vec![footer_only(0)],
        },
        Case {
            name: "footer_fallback_ru",
            input: with_footer(
                "Три новые функции на этой неделе.\n© 2026 Example News",
                vec![link(
                    "Отписаться от рассылки",
                    "https://news.example.com/u/7f3a",
                    1,
                    true,
                )],
            ),
            expected: vec![footer_only(0)],
        },
        Case {
            name: "footer_fallback_de",
            input: with_footer(
                body,
                vec![link(
                    "Newsletter abbestellen",
                    "https://news.example.com/u/7f3a",
                    1,
                    true,
                )],
            ),
            expected: vec![footer_only(0)],
        },
        Case {
            name: "footer_url_token_only",
            input: with_footer(
                body,
                vec![link(
                    "Click here",
                    "https://news.example.com/optout?u=7f3a",
                    1,
                    true,
                )],
            ),
            expected: vec![footer_only(0)],
        },
        Case {
            name: "footer_shop_now",
            input: with_footer(
                body,
                vec![link(
                    "Shop now",
                    "https://news.example.com/sale?utm_source=newsletter",
                    1,
                    true,
                )],
            ),
            expected: vec![],
        },
        Case {
            name: "footer_shop_now_with_header",
            input: {
                let mut input = listed(both(), true, true);
                input.links = vec![link(
                    "Shop now",
                    "https://news.example.com/sale?utm_source=newsletter",
                    1,
                    true,
                )];
                input
            },
            expected: vec![header(both(), true, None)],
        },
        Case {
            name: "personal_mail",
            input: personal_mail().remove(0),
            expected: vec![],
        },
        Case {
            name: "forwarded_footer",
            input: forwarded,
            expected: vec![],
        },
        Case {
            name: "unsubscribe_link_outside_footer",
            input: with_footer(
                body,
                vec![link(
                    "Unsubscribe",
                    "https://news.example.com/u/7f3a",
                    0,
                    false,
                )],
            ),
            expected: vec![],
        },
        Case {
            name: "footer_http_link",
            input: with_footer(
                body,
                vec![link(
                    "Unsubscribe",
                    "http://news.example.com/u/7f3a",
                    1,
                    true,
                )],
            ),
            expected: vec![],
        },
        Case {
            name: "footer_mailto_with_body",
            input: with_footer(
                body,
                vec![link(
                    "Unsubscribe",
                    "mailto:leave@news.example.com?subject=stop&body=please",
                    1,
                    true,
                )],
            ),
            expected: vec![],
        },
        Case {
            name: "header_and_footer",
            input: {
                let mut input = listed(both(), true, true);
                input.links = vec![
                    link(
                        "Manage preferences",
                        "https://news.example.com/preferences?u=7f3a",
                        1,
                        true,
                    ),
                    link(
                        "Unsubscribe",
                        "https://news.example.com/unsubscribe?u=7f3a",
                        1,
                        true,
                    ),
                ];
                input
            },
            expected: vec![header(both(), true, Some(1))],
        },
        Case {
            name: "holtmail_newsletter_shop_now",
            input: {
                let mut input = aligned(
                    "example.com",
                    "Autumn sale: 30% off",
                    "Autumn sale\nEverything in the store is 30% off until Sunday.\nShop now\nManage preferences · Unsubscribe\n© 2026 Example Store",
                );
                for block in input.blocks.iter_mut().skip(3) {
                    block.in_footer = true;
                }
                input.list = ListInfo {
                    unsubscribe: vec![https("https://example.com/unsubscribe?u=7c1d")],
                    one_click: true,
                    one_click_covered: true,
                };
                input.links = vec![
                    Link {
                        button_like: true,
                        ..link(
                            "Shop now",
                            "https://example.com/sale?utm_source=newsletter",
                            2,
                            false,
                        )
                    },
                    link(
                        "Manage preferences",
                        "https://example.com/preferences?u=7c1d",
                        3,
                        true,
                    ),
                    link(
                        "Unsubscribe",
                        "https://example.com/unsubscribe?u=7c1d",
                        3,
                        true,
                    ),
                ];
                input
            },
            expected: vec![header(
                vec![https("https://example.com/unsubscribe?u=7c1d")],
                true,
                Some(2),
            )],
        },
        Case {
            name: "holtmail_unsubscribe_confirm_button_in_body",
            input: {
                let mut input = aligned(
                    "example.com",
                    "Are you sure you want to leave?",
                    "You asked to stop receiving Example Weekly.\nConfirm\n© 2026 Example Media",
                );
                if let Some(last) = input.blocks.last_mut() {
                    last.in_footer = true;
                }
                let target = "https://example.com/unsubscribe/confirm?u=91c3e0&list=weekly";
                input.list.unsubscribe = vec![https(target)];
                input.links = vec![Link {
                    button_like: true,
                    ..link("Confirm", target, 1, false)
                }];
                input
            },
            expected: vec![header(
                vec![https(
                    "https://example.com/unsubscribe/confirm?u=91c3e0&list=weekly",
                )],
                false,
                None,
            )],
        },
    ]
}

#[test]
fn conforms() {
    let extractor = UnsubscribeExtractor::embedded().expect("embedded tables");
    conformance(&extractor, &cases());
}

#[test]
fn targets_are_only_https_urls_and_mailto_without_body() {
    let extractor = UnsubscribeExtractor::embedded().expect("embedded tables");
    let lexicon = bento_lexicon::Lexicon::embedded().expect("embedded lexicon");
    for case in cases() {
        let prepared = bento_extract::Prepared::new(&case.input, lexicon);
        for entity in bento_extract::Extractor::extract(&extractor, &prepared) {
            let EntityValue::Unsubscribe {
                targets,
                footer_link,
                ..
            } = &entity.value
            else {
                panic!("case {}: not an unsubscribe entity", case.name);
            };
            for target in targets {
                if let UnsubscribeTarget::Https { url } = target {
                    assert!(url.starts_with("https://"), "case {}", case.name);
                }
            }
            if let Some(i) = footer_link {
                let href = case.input.links[*i as usize]
                    .href
                    .as_deref()
                    .unwrap_or_default();
                assert!(
                    href.starts_with("https://") || href.starts_with("mailto:"),
                    "case {}",
                    case.name
                );
                assert!(
                    !href.to_ascii_lowercase().contains("body="),
                    "case {}",
                    case.name
                );
            }
        }
    }
}
