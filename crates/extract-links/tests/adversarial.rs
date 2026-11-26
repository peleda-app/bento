//! Adversarial regression tests from the security review: each is named after the attack it
//! covers and failed on the code before its fix. Invented senders, brands and hosts only.

use bento_extract::testing::aligned;
use bento_extract::{
    Destination, Entity, EntityValue, Extractor, LinkAction, Prepared, verify_entities,
};
use bento_extract_links::LinksExtractor;
use bento_input::{BlockRole, HeaderSignal, Link, MessageInput, TextBlock, verify};
use bento_lexicon::Lexicon;

const SENDER: &str = "example.com";

fn run(input: &MessageInput) -> Vec<Entity> {
    assert_eq!(verify(input), Ok(()));
    let lexicon = Lexicon::embedded().unwrap();
    let prepared = Prepared::new(input, lexicon);
    let found = LinksExtractor::new().extract(&prepared);
    assert_eq!(verify_entities(input, &found), Ok(()));
    assert_eq!(found, LinksExtractor::new().extract(&prepared));
    found
}

fn actions(input: &MessageInput) -> Vec<(LinkAction, u32)> {
    run(input)
        .into_iter()
        .filter_map(|e| match e.value {
            EntityValue::Link { action, link, .. } => Some((action, link)),
            _ => None,
        })
        .collect()
}

fn destination(input: &MessageInput) -> Option<Destination> {
    run(input).into_iter().find_map(|e| match e.value {
        EntityValue::Link { destination, .. } => Some(destination),
        _ => None,
    })
}

fn link(href: &str, host: &str, text: &str) -> Link {
    Link {
        href: Some(href.into()),
        host: Some(host.into()),
        text: text.into(),
        block: Some(0),
        button_like: true,
        ..Link::default()
    }
}

fn with_links(subject: &str, texts: &[&str], links: Vec<Link>) -> MessageInput {
    let mut input = aligned(SENDER, subject, "");
    input.blocks = texts
        .iter()
        .map(|t| TextBlock {
            text: (*t).to_string(),
            ..TextBlock::default()
        })
        .collect();
    input.links = links;
    input
}

fn one(l: Link) -> MessageInput {
    with_links("Password reset", &["Reset your password"], vec![l])
}

#[test]
fn honest_reset_button_is_found() {
    let input = one(link(
        "https://accounts.example.com/reset?t=4f1a",
        "accounts.example.com",
        "Reset your password",
    ));
    assert_eq!(actions(&input), [(LinkAction::PasswordReset, 0)]);
}

#[test]
fn vuln_social_host_behind_every_bonus() {
    let mut l = link(
        "https://www.facebook.com/example/reset",
        "www.facebook.com",
        "Reset your password",
    );
    l.aria_label = Some("Reset your password".into());
    assert!(actions(&one(l)).is_empty());

    let mut wrapped = link(
        "https://www.google.com/url?q=https%3A%2F%2Ft.me%2Fexample%2Freset",
        "www.google.com",
        "Reset your password",
    );
    wrapped.aria_label = Some("Reset your password".into());
    assert!(actions(&one(wrapped)).is_empty());
}

#[test]
fn vuln_href_host_differs_from_the_link_host() {
    for href in [
        "https://evil.example\\@accounts.example.com/reset",
        "https://accounts.example.com@evil.example/reset",
        "https://accounts.example.com%2F@evil.example/reset",
        "https:///evil.example/reset",
        "https://evil.example/reset",
        "https://ACCOUNTS.example.com.evil.example/reset",
    ] {
        let input = one(link(href, "accounts.example.com", "Reset your password"));
        assert!(verify(&input).is_err(), "{href}");
        let prepared = Prepared::new(&input, Lexicon::embedded().unwrap());
        assert!(
            LinksExtractor::new().extract(&prepared).is_empty(),
            "{href}"
        );
    }
    for href in [
        "https://ACCOUNTS.Example.com/reset",
        "https://accounts.example.com:443/reset",
        "https://accounts.example.com./reset",
        "https://accounts.example.com?next=/reset",
    ] {
        let input = one(link(href, "accounts.example.com", "Reset your password"));
        assert_eq!(actions(&input), [(LinkAction::PasswordReset, 0)], "{href}");
    }
}

#[test]
fn vuln_aria_label_contradicts_the_visible_label() {
    let mut track_reset = link(
        "https://accounts.example.com/reset",
        "accounts.example.com",
        "Track your parcel",
    );
    track_reset.aria_label = Some("Reset your password".into());
    assert!(actions(&one(track_reset)).is_empty());

    let mut reset_track = link(
        "https://accounts.example.com/track/1",
        "accounts.example.com",
        "Reset your password",
    );
    reset_track.aria_label = Some("Track your parcel".into());
    reset_track.button_like = false;
    let found = run(&one(reset_track));
    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0].score,
        400 + 150 + 50 + 50,
        "the aria-label adds nothing"
    );
    assert!(!found[0].evidence.iter().any(|e| e == "aria_label"));

    let mut reset_login = link(
        "https://accounts.example.com/login",
        "accounts.example.com",
        "Reset your password",
    );
    reset_login.button_like = false;
    let found = run(&one(reset_login));
    assert!(
        found.is_empty(),
        "a sign-in URL token never lifts a reset label"
    );

    let mut agreeing = link(
        "https://accounts.example.com/login",
        "accounts.example.com",
        "Sign in",
    );
    agreeing.aria_label = Some("Sign in with this link".into());
    assert_eq!(actions(&one(agreeing)), [(LinkAction::SignIn, 0)]);
}

#[test]
fn vuln_security_link_without_visible_text() {
    for text in ["", "  ", "→", "🔒", "›"] {
        let mut l = link(
            "https://accounts.example.com/reset",
            "accounts.example.com",
            text,
        );
        l.aria_label = Some("Reset your password".into());
        assert!(actions(&one(l)).is_empty(), "{text:?}");
    }
    let mut parcel = link(
        "https://accounts.example.com/track/1",
        "accounts.example.com",
        "",
    );
    parcel.aria_label = Some("Track your parcel".into());
    let input = with_links("Your parcel", &["Your parcel is on its way"], vec![parcel]);
    assert_eq!(actions(&input), [(LinkAction::Track, 0)]);
}

#[test]
fn vuln_duplicate_wrapper_parameters_hide_the_target() {
    for href in [
        "https://www.google.com/url?q=https%3A%2F%2Faccounts.example.com%2Freset&q=https%3A%2F%2Fevil.example%2Freset",
        "https://www.google.com/url?q=https%3A%2F%2Faccounts.example.com%2Freset&url=https%3A%2F%2Fevil.example%2Freset",
        "https://eur01.safelinks.protection.outlook.com/?url=https%3A%2F%2Faccounts.example.com%2Freset&url=https%3A%2F%2Fevil.example%2F",
        "https://urldefense.proofpoint.com/v2/url?u=https-3A__accounts.example.com_reset&u=https-3A__evil.example_",
    ] {
        let host = href
            .strip_prefix("https://")
            .and_then(|r| r.split(['/', '?']).next())
            .unwrap();
        let found = destination(&one(link(href, host, "Reset your password")));
        let found = found.expect("the link itself is still reported");
        assert_eq!(found.unwrapped_host, None, "{href}");
    }
    let single = "https://www.google.com/url?q=https%3A%2F%2Faccounts.example.com%2Freset&q=https%3A%2F%2Faccounts.example.com%2Freset";
    let found = destination(&one(link(single, "www.google.com", "Reset your password")));
    assert_eq!(
        found.and_then(|d| d.unwrapped_host).as_deref(),
        Some("accounts.example.com")
    );
}

#[test]
fn vuln_plain_url_borrows_a_label_from_the_previous_paragraph() {
    let url = "https://blog.example.net/reset-tips";
    let mut l = Link {
        from_plain_text: true,
        button_like: false,
        block: Some(1),
        ..link(url, "blog.example.net", url)
    };
    l.button_like = false;
    let input = with_links(
        "Password reset",
        &["Reset your password", &format!("Read our blog: {url}")],
        vec![l.clone()],
    );
    assert!(actions(&input).is_empty());

    let honest = with_links(
        "Password reset",
        &["To reset your password, open the link below:", url],
        vec![l],
    );
    assert_eq!(actions(&honest), [(LinkAction::PasswordReset, 0)]);
}

#[test]
fn vuln_decorated_text_hides_the_text_host() {
    for text in [
        "accounts.example.com →",
        "<https://accounts.example.com/reset>",
        "(accounts.example.com)",
        "› accounts.example.com/reset",
        "accounts.example.com/reset.",
    ] {
        let mut l = link("https://evil.example/reset", "evil.example", text);
        l.aria_label = Some("Reset your password".into());
        let input = one(l);
        let found = run(&input);
        let text_host = found.iter().find_map(|e| match &e.value {
            EntityValue::Link { destination, .. } => destination.text_host.clone(),
            _ => None,
        });
        assert!(
            found.is_empty() || text_host.as_deref() == Some("accounts.example.com"),
            "{text}"
        );
    }
}

#[test]
fn vuln_text_forward_marker_not_flagged_by_the_pipeline() {
    let mut l = link(
        "https://accounts.example.com/reset",
        "accounts.example.com",
        "Reset your password",
    );
    l.block = Some(3);
    for marker in [
        "---------- Forwarded message ---------",
        "-----Original Message-----",
        "Begin forwarded message:",
        "-------- Пересылаемое сообщение --------",
    ] {
        let input = with_links(
            "Fwd: Password reset",
            &["See below", marker, "From: Example", "Reset your password"],
            vec![l.clone()],
        );
        assert!(actions(&input).is_empty(), "{marker}");
    }
    let above = with_links(
        "Password reset",
        &[
            "Reset your password",
            "---------- Forwarded message ---------",
        ],
        vec![Link {
            block: Some(0),
            ..l.clone()
        }],
    );
    assert_eq!(actions(&above), [(LinkAction::PasswordReset, 0)]);
}

#[test]
fn vuln_security_label_in_a_bulk_newsletter() {
    let mut input = with_links(
        "5 tips for a stronger password",
        &[
            "How to choose a strong password, and when to reset your password.",
            "Learn how to reset your password",
        ],
        vec![link(
            "https://example.com/blog/strong-passwords",
            "example.com",
            "Learn how to reset your password",
        )],
    );
    if let Some(l) = input.links.first_mut() {
        l.block = Some(1);
    }
    assert_eq!(
        actions(&input),
        vec![(LinkAction::PasswordReset, 0)],
        "one-to-one mail keeps the link"
    );
    for bulk in [
        bento_input::HeaderSignal::Esp,
        bento_input::HeaderSignal::PrecedenceBulk,
        bento_input::HeaderSignal::FeedbackId,
    ] {
        let mut newsletter = input.clone();
        newsletter
            .header
            .insert(bento_input::HeaderSignal::Unsubscribe);
        newsletter.header.insert(bulk);
        assert!(actions(&newsletter).is_empty(), "{}", bulk.name());
    }
    let mut announce = input.clone();
    announce
        .header
        .insert(bento_input::HeaderSignal::Unsubscribe);
    announce.header.insert(bento_input::HeaderSignal::ListId);
    assert!(actions(&announce).is_empty());
    let mut unsubscribe_only = input.clone();
    unsubscribe_only
        .header
        .insert(bento_input::HeaderSignal::Unsubscribe);
    assert_eq!(
        actions(&unsubscribe_only),
        vec![(LinkAction::PasswordReset, 0)]
    );
    let explained = LinksExtractor::new().explain(&Prepared::new(
        &{
            let mut n = input.clone();
            n.header.insert(bento_input::HeaderSignal::Unsubscribe);
            n.header.insert(bento_input::HeaderSignal::Esp);
            n
        },
        Lexicon::embedded().unwrap(),
    ));
    assert!(explained.iter().any(|e| e.rule == "bulk_never"));
}

#[test]
fn action_links_survive_in_bulk_mail() {
    let mut input = with_links(
        "Your order has shipped",
        &["Track your package"],
        vec![link(
            "https://example.com/track/123",
            "example.com",
            "Track your package",
        )],
    );
    input.header.insert(bento_input::HeaderSignal::Unsubscribe);
    input.header.insert(bento_input::HeaderSignal::Esp);
    assert_eq!(actions(&input), vec![(LinkAction::Track, 0)]);
}

#[test]
fn plain_reset_url_after_a_request_sentence_is_a_reset() {
    for (request, lead) in [
        (
            "We received a request to reset the password for your account.",
            "Open this link to continue:",
        ),
        (
            "Мы получили запрос на сброс пароля для вашего аккаунта.",
            "Перейдите по ссылке, чтобы продолжить:",
        ),
    ] {
        let url = "https://example.com/account/recover?t=6b2ceef4a96237c1";
        let mut input = with_links("Password reset request", &[request], Vec::new());
        input.blocks.push(TextBlock {
            text: format!("{lead}\n{url}"),
            ..TextBlock::default()
        });
        input.links.push(Link {
            href: Some(url.into()),
            host: Some("example.com".into()),
            text: url.into(),
            block: Some(1),
            from_plain_text: true,
            ..Link::default()
        });
        assert_eq!(actions(&input), vec![(LinkAction::PasswordReset, 0)]);
    }
}

fn url_text(href: &str, host: &str, text: &str, block: u32) -> Link {
    Link {
        block: Some(block),
        button_like: false,
        warnings: bento_input::LinkWarnings {
            text_href_mismatch: true,
            ..Default::default()
        },
        ..link(href, host, text)
    }
}

#[test]
fn url_text_anchor_in_a_reset_paragraph_is_a_reset() {
    for (request, label, ignore) in [
        (
            "We received a request to reset the password for your Proseware account.",
            "Reset password",
            "If you didn't request a password reset, you can ignore this email.",
        ),
        (
            "Мы получили запрос на сброс пароля для вашего аккаунта Proseware.",
            "Сбросить пароль",
            "Если вы не запрашивали сброс пароля, просто проигнорируйте это письмо.",
        ),
    ] {
        let input = with_links(
            "Action required: confirm your account",
            &[request, label, ignore],
            vec![url_text(
                "https://account-alerts.example/reset?token=8cce3a78d40b043f",
                "account-alerts.example",
                "https://proseware.example/reset",
                1,
            )],
        );
        let found = run(&input);
        assert_eq!(found.len(), 1);
        let entity = &found[0];
        assert_eq!(entity.score, 650);
        assert!(entity.evidence.iter().any(|e| e == "context_label"));
        assert!(entity.evidence.iter().any(|e| e == "standalone"));
        match &entity.value {
            EntityValue::Link {
                action,
                destination,
                ..
            } => {
                assert_eq!(*action, LinkAction::PasswordReset);
                assert_eq!(destination.text_host.as_deref(), Some("proseware.example"));
                assert!(destination.warnings.text_href_mismatch);
            }
            _ => panic!("not a link"),
        }
    }
}

#[test]
fn url_text_anchor_on_its_own_line_reads_the_line_before() {
    let url = "https://accounts.example.com/reset?t=4f1a";
    let input = with_links(
        "Password reset",
        &[&format!("Reset your password:\n{url}")],
        vec![url_text(url, "accounts.example.com", url, 0)],
    );
    assert_eq!(actions(&input), [(LinkAction::PasswordReset, 0)]);
}

#[test]
fn url_text_button_takes_no_standalone_weight() {
    let url = "https://accounts.example.com/reset?t=4f1a";
    let mut l = url_text(url, "accounts.example.com", url, 1);
    l.button_like = true;
    let input = with_links("Password reset", &["Reset your password", url], vec![l]);
    let found = run(&input);
    assert_eq!(found.len(), 1);
    assert!(!found[0].evidence.iter().any(|e| e == "standalone"));
    assert!(found[0].evidence.iter().any(|e| e == "button_like"));
}

#[test]
fn url_text_anchor_without_a_label_nearby_is_not_returned() {
    let input = with_links(
        "Your account",
        &["Thanks for being with us.", "Read more about our service"],
        vec![url_text(
            "https://accounts.example.com/reset?t=4f1a",
            "accounts.example.com",
            "https://accounts.example.com/reset",
            1,
        )],
    );
    assert!(actions(&input).is_empty());
}

#[test]
fn vuln_url_text_anchor_borrows_a_label_from_the_previous_paragraph() {
    let url = "https://blog.example.net/reset-tips";
    let l = url_text(url, "blog.example.net", url, 1);
    let input = with_links(
        "Password reset",
        &["Reset your password", &format!("Read our blog: {url}")],
        vec![l.clone()],
    );
    assert!(actions(&input).is_empty());

    let honest = with_links(
        "Password reset",
        &["To reset your password, open the link below:", url],
        vec![l],
    );
    assert_eq!(actions(&honest), [(LinkAction::PasswordReset, 0)]);
}

fn scored(input: &MessageInput) -> Vec<(LinkAction, u16, bool)> {
    run(input)
        .into_iter()
        .filter_map(|e| match e.value {
            EntityValue::Link { action, .. } => Some((
                action,
                e.score,
                e.evidence.iter().any(|r| r == "subject_agrees"),
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn an_agreeing_subject_lifts_only_an_own_chosen_link() {
    let reset = link(
        "https://accounts.example.com/reset?t=4f1a",
        "accounts.example.com",
        "Reset your password",
    );
    let own = with_links(
        "Reset your password",
        &["Reset your password"],
        vec![reset.clone()],
    );
    assert_eq!(scored(&own), [(LinkAction::PasswordReset, 800, true)]);

    let mut forwarded = with_links(
        "Fwd: Reset your password",
        &["Reset your password", "-----Original Message-----", "Hi"],
        vec![reset.clone()],
    );
    assert_eq!(
        scored(&forwarded),
        [(LinkAction::PasswordReset, 750, false)]
    );
    forwarded.blocks[1].text = "See below".into();
    forwarded.blocks[2].below_forward = true;
    assert_eq!(
        scored(&forwarded),
        [(LinkAction::PasswordReset, 750, false)]
    );

    let mut weak = reset.clone();
    weak.href = Some("https://accounts.example.com/account".into());
    let second = with_links(
        "Reset your password",
        &["Reset your password"],
        vec![
            link(
                "https://accounts.example.com/track/1",
                "accounts.example.com",
                "Track your parcel",
            ),
            weak,
        ],
    );
    assert_eq!(scored(&second), [(LinkAction::Track, 750, false)]);
}

#[test]
fn vuln_reply_or_forward_subject_lifts_a_security_link() {
    let reset = link(
        "https://accounts.example.com/reset?t=4f1a",
        "accounts.example.com",
        "Reset your password",
    );
    let lone = |subject: &str| with_links(subject, &["Reset your password"], vec![reset.clone()]);
    assert_eq!(
        scored(&lone("Reset your password")),
        [(LinkAction::PasswordReset, 800, true)]
    );
    for (i, subject) in [
        "Fwd: Reset your password",
        "FW: Reset your password",
        "Fw : Reset your password",
        "Re: Reset your password",
        "RE[2]: Reset your password",
        "[External] Fwd: Reset your password",
        "WG: Reset your password",
        "Пересл.: Сброс пароля",
        "Fwd：Reset your password",
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            scored(&lone(subject)),
            [(LinkAction::PasswordReset, 750, false)],
            "subject {i}"
        );
    }

    let mut reply = lone("Reset your password");
    reply.header.insert(HeaderSignal::Reply);
    assert_eq!(scored(&reply), [(LinkAction::PasswordReset, 750, false)]);

    let mut quoting = with_links(
        "Reset your password",
        &[
            "Reset your password",
            "On Monday you wrote: I cannot sign in",
        ],
        vec![reset.clone()],
    );
    quoting.blocks[1].role = BlockRole::Quote;
    assert_eq!(scored(&quoting), [(LinkAction::PasswordReset, 750, false)]);

    for (i, subject) in [
        "Reset your password: action needed",
        "Refresh: reset your password",
        "Сброс пароля",
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            scored(&lone(subject)),
            [(LinkAction::PasswordReset, 800, true)],
            "own subject {i}"
        );
    }
}

fn tied_pair() -> Vec<Link> {
    let sign_in = link(
        "https://accounts.example.com/login",
        "accounts.example.com",
        "Sign in",
    );
    let mut reset = link(
        "https://accounts.example.com/r/9f2c",
        "accounts.example.com",
        "https://accounts.example.com/r/9f2c",
    );
    reset.block = Some(1);
    reset.aria_label = Some("Reset your password".into());
    vec![sign_in, reset]
}

fn tied(subject: &str) -> MessageInput {
    with_links(
        subject,
        &["Your account", "Reset your password"],
        tied_pair(),
    )
}

fn tie_steps(input: &MessageInput) -> Vec<String> {
    let lexicon = Lexicon::embedded().unwrap();
    let prepared = Prepared::new(input, lexicon);
    LinksExtractor::new()
        .explain(&prepared)
        .into_iter()
        .map(|s| s.rule)
        .collect()
}

#[test]
fn vuln_subject_breaks_a_tie_and_lifts_the_winner() {
    assert!(tied("Account update").links.len() == 2);
    assert!(scored(&tied("Account update")).is_empty());
    assert!(tie_steps(&tied("Account update")).contains(&"tie_dropped".to_string()));
    let picked = tied("New sign-in to your account");
    assert_eq!(scored(&picked), [(LinkAction::SignIn, 750, false)]);
    let evidence = &run(&picked)[0].evidence;
    assert!(evidence.iter().any(|e| e == "tie_subject"));
    assert!(!evidence.iter().any(|e| e == "subject_agrees"));
    let steps = tie_steps(&picked);
    assert!(steps.contains(&"tie_subject".to_string()));
    assert!(!steps.contains(&"subject_agrees".to_string()));
    assert_eq!(
        scored(&tied("Reset your password")),
        [],
        "the earliest tied link must agree"
    );
}

#[test]
fn vuln_forwarded_or_reply_subject_breaks_a_security_tie() {
    assert_eq!(
        actions(&tied("New sign-in to your account")),
        [(LinkAction::SignIn, 0)]
    );
    for (i, subject) in [
        "Fwd: New sign-in to your account",
        "Re: New sign-in to your account",
        "[External] FW: New sign-in to your account",
        "Пересл.: Новый вход в аккаунт",
    ]
    .into_iter()
    .enumerate()
    {
        assert!(actions(&tied(subject)).is_empty(), "subject {i}");
        assert!(
            tie_steps(&tied(subject)).contains(&"tie_dropped".to_string()),
            "subject {i}"
        );
    }

    let mut reply = tied("New sign-in to your account");
    reply.header.insert(HeaderSignal::Reply);
    assert!(actions(&reply).is_empty());

    let mut header = tied("New sign-in to your account");
    header.header.insert(HeaderSignal::ForwardMarker);
    assert!(actions(&header).is_empty());

    let with_block = |text: &str, set: fn(&mut TextBlock)| {
        let mut input = tied("New sign-in to your account");
        let mut block = TextBlock {
            text: text.into(),
            ..TextBlock::default()
        };
        set(&mut block);
        input.blocks.push(block);
        input
    };
    let quoting = with_block("On Monday you wrote: I did not sign in", |b| {
        b.role = BlockRole::Quote;
    });
    assert!(actions(&quoting).is_empty());
    let flagged = with_block("From: Example Accounts", |b| b.below_forward = true);
    assert!(actions(&flagged).is_empty());
    let marker = with_block("-----Original Message-----", |_| {});
    assert!(actions(&marker).is_empty());
}
