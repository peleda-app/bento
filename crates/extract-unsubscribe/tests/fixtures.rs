//! The Holtmail `insight-unsubscribe` fixtures (Holtmail docs/INSIGHTS.md §15), rebuilt by hand as
//! the `MessageInput` the content pipeline and the host would hand over for each `.eml`: the
//! `List-Unsubscribe` targets the pipeline accepts, whether `List-Unsubscribe-Post` declares
//! one-click, whether both fields are covered by an aligned DKIM signature, and the sender's trust.
//! Holtmail decided coverage in a later stage; here it arrives as `ListInfo::one_click_covered`, so
//! each fixture checks the final one-click answer.

use bento_extract::testing::{Case, conformance, message};
use bento_extract::{Confidence, Entity, EntityValue, Extractor, Location, Prepared, Provenance};
use bento_extract_unsubscribe::UnsubscribeExtractor;
use bento_input::{
    ListInfo, MessageInput, Sender, SenderAuth, SpamBucket, Trust, UnsubscribeTarget, VerifyError,
    verify,
};
use bento_lexicon::Lexicon;

const DOMAIN: &str = "news.example.com";
const REGISTRABLE: &str = "example.com";
const HTTPS: &str = "https://news.example.com/unsubscribe/one/7f3a";
const MAILTO: &str = "leave@news.example.com";
const BODY: &str = "This week at Example: three new features and a short story from the team.";

fn https(url: &str) -> UnsubscribeTarget {
    UnsubscribeTarget::Https {
        url: url.to_string(),
    }
}

fn mailto() -> UnsubscribeTarget {
    UnsubscribeTarget::Mailto {
        address: MAILTO.to_string(),
        subject: None,
    }
}

fn both() -> Vec<UnsubscribeTarget> {
    vec![https(HTTPS), mailto()]
}

fn eml(trust: Trust, dkim: &[&str], list: ListInfo) -> MessageInput {
    let mut input = message("This week at Example", BODY);
    input.sender = Sender {
        address: Some(format!("news@{DOMAIN}")),
        display_name: Some("Example News".into()),
        domain: Some(DOMAIN.into()),
        registrable_domain: Some(REGISTRABLE.into()),
        ..Sender::default()
    };
    input.auth = SenderAuth {
        trust,
        dkim_pass_domains: dkim.iter().map(|d| d.to_string()).collect(),
        spam: SpamBucket::NotChecked,
    };
    input.list = list;
    input.fresh = true;
    input
}

fn aligned() -> Trust {
    Trust::Aligned {
        domain: REGISTRABLE.into(),
    }
}

struct Fixture {
    name: &'static str,
    input: MessageInput,
    targets: Vec<UnsubscribeTarget>,
    one_click: bool,
    confidence: Confidence,
    evidence: &'static [&'static str],
}

fn fixtures() -> Vec<Fixture> {
    vec![
        Fixture {
            name: "unsub-one-click-covered",
            input: eml(
                aligned(),
                &[REGISTRABLE],
                ListInfo {
                    unsubscribe: both(),
                    one_click: true,
                    one_click_covered: true,
                },
            ),
            targets: both(),
            one_click: true,
            confidence: Confidence::Certain,
            evidence: &["list_unsubscribe", "one_click"],
        },
        Fixture {
            name: "unsub-one-click-h-missing-post",
            input: eml(
                aligned(),
                &[REGISTRABLE],
                ListInfo {
                    unsubscribe: both(),
                    one_click: true,
                    one_click_covered: false,
                },
            ),
            targets: both(),
            one_click: false,
            confidence: Confidence::Certain,
            evidence: &["list_unsubscribe", "one_click_uncovered"],
        },
        Fixture {
            name: "unsub-one-click-other-selector",
            input: eml(
                aligned(),
                &[REGISTRABLE],
                ListInfo {
                    unsubscribe: both(),
                    one_click: true,
                    one_click_covered: false,
                },
            ),
            targets: both(),
            one_click: false,
            confidence: Confidence::Certain,
            evidence: &["list_unsubscribe", "one_click_uncovered"],
        },
        Fixture {
            name: "unsub-one-click-unaligned",
            input: eml(
                Trust::Unverified,
                &["example.net"],
                ListInfo {
                    unsubscribe: both(),
                    one_click: true,
                    one_click_covered: false,
                },
            ),
            targets: both(),
            one_click: false,
            confidence: Confidence::Likely,
            evidence: &["list_unsubscribe", "one_click_uncovered", "unaligned"],
        },
        Fixture {
            name: "unsub-prepended-second-field",
            input: eml(
                aligned(),
                &[REGISTRABLE],
                ListInfo {
                    unsubscribe: vec![https("https://attacker.example.net/u/1")],
                    one_click: true,
                    one_click_covered: false,
                },
            ),
            targets: vec![https("https://attacker.example.net/u/1")],
            one_click: false,
            confidence: Confidence::Certain,
            evidence: &["list_unsubscribe", "one_click_uncovered"],
        },
        Fixture {
            name: "unsub-not-oversigned",
            input: eml(
                aligned(),
                &[REGISTRABLE],
                ListInfo {
                    unsubscribe: both(),
                    one_click: true,
                    one_click_covered: true,
                },
            ),
            targets: both(),
            one_click: true,
            confidence: Confidence::Certain,
            evidence: &["list_unsubscribe", "one_click"],
        },
        Fixture {
            name: "unsub-bad-item-stops",
            input: eml(
                Trust::Unknown,
                &[],
                ListInfo {
                    unsubscribe: vec![mailto()],
                    one_click: true,
                    one_click_covered: false,
                },
            ),
            targets: vec![mailto()],
            one_click: false,
            confidence: Confidence::Likely,
            evidence: &[
                "list_unsubscribe",
                "one_click_uncovered",
                "one_click_no_https",
                "unaligned",
            ],
        },
        Fixture {
            name: "unsub-file-scheme",
            input: eml(
                Trust::Unknown,
                &[],
                ListInfo {
                    unsubscribe: vec![mailto()],
                    one_click: false,
                    one_click_covered: false,
                },
            ),
            targets: vec![mailto()],
            one_click: false,
            confidence: Confidence::Likely,
            evidence: &["list_unsubscribe", "unaligned"],
        },
    ]
}

fn extract(input: &MessageInput) -> Vec<Entity> {
    let extractor = UnsubscribeExtractor::embedded().expect("embedded tables");
    let lexicon = Lexicon::embedded().expect("embedded lexicon");
    extractor.extract(&Prepared::new(input, lexicon))
}

#[test]
fn every_fixture_gives_its_entity() {
    for fixture in fixtures() {
        let name = fixture.name;
        assert_eq!(verify(&fixture.input), Ok(()), "{name}");
        let entities = extract(&fixture.input);
        assert_eq!(entities.len(), 1, "{name}");
        let entity = &entities[0];
        assert_eq!(
            entity.value,
            EntityValue::Unsubscribe {
                targets: fixture.targets,
                one_click: fixture.one_click,
                footer_link: None
            },
            "{name}"
        );
        assert_eq!(entity.confidence, fixture.confidence, "{name}");
        assert_eq!(entity.provenance, Provenance::Header, "{name}");
        assert_eq!(entity.location, Location::ListHeader, "{name}");
        assert_eq!(entity.evidence, fixture.evidence, "{name}");
        assert_eq!(entity.grade, None, "{name}");
    }
}

#[test]
fn vuln_unaligned_signer_never_gets_one_click_even_if_reported_covered() {
    let mut input = fixtures().remove(3).input;
    input.list.one_click_covered = true;
    let entities = extract(&input);
    assert!(matches!(
        &entities[0].value,
        EntityValue::Unsubscribe {
            one_click: false,
            ..
        }
    ));
}

#[test]
fn vuln_prepended_list_unsubscribe_withdraws_one_click() {
    let input = fixtures().remove(4).input;
    let entities = extract(&input);
    assert!(matches!(
        &entities[0].value,
        EntityValue::Unsubscribe {
            one_click: false,
            ..
        }
    ));
}

#[test]
fn file_scheme_never_reaches_the_extractor() {
    let mut input = fixtures().remove(7).input;
    input
        .list
        .unsubscribe
        .insert(0, https("file:///home/ada/unsubscribe.html"));
    assert_eq!(
        verify(&input),
        Err(VerifyError::Url("list.unsubscribe.url"))
    );

    let mut only_file = fixtures().remove(7).input;
    only_file.list.unsubscribe.clear();
    assert_eq!(verify(&only_file), Ok(()));
    assert!(extract(&only_file).is_empty());
}

#[test]
fn explanations_never_carry_targets() {
    let extractor = UnsubscribeExtractor::embedded().expect("embedded tables");
    let lexicon = Lexicon::embedded().expect("embedded lexicon");
    for fixture in fixtures() {
        let printed = format!(
            "{:?}",
            extractor.explain(&Prepared::new(&fixture.input, lexicon))
        );
        assert!(!printed.contains("example"), "{}", fixture.name);
        assert!(!printed.contains("leave"), "{}", fixture.name);
    }
}

#[test]
fn fixtures_keep_the_contract() {
    let cases: Vec<Case> = fixtures()
        .into_iter()
        .map(|f| Case {
            name: f.name,
            expected: vec![EntityValue::Unsubscribe {
                targets: f.targets,
                one_click: f.one_click,
                footer_link: None,
            }],
            input: f.input,
        })
        .collect();
    conformance(
        &UnsubscribeExtractor::embedded().expect("embedded tables"),
        &cases,
    );
}
