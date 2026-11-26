//! The contract's conformance suite over every Holtmail fixture and the new cases of EXTRACTION
//! "Links".

mod common;

use bento_extract::Extractor;
use bento_extract::testing::{Case, conformance};
use bento_extract_links::{ALGORITHM, ID, LinksExtractor};
use bento_lexicon::Lexicon;

#[test]
fn conforms() {
    let cases: Vec<Case> = common::all()
        .into_iter()
        .map(|f| Case {
            name: f.name,
            input: f.input,
            expected: f.expected,
        })
        .collect();
    assert_eq!(cases.len(), 13 + 11);
    conformance(&LinksExtractor::new(), &cases);
}

#[test]
fn id_and_version() {
    let extractor = LinksExtractor::try_new().expect("embedded table parses");
    assert_eq!(extractor.id(), ID);
    assert_eq!(ID, "links");
    let version = extractor.version();
    let parts: Vec<&str> = version.split('+').collect();
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0], ALGORITHM);
    assert_eq!(parts[1].len(), 12);
    assert!(parts[1].bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(parts[2], Lexicon::embedded().unwrap().version());
}
