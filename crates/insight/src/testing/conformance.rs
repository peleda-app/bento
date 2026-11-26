use crate::limits::MAX_ITEMS_PER_EXTRACTOR;
use crate::testing::corpus::{CANARIES, Case, CaseClass, corpus};
use crate::{Extractor, validate_insight};

/// Runs the conformance suite over the whole corpus. Panics with the case name and the broken
/// guarantee on the first violation (never with message content).
pub fn run_conformance(extractor: &dyn Extractor) {
    run_conformance_on(extractor, &corpus());
}

/// Runs the conformance suite over `cases`: an implementation adds its own fixtures this way.
///
/// Checks, for every case: no panic; equal output on a second call (determinism); at most
/// [`MAX_ITEMS_PER_EXTRACTOR`] items; every item passes [`validate_insight`]; no item at all for
/// personal mail; equal `explain` output on a second call, and no canary value in it. Also
/// checks that the id is non-empty lowercase ASCII and the version is non-empty and stable.
pub fn run_conformance_on(extractor: &dyn Extractor, cases: &[Case]) {
    let id = extractor.id();
    assert!(
        !id.is_empty()
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_' || b == b'-'),
        "extractor id must be lowercase ASCII"
    );
    let version = extractor.version();
    assert!(!version.is_empty(), "{id}: empty version");
    assert_eq!(
        version,
        extractor.version(),
        "{id}: version changes between calls"
    );
    for case in cases {
        let view = case.message.view();
        let name = case.name;
        let first = extractor.extract(&view);
        let second = extractor.extract(&view);
        assert_eq!(first, second, "{id}/{name}: not deterministic");
        assert!(
            first.len() <= MAX_ITEMS_PER_EXTRACTOR,
            "{id}/{name}: {} items, more than {MAX_ITEMS_PER_EXTRACTOR}",
            first.len()
        );
        for (i, item) in first.iter().enumerate() {
            if let Err(e) = validate_insight(item) {
                panic!("{id}/{name}: item {i} invalid: {e}");
            }
        }
        if case.class == CaseClass::Personal {
            assert!(first.is_empty(), "{id}/{name}: items on personal mail");
        }
        let explained = extractor.explain(&view);
        assert_eq!(
            explained,
            extractor.explain(&view),
            "{id}/{name}: explain not deterministic"
        );
        let text = format!("{explained:?}");
        for canary in CANARIES {
            assert!(!text.contains(canary), "{id}/{name}: explain leaks content");
        }
        for e in &explained {
            assert_eq!(
                e.extractor, id,
                "{id}/{name}: explain step of another extractor"
            );
        }
    }
}
