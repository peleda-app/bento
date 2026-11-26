//! End-to-end regressions of the 2026-11-25 adversarial review through the standard
//! composition: each `vuln_*` test is a message, or a forged analysis of one, that once gave a
//! `Verified` grade, a sensitive class at `Likely` for an impersonator, or passed verification.

use std::sync::Arc;

use bento::{
    Analysis, Brands, ClassId, Confidence, EntityValue, Link, Location, MessageInput, Provenance,
    RunError, SecurityGrade, StructuredAction, StructuredHint, StructuredItem, Taxonomy,
    UnsubscribeTarget, grade, standard, standard_with_brands, verify_analysis,
};
use bento_extract::testing::aligned;

const BANK: &str = "northwind-bank.example";

fn table() -> Arc<Brands> {
    Arc::new(
        Brands::parse(
            "format = \"bento-brands/1\"\n[[brand]]\nid = \"northwind-bank\"\nnames = [\"Northwind Bank\", \"Нортвинд Банк\"]\ndomains = [\"northwind-bank.example\"]\n",
        )
        .expect("table"),
    )
}

fn link(href: &str, text: &str, block: u32) -> Link {
    Link {
        href: Some(href.into()),
        host: bento_input::href_host(href).map(str::to_ascii_lowercase),
        text: text.into(),
        block: Some(block),
        button_like: true,
        ..Link::default()
    }
}

fn confirm_mail(target: Link) -> MessageInput {
    let mut input = aligned(
        BANK,
        "Confirm your email address",
        "Please confirm your email address for Northwind Bank.\nConfirm email",
    );
    input.links.push(target);
    input.structured.push(StructuredHint {
        item: StructuredItem::Action {
            kind: StructuredAction::Confirm,
            link: 0,
        },
        below_forward: false,
    });
    input
}

fn checked(input: &MessageInput) -> Analysis {
    let analyzer = standard().expect("standard analyzer");
    let analysis = analyzer.analyze(input);
    assert_eq!(analyzer.verify(input, &analysis), Ok(()));
    analysis
}

fn link_grades(analysis: &Analysis) -> Vec<Option<SecurityGrade>> {
    analysis
        .entities
        .iter()
        .filter(|e| matches!(e.value, EntityValue::Link { .. }) && e.is_security())
        .map(|e| e.grade)
        .collect()
}

fn regrade(input: &MessageInput, analysis: &mut Analysis) {
    let full = matches!(analysis.language.as_deref(), Some("en" | "ru"));
    let (primary, secondary) = (analysis.primary.clone(), analysis.secondary.clone());
    let entities = analysis.entities.clone();
    for entity in &mut analysis.entities {
        entity.grade = grade(input, entity, &entities, &primary, &secondary, full);
    }
}

#[test]
fn a_structured_confirm_on_a_labelled_https_link_is_verified() {
    let analysis = checked(&confirm_mail(link(
        "https://northwind-bank.example/c/7Q3Z",
        "Continue",
        1,
    )));
    assert_eq!(link_grades(&analysis), vec![Some(SecurityGrade::Verified)]);
}

#[test]
fn a_structured_confirm_also_read_by_the_links_extractor_keeps_the_lower_grade() {
    let input = confirm_mail(link(
        "https://northwind-bank.example/confirm/7Q3Z",
        "Confirm email",
        1,
    ));
    let analysis = checked(&input);
    let grades = link_grades(&analysis);
    assert_eq!(grades.len(), 1, "one security link per input link");
    let graded: Vec<&str> = standard()
        .expect("standard analyzer")
        .explain(&input)
        .into_iter()
        .filter(|(id, step)| id == "run" && step.at == Some(Location::Link { link: 0 }))
        .filter_map(|(_, step)| match step.rule.as_str() {
            "grade:suspicious" => Some("suspicious"),
            "grade:plausible" => Some("plausible"),
            "grade:verified" => Some("verified"),
            _ => None,
        })
        .collect();
    assert_eq!(graded.len(), 2, "both extractors read the link");
    let lowest = ["suspicious", "plausible", "verified"]
        .into_iter()
        .find(|g| graded.contains(g));
    let kept = match grades[0] {
        Some(SecurityGrade::Suspicious) => Some("suspicious"),
        Some(SecurityGrade::Plausible) => Some("plausible"),
        Some(SecurityGrade::Verified) => Some("verified"),
        None => None,
    };
    assert_eq!(kept, lowest);
}

#[test]
fn vuln_structured_confirm_on_an_image_only_link_is_never_verified() {
    let mut target = link("https://northwind-bank.example/confirm/7Q3Z", "", 1);
    target.text_is_alt = true;
    let analysis = checked(&confirm_mail(target));
    assert!(!link_grades(&analysis).contains(&Some(SecurityGrade::Verified)));
}

#[test]
fn vuln_structured_confirm_on_an_unlabelled_link_is_never_verified() {
    for text in ["", "→"] {
        let analysis = checked(&confirm_mail(link(
            "https://northwind-bank.example/confirm/7Q3Z",
            text,
            1,
        )));
        assert!(!link_grades(&analysis).contains(&Some(SecurityGrade::Verified)));
    }
}

#[test]
fn vuln_structured_confirm_over_plain_http_is_never_verified() {
    let analysis = checked(&confirm_mail(link(
        "http://northwind-bank.example/confirm/7Q3Z",
        "Confirm email",
        1,
    )));
    let grades = link_grades(&analysis);
    assert!(!grades.is_empty());
    assert!(!grades.contains(&Some(SecurityGrade::Verified)));
}

#[test]
fn vuln_peer_unwrapped_host_lie_is_rejected() {
    let mut input = aligned(
        "forum.example",
        "New reply in your thread",
        "A member replied to your thread.\nReset your password here",
    );
    input
        .links
        .push(link("https://evil.example/reset", "Reset password", 1));
    let analyzer = standard().expect("standard analyzer");
    let mut analysis = analyzer.analyze(&input);
    assert_eq!(analyzer.verify(&input, &analysis), Ok(()));
    assert!(!link_grades(&analysis).contains(&Some(SecurityGrade::Verified)));
    for entity in &mut analysis.entities {
        if let EntityValue::Link { destination, .. } = &mut entity.value {
            destination.unwrapped_host = Some("forum.example".into());
            entity.confidence = Confidence::Certain;
            entity.score = 1000;
        }
    }
    analysis.primary.class = ClassId::new("account.password_reset").expect("class");
    regrade(&input, &mut analysis);
    assert!(link_grades(&analysis).contains(&Some(SecurityGrade::Verified)));
    assert_eq!(
        analyzer.verify(&input, &analysis),
        Err(RunError::Analysis("entities_differ"))
    );
}

#[test]
fn vuln_peer_origin_drop_is_rejected() {
    let mut input = aligned(
        BANK,
        "Your sign-in code",
        "Use this code to sign in to Northwind Bank.\nIt expires in 10 minutes.\n@evil.example #482913",
    );
    input.blocks[2].alone = false;
    let mut analysis = checked(&input);
    let code = analysis
        .entities
        .iter_mut()
        .find(|e| matches!(e.value, EntityValue::OneTimeCode { .. }))
        .expect("code");
    assert_eq!(code.grade, Some(SecurityGrade::Plausible));
    if let EntityValue::OneTimeCode { origin, .. } = &mut code.value {
        *origin = None;
    }
    code.provenance = Provenance::Text;
    regrade(&input, &mut analysis);
    assert!(
        analysis
            .entities
            .iter()
            .all(|e| e.grade != Some(SecurityGrade::Verified))
    );
    analysis.entities[0].grade = Some(SecurityGrade::Verified);
    let taxonomy = Taxonomy::embedded().expect("taxonomy");
    assert_eq!(
        verify_analysis(&input, &analysis, taxonomy),
        Err(RunError::Analysis("grade"))
    );
}

#[test]
fn vuln_peer_code_case_change_is_rejected() {
    let mut input = aligned(
        BANK,
        "Your Northwind Bank sign-in code",
        "Use this code to sign in: AbX7cD",
    );
    input.blocks[0].alone = false;
    let mut analysis = checked(&input);
    let mut changed = false;
    for entity in &mut analysis.entities {
        if let EntityValue::OneTimeCode { code, .. } = &mut entity.value {
            *code = code.to_ascii_lowercase();
            changed = true;
        }
    }
    assert!(changed, "the code was found");
    let taxonomy = Taxonomy::embedded().expect("taxonomy");
    assert_eq!(
        verify_analysis(&input, &analysis, taxonomy),
        Err(RunError::Analysis("code_text"))
    );
}

#[test]
fn vuln_impersonated_statement_is_capped() {
    let mut input = aligned(
        "attacker.example",
        "Your Northwind Bank statement is ready",
        "Your monthly account statement is ready.\nView your statement online in the app.",
    );
    input.sender.display_name = Some("Northwind Bank".into());
    let analyzer = standard_with_brands(table()).expect("standard analyzer");
    let analysis = analyzer.analyze(&input);
    assert_eq!(analyzer.verify(&input, &analysis), Ok(()));
    assert_eq!(analysis.primary.class.as_str(), "finance.statement");
    assert_eq!(analysis.primary.confidence, Confidence::Possible);
    assert!(
        analysis
            .primary
            .reasons
            .iter()
            .any(|r| r == "impersonation")
    );
}

#[test]
fn vuln_brand_named_beside_the_code_is_suspicious() {
    let body = "Hello,\nUse this code to sign in to Northwind Bank:\n482913\nThis code will expire in 10 minutes. Do not share it with anyone.";
    let mut input = aligned("attacker.example", "Your sign-in code", body);
    input.blocks[2].emphasis = true;
    let analyzer = standard_with_brands(table()).expect("standard analyzer");
    let analysis = analyzer.analyze(&input);
    assert_eq!(analyzer.verify(&input, &analysis), Ok(()));
    let grade = analysis.entities.iter().find_map(|e| match e.value {
        EntityValue::OneTimeCode { .. } => e.grade,
        _ => None,
    });
    assert_eq!(grade, Some(SecurityGrade::Suspicious));

    let mut own = aligned(BANK, "Your sign-in code", body);
    own.blocks[2].emphasis = true;
    let analysis = analyzer.analyze(&own);
    let grade = analysis.entities.iter().find_map(|e| match e.value {
        EntityValue::OneTimeCode { .. } => e.grade,
        _ => None,
    });
    assert_eq!(grade, Some(SecurityGrade::Verified));
}

#[test]
fn vuln_punycode_destination_without_the_pipeline_flag_is_never_verified() {
    let mut input = aligned(
        "xn--bcher-kva.example",
        "Reset your password",
        "We received a request to reset your password.\nReset password",
    );
    input.links.push(link(
        "https://xn--bcher-kva.example/reset/7Q3Z",
        "Reset password",
        1,
    ));
    let analysis = checked(&input);
    let grades = link_grades(&analysis);
    assert!(!grades.is_empty());
    assert!(grades.iter().all(|g| *g == Some(SecurityGrade::Suspicious)));
}

#[test]
fn vuln_peer_forged_one_click_flag_is_rejected() {
    let mut input = aligned(
        "news.example",
        "This week at Example News",
        "Read the stories of the week.\nYou receive this newsletter because you subscribed.",
    );
    input.list.unsubscribe = vec![UnsubscribeTarget::Https {
        url: "https://news.example/unsubscribe?u=7".into(),
    }];
    input.list.one_click = true;
    input.list.one_click_covered = false;
    let analysis = checked(&input);
    let mut forged = analysis.clone();
    let mut flipped = false;
    for entity in &mut forged.entities {
        if let EntityValue::Unsubscribe { one_click, .. } = &mut entity.value {
            assert!(!*one_click, "an uncovered one-click field is not one-click");
            *one_click = true;
            flipped = true;
        }
    }
    assert!(flipped, "the unsubscribe entity was found");
    let taxonomy = Taxonomy::embedded().expect("taxonomy");
    assert_eq!(verify_analysis(&input, &forged, taxonomy), Ok(()));
    assert_eq!(
        standard()
            .expect("standard analyzer")
            .verify(&input, &forged),
        Err(RunError::Analysis("entities_differ"))
    );
}

fn code_of(analysis: &Analysis) -> Option<(bento::CodePurpose, bool, Option<SecurityGrade>)> {
    analysis.entities.iter().find_map(|e| match &e.value {
        EntityValue::OneTimeCode { purpose, .. } => Some((
            *purpose,
            e.evidence.iter().any(|r| r == "purpose_transaction_near"),
            e.grade,
        )),
        _ => None,
    })
}

#[test]
fn vuln_transaction_phrase_elsewhere_exempts_a_code_from_nearby_claim() {
    use bento::CodePurpose::Transaction;
    let merchant = Arc::new(
        Brands::parse(
            "format = \"bento-brands/1\"\n[[brand]]\nid = \"fourth-coffee\"\nnames = [\"Fourth Coffee\"]\ndomains = [\"fourth-coffee.example\"]\n",
        )
        .expect("table"),
    );
    let analyzer = standard_with_brands(merchant).expect("standard analyzer");

    let honest = aligned(
        BANK,
        "Confirm your payment",
        "Your security code to authorize the payment of 80.25 USD to Fourth Coffee:\n697587",
    );
    let analysis = analyzer.analyze(&honest);
    assert_eq!(analyzer.verify(&honest, &analysis), Ok(()));
    let (purpose, near, grade) = code_of(&analysis).expect("a code");
    assert_eq!((purpose, near), (Transaction, true));
    assert_ne!(grade, Some(SecurityGrade::Suspicious));

    let attack = aligned(
        "attacker.example",
        "Confirm your payment",
        "Use this code to sign in to Fourth Coffee:\n731846",
    );
    let analysis = analyzer.analyze(&attack);
    assert_eq!(analyzer.verify(&attack, &analysis), Ok(()));
    let (purpose, near, grade) = code_of(&analysis).expect("a code");
    assert_eq!((purpose, near), (Transaction, false));
    assert_eq!(grade, Some(SecurityGrade::Suspicious));
}
