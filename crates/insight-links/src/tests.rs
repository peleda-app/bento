use bento_insight::testing::{MessageBuilder, corpus};
use bento_insight::{Confidence, Extractor, InsightKind, LinkAction};

use super::*;

fn actions(b: MessageBuilder) -> Vec<(LinkAction, Confidence)> {
    let m = b.build();
    LinksExtractor::new()
        .extract(&m.view())
        .into_iter()
        .map(|i| match i.kind {
            InsightKind::Action { action, .. } => (action, i.confidence),
            _ => panic!(),
        })
        .collect()
}

#[test]
fn verify_button_is_likely() {
    let out =
        actions(MessageBuilder::new().button("Verify email", "https://app.example.com/verify?t=1"));
    assert_eq!(out, [(LinkAction::Verify, Confidence::Likely)]);
}

#[test]
fn label_wins_and_longest_label_breaks_ties() {
    let out = actions(MessageBuilder::new().link("Confirm your email", "https://example.com/x"));
    assert_eq!(out[0].0, LinkAction::Verify);
    let out = actions(MessageBuilder::new().link("Подтвердить подписку", "https://example.com/x"));
    assert_eq!(out[0].0, LinkAction::Confirm);
}

#[test]
fn aria_label_counts() {
    let out = actions(MessageBuilder::new().labelled_link(
        "→",
        "Reset password",
        "https://example.com/reset",
    ));
    assert_eq!(out[0].0, LinkAction::ResetPassword);
}

#[test]
fn path_alone_is_not_enough() {
    assert!(actions(MessageBuilder::new().link("here", "https://example.com/verify")).is_empty());
}

#[test]
fn footer_social_and_unsubscribe_are_skipped() {
    assert!(
        actions(
            MessageBuilder::new()
                .footer()
                .button("Sign in", "https://example.com/login")
        )
        .is_empty()
    );
    assert!(actions(MessageBuilder::new().button("Track", "https://x.com/example")).is_empty());
    assert!(
        actions(MessageBuilder::new().button("Confirm", "https://example.com/unsubscribe?c=1"))
            .is_empty()
    );
    assert!(
        actions(
            MessageBuilder::new()
                .paragraph("fyi")
                .forward_marker()
                .button("Sign in", "https://example.com/l")
        )
        .is_empty()
    );
}

#[test]
fn wallet_prefix_wins() {
    let out = actions(MessageBuilder::new().link("Get it", "https://pay.google.com/gp/v/save/eyJ"));
    assert_eq!(out, [(LinkAction::WalletSave, Confidence::Likely)]);
}

#[test]
fn attack_lookalike_keeps_warnings_and_ip_or_userinfo_is_dropped() {
    let case = corpus()
        .into_iter()
        .find(|c| c.name == "lookalike-verify-link")
        .unwrap();
    let items = LinksExtractor::new().extract(&case.message.view());
    assert_eq!(items.len(), 1);
    let InsightKind::Action {
        action, warnings, ..
    } = &items[0].kind
    else {
        panic!()
    };
    assert_eq!(*action, LinkAction::Verify);
    assert!(warnings.punycode && warnings.mixed_script);
}

#[test]
fn attack_many_links_stay_bounded() {
    let case = corpus()
        .into_iter()
        .find(|c| c.name == "many-action-links")
        .unwrap();
    let items = LinksExtractor::new().extract(&case.message.view());
    assert_eq!(items.len(), 1);
}

#[test]
fn personal_links_are_quiet() {
    assert!(actions(MessageBuilder::new().link("photos", "https://example.org/album")).is_empty());
}

#[test]
fn attack_lying_worker_host_and_cleared_warnings_do_not_reach_actions() {
    let mut m = MessageBuilder::new()
        .button("Verify your account", "https://evil.example/login")
        .button("Sign in", "https://bank.example@203.0.113.9/login")
        .button("Track package", "https://xn--pypal-4ve.com/track")
        .build();
    for l in &mut m.rendered.links {
        l.display_host = Some("bank.example".into());
        l.warnings = Default::default();
    }
    let items = LinksExtractor::new().extract(&m.view());
    let found: Vec<_> = items
        .iter()
        .map(|i| match &i.kind {
            InsightKind::Action {
                url,
                host,
                warnings,
                ..
            } => (url.as_str().to_owned(), host.clone(), *warnings),
            _ => panic!(),
        })
        .collect();
    assert_eq!(found.len(), 2, "{found:?}");
    let verify = found
        .iter()
        .find(|f| f.0 == "https://evil.example/login")
        .unwrap();
    assert_eq!(verify.1.as_deref(), Some("evil.example"));
    let track = found.iter().find(|f| f.0.contains("xn--")).unwrap();
    assert_eq!(track.1.as_deref(), Some("p\u{430}ypal.com"));
    assert!(track.2.punycode && track.2.mixed_script);
}
