//! Invented messages shared by the integration tests: the Holtmail `insight-links` `.eml` fixtures
//! recreated by hand as `MessageInput`s, and the cases EXTRACTION "Links" adds.

#![allow(dead_code)]

use bento_extract::testing::{aligned, message};
use bento_extract::{Destination, EntityValue, LinkAction};
use bento_input::{BlockRole, Link, LinkWarnings, ListInfo, MessageInput, UnsubscribeTarget};

/// One message and what the extractor must return for it.
pub struct Fixture {
    /// The Holtmail fixture name, or a new case name.
    pub name: &'static str,
    /// The input.
    pub input: MessageInput,
    /// The expected values, in order.
    pub expected: Vec<EntityValue>,
    /// The expected scores, in the same order.
    pub scores: Vec<u16>,
}

pub fn host_of(href: &str) -> Option<String> {
    let rest = href
        .strip_prefix("https://")
        .or_else(|| href.strip_prefix("http://"))?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    Some(rest[..end].to_ascii_lowercase())
}

pub fn link(href: &str, text: &str, block: u32) -> Link {
    Link {
        href: Some(href.to_string()),
        host: host_of(href),
        text: text.to_string(),
        block: Some(block),
        ..Link::default()
    }
}

pub fn button(href: &str, text: &str, block: u32) -> Link {
    Link {
        button_like: true,
        ..link(href, text, block)
    }
}

pub fn plain(href: &str, block: u32) -> Link {
    Link {
        from_plain_text: true,
        ..link(href, href, block)
    }
}

pub fn value(action: LinkAction, link: u32, destination: Destination) -> EntityValue {
    EntityValue::Link {
        action,
        link,
        destination,
    }
}

pub fn at(host: &str) -> Destination {
    Destination {
        host: Some(host.to_string()),
        ..Destination::default()
    }
}

fn footer_from(input: &mut MessageInput, block: usize) {
    for b in input.blocks.iter_mut().skip(block) {
        b.in_footer = true;
    }
    for l in &mut input.links {
        if l.block.is_some_and(|b| b as usize >= block) {
            l.in_footer = true;
        }
    }
}

fn forward_from(input: &mut MessageInput, block: usize) {
    for b in input.blocks.iter_mut().skip(block) {
        b.below_forward = true;
    }
    for l in &mut input.links {
        if l.block.is_some_and(|b| b as usize >= block) {
            l.below_forward = true;
        }
    }
}

fn one(name: &'static str, input: MessageInput, expected: EntityValue, score: u16) -> Fixture {
    Fixture {
        name,
        input,
        expected: vec![expected],
        scores: vec![score],
    }
}

fn none(name: &'static str, input: MessageInput) -> Fixture {
    Fixture {
        name,
        input,
        expected: Vec::new(),
        scores: Vec::new(),
    }
}

pub const SAFELINKS: &str = "https://eur01.safelinks.protection.outlook.com/?url=https%3A%2F%2Faccounts.example.com%2Freset%3Ft%3D7d41c09e&data=05%7C02%7Cada%40example.org%7C0000%7C&sdata=AbCdEf%3D&reserved=0";
pub const URLDEFENSE: &str = "https://urldefense.com/v3/__https://accounts.example.com/verify?t=8f2c1a__;!!AbCdEfGh!x1Y2z3W4v5U6$";
pub const LOOKALIKE: &str = "https://safelinks.protection.outlook.com.evil.example/?url=https%3A%2F%2Faccounts.example.com%2Freset%3Ft%3D19ab&data=1";
pub const SENDGRID: &str = "https://u4812.ct.sendgrid.net/ls/click?upn=u001.Qm9va2luZ0V4YW1wbGVDb25maXJtLTEyMzQ1Njc4OTA-2BxYz";
pub const WALLET: &str = "https://pay.google.com/gp/v/save/eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCJ9.eyJpc3MiOiJib29raW5nQGV4YW1wbGUuY29tIn0.c2lnbmF0dXJl";

/// Every Holtmail `insight-links` fixture of INSIGHTS.md section 15, with Holtmail's outcome:
/// the same action and score for the nine that give one action, nothing for the other four.
pub fn holtmail() -> Vec<Fixture> {
    let mut fixtures = Vec::new();

    let mut input = aligned(
        "accounts.example.com",
        "Reset your password",
        "Hi Ada,\nWe received a request to reset the password for your account.\nReset password\nIf you did not ask for this, ignore this message.",
    );
    input.links = vec![button(SAFELINKS, "Reset password", 2)];
    let destination = Destination {
        unwrapped_host: Some("accounts.example.com".into()),
        ..at("eur01.safelinks.protection.outlook.com")
    };
    fixtures.push(one(
        "link-reset-safelinks",
        input,
        value(LinkAction::PasswordReset, 0, destination),
        800,
    ));

    let mut input = aligned(
        "accounts.example.com",
        "Verify your email address",
        "Welcome to Example!\nPlease confirm that this is your address.\nVerify email\nThe link expires in 24 hours.",
    );
    input.links = vec![button(URLDEFENSE, "Verify email", 2)];
    let destination = Destination {
        unwrapped_host: Some("accounts.example.com".into()),
        ..at("urldefense.com")
    };
    fixtures.push(one(
        "link-urldefense-v3",
        input,
        value(LinkAction::VerifyEmail, 0, destination),
        800,
    ));

    let mut input = aligned(
        "accounts.example.com",
        "Reset your password",
        "Hi Ada,\nUse the button below to choose a new password.\nReset password",
    );
    input.links = vec![button(LOOKALIKE, "Reset password", 2)];
    let destination = at("safelinks.protection.outlook.com.evil.example");
    fixtures.push(one(
        "link-lookalike-wrapper-host",
        input,
        value(LinkAction::PasswordReset, 0, destination),
        800,
    ));

    let mut input = aligned(
        "example.com",
        "Please confirm your subscription",
        "Thanks for signing up for Example Weekly.\nOne more step: confirm that you want to receive it.\nConfirm your subscription",
    );
    input.links = vec![button(SENDGRID, "Confirm your subscription", 2)];
    let destination = Destination {
        opaque_tracker: true,
        ..at("u4812.ct.sendgrid.net")
    };
    fixtures.push(one(
        "link-esp-tracked",
        input,
        value(LinkAction::Confirm, 0, destination),
        650,
    ));

    let mismatch = LinkWarnings {
        text_href_mismatch: true,
        ..LinkWarnings::default()
    };
    for (name, text, score) in [
        ("link-text-domain-mismatch", "accounts.example.com", 700),
        (
            "link-text-url-mismatch",
            "https://accounts.example.com/login",
            1000,
        ),
    ] {
        let mut input = aligned(
            "example.com",
            "Unusual sign-in attempt",
            "We noticed a sign-in from a new device.\nReview your account at\nACCOUNT\nThank you for banking with us.",
        );
        input.blocks[2].text = text.to_string();
        let mut l = button("https://example.net/login?session=4d2b", text, 2);
        l.aria_label = Some("Sign in to your account".into());
        l.warnings = mismatch;
        input.links = vec![l];
        let destination = Destination {
            text_host: Some("accounts.example.com".into()),
            warnings: mismatch,
            ..at("example.net")
        };
        fixtures.push(one(
            name,
            input,
            value(LinkAction::SignIn, 0, destination),
            score,
        ));
    }

    let mut input = aligned(
        "example.com",
        "Verify your email",
        "Hi Ada,\nConfirm your address to finish creating your account.\nVerify email address\nSee you soon.",
    );
    input.links = vec![button(
        "https://verify.example.org/verify?t=5c7e2a91",
        "Verify email address",
        2,
    )];
    fixtures.push(one(
        "link-destination-differs",
        input,
        value(LinkAction::VerifyEmail, 0, at("verify.example.org")),
        800,
    ));

    let homograph = LinkWarnings {
        punycode: true,
        mixed_script: true,
        ..LinkWarnings::default()
    };
    let mut input = aligned(
        "example.com",
        "Action required: sign in",
        "Your session has expired.\nSign in again to keep using your account.\nSign in",
    );
    let mut l = button(
        "https://xn--exmple-4nf.com/login?next=%2Fhome",
        "Sign in",
        2,
    );
    l.warnings = homograph;
    input.links = vec![l];
    let destination = Destination {
        warnings: homograph,
        ..at("xn--exmple-4nf.com")
    };
    fixtures.push(one(
        "link-idn-homograph",
        input,
        value(LinkAction::SignIn, 0, destination),
        750,
    ));

    let mut input = aligned(
        "example.com",
        "Are you sure you want to leave?",
        "You asked to stop receiving Example Weekly.\nPress the button to confirm.\nConfirm\nChanged your mind? Just ignore this message.\n© 2026 Example Media, 1 Example Street",
    );
    let target = "https://example.com/unsubscribe/confirm?u=91c3e0&list=weekly";
    input.list = ListInfo {
        unsubscribe: vec![UnsubscribeTarget::Https { url: target.into() }],
        ..ListInfo::default()
    };
    input.links = vec![button(target, "Confirm", 2)];
    footer_from(&mut input, 4);
    fixtures.push(none("link-unsubscribe-not-action", input));

    let mut input = aligned(
        "example.com",
        "Your boarding pass",
        "Your boarding pass for flight EX 123 is ready.\nManage booking\nHave a good flight.",
    );
    input.links = vec![
        link("https://example.com/trips/QX7K2P", "Manage booking", 1),
        Link {
            href: Some(WALLET.into()),
            host: Some("pay.google.com".into()),
            text: "Add to Google Wallet".into(),
            text_is_alt: true,
            ..Link::default()
        },
    ];
    fixtures.push(one(
        "link-wallet-save",
        input,
        value(LinkAction::WalletSave, 1, at("pay.google.com")),
        600,
    ));

    let mut input = message(
        "Fwd: Reset your password",
        "Bob, did you ask for this? I did not.\n---------- Forwarded message ---------\nFrom: Example Accounts <no-reply@accounts.example.com>\nSubject: Reset your password\nWe received a request to reset your password.\nReset password",
    );
    input.links = vec![button(
        "https://accounts.example.com/reset?t=0b6e3f",
        "Reset password",
        5,
    )];
    forward_from(&mut input, 1);
    fixtures.push(none("link-forwarded-below-marker", input));

    let mut input = aligned(
        "example.com",
        "Your weekly summary",
        "You wrote 4 notes this week and finished 2 lists.\nKeep going!\n© 2026 Example Notes · 1 Example Street\nVerify your email\nHelp",
    );
    input.links = vec![
        button(
            "https://example.com/account/verify?t=3a9f",
            "Verify your email",
            3,
        ),
        link("https://example.com/help", "Help", 4),
    ];
    footer_from(&mut input, 2);
    fixtures.push(none("link-footer-only", input));

    let mut input = aligned(
        "example.com",
        "Autumn sale: 30% off",
        "Autumn sale\nEverything in the store is 30% off until Sunday.\nShop now\nSee what's new\nInstagram Facebook\nManage preferences · Unsubscribe\n© 2026 Example Store",
    );
    input.blocks[0].role = BlockRole::Heading;
    input.list = ListInfo {
        unsubscribe: vec![UnsubscribeTarget::Https {
            url: "https://example.com/unsubscribe?u=7c1d".into(),
        }],
        one_click: true,
        one_click_covered: false,
    };
    let mut instagram = link("https://www.instagram.com/example_store", "Instagram", 4);
    instagram.aria_label = Some("Follow us on Instagram".into());
    input.links = vec![
        button(
            "https://example.com/sale?utm_source=newsletter&utm_campaign=autumn",
            "Shop now",
            2,
        ),
        button(
            "https://example.com/new?utm_source=newsletter",
            "See what's new",
            3,
        ),
        instagram,
        link("https://www.facebook.com/examplestore", "Facebook", 4),
        link(
            "https://example.com/preferences?u=7c1d",
            "Manage preferences",
            5,
        ),
        link("https://example.com/unsubscribe?u=7c1d", "Unsubscribe", 5),
    ];
    footer_from(&mut input, 5);
    fixtures.push(none("link-newsletter-shop-now", input));

    fixtures
}

fn sign_in_alert(subject: &str, strong: bool) -> MessageInput {
    let mut input = aligned(
        "accounts.example.com",
        subject,
        "We noticed a new sign-in to your account from a new device.\nWas this you?\nYes, it was me\nNo, secure my account",
    );
    let mut approve = button(
        "https://accounts.example.com/approve-sign-in?t=a1",
        "Yes, it was me",
        2,
    );
    let mut deny = button(
        "https://accounts.example.com/secure-account?t=a1",
        "No, secure my account",
        3,
    );
    if strong {
        approve.aria_label = Some("Yes, it was me".into());
        deny.aria_label = Some("No, secure my account".into());
    }
    input.links = vec![approve, deny];
    input
}

/// The cases EXTRACTION "Links" adds to Holtmail's.
pub fn new_cases() -> Vec<Fixture> {
    let mut fixtures = Vec::new();

    let mut input = aligned(
        "example.com",
        "Your sign-in link",
        "Hi Ada,\nUse the button below to sign in. It works once.\nSign in with this link\nThe link expires in 15 minutes.",
    );
    input.links = vec![button(
        "https://app.example.com/magic?token=k3y9",
        "Sign in with this link",
        2,
    )];
    fixtures.push(one(
        "magic-sign-in-en",
        input,
        value(LinkAction::MagicSignIn, 0, at("app.example.com")),
        800,
    ));

    let mut input = aligned(
        "example.com",
        "Ссылка для входа",
        "Здравствуйте!\nНажмите кнопку, чтобы войти в аккаунт.\nВойти по ссылке\nСсылка действует 15 минут.",
    );
    input.links = vec![button(
        "https://app.example.com/magic/9f3c",
        "Войти по ссылке",
        2,
    )];
    fixtures.push(one(
        "magic-sign-in-ru",
        input,
        value(LinkAction::MagicSignIn, 0, at("app.example.com")),
        800,
    ));

    fixtures.push(one(
        "approve-deny-pair-first-scores-higher",
        sign_in_alert("Was this you?", false),
        value(LinkAction::ApproveSignIn, 0, at("accounts.example.com")),
        800,
    ));
    fixtures.push(one(
        "approve-deny-tie-subject-agrees",
        sign_in_alert("New sign-in to your account", true),
        value(LinkAction::ApproveSignIn, 0, at("accounts.example.com")),
        1000,
    ));
    fixtures.push(none(
        "approve-deny-tie-subject-silent",
        sign_in_alert("Account update", true),
    ));

    let url = "https://accounts.example.com/reset?t=4f1a";
    let mut input = aligned(
        "accounts.example.com",
        "Password reset",
        &format!(
            "We received a request to reset your password.\nReset your password: {url}\nIf you did not ask for this, ignore this message."
        ),
    );
    input.links = vec![plain(url, 1)];
    let destination = Destination {
        text_host: Some("accounts.example.com".into()),
        ..at("accounts.example.com")
    };
    fixtures.push(one(
        "plain-text-reset",
        input,
        value(LinkAction::PasswordReset, 0, destination),
        700,
    ));

    let mut input = aligned(
        "example.com",
        "Verify your email",
        "Welcome!\nTap the button to verify your address.",
    );
    input.links = vec![Link {
        text_is_alt: true,
        ..button("https://example.com/verify?t=7e1c", "Verify your email", 1)
    }];
    fixtures.push(none("image-only-verify", input));

    let mut input = aligned(
        "accounts.example.com",
        "Сброс пароля",
        "Здравствуйте!\nМы получили запрос на сброс пароля.\nСбросить пароль\nЕсли это были не вы, просто проигнорируйте письмо.",
    );
    input.links = vec![button(
        "https://accounts.example.com/reset?t=8c2e",
        "Сбросить пароль",
        2,
    )];
    fixtures.push(one(
        "reset-button-ru",
        input,
        value(LinkAction::PasswordReset, 0, at("accounts.example.com")),
        800,
    ));

    let mut input = aligned(
        "accounts.example.com",
        "Reset your password",
        "Hi Ada,\nWe received a request to reset your password.\nReset password",
    );
    input.links = vec![Link {
        href: None,
        host: None,
        text: "Reset password".into(),
        button_like: true,
        block: Some(2),
        ..Link::default()
    }];
    fixtures.push(none("removed-href", input));

    let google = "https://www.google.com/url?q=https%3A%2F%2Faccounts.example.com%2Flogin%3Fnext%3D%252Fhome&sa=D";
    let mut input = aligned(
        "example.com",
        "Sign in to Example",
        "Your session has expired.\nSign in",
    );
    input.links = vec![button(google, "Sign in", 1)];
    let destination = Destination {
        unwrapped_host: Some("accounts.example.com".into()),
        ..at("www.google.com")
    };
    fixtures.push(one(
        "google-url-wrapper",
        input,
        value(LinkAction::SignIn, 0, destination),
        750,
    ));

    let mut input = aligned(
        "example.com",
        "Your order has shipped",
        "Verify your email\nTrack your parcel",
    );
    input.links = (0..500u32)
        .map(|i| {
            if i % 2 == 0 {
                button(
                    &format!("https://example.com/verify?t={i}"),
                    "Verify your email",
                    0,
                )
            } else {
                button(
                    &format!("https://example.com/track/{i}"),
                    "Track your parcel",
                    1,
                )
            }
        })
        .collect();
    fixtures.push(Fixture {
        name: "five-hundred-links",
        input,
        expected: vec![
            value(LinkAction::VerifyEmail, 0, at("example.com")),
            value(LinkAction::Track, 1, at("example.com")),
            value(LinkAction::Track, 3, at("example.com")),
        ],
        scores: vec![750, 700, 700],
    });

    fixtures
}

/// Every fixture.
pub fn all() -> Vec<Fixture> {
    let mut all = holtmail();
    all.extend(new_cases());
    all
}
