//! The contract suite on a quiet extractor, the hostile corpus and the position map of `Prepared`.

use bento_extract::testing::{conformance, hostile_corpus};
use bento_extract::{Entity, Extractor, Prepared};

struct Quiet;

impl Extractor for Quiet {
    fn id(&self) -> &'static str {
        "quiet"
    }
    fn version(&self) -> String {
        "1".into()
    }
    fn extract(&self, _: &Prepared<'_>) -> Vec<Entity> {
        Vec::new()
    }
}

#[test]
fn hostile_corpus_verifies() {
    for input in hostile_corpus() {
        assert_eq!(bento_input::verify(&input), Ok(()));
    }
}

#[test]
fn a_quiet_extractor_conforms() {
    conformance(&Quiet, &[]);
}

#[test]
fn prepared_maps_positions_back_to_blocks() {
    let input = bento_extract::testing::message("s", "ab\nＣＤ ef");
    let lexicon = bento_lexicon::Lexicon::embedded().unwrap();
    let p = Prepared::new(&input, lexicon);
    assert_eq!(p.block_at(0), Some(0));
    assert_eq!(p.block_at(2), None);
    assert_eq!(p.block_at(3), Some(1));
    assert_eq!(p.block_range(1), Some((3, 8)));
    assert_eq!(
        p.body_location(3, 5),
        Some(bento_extract::Location::Block {
            block: 1,
            start: 0,
            end: 2
        })
    );
    assert_eq!(p.body_location(1, 4), None);
}
