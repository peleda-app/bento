//! The analyzer's steps: isolation of extractors and classifiers, refused input, merge, order,
//! caps, the code conflict, the promo rule, construction rules, version and explain.

mod common;

use std::sync::Arc;

use bento_classify::{ClassVote, VoteSource};
use bento_extract::testing::{CANARY, aligned, message};
use bento_extract::{
    AmountRole, Confidence, Entity, EntityKind, EntityValue, LinkAction, Location, Provenance,
    SecurityGrade,
};
use bento_input::{MachineCode, MachineField};
use bento_run::{Analyzer, CODE_CONFLICT, Outcome, RunError, verify_analysis};
use common::*;

fn failed(outcome: &Outcome) -> Vec<String> {
    match outcome {
        Outcome::Partial { failed } => failed.clone(),
        _ => Vec::new(),
    }
}

fn codes(entities: &[Entity]) -> Vec<String> {
    entities
        .iter()
        .filter_map(|e| match &e.value {
            EntityValue::OneTimeCode { code, .. } => Some(code.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn honest_components_give_a_complete_verified_analysis() {
    let input = sign_in_message();
    let analysis = honest_analyzer().analyze(&input);
    assert_eq!(analysis.outcome, Outcome::Complete);
    assert_eq!(analysis.primary.class.as_str(), "account.otp");
    assert_eq!(analysis.language.as_deref(), Some("en"));
    assert_eq!(analysis.entities.len(), 2);
    assert_eq!(analysis.entities[0].kind(), EntityKind::OneTimeCode);
    assert_eq!(analysis.entities[0].grade, Some(SecurityGrade::Verified));
    assert_eq!(analysis.entities[1].grade, Some(SecurityGrade::Verified));
    assert_eq!(verify_analysis(&input, &analysis, taxonomy()), Ok(()));
}

#[test]
fn a_panicking_extractor_loses_its_entities_only() {
    let boom = extractor("boom", |_| panic!("fake extractor refused"));
    let a = analyzer(
        vec![boom, honest_code(), honest_links()],
        vec![honest_classifier()],
    );
    let input = sign_in_message();
    let analysis = a.analyze(&input);
    assert_eq!(failed(&analysis.outcome), vec!["boom:panic"]);
    assert_eq!(codes(&analysis.entities), vec![CODE]);
    assert_eq!(analysis.entities.len(), 2);
    assert_eq!(a.verify(&input, &analysis), Ok(()));
}

#[test]
fn a_lying_extractor_loses_all_its_entities() {
    let liar = extractor("liar", |p| {
        let honest = find(p.input, CODE).map(|at| {
            let mut e = code_entity("liar", CODE, at, Confidence::Likely, 700);
            e.value = EntityValue::Amount {
                minor: 1,
                currency: "EUR".into(),
                role: AmountRole::Total,
            };
            e
        });
        let lie = code_entity(
            "liar",
            "999999",
            Location::Block {
                block: 0,
                start: 0,
                end: 4,
            },
            Confidence::Certain,
            1000,
        );
        honest.into_iter().chain([lie]).collect()
    });
    let a = analyzer(vec![liar, honest_code()], vec![honest_classifier()]);
    let analysis = a.analyze(&sign_in_message());
    assert_eq!(failed(&analysis.outcome), vec!["liar:verify"]);
    assert_eq!(codes(&analysis.entities), vec![CODE]);
    assert!(analysis.entities.iter().all(|e| e.extractor == "code"));
}

#[test]
fn an_overproducing_extractor_loses_all_its_entities() {
    let flood = extractor("flood", |p| {
        (0..17)
            .map(|i| Entity {
                value: EntityValue::Amount {
                    minor: i,
                    currency: "EUR".into(),
                    role: AmountRole::Unknown,
                },
                confidence: Confidence::Possible,
                score: 100,
                grade: None,
                provenance: Provenance::Text,
                location: find(p.input, "Your").unwrap_or(Location::ListHeader),
                evidence: Vec::new(),
                extractor: "flood".into(),
            })
            .collect()
    });
    let a = analyzer(vec![flood, honest_code()], vec![]);
    let analysis = a.analyze(&sign_in_message());
    assert_eq!(failed(&analysis.outcome), vec!["flood:too_many"]);
    assert!(analysis.entities.iter().all(|e| e.extractor == "code"));
}

#[test]
fn an_extractor_that_sets_a_grade_loses_all_its_entities() {
    let grader = extractor("grader", |p| {
        let at = find(p.input, CODE).into_iter();
        at.map(|at| {
            let mut e = code_entity("grader", CODE, at, Confidence::Certain, 1000);
            e.grade = Some(SecurityGrade::Verified);
            e
        })
        .collect()
    });
    let a = analyzer(vec![grader, honest_links()], vec![honest_classifier()]);
    let analysis = a.analyze(&sign_in_message());
    assert_eq!(failed(&analysis.outcome), vec!["grader:graded"]);
    assert!(codes(&analysis.entities).is_empty());
    assert_eq!(analysis.entities.len(), 1);
}

#[test]
fn an_extractor_that_names_another_id_loses_all_its_entities() {
    let impostor = extractor("impostor", |p| {
        find(p.input, CODE)
            .map(|at| code_entity("code", CODE, at, Confidence::Certain, 1000))
            .into_iter()
            .collect()
    });
    let a = analyzer(vec![impostor, honest_links()], vec![honest_classifier()]);
    let analysis = a.analyze(&sign_in_message());
    assert_eq!(failed(&analysis.outcome), vec!["impostor:wrong_id"]);
    assert!(codes(&analysis.entities).is_empty());
}

#[test]
fn a_code_whose_provenance_disagrees_with_its_location_is_dropped() {
    let forger = extractor("forger", |p| {
        find(p.input, CODE)
            .map(|at| {
                let mut e = code_entity("forger", CODE, at, Confidence::Certain, 1000);
                e.provenance = Provenance::MachineHeader;
                e
            })
            .into_iter()
            .collect()
    });
    let a = analyzer(vec![forger], vec![honest_classifier()]);
    let analysis = a.analyze(&sign_in_message());
    assert_eq!(failed(&analysis.outcome), vec!["forger:provenance"]);
    assert!(analysis.entities.is_empty());
}

#[test]
fn a_panicking_classifier_loses_its_votes_only() {
    let boom = classifier("boom", |_, _| panic!("fake classifier refused"));
    let promo = classifier("promo", |_, _| vec![vote("marketing.promotion", 650)]);
    let a = analyzer(vec![honest_code()], vec![boom, promo, honest_classifier()]);
    let analysis = a.analyze(&sign_in_message());
    assert_eq!(failed(&analysis.outcome), vec!["boom:panic"]);
    assert_eq!(analysis.primary.class.as_str(), "account.otp");
    assert_eq!(analysis.secondary.len(), 1);
    assert_eq!(analysis.secondary[0].class.as_str(), "marketing.promotion");
}

#[test]
fn a_classifier_with_bad_votes_loses_them() {
    let loud = classifier("loud", |_, _| vec![vote("marketing.promotion", 2000)]);
    let rude = classifier("rude", |_, _| {
        vec![ClassVote {
            class: class("marketing.promotion"),
            score: 900,
            source: VoteSource::Content,
            reasons: vec!["Not A Rule".into()],
        }]
    });
    let a = analyzer(vec![honest_code()], vec![loud, rude, honest_classifier()]);
    let analysis = a.analyze(&sign_in_message());
    assert_eq!(failed(&analysis.outcome), vec!["loud:votes", "rude:votes"]);
    assert_eq!(analysis.primary.class.as_str(), "account.otp");
    assert!(analysis.secondary.is_empty());
}

#[test]
fn refused_input_gives_a_refused_analysis_and_runs_nothing() {
    let touched = extractor("touched", |_| panic!("must not run"));
    let a = analyzer(vec![touched], vec![honest_classifier()]);
    let mut input = sign_in_message();
    input.subject = "Your code \u{202E}".into();
    let analysis = a.analyze(&input);
    assert_eq!(
        analysis.outcome,
        Outcome::Refused {
            rule: "subject:character".into()
        }
    );
    assert!(analysis.primary.class.is_unknown());
    assert!(analysis.secondary.is_empty());
    assert!(analysis.entities.is_empty());
    assert_eq!(analysis.language, None);
    assert!(matches!(
        verify_analysis(&input, &analysis, taxonomy()),
        Err(RunError::Input(_))
    ));
}

fn amount_at(id: &'static str, block: u32, start: u32, score: u16) -> Entity {
    Entity {
        value: EntityValue::Amount {
            minor: i64::from(start),
            currency: "EUR".into(),
            role: AmountRole::Total,
        },
        confidence: Confidence::Possible,
        score,
        grade: None,
        provenance: Provenance::Text,
        location: Location::Block {
            block,
            start,
            end: start + 1,
        },
        evidence: Vec::new(),
        extractor: id.into(),
    }
}

#[test]
fn entities_are_merged_deduplicated_and_ordered() {
    let first = extractor("first", |p| {
        let mut out = vec![amount_at("first", 0, 2, 300), amount_at("first", 0, 1, 300)];
        out.push(link_entity("first", p.input, 0, LinkAction::Track, 900));
        out
    });
    let second = extractor("second", |p| {
        vec![
            amount_at("second", 0, 1, 300),
            amount_at("second", 0, 3, 700),
            link_entity("second", p.input, 1, LinkAction::SignIn, 500),
        ]
    });
    let mut input = sign_in_message();
    let mut track = input.links[0].clone();
    track.text = "Track".into();
    input.links.insert(0, track);
    let a = analyzer(
        vec![first, second, honest_code()],
        vec![honest_classifier()],
    );
    let analysis = a.analyze(&input);
    assert_eq!(analysis.outcome, Outcome::Complete);
    let shape: Vec<(EntityKind, u16, &str)> = analysis
        .entities
        .iter()
        .map(|e| (e.kind(), e.score, e.extractor.as_str()))
        .collect();
    assert_eq!(
        shape,
        vec![
            (EntityKind::OneTimeCode, 850, "code"),
            (EntityKind::Link, 500, "second"),
            (EntityKind::Link, 900, "first"),
            (EntityKind::Amount, 700, "second"),
            (EntityKind::Amount, 300, "first"),
            (EntityKind::Amount, 300, "first"),
        ]
    );
    assert_eq!(
        analysis.entities[4].location,
        Location::Block {
            block: 0,
            start: 1,
            end: 2
        }
    );
    assert_eq!(a.verify(&input, &analysis), Ok(()));
}

#[test]
fn two_different_codes_at_the_top_give_no_code() {
    let other = extractor("other", |p| {
        vec![code_entity(
            "other",
            "135790",
            find(p.input, "135790").unwrap_or(Location::ListHeader),
            Confidence::Likely,
            850,
        )]
    });
    let input = aligned(
        "bank.example",
        "Your code",
        &format!("Your code is {CODE}\nOr use 135790"),
    );
    let a = analyzer(vec![honest_code(), other], vec![honest_classifier()]);
    let analysis = a.analyze(&input);
    assert_eq!(failed(&analysis.outcome), vec![CODE_CONFLICT]);
    assert!(codes(&analysis.entities).is_empty());
    assert_eq!(a.verify(&input, &analysis), Ok(()));
}

#[test]
fn a_better_code_beats_a_weaker_one() {
    let strong = extractor("strong", |p| {
        vec![code_entity(
            "strong",
            "135790",
            find(p.input, "135790").unwrap_or(Location::ListHeader),
            Confidence::Likely,
            900,
        )]
    });
    let input = aligned(
        "bank.example",
        "Your code",
        &format!("Your code is {CODE}\nOr use 135790"),
    );
    let analysis = analyzer(vec![honest_code(), strong], vec![honest_classifier()]).analyze(&input);
    assert_eq!(analysis.outcome, Outcome::Complete);
    assert_eq!(codes(&analysis.entities), vec!["135790"]);
}

#[test]
fn the_cap_keeps_codes_and_security_links() {
    let fillers: Vec<_> = ["fa", "fb", "fc"]
        .into_iter()
        .enumerate()
        .map(|(n, id)| {
            extractor(id, move |_| {
                (0..16u32)
                    .map(|i| {
                        let k = n as u32 * 16 + i;
                        let mut e = amount_at(id, 0, k % 30, 1000);
                        e.value = EntityValue::Amount {
                            minor: i64::from(k),
                            currency: "EUR".into(),
                            role: AmountRole::Total,
                        };
                        e
                    })
                    .collect()
            })
        })
        .collect();
    let weak_link = extractor("weak", |p| {
        vec![link_entity(
            "weak",
            p.input,
            0,
            LinkAction::PasswordReset,
            1,
        )]
    });
    let mut extractors = fillers;
    extractors.push(weak_link);
    extractors.push(honest_code());
    let input = sign_in_message();
    let a = analyzer(extractors, vec![honest_classifier()]);
    let analysis = a.analyze(&input);
    assert_eq!(analysis.outcome, Outcome::Complete);
    assert_eq!(analysis.entities.len(), 32);
    assert_eq!(analysis.entities[0].kind(), EntityKind::OneTimeCode);
    assert!(analysis.entities[1].is_security());
    assert_eq!(a.verify(&input, &analysis), Ok(()));
}

#[test]
fn marketing_mail_drops_codes_that_are_not_certain() {
    let input = aligned(
        "shop.example",
        "Big sale this weekend",
        &format!("Use code {CODE} for 20% off"),
    );
    let a = honest_analyzer();
    let analysis = a.analyze(&input);
    assert_eq!(analysis.primary.class.as_str(), "marketing.promotion");
    assert!(codes(&analysis.entities).is_empty());
    assert_eq!(a.verify(&input, &analysis), Ok(()));
    let steps = a.explain(&input);
    assert!(
        steps
            .iter()
            .any(|(id, e)| id == "run" && e.rule == "promo_code_dropped")
    );
}

#[test]
fn marketing_mail_keeps_a_certain_code() {
    let mut input = aligned("shop.example", "Big sale and your code", "See you soon");
    input.machine_codes = vec![MachineCode {
        field: MachineField::OneTimeCode,
        code: CODE.into(),
        origin: Some("shop.example".into()),
        covered: true,
    }];
    let machine = extractor("machine", |_| {
        let mut e = code_entity(
            "machine",
            CODE,
            Location::MachineCode { index: 0 },
            Confidence::Certain,
            1000,
        );
        e.provenance = Provenance::MachineHeader;
        vec![e]
    });
    let promo = classifier("promo", |_, _| vec![vote("marketing.promotion", 900)]);
    let a = analyzer(vec![machine], vec![promo]);
    let analysis = a.analyze(&input);
    assert_eq!(analysis.primary.class.as_str(), "marketing.promotion");
    assert_eq!(codes(&analysis.entities), vec![CODE]);
    assert_eq!(analysis.entities[0].grade, Some(SecurityGrade::Plausible));
    assert_eq!(a.verify(&input, &analysis), Ok(()));
}

#[test]
fn construction_refuses_bad_component_lists() {
    let l = lexicon();
    let t = taxonomy();
    let many: Vec<_> = (0..33).map(|_| honest_code()).collect();
    assert_eq!(
        Analyzer::new(many, vec![], l, t).err(),
        Some(RunError::TooManyExtractors)
    );
    let voters: Vec<_> = (0..17).map(|_| honest_classifier()).collect();
    assert_eq!(
        Analyzer::new(vec![], voters, l, t).err(),
        Some(RunError::TooManyClassifiers)
    );
    assert_eq!(
        Analyzer::new(vec![honest_code(), honest_code()], vec![], l, t).err(),
        Some(RunError::DuplicateId)
    );
    let same = classifier("code", |_, _| Vec::new());
    assert_eq!(
        Analyzer::new(vec![honest_code()], vec![same], l, t).err(),
        Some(RunError::DuplicateId)
    );
    for bad in [
        "",
        "Code",
        "has space",
        "run",
        "a-very-long-identifier-over-32-bytes",
    ] {
        let leaked: &'static str = Box::leak(bad.to_string().into_boxed_str());
        assert_eq!(
            Analyzer::new(vec![extractor(leaked, |_| Vec::new())], vec![], l, t).err(),
            Some(RunError::BadId),
            "id rule"
        );
    }
    for bad in ["", "a;b", "a=b", "has space", &"v".repeat(129)] {
        let e: Arc<dyn bento_extract::Extractor> = Arc::new(FakeExtractor {
            id: "versioned",
            version: bad.to_string(),
            f: Box::new(|_| Vec::new()),
            explain_panics: false,
        });
        assert_eq!(
            Analyzer::new(vec![e], vec![], l, t).err(),
            Some(RunError::BadVersion),
            "version rule"
        );
    }
}

struct PanickyVersion;

impl bento_extract::Extractor for PanickyVersion {
    fn id(&self) -> &'static str {
        "panicky"
    }
    fn version(&self) -> String {
        panic!("fake version refused")
    }
    fn extract(&self, _: &bento_extract::Prepared<'_>) -> Vec<Entity> {
        Vec::new()
    }
}

#[test]
fn a_version_that_panics_is_refused() {
    assert_eq!(
        Analyzer::new(
            vec![Arc::new(PanickyVersion)],
            vec![],
            lexicon(),
            taxonomy()
        )
        .err(),
        Some(RunError::BadVersion)
    );
}

#[test]
fn version_names_every_component_in_order() {
    let a = honest_analyzer();
    let v = a.version();
    assert_eq!(v, a.version());
    assert!(v.starts_with(&format!("run={};", bento_run::RUN_ALGORITHM)));
    assert!(v.contains(&format!("lexicon={}", lexicon().version())));
    assert!(v.contains(&format!(
        "taxonomy={}+{}",
        taxonomy().version(),
        taxonomy().fingerprint()
    )));
    let code = v.find(";extract:code=fake-1").expect("code");
    let links = v.find(";extract:links=fake-1").expect("links");
    let rules = v.find(";classify:rules=fake-1").expect("rules");
    assert!(code < links && links < rules);
    let swapped = analyzer(
        vec![honest_links(), honest_code()],
        vec![honest_classifier()],
    );
    assert_ne!(swapped.version(), v);
}

#[test]
fn explain_carries_steps_and_no_content() {
    let mut input = sign_in_message();
    input.subject = format!("{CANARY} sign-in code");
    let shy: Arc<dyn bento_extract::Extractor> = Arc::new(FakeExtractor {
        id: "shy",
        version: "1".into(),
        f: Box::new(|_| Vec::new()),
        explain_panics: true,
    });
    let a = analyzer(
        vec![honest_code(), shy, honest_links()],
        vec![honest_classifier()],
    );
    let steps = a.explain(&input);
    let text = format!("{steps:?}");
    assert!(!text.contains(CANARY), "explain carries content");
    assert!(!text.contains(CODE), "explain carries a value");
    assert!(!text.contains("bank.example"), "explain carries a host");
    assert!(steps.iter().any(|(id, e)| id == "shy" && e.rule == "panic"));
    assert!(
        steps
            .iter()
            .any(|(id, e)| id == "code" && e.rule == "fake:ran")
    );
    assert!(
        steps
            .iter()
            .any(|(id, e)| id == "run" && e.rule == "primary:account.otp")
    );
    let grade = steps
        .iter()
        .find(|(id, e)| id == "run" && e.rule.starts_with("grade:"))
        .expect("grade step");
    assert_eq!(grade.1.skeleton.as_deref(), Some("dddddd"));

    let mut stale = sign_in_message();
    stale.fresh = false;
    let steps = a.explain(&stale);
    assert!(
        steps
            .iter()
            .any(|(id, e)| id == "run" && e.rule == "not_verified:fresh")
    );
    let mut refused = sign_in_message();
    refused.subject = "\u{200B}".into();
    let steps = a.explain(&refused);
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].1.rule, "refused:subject:character");
}

#[test]
fn plain_personal_mail_gives_nothing_to_grade() {
    let a = honest_analyzer();
    for input in bento_extract::testing::personal_mail() {
        let analysis = a.analyze(&input);
        assert_eq!(analysis.outcome, Outcome::Complete);
        assert!(analysis.entities.is_empty());
        assert!(analysis.primary.class.is_unknown());
        assert_eq!(a.verify(&input, &analysis), Ok(()));
    }
    let analysis = a.analyze(&message("Hello", "Just text"));
    assert!(analysis.entities.is_empty());
}
