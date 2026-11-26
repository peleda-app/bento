//! The contracts' conformance suites over the fakes the other tests rely on, and the analyzer's
//! own guarantees over the shared personal mail set and hostile corpus: no panic, caps held,
//! output accepted by `verify_analysis`, explain free of content.

mod common;

use bento_extract::testing::{
    CANARY, Case, aligned, conformance, hostile_corpus, message, personal_mail,
};
use bento_extract::{
    CodePurpose, EntityKind, EntityValue, LinkAction, MAX_MESSAGE_ENTITIES, SecurityGrade,
};
use bento_run::{Outcome, verify_analysis};
use common::*;

#[test]
fn the_fake_code_extractor_conforms() {
    conformance(
        honest_code().as_ref(),
        &[
            Case {
                name: "code-plain-en",
                input: aligned(
                    "bank.example",
                    "Your code",
                    &format!("Your verification code is {CODE}"),
                ),
                expected: vec![EntityValue::OneTimeCode {
                    code: CODE.into(),
                    purpose: CodePurpose::SignIn,
                    origin: None,
                    expires_in_secs: None,
                }],
            },
            Case {
                name: "no-keyword",
                input: message("Hello", &format!("Number {CODE}")),
                expected: Vec::new(),
            },
        ],
    );
}

#[test]
fn the_fake_link_extractor_conforms() {
    let input = sign_in_message();
    let expected = vec![EntityValue::Link {
        action: LinkAction::PasswordReset,
        link: 0,
        destination: bento_extract::Destination {
            host: Some("accounts.bank.example".into()),
            ..Default::default()
        },
    }];
    conformance(
        honest_links().as_ref(),
        &[Case {
            name: "reset-link",
            input,
            expected,
        }],
    );
}

#[test]
fn the_fake_classifier_conforms() {
    bento_classify::testing::conformance(
        honest_classifier().as_ref(),
        &[
            (sign_in_message(), Some("account.otp")),
            (
                aligned("shop.example", "Big sale", "Everything half price"),
                Some("marketing.promotion"),
            ),
            (message("Lunch?", "Are you free on Friday?"), None),
        ],
    );
}

#[test]
fn the_analyzer_keeps_its_guarantees_on_the_hostile_corpus() {
    let a = honest_analyzer();
    for (i, input) in hostile_corpus().iter().enumerate() {
        let analysis = a.analyze(input);
        assert_eq!(analysis, a.analyze(input), "hostile {i}: not deterministic");
        assert!(
            analysis.entities.len() <= MAX_MESSAGE_ENTITIES,
            "hostile {i}: too many entities"
        );
        assert!(analysis.secondary.len() <= 3, "hostile {i}: secondaries");
        assert!(
            analysis
                .entities
                .iter()
                .filter(|e| e.kind() == EntityKind::OneTimeCode)
                .count()
                <= 1,
            "hostile {i}: codes"
        );
        assert!(
            !matches!(analysis.outcome, Outcome::Refused { .. }),
            "hostile {i}: refused"
        );
        if let Err(e) = verify_analysis(input, &analysis, taxonomy()) {
            panic!("hostile {i}: {e}");
        }
        let explained = format!("{:?}", a.explain(input));
        assert!(!explained.contains(CANARY), "hostile {i}: explain content");
        assert!(!explained.contains(CODE), "hostile {i}: explain value");
    }
}

#[test]
fn personal_mail_gives_no_security_entity() {
    let a = honest_analyzer();
    for (i, input) in personal_mail().iter().enumerate() {
        let analysis = a.analyze(input);
        assert!(
            analysis.entities.iter().all(|e| !e.is_security()),
            "personal {i}: security entity"
        );
        assert!(
            analysis
                .entities
                .iter()
                .all(|e| e.grade != Some(SecurityGrade::Verified)),
            "personal {i}: verified"
        );
        assert_eq!(verify_analysis(input, &analysis, taxonomy()), Ok(()));
    }
}
