//! Confidence, provenance, location, evidence and explain output of the recreated fixtures and
//! the added cases.

mod common;

use bento_extract::{Confidence, Entity, Extractor, Location, Prepared, Provenance};
use bento_extract_code::{ALGORITHM, CodeExtractor, ID};
use bento_input::MessageInput;
use bento_lexicon::Lexicon;

fn extract(input: &MessageInput) -> Vec<Entity> {
    let lexicon = Lexicon::embedded().unwrap();
    CodeExtractor::new().extract(&Prepared::new(input, lexicon))
}

fn explain(input: &MessageInput) -> (Vec<String>, String) {
    let lexicon = Lexicon::embedded().unwrap();
    let steps = CodeExtractor::new().explain(&Prepared::new(input, lexicon));
    (
        steps.iter().map(|s| s.rule.clone()).collect(),
        format!("{steps:?}"),
    )
}

fn by_name(name: &str) -> common::Sample {
    common::all()
        .into_iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no case {name}"))
}

#[test]
fn every_case_has_its_confidence_provenance_and_location() {
    for s in common::all() {
        let found = extract(&s.input);
        assert!(found.len() <= 1, "{}", s.name);
        let Some(entity) = found.first() else {
            assert!(s.code.is_none(), "{}: nothing found", s.name);
            continue;
        };
        let location_fits = match entity.provenance {
            Provenance::Text | Provenance::OriginBound => {
                matches!(entity.location, Location::Block { .. })
            }
            Provenance::Subject => matches!(entity.location, Location::Subject { .. }),
            Provenance::MachineHeader => matches!(entity.location, Location::MachineCode { .. }),
            _ => false,
        };
        assert!(
            location_fits,
            "{}: {:?} at {:?}",
            s.name, entity.provenance, entity.location
        );
        assert!(entity.evidence.len() <= 16, "{}", s.name);
        match entity.provenance {
            Provenance::Text | Provenance::Subject => {
                assert!(entity.score < 1000, "{}", s.name);
                assert_ne!(entity.confidence, Confidence::Certain, "{}", s.name);
                let capped = entity.evidence.iter().any(|e| e == "lookalike_present");
                let likely = entity.score >= 600 && !capped;
                let want = if likely {
                    Confidence::Likely
                } else {
                    Confidence::Possible
                };
                assert_eq!(entity.confidence, want, "{}", s.name);
            }
            Provenance::OriginBound => assert_eq!(
                (entity.confidence, entity.score),
                (Confidence::Certain, 1000)
            ),
            _ => {}
        }
        if let Some(expect) = s.expect {
            assert_eq!(entity.confidence, expect.confidence, "{}", s.name);
            assert_eq!(entity.provenance, expect.provenance, "{}", s.name);
        }
    }
}

#[test]
fn machine_header_scores() {
    let covered = extract(&by_name("machine-header-covered").input);
    assert_eq!(
        (covered[0].confidence, covered[0].score),
        (Confidence::Certain, 1000)
    );
    assert_eq!(covered[0].location, Location::MachineCode { index: 0 });
    let uncovered = extract(&by_name("machine-header-uncovered").input);
    assert_eq!(
        (uncovered[0].confidence, uncovered[0].score),
        (Confidence::Likely, 650)
    );
    let wins = extract(&by_name("machine-covered-wins-over-uncovered").input);
    assert_eq!(wins[0].location, Location::MachineCode { index: 1 });
}

#[test]
fn evidence_names_what_fired() {
    let hidden = extract(&by_name("hidden-content-near-code").input);
    assert!(
        hidden[0]
            .evidence
            .iter()
            .any(|e| e == "hidden_content_near_code"),
        "{:?}",
        hidden[0].evidence
    );
    let capped = extract(&by_name("lookalike-present-caps-confidence").input);
    assert!(capped[0].evidence.iter().any(|e| e == "lookalike_present"));
    let plain = extract(&by_name("otp-plain-en").input);
    for name in [
        "heuristic",
        "keyword",
        "alone",
        "early",
        "purpose_sign_in",
        "expiry",
    ] {
        assert!(
            plain[0].evidence.iter().any(|e| e == name),
            "{name} missing in {:?}",
            plain[0].evidence
        );
    }
    let bulk = extract(&by_name("bulk-digits-with-subject-keyword").input);
    assert!(bulk[0].evidence.iter().any(|e| e == "bulk_digits_only"));
    let bound = extract(&by_name("otp-wicg-origin-bound").input);
    assert_eq!(bound[0].evidence, vec!["origin_bound".to_string()]);
}

#[test]
fn subject_and_body_merge_on_the_body() {
    let found = extract(&by_name("otp-subject-and-body-same").input);
    assert_eq!(found.len(), 1);
    assert!(matches!(
        found[0].location,
        Location::Block { block: 1, .. }
    ));
    assert!(found[0].evidence.iter().any(|e| e == "subject"));
}

#[test]
fn explanations_name_their_rules() {
    let expected: &[(&str, &[&str])] = &[
        (
            "otp-near-order-number",
            &[
                "gate:keyword",
                "reference_prefix",
                "candidate",
                "value",
                "outcome:likely",
                "purpose_transaction",
            ],
        ),
        (
            "otp-price-date-phone",
            &["money", "year_near_month", "phone"],
        ),
        ("otp-in-href-only-text", &["in_url", "outcome:all_negative"]),
        ("otp-in-footer", &["footer"]),
        ("otp-hex-color", &["hex_color"]),
        ("otp-newsletter-year", &["year_near_month"]),
        ("otp-tie-two-codes", &["outcome:tie"]),
        ("otp-backup-codes", &["gate:backup_list"]),
        ("otp-promo-code-newsletter", &["gate:no_keyword"]),
        ("otp-barcode-word", &["reference_prefix", "not_code"]),
        ("otp-css-leaked-as-text", &["quantity"]),
        ("fwd-inline-otp", &["forwarded"]),
        ("otp-wicg-origin-bound", &["origin_bound"]),
        ("otp-zh-no-space", &["expiry"]),
        ("neg-card-tail-dots", &["masked_number"]),
        ("neg-card-tail-ending", &["masked_number"]),
        ("neg-time-shape", &["time_shape"]),
        ("neg-date-shape", &["date_shape"]),
        ("neg-date-shape-us", &["date_shape"]),
        ("neg-version-shape", &["version_shape"]),
        ("neg-quantity-percent", &["quantity", "percent"]),
        ("neg-postcode", &["postcode"]),
        ("neg-grouped-digits", &["grouped_digits"]),
        ("neg-cyrillic-lookalike", &["refused:boundary"]),
        ("neg-mathematical-digits", &["refused:lookalike"]),
        ("neg-confusable-letters", &["refused:confusable"]),
        ("neg-promo-en", &["promo_keyword"]),
        ("neg-promo-ru", &["promo_keyword"]),
        ("neg-promo-en-bulk", &["gate:bulk_without_subject_keyword"]),
        ("neg-promo-ru-bulk", &["gate:bulk_without_subject_keyword"]),
        ("neg-list-id", &["gate:list_id"]),
        (
            "neg-bulk-alphanumeric",
            &["gate:bulk_digits_only", "outcome:no_candidate"],
        ),
        ("neg-quoted", &["quoted"]),
        ("neg-only-in-footer", &["footer"]),
        ("neg-machine-conflict", &["machine:conflict"]),
        ("machine-header-covered", &["machine:covered"]),
        (
            "machine-header-uncovered",
            &["machine:uncovered", "purpose_sign_in"],
        ),
        (
            "lookalike-present-caps-confidence",
            &[
                "refused:lookalike",
                "cap:lookalike_present",
                "outcome:possible",
            ],
        ),
    ];
    for (name, rules) in expected {
        let (got, _) = explain(&by_name(name).input);
        for rule in *rules {
            assert!(
                got.iter().any(|g| g == rule),
                "{name}: {rule} missing in {got:?}"
            );
        }
    }
}

#[test]
fn explanations_never_carry_values() {
    for s in common::all() {
        let (_, printed) = explain(&s.input);
        let mut texts: Vec<String> = s.input.blocks.iter().map(|b| b.text.clone()).collect();
        texts.push(s.input.subject.clone());
        for text in texts {
            for run in text.split(|c: char| !c.is_ascii_alphanumeric()) {
                let digits = run.bytes().filter(u8::is_ascii_digit).count();
                if run.len() >= 4 && digits >= 2 {
                    assert!(
                        !printed.contains(run),
                        "{}: a value in the explanation",
                        s.name
                    );
                }
            }
        }
        assert!(
            !printed.contains("example.com"),
            "{}: a host in the explanation",
            s.name
        );
    }
    let (_, printed) = explain(&by_name("otp-near-order-number").input);
    assert!(printed.contains("dddddd"));
}

#[test]
fn version_carries_the_table_and_lexicon_hashes() {
    let version = CodeExtractor::new().version();
    let parts: Vec<&str> = version.split('+').collect();
    assert_eq!(parts.len(), 3, "{version}");
    assert_eq!(parts[0], ALGORITHM);
    assert_eq!(parts[1].len(), 12);
    assert!(parts[1].bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(parts[2], Lexicon::embedded().unwrap().version());
    assert_eq!(CodeExtractor::new().id(), ID);
    assert!(CodeExtractor::try_new().is_ok());
}
