//! The Holtmail `insight-parcel` fixtures of INSIGHTS §15, recreated as `MessageInput`s, and the
//! cases bento adds: each gives exactly its expected tracking number or nothing.

mod common;

use bento_extract::testing::conformance;
use bento_extract::{
    Confidence, Entity, Extractor, Location, Prepared, Provenance, verify_entities,
};
use bento_extract_parcel::ParcelExtractor;
use bento_input::verify;
use bento_lexicon::Lexicon;
use common::{Fixture, bento_fixtures, holtmail_fixtures};

fn extract(fixture: &Fixture) -> Vec<Entity> {
    let lexicon = Lexicon::embedded().unwrap();
    let prepared = Prepared::new(&fixture.input, lexicon);
    ParcelExtractor::new(lexicon).unwrap().extract(&prepared)
}

fn rules(fixture: &Fixture) -> Vec<String> {
    let lexicon = Lexicon::embedded().unwrap();
    let prepared = Prepared::new(&fixture.input, lexicon);
    ParcelExtractor::new(lexicon)
        .unwrap()
        .explain(&prepared)
        .into_iter()
        .map(|s| s.rule)
        .collect()
}

fn fixture(name: &str) -> Fixture {
    holtmail_fixtures()
        .into_iter()
        .chain(bento_fixtures())
        .find(|f| f.name == name)
        .unwrap()
}

#[test]
fn every_fixture_gives_its_number() {
    let all: Vec<Fixture> = holtmail_fixtures()
        .into_iter()
        .chain(bento_fixtures())
        .collect();
    assert_eq!(all.len(), 15);
    for f in &all {
        assert_eq!(verify(&f.input), Ok(()), "{}", f.name);
        let entities = extract(f);
        let values: Vec<_> = entities.iter().map(|e| e.value.clone()).collect();
        assert_eq!(
            values,
            f.expected.clone().into_iter().collect::<Vec<_>>(),
            "{}",
            f.name
        );
        assert_eq!(verify_entities(&f.input, &entities), Ok(()), "{}", f.name);
        for e in &entities {
            assert_eq!(e.provenance, Provenance::Text, "{}", f.name);
            assert_eq!(e.confidence, Confidence::Likely, "{}", f.name);
            assert_eq!(e.score, 850, "{}", f.name);
            assert!(e.grade.is_none(), "{}", f.name);
        }
    }
}

#[test]
fn locations_point_at_the_number_as_written() {
    let ups = extract(&fixture("parcel-ups-valid"));
    assert_eq!(
        ups[0].location,
        Location::Block {
            block: 2,
            start: 0,
            end: 23
        }
    );
    let usps = extract(&fixture("parcel-usps-valid"));
    assert_eq!(
        usps[0].location,
        Location::Block {
            block: 3,
            start: 0,
            end: 27
        }
    );
    let s10 = extract(&fixture("parcel-s10-valid"));
    assert_eq!(
        s10[0].location,
        Location::Block {
            block: 2,
            start: 17,
            end: 34
        }
    );
}

#[test]
fn evidence_names_the_rules_that_fired() {
    let ups = extract(&fixture("parcel-ups-valid"));
    assert_eq!(
        ups[0].evidence,
        ["check_digit", "keyword", "carrier_keyword"]
    );
    let dhl = extract(&fixture("parcel-dhl-express-valid"));
    assert_eq!(
        dhl[0].evidence,
        ["check_digit", "keyword", "carrier_keyword"]
    );
    let s10 = extract(&fixture("parcel-s10-valid"));
    assert_eq!(s10[0].evidence, ["check_digit", "keyword"]);
    let rp = extract(&fixture("parcel-russian-post-valid"));
    assert_eq!(
        rp[0].evidence,
        ["check_digit", "keyword", "carrier_keyword"],
        "the instrumental case of the brand is a carrier word"
    );
}

#[test]
fn negatives_say_why() {
    assert!(rules(&fixture("parcel-s10-bad-check")).contains(&"check_digit".to_string()));
    assert!(!rules(&fixture("parcel-s10-bad-check")).contains(&"chosen".to_string()));
    assert!(rules(&fixture("parcel-forwarded")).contains(&"forwarded".to_string()));
    assert!(rules(&fixture("parcel-no-context")).contains(&"no_evidence".to_string()));
    let phone = rules(&fixture("parcel-phone-number"));
    assert!(phone.contains(&"negative".to_string()), "{phone:?}");
    assert!(phone.contains(&"boundary".to_string()), "{phone:?}");
    assert!(rules(&fixture("parcel-order-number")).contains(&"negative".to_string()));
    assert!(rules(&fixture("parcel-iban")).contains(&"boundary".to_string()));
}

#[test]
fn explanations_name_rules_and_never_values() {
    let lexicon = Lexicon::embedded().unwrap();
    let extractor = ParcelExtractor::new(lexicon).unwrap();
    for f in holtmail_fixtures().into_iter().chain(bento_fixtures()) {
        let prepared = Prepared::new(&f.input, lexicon);
        let printed = format!("{:?}", extractor.explain(&prepared));
        for value in [
            "RA123456785RU",
            "123 456",
            "1Z4E8752A038192654",
            "4E8 752",
            "9400111899223197428497",
            "798530184721",
            "7985 3018",
            "612900348571028",
            "4738291051",
            "14102081078442",
            "3125550186",
            "4111",
            "pochta",
            "example.com",
            "example.org",
        ] {
            assert!(
                !printed.contains(value),
                "{}: a value in the explanation",
                f.name
            );
        }
    }
    let s10 = fixture("parcel-s10-valid");
    let prepared = Prepared::new(&s10.input, lexicon);
    let printed = format!("{:?}", extractor.explain(&prepared));
    assert!(printed.contains("AAdddddddddAA"));
    assert!(printed.contains("tracking number"));
    let all = rules(&s10);
    for rule in ["pattern", "check_digit", "keyword", "chosen"] {
        assert!(all.contains(&rule.to_string()), "{rule} missing in {all:?}");
    }
}

#[test]
fn fixtures_keep_the_contract() {
    let cases: Vec<_> = holtmail_fixtures()
        .iter()
        .chain(bento_fixtures().iter())
        .map(Fixture::case)
        .collect();
    conformance(&ParcelExtractor::embedded().unwrap(), &cases);
}
