//! The Holtmail fixtures and the new cases in detail: scores, entity fields, and explain output
//! that names rules but never the fixture's hosts, URLs or labels.

mod common;

use bento_extract::{Confidence, EntityValue, Extractor, Location, Prepared, Provenance};
use bento_extract_links::LinksExtractor;
use bento_lexicon::Lexicon;

fn prepared(input: &bento_input::MessageInput) -> Prepared<'_> {
    Prepared::new(input, Lexicon::embedded().unwrap())
}

#[test]
fn every_fixture_gives_its_links_and_scores() {
    let extractor = LinksExtractor::new();
    for fixture in common::all() {
        let entities = extractor.extract(&prepared(&fixture.input));
        let values: Vec<&EntityValue> = entities.iter().map(|e| &e.value).collect();
        let expected: Vec<&EntityValue> = fixture.expected.iter().collect();
        assert!(values == expected, "{}: values differ", fixture.name);
        let scores: Vec<u16> = entities.iter().map(|e| e.score).collect();
        assert_eq!(scores, fixture.scores, "{}", fixture.name);
        for entity in &entities {
            let EntityValue::Link { link, .. } = &entity.value else {
                panic!("{}: not a link", fixture.name);
            };
            assert_eq!(
                entity.location,
                Location::Link { link: *link },
                "{}",
                fixture.name
            );
            assert_eq!(entity.provenance, Provenance::Link, "{}", fixture.name);
            assert_eq!(entity.confidence, Confidence::Likely, "{}", fixture.name);
            assert_eq!(entity.grade, None, "{}", fixture.name);
            assert!(!entity.evidence.is_empty(), "{}", fixture.name);
        }
    }
}

#[test]
fn explanations_name_rules_and_never_hosts_or_urls() {
    let extractor = LinksExtractor::new();
    let fixtures = common::all();
    let find = |name: &str| {
        fixtures
            .iter()
            .find(|f| f.name == name)
            .map(|f| &f.input)
            .unwrap()
    };

    let steps = extractor.explain(&prepared(find("link-reset-safelinks")));
    let rules: Vec<&str> = steps.iter().map(|s| s.rule.as_str()).collect();
    for rule in [
        "label",
        "button_like",
        "path_token",
        "first",
        "score",
        "candidates",
        "chosen",
    ] {
        assert!(rules.contains(&rule), "{rule} missing");
    }
    let printed = format!("{steps:?}");
    for value in [
        "example.com",
        "outlook.com",
        "7d41c09e",
        "Reset password",
        "http",
        "Ada",
    ] {
        assert!(
            !printed.contains(value),
            "a fixture value is in the explanation"
        );
    }

    let shop = extractor.explain(&prepared(find("link-newsletter-shop-now")));
    assert!(shop.iter().any(|s| s.rule == "unsubscribe"));
    let printed = format!("{shop:?}");
    assert!(
        !printed.contains("example_store")
            && !printed.contains("7c1d")
            && !printed.contains("instagram")
    );

    let forwarded = extractor.explain(&prepared(find("link-forwarded-below-marker")));
    assert!(forwarded.iter().any(|s| s.rule == "forwarded"));

    let wallet = extractor.explain(&prepared(find("link-wallet-save")));
    assert!(wallet.iter().any(|s| s.rule == "wallet"));
    assert!(!format!("{wallet:?}").contains("pay.google.com"));

    let footer = extractor.explain(&prepared(find("link-footer-only")));
    assert!(footer.iter().any(|s| s.rule == "footer"));

    let tie = extractor.explain(&prepared(find("approve-deny-tie-subject-silent")));
    assert!(tie.iter().any(|s| s.rule == "tie_dropped"));

    let plain = extractor.explain(&prepared(find("plain-text-reset")));
    let rules: Vec<&str> = plain.iter().map(|s| s.rule.as_str()).collect();
    assert!(rules.contains(&"context_label") && rules.contains(&"standalone"));
    assert!(!format!("{plain:?}").contains("4f1a"));

    let image = extractor.explain(&prepared(find("image-only-verify")));
    assert!(image.iter().any(|s| s.rule == "image_only"));

    let removed = extractor.explain(&prepared(find("removed-href")));
    assert!(removed.iter().any(|s| s.rule == "removed"));
}

#[test]
fn explain_describes_the_same_run() {
    let extractor = LinksExtractor::new();
    for fixture in common::all() {
        let p = prepared(&fixture.input);
        let chosen = extractor
            .explain(&p)
            .iter()
            .filter(|s| s.rule == "chosen")
            .count();
        assert_eq!(chosen, extractor.extract(&p).len(), "{}", fixture.name);
    }
}

#[test]
fn the_tie_rule_shows_in_the_evidence() {
    let fixtures = common::new_cases();
    let fixture = fixtures
        .iter()
        .find(|f| f.name == "approve-deny-tie-subject-agrees")
        .unwrap();
    let entities = LinksExtractor::new().extract(&prepared(&fixture.input));
    assert!(entities[0].evidence.iter().any(|e| e == "tie_subject"));
}
