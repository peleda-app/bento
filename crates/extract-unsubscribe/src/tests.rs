#![allow(clippy::indexing_slicing)]

use bento_extract::testing::{CANARY, aligned, message};
use bento_extract::verify_entities;
use bento_input::{LinkWarnings, MAX_LABEL_CHARS, MAX_URL_BYTES, MessageInput, Trust, verify};
use proptest::prelude::*;

use super::*;

const HTTPS: &str = "https://news.example.com/unsubscribe/one/7f3a";

fn extractor() -> UnsubscribeExtractor {
    UnsubscribeExtractor::embedded().expect("embedded tables")
}

fn lexicon() -> &'static Lexicon {
    Lexicon::embedded().expect("embedded lexicon")
}

fn run(input: &MessageInput) -> Option<Entity> {
    assert_eq!(verify(input), Ok(()), "test input does not verify");
    let p = Prepared::new(input, lexicon());
    let mut entities = extractor().extract(&p);
    assert!(entities.len() <= 1);
    assert_eq!(verify_entities(input, &entities), Ok(()));
    entities.pop()
}

fn rules(input: &MessageInput) -> Vec<String> {
    let p = Prepared::new(input, lexicon());
    extractor()
        .explain(&p)
        .into_iter()
        .map(|e| e.rule)
        .collect()
}

fn https(url: &str) -> UnsubscribeTarget {
    UnsubscribeTarget::Https {
        url: url.to_string(),
    }
}

fn mailto(address: &str) -> UnsubscribeTarget {
    UnsubscribeTarget::Mailto {
        address: address.to_string(),
        subject: None,
    }
}

fn newsletter() -> MessageInput {
    let mut input = aligned(
        "news.example.com",
        "This week at Example",
        "Three new features.\n© 2026 Example News",
    );
    if let Some(last) = input.blocks.last_mut() {
        last.in_footer = true;
    }
    input
}

fn footer(text: &str, href: &str) -> Link {
    let host = href
        .strip_prefix("https://")
        .or_else(|| href.strip_prefix("http://"))
        .map(|rest| rest.split('/').next().unwrap_or_default().to_string());
    Link {
        href: Some(href.to_string()),
        host,
        text: text.to_string(),
        block: Some(1),
        in_footer: true,
        ..Link::default()
    }
}

fn with_header(targets: Vec<UnsubscribeTarget>, one_click: bool, covered: bool) -> MessageInput {
    let mut input = newsletter();
    input.list = ListInfo {
        unsubscribe: targets,
        one_click,
        one_click_covered: covered,
    };
    input
}

fn unsubscribe(entity: &Entity) -> (&[UnsubscribeTarget], bool, Option<u32>) {
    match &entity.value {
        EntityValue::Unsubscribe {
            targets,
            one_click,
            footer_link,
        } => (targets, *one_click, *footer_link),
        _ => panic!("not an unsubscribe entity"),
    }
}

#[test]
fn embedded_token_table_is_valid() {
    let tokens = Tokens::embedded().expect("token table");
    assert!(tokens.tokens.iter().any(|t| t == "unsubscribe"));
    assert!(!tokens.tokens.iter().any(|t| t == "privacy"));
    assert_eq!(tokens.hash.len(), 12);
}

#[test]
fn version_names_algorithm_tokens_and_lexicon() {
    let version = extractor().version();
    let tokens = Tokens::embedded().expect("token table");
    assert!(version.starts_with(&format!("{ALGORITHM}+tokens.{}", tokens.hash)));
    assert!(version.ends_with(&format!("+lexicon.{}", lexicon().version())));
}

#[test]
fn token_table_rules() {
    let good = "format = \"bento-unsubscribe-tokens/1\"\n[url]\ntokens = [\"unsub\"]\n";
    assert!(Tokens::parse(good).is_ok());
    let cases = [
        (
            "format = \"other/1\"\n[url]\ntokens = [\"unsub\"]\n",
            "tokens_format",
        ),
        (
            "format = \"bento-unsubscribe-tokens/1\"\n[url]\ntokens = []\n",
            "tokens_count",
        ),
        (
            "format = \"bento-unsubscribe-tokens/1\"\n[url]\ntokens = [\"Unsub\"]\n",
            "token_shape",
        ),
        (
            "format = \"bento-unsubscribe-tokens/1\"\n[url]\ntokens = [\"u\"]\n",
            "token_shape",
        ),
        (
            "format = \"bento-unsubscribe-tokens/1\"\n[url]\ntokens = [\"désabo\"]\n",
            "token_shape",
        ),
        (
            "format = \"bento-unsubscribe-tokens/1\"\n[url]\ntokens = [\"unsub\", \"unsub\"]\n",
            "token_duplicate",
        ),
        (
            "format = \"bento-unsubscribe-tokens/1\"\n[url]\ntokens = [\"unsub\"]\nextra = 1\n",
            "tokens_syntax",
        ),
        ("not toml", "tokens_syntax"),
    ];
    for (text, rule) in cases {
        assert_eq!(
            Tokens::parse(text).err(),
            Some(ExtractError::Data(rule)),
            "{rule}"
        );
    }
    let many: Vec<String> = (0..=MAX_TOKENS).map(|i| format!("\"t{i:02}\"")).collect();
    let text = format!(
        "format = \"bento-unsubscribe-tokens/1\"\n[url]\ntokens = [{}]\n",
        many.join(",")
    );
    assert_eq!(
        Tokens::parse(&text).err(),
        Some(ExtractError::Data("tokens_count"))
    );
}

#[test]
fn tokens_match_without_ascii_case_and_prefer_the_longest() {
    let tokens = Tokens::embedded().expect("token table");
    assert_eq!(
        tokens.find("https://news.example.com/UnSubscribe?u=1"),
        Some("unsubscribe")
    );
    assert_eq!(
        tokens.find("https://news.example.com/unsub/1"),
        Some("unsub")
    );
    assert_eq!(
        tokens.find("https://news.example.com/x?a=OPT-OUT"),
        Some("opt-out")
    );
    assert_eq!(
        tokens.find("https://news.example.com/D%C3%A9sinscription"),
        Some("d%c3%a9sinscription")
    );
    assert_eq!(tokens.find("https://news.example.com/privacy"), None);
    assert_eq!(
        tokens.find("https://news.example.com/cookie-preferences"),
        None
    );
    assert_eq!(
        tokens.find("https://shop.example.com/sale?utm_source=newsletter"),
        None
    );
}

#[test]
fn mailto_allows_one_address_and_a_subject_only() {
    assert!(mailto_ok("mailto:leave@news.example.com"));
    assert!(mailto_ok(
        "mailto:leave@news.example.com?subject=unsubscribe"
    ));
    assert!(mailto_ok(
        "mailto:leave@news.example.com?Subject=stop&subject=again"
    ));
    assert!(!mailto_ok(
        "mailto:leave@news.example.com?subject=stop&body=please"
    ));
    assert!(!mailto_ok("mailto:leave@news.example.com?body=please"));
    assert!(!mailto_ok("mailto:leave@news.example.com?b%6Fdy=please"));
    assert!(!mailto_ok(
        "mailto:leave@news.example.com?cc=other@example.org"
    ));
    assert!(!mailto_ok("mailto:leave@news.example.com?"));
    assert!(!mailto_ok(
        "mailto:leave@news.example.com,other@example.org"
    ));
    assert!(!mailto_ok("mailto:leave%40news.example.com"));
    assert!(!mailto_ok("mailto:@news.example.com"));
    assert!(!mailto_ok("mailto:leave@"));
    assert!(!mailto_ok("mailto:a@b@news.example.com"));
    assert!(!mailto_ok("https://news.example.com/unsubscribe"));
}

#[test]
fn header_targets_put_https_first_and_keep_order() {
    let input = with_header(
        vec![
            mailto("leave@news.example.com"),
            https(HTTPS),
            https("https://news.example.com/u/2"),
            https(HTTPS),
        ],
        false,
        false,
    );
    let entity = run(&input).expect("entity");
    let (targets, one_click, footer_link) = unsubscribe(&entity);
    assert_eq!(
        targets,
        [
            https(HTTPS),
            https("https://news.example.com/u/2"),
            mailto("leave@news.example.com")
        ]
    );
    assert!(!one_click);
    assert_eq!(footer_link, None);
    assert_eq!(
        rules(&input)[..4],
        [
            "target:mailto",
            "target:https",
            "target:https",
            "target:duplicate"
        ]
    );
}

#[test]
fn defensive_target_checks_refuse_what_verify_would_refuse() {
    assert!(target_ok(&https(HTTPS)));
    assert!(!target_ok(&https("http://news.example.com/u")));
    assert!(!target_ok(&https("https://")));
    assert!(!target_ok(&https("file:///home/unsubscribe.html")));
    assert!(!target_ok(&https("https://news.example.com/u x")));
    assert!(target_ok(&mailto("leave@news.example.com")));
    assert!(!target_ok(&mailto("leave@news.example.com?body=x")));
    assert!(!target_ok(&mailto("leave")));

    let list = ListInfo {
        unsubscribe: vec![https("http://news.example.com/u"), mailto("leave")],
        ..ListInfo::default()
    };
    assert!(header_targets(&list, &mut Log(None)).is_empty());
}

#[test]
fn one_click_needs_every_condition() {
    let targets = [https(HTTPS), mailto("leave@news.example.com")];
    let trusts = [
        (
            Trust::Aligned {
                domain: "news.example.com".into(),
            },
            true,
        ),
        (
            Trust::Relayed {
                provider: "relay.example.net".into(),
            },
            false,
        ),
        (Trust::Unverified, false),
        (Trust::Unknown, false),
    ];
    for (trust, aligned) in trusts {
        for declared in [false, true] {
            for covered in [false, true] {
                for with_https in [false, true] {
                    let kept: Vec<UnsubscribeTarget> = targets
                        .iter()
                        .filter(|t| with_https || matches!(t, UnsubscribeTarget::Mailto { .. }))
                        .cloned()
                        .collect();
                    let mut input = with_header(kept, declared, covered);
                    input.auth.trust = trust.clone();
                    let entity = run(&input).expect("entity");
                    let (_, one_click, _) = unsubscribe(&entity);
                    assert_eq!(one_click, aligned && declared && covered && with_https);
                    assert_eq!(
                        entity.confidence,
                        if aligned {
                            Confidence::Certain
                        } else {
                            Confidence::Likely
                        }
                    );
                    assert_eq!(entity.score, if aligned { 1000 } else { 800 });
                    assert_eq!(entity.provenance, Provenance::Header);
                    assert_eq!(entity.location, Location::ListHeader);
                    assert_eq!(entity.evidence.contains(&"unaligned".to_string()), !aligned);
                    assert_eq!(
                        entity.evidence.contains(&"one_click".to_string()),
                        one_click
                    );
                    assert_eq!(
                        entity.evidence.contains(&"one_click_uncovered".to_string()),
                        declared && !covered
                    );
                    assert_eq!(
                        entity.evidence.contains(&"one_click_no_https".to_string()),
                        declared && !with_https
                    );
                }
            }
        }
    }
}

#[test]
fn explain_says_why_one_click_is_withheld() {
    let mut input = with_header(vec![mailto("leave@news.example.com")], true, false);
    input.auth.trust = Trust::Unverified;
    let steps = rules(&input);
    for rule in [
        "sender:unaligned",
        "one_click:uncovered",
        "one_click:unaligned",
        "one_click:no_https",
        "outcome:header",
    ] {
        assert!(steps.iter().any(|s| s == rule), "{rule}");
    }
    let offered = rules(&with_header(vec![https(HTTPS)], true, true));
    assert!(offered.iter().any(|s| s == "one_click:offered"));
    let undeclared = rules(&with_header(vec![https(HTTPS)], false, true));
    assert!(undeclared.iter().any(|s| s == "one_click:not_declared"));
}

#[test]
fn footer_fallback_takes_the_labelled_link() {
    let mut input = newsletter();
    input.links = vec![
        footer("Shop now", "https://shop.example.com/sale"),
        footer("Unsubscribe", "https://news.example.com/u/7f3a"),
        footer("Privacy policy", "https://news.example.com/privacy"),
    ];
    let entity = run(&input).expect("entity");
    assert_eq!(unsubscribe(&entity), (&[][..], false, Some(1)));
    assert_eq!(entity.confidence, Confidence::Likely);
    assert_eq!(entity.provenance, Provenance::Link);
    assert_eq!(entity.location, Location::Link { link: 1 });
    assert_eq!(entity.score, 600);
    assert_eq!(entity.evidence, ["footer_link", "footer_label"]);
}

#[test]
fn footer_rank_prefers_label_and_token_then_label_then_token() {
    let mut input = newsletter();
    input.links = vec![
        footer("Unsubscribe", "https://news.example.com/unsubscribe?u=1"),
        footer("Manage preferences", "https://news.example.com/prefs?u=1"),
        footer("Click here", "https://news.example.com/optout?u=1"),
    ];
    let entity = run(&input).expect("entity");
    assert_eq!(unsubscribe(&entity).2, Some(0));
    assert_eq!(entity.score, 650);
    assert_eq!(
        entity.evidence,
        ["footer_link", "footer_label", "footer_url_token"]
    );

    input.links.remove(0);
    assert_eq!(run(&input).map(|e| unsubscribe(&e).2), Some(Some(0)));

    input.links.remove(0);
    let entity = run(&input).expect("entity");
    assert_eq!(unsubscribe(&entity).2, Some(0));
    assert_eq!(entity.score, 450);
    assert_eq!(entity.evidence, ["footer_link", "footer_url_token"]);
}

#[test]
fn footer_takes_the_last_of_equal_rank() {
    let mut input = newsletter();
    input.links = vec![
        footer("Manage preferences", "https://news.example.com/p?u=1"),
        footer("Unsubscribe", "https://news.example.com/u?u=1"),
    ];
    assert_eq!(run(&input).map(|e| unsubscribe(&e).2), Some(Some(1)));
}

#[test]
fn footer_label_can_come_from_aria_label() {
    let mut input = newsletter();
    let mut link = footer("✕", "https://news.example.com/u/7f3a");
    link.aria_label = Some("Unsubscribe from this list".into());
    input.links = vec![link];
    assert_eq!(run(&input).map(|e| unsubscribe(&e).2), Some(Some(0)));
}

#[test]
fn footer_refusals() {
    let refused = [
        (
            "http",
            footer("Unsubscribe", "http://news.example.com/u/7f3a"),
            "footer:not_https",
        ),
        (
            "mailto_body",
            footer("Unsubscribe", "mailto:leave@news.example.com?body=stop"),
            "footer:mailto_fields",
        ),
        (
            "mailto_cc",
            footer(
                "Unsubscribe",
                "mailto:leave@news.example.com?cc=a@example.org",
            ),
            "footer:mailto_fields",
        ),
        (
            "below_forward",
            Link {
                below_forward: true,
                ..footer("Unsubscribe", "https://news.example.com/u")
            },
            "footer:below_forward",
        ),
        (
            "no_href",
            Link {
                href: None,
                host: None,
                ..footer("Unsubscribe", "https://news.example.com/u")
            },
            "footer:no_href",
        ),
        (
            "warning",
            Link {
                warnings: LinkWarnings {
                    userinfo: true,
                    ..LinkWarnings::default()
                },
                ..footer("Unsubscribe", "https://news.example.com/u")
            },
            "footer:link_warning",
        ),
        (
            "other_action",
            footer("Track your parcel", "https://news.example.com/unsub/track"),
            "footer:other_action_label",
        ),
        (
            "no_host",
            Link {
                host: None,
                ..footer("Unsubscribe", "https://news.example.com/u")
            },
            "footer:no_host",
        ),
    ];
    for (name, link, rule) in refused {
        let mut input = newsletter();
        input.links = vec![link];
        assert_eq!(run(&input), None, "{name}");
        assert!(rules(&input).iter().any(|r| r == rule), "{name}");
    }
}

#[test]
fn mailto_footer_link_with_subject_is_kept() {
    let mut input = newsletter();
    input.links = vec![footer(
        "Unsubscribe",
        "mailto:leave@news.example.com?subject=unsubscribe",
    )];
    assert_eq!(run(&input).map(|e| unsubscribe(&e).2), Some(Some(0)));
}

#[test]
fn links_outside_the_footer_are_never_taken() {
    let mut input = newsletter();
    input.links = vec![Link {
        in_footer: false,
        ..footer("Unsubscribe", "https://news.example.com/unsubscribe")
    }];
    assert_eq!(run(&input), None);
    assert_eq!(rules(&input), ["outcome:none"]);
}

#[test]
fn header_entity_carries_the_footer_link_too() {
    let mut input = with_header(vec![https(HTTPS)], true, true);
    input.links = vec![
        footer("Shop now", "https://shop.example.com/sale"),
        footer("Unsubscribe", HTTPS),
    ];
    let entity = run(&input).expect("entity");
    assert_eq!(unsubscribe(&entity), (&[https(HTTPS)][..], true, Some(1)));
    assert_eq!(
        entity.evidence,
        [
            "list_unsubscribe",
            "one_click",
            "footer_link",
            "footer_label",
            "footer_url_token"
        ]
    );
    assert_eq!(entity.location, Location::ListHeader);
}

#[test]
fn explain_never_carries_content() {
    let mut input = with_header(
        vec![https(&format!("https://news.example.com/{CANARY}"))],
        true,
        true,
    );
    input.links = vec![
        footer(
            &format!("Unsubscribe {CANARY}"),
            &format!("https://{}.example.com/unsubscribe", CANARY.to_lowercase()),
        ),
        footer(
            &format!("{CANARY} here"),
            &format!("https://news.example.com/optout/{CANARY}"),
        ),
        footer(
            "Unsubscribe",
            &format!("mailto:{CANARY}@news.example.com?body={CANARY}"),
        ),
    ];
    input.links[0].aria_label = Some(CANARY.into());
    let p = Prepared::new(&input, lexicon());
    let printed = format!("{:?}", extractor().explain(&p));
    assert!(!printed.contains(CANARY));
    assert!(!printed.to_lowercase().contains(&CANARY.to_lowercase()));
    assert!(!printed.contains("news.example.com"));
    assert!(printed.contains("footer:label"));
}

#[test]
fn every_link_cap_at_once_stays_bounded() {
    let mut input = newsletter();
    let label = "Unsubscribe ".repeat(MAX_LABEL_CHARS / 12);
    let href = format!(
        "https://news.example.com/unsubscribe?t={}",
        "a".repeat(MAX_URL_BYTES - 64)
    );
    input.links = (0..MAX_LINKS).map(|_| footer(&label, &href)).collect();
    input.list.unsubscribe = vec![
        https(HTTPS),
        https("https://news.example.com/u/2"),
        mailto("a@news.example.com"),
        mailto("b@news.example.com"),
    ];
    let entity = run(&input).expect("entity");
    assert_eq!(unsubscribe(&entity).2, u32::try_from(MAX_LINKS - 1).ok());
    assert_eq!(unsubscribe(&entity).0.len(), 4);
}

#[test]
fn personal_mail_gives_nothing() {
    for input in bento_extract::testing::personal_mail() {
        assert_eq!(run(&input), None);
    }
    assert_eq!(run(&message("Lunch?", "Are you free on Friday?")), None);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn mailto_check_never_panics(href in "\\PC{0,80}") {
        let ok = mailto_ok(&href);
        if ok {
            prop_assert!(href.starts_with("mailto:"));
            prop_assert!(!href.to_ascii_lowercase().contains("body="));
        }
    }

    #[test]
    fn token_find_never_panics(href in "\\PC{0,120}") {
        if let Some(token) = Tokens::embedded().expect("token table").find(&href) {
            prop_assert!(href.to_ascii_lowercase().contains(token));
        }
    }

    #[test]
    fn token_parse_never_panics(text in "\\PC{0,200}") {
        let _ = Tokens::parse(&text);
    }
}
