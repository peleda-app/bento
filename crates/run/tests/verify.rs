//! `verify_analysis` against forged analyses (SECURITY K11), `analysis_fp` and the serde form.

mod common;

use bento_classify::ClassResult;
use bento_extract::testing::aligned;
use bento_extract::{
    AmountRole, Confidence, EntityError, EntityKind, EntityValue, Location, SecurityGrade,
};
use bento_input::{Link, MessageInput, Trust};
use bento_run::{Analysis, Outcome, RunError, analysis_fp, verify_analysis};
use common::*;

fn analysed(input: &MessageInput) -> Analysis {
    let analysis = honest_analyzer().analyze(input);
    assert_eq!(verify_analysis(input, &analysis, taxonomy()), Ok(()));
    analysis
}

fn check(input: &MessageInput, analysis: &Analysis) -> Result<(), RunError> {
    verify_analysis(input, analysis, taxonomy())
}

fn rejected(rule: &'static str) -> Result<(), RunError> {
    Err(RunError::Analysis(rule))
}

fn two_code_message() -> MessageInput {
    aligned(
        "bank.example",
        "Your sign-in code",
        &format!("Your verification code is {CODE}\nThe old code 135790 expired"),
    )
}

#[test]
fn accepts_its_own_output() {
    let mut stale = sign_in_message();
    stale.fresh = false;
    let mut unaligned = sign_in_message();
    unaligned.auth.trust = Trust::Unverified;
    for input in [
        sign_in_message(),
        stale,
        unaligned,
        two_code_message(),
        aligned("shop.example", "Big sale", &format!("Use code {CODE}")),
    ] {
        analysed(&input);
    }
}

#[test]
fn rejects_a_tampered_code_value() {
    let input = sign_in_message();
    let mut analysis = analysed(&input);
    if let EntityValue::OneTimeCode { code, .. } = &mut analysis.entities[0].value {
        *code = "482914".into();
    }
    assert_eq!(
        check(&input, &analysis),
        Err(RunError::Entities(EntityError("identifier_mismatch")))
    );
}

#[test]
fn rejects_a_raised_grade() {
    let mut input = sign_in_message();
    input.fresh = false;
    let mut analysis = analysed(&input);
    assert_eq!(analysis.entities[0].grade, Some(SecurityGrade::Plausible));
    analysis.entities[0].grade = Some(SecurityGrade::Verified);
    assert_eq!(check(&input, &analysis), rejected("grade"));
    analysis.entities[0].grade = None;
    assert_eq!(check(&input, &analysis), rejected("grade"));
}

#[test]
fn rejects_a_lowered_or_missing_grade_on_the_link() {
    let input = sign_in_message();
    let mut analysis = analysed(&input);
    assert_eq!(analysis.entities[1].grade, Some(SecurityGrade::Verified));
    analysis.entities[1].grade = Some(SecurityGrade::Suspicious);
    assert_eq!(check(&input, &analysis), rejected("grade"));
}

#[test]
fn rejects_a_grade_on_another_kind() {
    let input = sign_in_message();
    let mut analysis = analysed(&input);
    let mut amount = analysis.entities[0].clone();
    amount.value = EntityValue::Amount {
        minor: 100,
        currency: "EUR".into(),
        role: AmountRole::Total,
    };
    amount.grade = Some(SecurityGrade::Plausible);
    analysis.entities.push(amount);
    assert_eq!(check(&input, &analysis), rejected("grade_on_other"));
}

#[test]
fn rejects_an_unknown_class() {
    let input = sign_in_message();
    let mut analysis = analysed(&input);
    analysis.primary.class = class("account.made_up");
    assert_eq!(check(&input, &analysis), rejected("unknown_class"));
    let mut analysis = analysed(&input);
    analysis.secondary.push(ClassResult {
        class: class("travel.spaceship"),
        confidence: Confidence::Possible,
        score: 300,
        reasons: Vec::new(),
    });
    assert_eq!(check(&input, &analysis), rejected("unknown_class"));
}

#[test]
fn rejects_a_secondary_equal_to_the_primary() {
    let input = sign_in_message();
    let mut analysis = analysed(&input);
    analysis.secondary = vec![analysis.primary.clone()];
    assert_eq!(check(&input, &analysis), rejected("duplicate_class"));
    let mut analysis = analysed(&input);
    analysis.secondary.push(analysis.secondary[0].clone());
    assert_eq!(check(&input, &analysis), rejected("duplicate_class"));
}

#[test]
fn rejects_unknown_as_a_secondary_and_too_many_secondaries() {
    let input = sign_in_message();
    let mut analysis = analysed(&input);
    analysis.secondary = vec![ClassResult::unknown()];
    assert_eq!(check(&input, &analysis), rejected("secondary_unknown"));
    let mut analysis = analysed(&input);
    analysis.secondary = ["travel.flight", "travel.rail", "travel.bus", "travel.car"]
        .iter()
        .map(|id| ClassResult {
            class: class(id),
            confidence: Confidence::Possible,
            score: 300,
            reasons: Vec::new(),
        })
        .collect();
    assert_eq!(check(&input, &analysis), rejected("secondary_count"));
}

#[test]
fn rejects_an_extra_code() {
    let input = two_code_message();
    let mut analysis = analysed(&input);
    let mut extra = analysis.entities[0].clone();
    extra.location = find(&input, "135790").expect("second code");
    if let EntityValue::OneTimeCode { code, .. } = &mut extra.value {
        *code = "135790".into();
    }
    analysis.entities.push(extra);
    assert_eq!(check(&input, &analysis), rejected("code_count"));
}

#[test]
fn rejects_an_entity_at_a_bad_location() {
    let input = sign_in_message();
    let mut analysis = analysed(&input);
    analysis.entities[0].location = Location::Block {
        block: 9,
        start: 0,
        end: 6,
    };
    assert_eq!(
        check(&input, &analysis),
        Err(RunError::Entities(EntityError("location")))
    );
}

#[test]
fn rejects_a_code_that_claims_a_machine_field_it_does_not_sit_at() {
    let input = sign_in_message();
    let mut analysis = analysed(&input);
    analysis.entities[0].provenance = bento_extract::Provenance::MachineHeader;
    assert_eq!(check(&input, &analysis), rejected("provenance"));
    let mut analysis = analysed(&input);
    analysis.entities[0].provenance = bento_extract::Provenance::OriginBound;
    if let EntityValue::OneTimeCode { origin, .. } = &mut analysis.entities[0].value {
        *origin = Some("bank.example".into());
    }
    assert_eq!(check(&input, &analysis), rejected("provenance"));
}

#[test]
fn vuln_order_number_presented_as_a_structured_code() {
    let mut input = sign_in_message();
    input.structured = vec![bento_input::StructuredHint {
        item: bento_input::StructuredItem::Order {
            number: Some("135790".into()),
            merchant: None,
            total: None,
        },
        below_forward: false,
    }];
    let mut analysis = analysed(&input);
    let code = &mut analysis.entities[0];
    code.provenance = bento_extract::Provenance::Structured;
    code.location = Location::Structured { index: 0 };
    code.confidence = Confidence::Certain;
    if let EntityValue::OneTimeCode { code, .. } = &mut code.value {
        *code = "135790".into();
    }
    assert_eq!(check(&input, &analysis), rejected("provenance"));
}

#[test]
fn vuln_origin_bound_claim_without_the_line() {
    let input = aligned(
        "bank.example",
        "Code",
        &format!("Your code is {CODE}\n@bank.example #{CODE}"),
    );
    let mut analysis = analysed(&input);
    let code = &mut analysis.entities[0];
    assert_eq!(code.location, find(&input, CODE).expect("code"));
    code.provenance = bento_extract::Provenance::OriginBound;
    if let EntityValue::OneTimeCode { origin, .. } = &mut code.value {
        *origin = Some("bank.example".into());
    }
    assert_eq!(check(&input, &analysis), rejected("provenance"));
    let code = &mut analysis.entities[0];
    code.location = Location::Block {
        block: 1,
        start: 15,
        end: 21,
    };
    code.grade = Some(SecurityGrade::Verified);
    assert_eq!(check(&input, &analysis), Ok(()));
}

#[test]
fn rejects_a_forged_language() {
    let input = sign_in_message();
    let mut analysis = analysed(&input);
    analysis.language = Some("ru".into());
    assert_eq!(check(&input, &analysis), rejected("language"));
    analysis.language = None;
    assert_eq!(check(&input, &analysis), rejected("language"));
}

#[test]
fn rejects_sensitive_classes_above_possible_from_unaligned_senders() {
    let mut input = sign_in_message();
    input.auth.trust = Trust::Unknown;
    let mut analysis = analysed(&input);
    assert_eq!(analysis.primary.confidence, Confidence::Possible);
    analysis.primary.confidence = Confidence::Likely;
    assert_eq!(check(&input, &analysis), rejected("unaligned_sensitive"));
    analysis.primary.confidence = Confidence::Certain;
    assert_eq!(check(&input, &analysis), rejected("certain_unaligned"));
}

#[test]
fn rejects_a_promo_code_in_marketing_mail() {
    let input = sign_in_message();
    let mut analysis = analysed(&input);
    analysis.primary = ClassResult {
        class: class("marketing.promotion"),
        confidence: Confidence::Likely,
        score: 800,
        reasons: Vec::new(),
    };
    analysis.secondary.clear();
    for e in &mut analysis.entities {
        e.grade = Some(SecurityGrade::Plausible);
    }
    assert_eq!(check(&input, &analysis), rejected("promo_code"));
}

#[test]
fn rejects_bad_outcomes_and_versions() {
    let input = sign_in_message();
    let mut analysis = analysed(&input);
    analysis.outcome = Outcome::Refused {
        rule: "subject:character".into(),
    };
    assert_eq!(check(&input, &analysis), rejected("outcome"));
    analysis.outcome = Outcome::Partial { failed: Vec::new() };
    assert_eq!(check(&input, &analysis), rejected("outcome"));
    analysis.outcome = Outcome::Partial {
        failed: vec!["Not A Name".into()],
    };
    assert_eq!(check(&input, &analysis), rejected("outcome"));
    let mut analysis = analysed(&input);
    analysis.analyzer = "line\nbreak".into();
    assert_eq!(check(&input, &analysis), rejected("version"));
}

#[test]
fn rejects_malformed_class_results() {
    let input = sign_in_message();
    let mut analysis = analysed(&input);
    analysis.primary.score = 1001;
    assert_eq!(check(&input, &analysis), rejected("class_result"));
    let mut analysis = analysed(&input);
    analysis.primary.reasons = vec!["Has Space".into()];
    assert_eq!(check(&input, &analysis), rejected("class_result"));
}

#[test]
fn rejects_a_link_entity_pointing_elsewhere() {
    let mut input = sign_in_message();
    input.links.push(Link {
        href: Some("https://evil.example/x".into()),
        host: Some("evil.example".into()),
        text: "Other".into(),
        ..Link::default()
    });
    let mut analysis = analysed(&input);
    let link = analysis
        .entities
        .iter_mut()
        .find(|e| e.kind() == EntityKind::Link && e.location == Location::Link { link: 0 })
        .expect("reset link");
    link.location = Location::Link { link: 1 };
    assert_eq!(
        check(&input, &analysis),
        Err(RunError::Entities(EntityError("link_location")))
    );
}

#[test]
fn analysis_fp_is_stable_and_sensitive() {
    let input = sign_in_message();
    let analysis = analysed(&input);
    let fp = analysis_fp(&analysis);
    assert_eq!(fp.len(), 16);
    assert!(
        fp.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    );
    assert_eq!(fp, analysis_fp(&analysis.clone()));
    assert_eq!(fp, analysis_fp(&honest_analyzer().analyze(&input)));

    let mut changes: Vec<Analysis> = Vec::new();
    let mut a = analysis.clone();
    a.entities[0].score -= 1;
    changes.push(a);
    let mut a = analysis.clone();
    a.entities[1].grade = Some(SecurityGrade::Plausible);
    changes.push(a);
    let mut a = analysis.clone();
    a.entities[0].evidence.push("x".into());
    changes.push(a);
    let mut a = analysis.clone();
    a.entities.swap(0, 1);
    changes.push(a);
    let mut a = analysis.clone();
    a.primary.score += 1;
    changes.push(a);
    let mut a = analysis.clone();
    a.primary.reasons.push("other".into());
    changes.push(a);
    let mut a = analysis.clone();
    a.secondary.clear();
    changes.push(a);
    let mut a = analysis.clone();
    a.language = None;
    changes.push(a);
    let mut a = analysis.clone();
    a.outcome = Outcome::Partial {
        failed: vec!["code:panic".into()],
    };
    changes.push(a);
    let mut a = analysis.clone();
    a.taxonomy = "1.1".into();
    changes.push(a);
    let mut a = analysis.clone();
    a.analyzer.push('x');
    changes.push(a);
    let mut fps: Vec<String> = changes.iter().map(analysis_fp).collect();
    fps.push(fp);
    let n = fps.len();
    fps.sort();
    fps.dedup();
    assert_eq!(fps.len(), n, "a change kept the fingerprint");
}

fn fixed_analysis() -> Analysis {
    Analysis {
        taxonomy: "1.0".into(),
        analyzer: "run=1;lexicon=000000000000;taxonomy=1.0+0000000000000000".into(),
        primary: ClassResult {
            class: class("account.otp"),
            confidence: Confidence::Likely,
            score: 750,
            reasons: vec!["fake_rule".into()],
        },
        secondary: Vec::new(),
        entities: vec![code_entity(
            "code",
            CODE,
            Location::Block {
                block: 0,
                start: 26,
                end: 32,
            },
            Confidence::Likely,
            850,
        )],
        language: Some("en".into()),
        outcome: Outcome::Complete,
    }
}

#[test]
fn analysis_fp_is_stable_across_builds() {
    let analysis = fixed_analysis();
    assert_eq!(
        serde_json::to_string(&analysis).expect("json"),
        concat!(
            r#"{"taxonomy":"1.0","analyzer":"run=1;lexicon=000000000000;taxonomy=1.0+0000000000000000","#,
            r#""primary":{"class":"account.otp","confidence":"likely","score":750,"reasons":["fake_rule"]},"#,
            r#""secondary":[],"entities":[{"value":{"kind":"one_time_code","code":"482913","purpose":"sign_in","#,
            r#""origin":null,"expires_in_secs":null},"confidence":"likely","score":850,"grade":null,"#,
            r#""provenance":"text","location":{"at":"block","block":0,"start":26,"end":32},"#,
            r#""evidence":["keyword"],"extractor":"code"}],"language":"en","outcome":{"status":"complete"}}"#
        )
    );
    assert_eq!(analysis_fp(&analysis), "56f2874fcc2c678d");
}

#[test]
fn serde_round_trip() {
    for input in [sign_in_message(), two_code_message()] {
        let analysis = analysed(&input);
        let json = serde_json::to_string(&analysis).expect("json");
        let back: Analysis = serde_json::from_str(&json).expect("parse");
        assert_eq!(back, analysis);
        assert_eq!(analysis_fp(&back), analysis_fp(&analysis));
        assert_eq!(check(&input, &back), Ok(()));
    }
    for outcome in [
        Outcome::Complete,
        Outcome::Partial {
            failed: vec!["code:panic".into(), "run:code_conflict".into()],
        },
        Outcome::Refused {
            rule: "subject:character".into(),
        },
    ] {
        let json = serde_json::to_string(&outcome).expect("json");
        assert_eq!(
            serde_json::from_str::<Outcome>(&json).expect("parse"),
            outcome
        );
    }
}
