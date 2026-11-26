use bento_extract::{Explanation, Extractor, verify_entities};
use bento_input::{LinkWarnings, MessageInput, verify};

use super::*;
use crate::data::embedded;
use crate::unwrap::split_url;

const PLAIN: &str = "https://example.com/account";

fn link(href: &str, text: &str) -> Link {
    Link {
        href: Some(href.into()),
        host: split_url(href).map(|p| p.host),
        text: text.into(),
        ..Link::default()
    }
}

fn button(href: &str, text: &str) -> Link {
    Link {
        button_like: true,
        ..link(href, text)
    }
}

fn aria(mut l: Link, label: &str) -> Link {
    l.aria_label = Some(label.into());
    l
}

fn message(subject: &str, blocks: &[&str], links: Vec<Link>) -> MessageInput {
    MessageInput {
        subject: subject.into(),
        blocks: blocks
            .iter()
            .map(|t| TextBlock {
                text: (*t).into(),
                ..TextBlock::default()
            })
            .collect(),
        links,
        ..MessageInput::default()
    }
}

fn input(links: Vec<Link>) -> MessageInput {
    message("Hello", &["Hello"], links)
}

fn run_on(input: &MessageInput) -> Vec<Entity> {
    assert_eq!(verify(input), Ok(()));
    let lexicon = Lexicon::embedded().unwrap();
    let prepared = Prepared::new(input, lexicon);
    let entities = run(embedded().unwrap(), &prepared, &mut Log::off());
    assert_eq!(verify_entities(input, &entities), Ok(()));
    entities
}

fn steps_on(input: &MessageInput) -> Vec<Explanation> {
    let lexicon = Lexicon::embedded().unwrap();
    let prepared = Prepared::new(input, lexicon);
    let mut log = Log::on();
    run(embedded().unwrap(), &prepared, &mut log);
    log.into_steps()
}

fn rules(input: &MessageInput) -> Vec<String> {
    steps_on(input).into_iter().map(|s| s.rule).collect()
}

fn score_of(links: Vec<Link>) -> Option<i32> {
    steps_on(&input(links))
        .iter()
        .find(|s| s.rule == "score")
        .and_then(|s| s.score)
}

fn found(input: &MessageInput) -> Vec<(LinkAction, u32, u16)> {
    run_on(input)
        .into_iter()
        .map(|e| match e.value {
            EntityValue::Link { action, link, .. } => (action, link, e.score),
            other => panic!("not a link: {:?}", other.kind()),
        })
        .collect()
}

fn found_links(links: Vec<Link>) -> Vec<(LinkAction, u32, u16)> {
    found(&input(links))
}

#[test]
fn each_weight_adds_up() {
    assert_eq!(score_of(vec![link(PLAIN, "Track")]), Some(400 + 50));
    assert_eq!(score_of(vec![button(PLAIN, "Track")]), Some(400 + 150 + 50));
    assert_eq!(
        score_of(vec![link("https://example.com/track/1", "Track")]),
        Some(400 + 150 + 50)
    );
    assert_eq!(
        score_of(vec![aria(link(PLAIN, ""), "Track your parcel")]),
        Some(300 + 50)
    );
    assert_eq!(
        score_of(vec![link("https://example.com/track/1", "")]),
        Some(150 + 50)
    );
}

#[test]
fn first_bonus_goes_to_the_first_link_with_an_action() {
    let all = steps_on(&input(vec![
        link(PLAIN, "Read more"),
        button(PLAIN, "Track"),
        button("https://example.com/b", "Track"),
    ]));
    let first: Vec<Option<Location>> = all
        .iter()
        .filter(|s| s.rule == "first")
        .map(|s| s.at)
        .collect();
    assert_eq!(first, [Some(Location::Link { link: 1 })]);
}

#[test]
fn likely_needs_six_hundred() {
    let items = run_on(&input(vec![button(PLAIN, "Track your parcel")]));
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].score, 600);
    assert_eq!(items[0].confidence, Confidence::Likely);
    assert_eq!(items[0].provenance, Provenance::Link);
    assert_eq!(items[0].location, Location::Link { link: 0 });
    assert_eq!(items[0].extractor, "links");
    assert_eq!(items[0].grade, None);
    assert_eq!(items[0].evidence, ["label", "button_like", "first"]);
    assert!(found_links(vec![link(PLAIN, "Track your parcel")]).is_empty());
}

#[test]
fn scores_clamp_to_one_thousand() {
    let full = aria(
        button("https://example.com/reset", "Reset password"),
        "Reset password",
    );
    assert_eq!(
        found_links(vec![full]),
        [(LinkAction::PasswordReset, 0, 1000)]
    );
}

#[test]
fn footer_costs_four_hundred_and_is_never_returned() {
    let footer = Link {
        in_footer: true,
        ..button("https://example.com/verify", "Verify")
    };
    assert_eq!(score_of(vec![footer.clone()]), Some(750 - 400));
    assert!(rules(&input(vec![footer.clone()])).contains(&"footer".to_string()));
    assert!(found_links(vec![footer]).is_empty());
    let strong = Link {
        in_footer: true,
        ..aria(
            button("https://example.com/reset", "Reset password"),
            "Reset password",
        )
    };
    assert_eq!(score_of(vec![strong.clone()]), Some(1050 - 400));
    assert!(found_links(vec![strong.clone()]).is_empty());
    assert!(rules(&input(vec![strong])).contains(&"footer_never".to_string()));
    let mut in_footer_block = input(vec![button(
        "https://example.com/verify",
        "Verify your email",
    )]);
    in_footer_block.blocks[0].in_footer = true;
    in_footer_block.links[0].block = Some(0);
    assert!(found(&in_footer_block).is_empty());
}

#[test]
fn social_hosts_cost_three_hundred() {
    let social = button("https://www.facebook.com/example/verify", "Verify");
    assert_eq!(score_of(vec![social.clone()]), Some(750 - 300));
    assert!(found_links(vec![social]).is_empty());
    let wrapped = button(
        "https://www.google.com/url?q=https%3A%2F%2Ft.me%2Fexample%2Fverify",
        "Verify",
    );
    assert!(rules(&input(vec![wrapped.clone()])).contains(&"social".to_string()));
    assert!(found_links(vec![wrapped]).is_empty());
    assert_eq!(
        found_links(vec![button("https://notfacebook.example/verify", "Verify")]).len(),
        1
    );
}

#[test]
fn mailto_is_never_an_action() {
    let mail = Link {
        href: Some("mailto:confirm@example.com?subject=confirm".into()),
        host: None,
        button_like: true,
        text: "Confirm".into(),
        aria_label: Some("Confirm".into()),
        ..Link::default()
    };
    assert!(found_links(vec![mail.clone()]).is_empty());
    let all = steps_on(&input(vec![mail]));
    assert_eq!(all[0].rule, "mailto");
    assert_eq!(all[0].score, Some(0));
}

#[test]
fn unsubscribe_preference_and_privacy_urls_are_skipped() {
    for href in [
        "https://example.com/unsubscribe?token=1",
        "https://example.com/email/preferences",
        "https://example.com/privacy",
        "https://eur01.safelinks.protection.outlook.com/?url=https%3A%2F%2Fexample.com%2Funsubscribe&data=1",
    ] {
        let a = aria(button(href, "Confirm"), "Confirm");
        assert!(found_links(vec![a.clone()]).is_empty(), "{href}");
        assert_eq!(rules(&input(vec![a]))[0], "unsubscribe", "{href}");
    }
}

#[test]
fn unsubscribe_labels_are_skipped() {
    for (text, label) in [
        ("Unsubscribe", None),
        ("Sign in", Some("Manage your preferences")),
        ("Отписаться", None),
    ] {
        let mut l = button("https://example.com/login/u/7", text);
        l.aria_label = label.map(str::to_string);
        assert!(found_links(vec![l.clone()]).is_empty(), "{text}");
        assert_eq!(rules(&input(vec![l]))[0], "unsubscribe_label", "{text}");
    }
}

#[test]
fn wallet_links_are_wallet_save_whatever_the_text() {
    let wallet =
        "https://pay.google.com/gp/v/save/eyJhbGciOiJSUzI1NiJ9.eyJpc3MiOiJleGFtcGxlIn0.c2ln";
    assert_eq!(
        found_links(vec![link(wallet, "Sign in")]),
        [(LinkAction::WalletSave, 0, 600)]
    );
    let image_only = Link {
        text_is_alt: true,
        ..link(wallet, "")
    };
    assert_eq!(
        found_links(vec![image_only.clone()]),
        [(LinkAction::WalletSave, 0, 600)]
    );
    assert!(rules(&input(vec![image_only])).contains(&"wallet".to_string()));
    let footer = Link {
        in_footer: true,
        ..link(wallet, "")
    };
    assert!(found_links(vec![footer]).is_empty());
    assert_eq!(
        found_links(vec![button(PLAIN, "Add to Google Wallet")]),
        [(LinkAction::WalletSave, 0, 600)]
    );
    let wrapped = format!(
        "https://www.google.com/url?q={}",
        wallet.replace(':', "%3A").replace('/', "%2F")
    );
    assert!(found_links(vec![link(&wrapped, "Open")]).is_empty());
}

#[test]
fn forwarded_and_quoted_links_are_skipped() {
    let below = Link {
        below_forward: true,
        ..aria(
            button("https://example.com/reset", "Reset password"),
            "Reset password",
        )
    };
    assert!(found_links(vec![below.clone()]).is_empty());
    assert_eq!(
        rules(&input(vec![below.clone()])),
        ["forwarded", "candidates"]
    );
    let above = button("https://example.org/verify", "Verify");
    assert_eq!(
        found_links(vec![below, above]),
        [(LinkAction::VerifyEmail, 1, 750)]
    );

    let mut block_below = input(vec![button("https://example.com/reset", "Reset password")]);
    block_below.blocks[0].below_forward = true;
    block_below.links[0].block = Some(0);
    assert!(found(&block_below).is_empty());

    let mut quoted = input(vec![button("https://example.com/reset", "Reset password")]);
    quoted.blocks[0].role = BlockRole::Quote;
    quoted.links[0].block = Some(0);
    assert!(found(&quoted).is_empty());
    assert_eq!(rules(&quoted)[0], "quoted");
}

#[test]
fn removed_hrefs_and_missing_hosts_are_skipped() {
    let removed = Link {
        href: None,
        host: None,
        ..button("https://example.com/reset", "Reset password")
    };
    assert!(found_links(vec![removed.clone()]).is_empty());
    assert_eq!(rules(&input(vec![removed.clone()]))[0], "removed");
    let later = button("https://example.com/track/1", "Track");
    assert_eq!(
        found_links(vec![removed, later]),
        [(LinkAction::Track, 1, 750)]
    );
    let hostless = Link {
        host: None,
        ..button("https://example.com/reset", "Reset password")
    };
    assert!(found_links(vec![hostless.clone()]).is_empty());
    assert_eq!(rules(&input(vec![hostless]))[0], "no_host");
}

#[test]
fn image_only_links_are_never_security_actions() {
    let verify = Link {
        text_is_alt: true,
        ..button("https://example.com/verify", "Verify your email")
    };
    assert!(found_links(vec![verify.clone()]).is_empty());
    assert_eq!(rules(&input(vec![verify]))[0], "image_only");
    let aria_reset = Link {
        text_is_alt: true,
        ..aria(button("https://example.com/a", ""), "Reset password")
    };
    assert!(found_links(vec![aria_reset]).is_empty());
    let track = Link {
        text_is_alt: true,
        ..button("https://example.com/track/9", "Track your parcel")
    };
    assert_eq!(found_links(vec![track]), [(LinkAction::Track, 0, 750)]);
}

#[test]
fn one_security_link_and_two_actions_with_distinct_hrefs() {
    let items = found_links(vec![
        button("https://example.com/verify", "Verify"),
        button("https://example.com/verify", "Verify"),
        button("https://example.com/login", "Sign in"),
        button("https://example.com/track/1", "Track"),
        button("https://example.com/track/1", "Track"),
        button("https://example.com/orders/1", "View order"),
        button("https://example.com/checkin", "Check in"),
    ]);
    assert_eq!(
        items,
        [
            (LinkAction::VerifyEmail, 0, 750),
            (LinkAction::Track, 3, 700),
            (LinkAction::ViewOrder, 5, 700)
        ]
    );
}

#[test]
fn an_action_never_repeats_the_security_href() {
    let items = found_links(vec![
        button("https://example.com/orders/1", "Sign in"),
        button("https://example.com/orders/1", "View order"),
        button("https://example.com/orders/2", "View order"),
    ]);
    assert_eq!(
        items,
        [
            (LinkAction::SignIn, 0, 750),
            (LinkAction::ViewOrder, 2, 700)
        ]
    );
}

#[test]
fn ties_go_to_the_lower_link_index() {
    let items = found_links(vec![
        link("https://example.com/z/track", "Track"),
        button("https://example.com/a/track", "Track"),
        button("https://example.com/b/track", "Track"),
        button("https://example.com/c/track", "Track"),
    ]);
    assert_eq!(
        items,
        [(LinkAction::Track, 1, 700), (LinkAction::Track, 2, 700)]
    );
}

#[test]
fn label_wins_then_aria_then_path() {
    let both = aria(button("https://example.com/reset", "Confirm"), "Track");
    assert_eq!(found_links(vec![both])[0].0, LinkAction::Confirm);
    let by_aria = aria(
        button("https://example.com/reset", "Go"),
        "Track your parcel",
    );
    assert_eq!(found_links(vec![by_aria])[0].0, LinkAction::Track);
    let by_path = aria(button("https://example.com/reset?token=1", "Go"), "Open");
    assert!(found_links(vec![by_path.clone()]).is_empty());
    assert_eq!(
        steps_on(&input(vec![by_path]))
            .iter()
            .find(|s| s.rule == "path_token")
            .and_then(|s| s.keyword.clone()),
        Some("/reset".to_string())
    );
}

#[test]
fn no_action_no_item() {
    assert!(
        found_links(vec![
            button("https://example.com/shop?token=1", "Shop now"),
            button("https://example.com/sale", "See the sale")
        ])
        .is_empty()
    );
}

#[test]
fn longest_label_wins_over_the_shorter_one_inside_it() {
    assert_eq!(
        found_links(vec![button(PLAIN, "Sign in with this link")])[0].0,
        LinkAction::MagicSignIn
    );
    assert_eq!(
        found_links(vec![button(PLAIN, "Войти по ссылке")])[0].0,
        LinkAction::MagicSignIn
    );
    assert_eq!(
        found_links(vec![button(PLAIN, "Confirm your email")])[0].0,
        LinkAction::VerifyEmail
    );
    assert_eq!(
        found_links(vec![button(PLAIN, "No, secure my account")])[0].0,
        LinkAction::DenySignIn
    );
    assert_eq!(
        found_links(vec![button(PLAIN, "Yes, it was me")])[0].0,
        LinkAction::ApproveSignIn
    );
}

#[test]
fn a_label_per_language() {
    for (text, expected) in [
        ("Verify email", LinkAction::VerifyEmail),
        ("Подтвердить почту", LinkAction::VerifyEmail),
        ("Сбросить пароль", LinkAction::PasswordReset),
        ("Passwort zurücksetzen", LinkAction::PasswordReset),
        ("Réinitialiser le mot de passe", LinkAction::PasswordReset),
        ("Iniciar sesión", LinkAction::SignIn),
        ("Rastrear pedido", LinkAction::Track),
        ("Attiva account", LinkAction::Activate),
        ("查看订单", LinkAction::ViewOrder),
        ("チェックイン", LinkAction::CheckIn),
        ("비밀번호 재설정", LinkAction::PasswordReset),
        ("Siparişi görüntüle", LinkAction::ViewOrder),
        ("Potwierdź", LinkAction::Confirm),
        ("ＬＯＧ ＩＮ", LinkAction::SignIn),
        ("Get your magic link", LinkAction::MagicSignIn),
        ("Manage   your\u{a0}booking", LinkAction::ManageBooking),
        ("Оплатить заказ", LinkAction::Pay),
        ("Это не я", LinkAction::DenySignIn),
    ] {
        let items = found_links(vec![button(PLAIN, text)]);
        assert_eq!(items.len(), 1, "{text}");
        assert_eq!(items[0].0, expected, "{text}");
    }
}

fn tie(subject: &str, first: (&str, &str), second: (&str, &str)) -> Vec<(LinkAction, u32, u16)> {
    let strong = |href: &str, text: &str| aria(button(href, text), text);
    found(&message(
        subject,
        &["Hello"],
        vec![strong(first.0, first.1), strong(second.0, second.1)],
    ))
}

#[test]
fn equal_security_actions_need_the_subject_to_agree() {
    let approve = (
        "https://accounts.example.com/approve-sign-in?t=1",
        "Yes, it was me",
    );
    let deny = (
        "https://accounts.example.com/secure-account?t=2",
        "No, secure my account",
    );
    assert_eq!(
        tie("New sign-in to your account", approve, deny),
        [(LinkAction::ApproveSignIn, 0, 1000)]
    );
    assert_eq!(
        tie("Новый вход в аккаунт", deny, approve),
        [(LinkAction::DenySignIn, 0, 1000)]
    );
    assert!(tie("Account update", approve, deny).is_empty());

    let sign_in = ("https://accounts.example.com/login", "Sign in");
    let reset = ("https://accounts.example.com/reset", "Reset password");
    assert!(tie("Reset your password", sign_in, reset).is_empty());
    assert_eq!(
        tie("Reset your password", reset, sign_in),
        [(LinkAction::PasswordReset, 0, 1000)]
    );
    assert_eq!(
        tie(
            "Verify your email",
            ("https://example.com/verify", "Verify"),
            ("https://example.com/confirm", "Confirm")
        ),
        [(LinkAction::VerifyEmail, 0, 1000)]
    );
    assert!(
        tie(
            "Pay your bill",
            ("https://example.com/pay", "Pay now"),
            sign_in
        )
        .is_empty()
    );

    let rules = rules(&message(
        "Account update",
        &["Hello"],
        vec![
            aria(button(approve.0, approve.1), approve.1),
            aria(button(deny.0, deny.1), deny.1),
        ],
    ));
    assert!(rules.contains(&"tie_dropped".to_string()));
}

#[test]
fn equal_scores_of_one_security_action_keep_the_earliest() {
    let items = tie(
        "Hello",
        ("https://example.com/reset?a=1", "Reset password"),
        ("https://example.com/reset?a=2", "Reset password"),
    );
    assert_eq!(items, [(LinkAction::PasswordReset, 0, 1000)]);
}

#[test]
fn the_tie_rule_is_evidence() {
    let input = message(
        "New sign-in to your account",
        &["Hello"],
        vec![
            aria(
                button(
                    "https://accounts.example.com/approve-sign-in",
                    "Yes, it was me",
                ),
                "Yes, it was me",
            ),
            aria(
                button(
                    "https://accounts.example.com/secure-account",
                    "No, secure my account",
                ),
                "No, secure my account",
            ),
        ],
    );
    assert!(
        run_on(&input)[0]
            .evidence
            .contains(&"tie_subject".to_string())
    );
}

#[test]
fn the_higher_security_score_wins_without_a_tie() {
    let items = found_links(vec![
        button(
            "https://accounts.example.com/approve-sign-in?t=1",
            "Yes, it was me",
        ),
        button(
            "https://accounts.example.com/secure-account?t=2",
            "No, secure my account",
        ),
    ]);
    assert_eq!(items, [(LinkAction::ApproveSignIn, 0, 750)]);
}

fn plain(href: &str, block: u32) -> Link {
    Link {
        block: Some(block),
        from_plain_text: true,
        ..link(href, href)
    }
}

#[test]
fn plain_urls_take_the_label_before_them() {
    let url = "https://accounts.example.com/reset?t=4f1a";
    let same_line = message(
        "Password reset",
        &["Hi Ada,", &format!("Reset your password: {url}")],
        vec![plain(url, 1)],
    );
    assert_eq!(found(&same_line), [(LinkAction::PasswordReset, 0, 700)]);
    let evidence = run_on(&same_line)[0].evidence.clone();
    assert_eq!(
        evidence,
        [
            "context_label",
            "standalone",
            "path_token",
            "first",
            "subject_agrees"
        ]
    );

    let previous = message(
        "Password reset",
        &["To reset your password, open the link below:", url],
        vec![plain(url, 1)],
    );
    assert_eq!(found(&previous), [(LinkAction::PasswordReset, 0, 700)]);

    let inline = message(
        "Password reset",
        &[&format!("Reset your password at {url} today")],
        vec![plain(url, 0)],
    );
    assert!(found(&inline).is_empty());
    assert_eq!(
        steps_on(&inline)
            .iter()
            .find(|s| s.rule == "score")
            .and_then(|s| s.score),
        Some(300 + 150 + 50)
    );

    let unlabelled = message("Hello", &["Here it is:", url], vec![plain(url, 1)]);
    assert!(found(&unlabelled).is_empty());
}

#[test]
fn plain_urls_never_label_themselves() {
    let url = "https://example.com/login";
    let input = message("Hello", &[url], vec![plain(url, 0)]);
    assert!(found(&input).is_empty());
    assert!(!rules(&input).contains(&"label".to_string()));
}

#[test]
fn the_nearest_label_before_a_plain_url_wins() {
    let track = "https://example.com/track/77";
    let order = "https://example.com/orders/77";
    let text = format!("Track your parcel: {track}\nView your order: {order}");
    let input = message(
        "Your order",
        &[&text],
        vec![plain(track, 0), plain(order, 0)],
    );
    assert_eq!(
        found(&input),
        [(LinkAction::Track, 0, 650), (LinkAction::ViewOrder, 1, 600)]
    );
}

#[test]
fn the_previous_block_only_labels_the_first_url_of_a_block() {
    let a = "https://example.com/track/1";
    let b = "https://example.com/track/2";
    let input = message(
        "Hello",
        &["Track your parcel:", &format!("{a} {b}")],
        vec![plain(a, 1), plain(b, 1)],
    );
    let labelled: Vec<Option<Location>> = steps_on(&input)
        .into_iter()
        .filter(|s| s.rule == "context_label")
        .map(|s| s.at)
        .collect();
    assert_eq!(labelled, [Some(Location::Link { link: 0 })]);
}

#[test]
fn an_unsubscribe_context_skips_a_plain_url() {
    let url = "https://example.com/u/abc";
    let input = message(
        "News",
        &[&format!(
            "To stop receiving these emails, unsubscribe: {url}"
        )],
        vec![plain(url, 0)],
    );
    assert!(found(&input).is_empty());
    assert_eq!(rules(&input)[0], "unsubscribe_label");
}

#[test]
fn context_from_a_footer_or_quoted_previous_block_is_ignored() {
    let url = "https://accounts.example.com/reset?t=1";
    let mut input = message("Hello", &["Reset your password", url], vec![plain(url, 1)]);
    input.blocks[0].role = BlockRole::Quote;
    assert!(!rules(&input).contains(&"context_label".to_string()));
}

#[test]
fn tails_do_not_cut_words() {
    assert_eq!(tail("abc verify", 6), "verify");
    assert_eq!(tail("xverify", 6), "");
    assert_eq!(tail("short", 64), "short");
    assert_eq!(tail("один два", 3), "два");
}

#[test]
fn standalone_needs_the_end_of_a_line_and_nothing_or_a_colon_before() {
    let t = "Reset your password: URL\nnext";
    let start = t.find("URL").unwrap();
    assert!(standalone(
        t,
        Place {
            block: 0,
            from: 0,
            start,
            end: start + 3
        }
    ));
    let t = "Open URL now";
    let start = t.find("URL").unwrap();
    assert!(!standalone(
        t,
        Place {
            block: 0,
            from: 0,
            start,
            end: start + 3
        }
    ));
    let t = "Open URL";
    let start = t.find("URL").unwrap();
    assert!(!standalone(
        t,
        Place {
            block: 0,
            from: 0,
            start,
            end: start + 3
        }
    ));
    let t = "URL.";
    assert!(standalone(
        t,
        Place {
            block: 0,
            from: 0,
            start: 0,
            end: 3
        }
    ));
}

#[test]
fn destination_facts() {
    let mut l = button(
        "https://eur01.safelinks.protection.outlook.com/?url=https%3A%2F%2Faccounts.example.com%2Freset&data=1",
        "Reset password",
    );
    l.warnings = LinkWarnings {
        text_href_mismatch: true,
        ..LinkWarnings::default()
    };
    let items = run_on(&input(vec![l]));
    let EntityValue::Link { destination, .. } = &items[0].value else {
        panic!("not a link")
    };
    assert_eq!(
        *destination,
        Destination {
            host: Some("eur01.safelinks.protection.outlook.com".into()),
            unwrapped_host: Some("accounts.example.com".into()),
            opaque_tracker: false,
            text_host: None,
            warnings: LinkWarnings {
                text_href_mismatch: true,
                ..LinkWarnings::default()
            },
        }
    );
    let tracked = run_on(&input(vec![button(
        "https://u1.ct.sendgrid.net/ls/click?upn=x",
        "Confirm",
    )]));
    let EntityValue::Link { destination, .. } = &tracked[0].value else {
        panic!("not a link")
    };
    assert!(destination.opaque_tracker);
    let wrapped_tracker = run_on(&input(vec![button(
        "https://www.google.com/url?q=https%3A%2F%2Fe.customeriomail.com%2Fe%2Fc%2Fabc",
        "Confirm",
    )]));
    let EntityValue::Link { destination, .. } = &wrapped_tracker[0].value else {
        panic!("not a link")
    };
    assert!(destination.opaque_tracker);
    assert_eq!(
        destination.unwrapped_host.as_deref(),
        Some("e.customeriomail.com")
    );
    let texted = run_on(&input(vec![aria(
        button("https://example.net/login", "accounts.example.com"),
        "Sign in",
    )]));
    let EntityValue::Link { destination, .. } = &texted[0].value else {
        panic!("not a link")
    };
    assert_eq!(
        destination.text_host.as_deref(),
        Some("accounts.example.com")
    );
}

#[test]
fn explain_never_names_hosts_urls_or_labels_of_returned_links() {
    let input = input(vec![
        button(
            "https://eur01.safelinks.protection.outlook.com/?url=https%3A%2F%2Faccounts.example.com%2Freset",
            "reset password",
        ),
        button("https://www.facebook.com/examplestore", "Follow"),
    ]);
    let printed = format!("{:?}", steps_on(&input));
    assert!(
        printed.contains("\"reset password\""),
        "the table phrase is shown while explaining internally"
    );
    let lexicon = Lexicon::embedded().unwrap();
    let prepared = Prepared::new(&input, lexicon);
    let explained = format!("{:?}", crate::LinksExtractor::new().explain(&prepared));
    for secret in [
        "example.com",
        "outlook.com",
        "facebook",
        "http",
        "reset password",
    ] {
        assert!(!explained.contains(secret), "{secret}");
    }
}

#[test]
fn hundreds_of_links_stay_bounded() {
    let links: Vec<Link> = (0..500)
        .map(|i| {
            if i % 2 == 0 {
                button(
                    &format!("https://example.com/verify?t={i}"),
                    "Verify your email",
                )
            } else {
                button(
                    &format!("https://example.com/track/{i}"),
                    "Track your parcel",
                )
            }
        })
        .collect();
    assert_eq!(
        found_links(links),
        [
            (LinkAction::VerifyEmail, 0, 750),
            (LinkAction::Track, 1, 700),
            (LinkAction::Track, 3, 700)
        ]
    );
}

#[test]
fn compatible_actions() {
    use LinkAction::*;
    assert!(compatible(SignIn, MagicSignIn));
    assert!(compatible(VerifyEmail, Activate));
    assert!(compatible(ApproveSignIn, Confirm));
    assert!(compatible(DenySignIn, PasswordReset));
    assert!(!compatible(PasswordReset, SignIn));
    assert!(!compatible(Track, PasswordReset));
    assert!(!compatible(ApproveSignIn, DenySignIn));
}

#[test]
fn social_links_are_scored_but_never_returned() {
    let social = aria(
        button(
            "https://www.facebook.com/example/reset",
            "Reset your password",
        ),
        "Reset your password",
    );
    let social = input(vec![social]);
    assert!(found(&social).is_empty());
    assert!(rules(&social).contains(&"social_never".to_string()));
}

#[test]
fn host_mismatches_are_skipped() {
    let mut l = button("https://accounts.example.com/reset", "Reset your password");
    l.host = Some("example.org".into());
    let mismatch = input(vec![l]);
    assert_eq!(
        verify(&mismatch),
        Err(bento_input::VerifyError::Format("links.host"))
    );
    let prepared = Prepared::new(&mismatch, Lexicon::embedded().unwrap());
    assert!(run(embedded().unwrap(), &prepared, &mut Log::off()).is_empty());
    assert_eq!(rules(&mismatch)[0], "host_mismatch");
}

#[test]
fn hidden_security_labels_are_refused() {
    let conflict = aria(
        button("https://example.com/track/1", "Track your parcel"),
        "Reset your password",
    );
    let conflicting = input(vec![conflict]);
    assert!(found(&conflicting).is_empty());
    assert!(rules(&conflicting).contains(&"label_conflict".to_string()));
    let blank = aria(
        button("https://example.com/reset", ""),
        "Reset your password",
    );
    let blank = input(vec![blank]);
    assert!(found(&blank).is_empty());
    assert!(rules(&blank).contains(&"image_only".to_string()));
}

#[test]
fn text_forward_markers_skip_links_when_no_block_is_marked() {
    let mut l = button("https://example.com/verify", "Verify your email");
    l.block = Some(2);
    let mut input = message(
        "Fwd",
        &["Hi", "-----Original Message-----", "Verify your email"],
        vec![l],
    );
    assert!(found(&input).is_empty());
    assert!(rules(&input).contains(&"forwarded".to_string()));
    input.blocks[1].text = "This is the original message.".into();
    assert_eq!(found(&input).len(), 1);
    for (i, marker) in [
        "> -----Original Message-----",
        "Hi\n>> Begin forwarded message:",
        "-------- Message dʼorigine --------",
    ]
    .into_iter()
    .enumerate()
    {
        input.blocks[1].text = marker.into();
        assert!(found(&input).is_empty(), "marker {i}");
    }
}

#[test]
fn plain_urls_read_only_their_own_line_when_it_has_words() {
    let url = "https://example.com/reset";
    let input = message(
        "Hello",
        &[&format!("Reset your password\nRead our blog: {url}")],
        vec![plain(url, 0)],
    );
    assert!(!rules(&input).contains(&"context_label".to_string()));
    let input = message(
        "Hello",
        &[&format!("Reset your password:\n{url}")],
        vec![plain(url, 0)],
    );
    assert!(rules(&input).contains(&"context_label".to_string()));
}

fn reset_button() -> Link {
    button("https://accounts.example.com/reset?t=1", "Reset password")
}

fn has(entity: &Entity, rule: &str) -> bool {
    entity.evidence.iter().any(|e| e == rule)
}

#[test]
fn an_agreeing_own_subject_lifts_the_security_link() {
    for subject in ["Reset your password", "Запрос на сброс пароля"] {
        let items = run_on(&message(subject, &["Hello"], vec![reset_button()]));
        assert_eq!(items.len(), 1, "{subject}");
        assert_eq!(items[0].score, 400 + 150 + 150 + 50 + 50, "{subject}");
        assert_eq!(
            items[0].evidence,
            [
                "label",
                "button_like",
                "path_token",
                "first",
                "subject_agrees"
            ],
            "{subject}"
        );
    }
    let silent = run_on(&message("Account update", &["Hello"], vec![reset_button()]));
    assert_eq!(silent[0].score, 750);
    assert!(!has(&silent[0], "subject_agrees"));
    let steps = steps_on(&message(
        "Reset your password",
        &["Hello"],
        vec![reset_button()],
    ));
    assert!(steps.iter().any(|s| s.rule == "subject_agrees"
        && s.score == Some(50)
        && s.at == Some(Location::Link { link: 0 })));
    assert!(
        steps
            .iter()
            .any(|s| s.rule == "chosen" && s.score == Some(800))
    );
}

#[test]
fn subject_agreement_uses_the_tie_rule_map() {
    let magic = button("https://example.com/magic/1", "Sign in with this link");
    let deny = button("https://example.com/not-me/1", "This wasn't me");
    let approve = button("https://example.com/approve-sign-in/1", "Yes, it was me");
    let verify_link = button("https://example.com/verify/1", "Verify email");
    let activate = button("https://example.com/activate/1", "Activate account");
    let pay = button("https://example.com/pay/1", "Pay now");
    for (subject, l, agrees) in [
        ("Your sign-in link", magic.clone(), true),
        ("New sign-in to your account", magic.clone(), true),
        ("New sign-in to your account", deny.clone(), true),
        ("Новый вход в аккаунт", approve.clone(), true),
        ("Verify your email", verify_link.clone(), true),
        ("Activate your account", activate.clone(), true),
        ("Подтвердите почту", verify_link.clone(), true),
        ("Your password was changed", deny, false),
        ("Reset your password", verify_link, false),
        ("Verify your email", reset_button(), false),
        ("Reset your password", magic, false),
        ("Pay your bill", pay, false),
    ] {
        let items = run_on(&message(subject, &["Hello"], vec![l]));
        assert_eq!(items.len(), 1, "{subject}");
        assert_eq!(has(&items[0], "subject_agrees"), agrees, "{subject}");
    }
}

#[test]
fn a_forwarded_subject_never_agrees() {
    let mut flagged = message(
        "Reset your password",
        &["Hello", "Reset your password"],
        vec![reset_button()],
    );
    flagged.blocks[1].below_forward = true;
    let mut link_flagged = message("Reset your password", &["Hello"], vec![reset_button()]);
    link_flagged.links.push(Link {
        below_forward: true,
        ..link("https://example.org/a", "Read more")
    });
    let mut header = message("Reset your password", &["Hello"], vec![reset_button()]);
    header.header.insert(HeaderSignal::ForwardMarker);
    let text_marker = message(
        "Reset your password",
        &["Hello", "-----Original Message-----", "From: Example"],
        vec![Link {
            block: Some(0),
            ..reset_button()
        }],
    );
    for input in [flagged, link_flagged, header, text_marker] {
        let items = run_on(&input);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].score, 750);
        assert!(!has(&items[0], "subject_agrees"));
    }
}

#[test]
fn subject_agreement_never_returns_or_chooses_a_link() {
    let weak = button("https://accounts.example.com/x", "Reset password");
    let second = message(
        "Reset your password",
        &["Hello"],
        vec![button(PLAIN, "Track your parcel"), weak.clone()],
    );
    assert_eq!(found(&second), [(LinkAction::Track, 0, 600)]);
    let below = message(
        "Reset your password",
        &["Hello"],
        vec![link("https://accounts.example.com/x", "Reset password")],
    );
    assert!(found(&below).is_empty());
    let sign_in = button("https://accounts.example.com/login", "Sign in");
    let reset = button("https://accounts.example.com/reset", "Reset password");
    let pair = message("Reset your password", &["Hello"], vec![sign_in, reset]);
    assert_eq!(found(&pair), [(LinkAction::SignIn, 0, 750)]);
}

#[test]
fn subject_agreement_clamps_to_one_thousand() {
    let strong = aria(reset_button(), "Reset your password");
    let items = run_on(&message("Reset your password", &["Hello"], vec![strong]));
    assert_eq!(items[0].score, 1000);
    assert!(has(&items[0], "subject_agrees"));
}

#[test]
fn bulk_mail_gets_no_security_link_to_lift() {
    let mut input = message("Reset your password", &["Hello"], vec![reset_button()]);
    input.header.insert(HeaderSignal::Unsubscribe);
    input.header.insert(HeaderSignal::FeedbackId);
    assert!(found(&input).is_empty());
}
