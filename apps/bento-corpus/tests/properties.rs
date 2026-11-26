//! Property tests: generation is deterministic for any seed, files round-trip any text, and
//! neither `check` nor the Holtmail importer panics on arbitrary input.

use bento_corpus::holtmail::{HoltCase, convert};
use bento_corpus::{Case, CodeLabel, check, generate, parse_file, render_file};
use proptest::prelude::*;

fn sample() -> Case {
    generate(5).swap_remove(0)
}

fn holt(file: String) -> HoltCase {
    HoltCase {
        file,
        negative: None,
        code: None,
        origin: None,
        unsubscribe: None,
        links: Vec::new(),
        parcel: Vec::new(),
        structured: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4))]

    #[test]
    fn any_seed_is_deterministic_and_checked(seed in any::<u64>()) {
        let a = generate(seed);
        prop_assert_eq!(&a, &generate(seed));
        for case in &a {
            prop_assert!(check(case).is_ok(), "{}", case.id);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn files_round_trip_any_text(
        subject in any::<String>(),
        block in any::<String>(),
        primary in any::<String>(),
        value in any::<String>(),
    ) {
        let mut case = sample();
        case.input.subject = subject;
        case.input.blocks[0].text = block;
        case.labels.primary = primary;
        case.labels.code = Some(CodeLabel { value, grade: "plausible".into(), purpose: None });
        let text = render_file(&["any"], std::slice::from_ref(&case));
        let back = parse_file(&text, "memory").unwrap();
        prop_assert_eq!(back, vec![case]);
    }

    #[test]
    fn check_never_panics_on_mutated_labels(
        primary in any::<String>(),
        value in "[A-Za-z0-9 ]{0,12}",
        grade in prop::sample::select(vec!["verified", "plausible", "suspicious", "bogus"]),
        link in 0u32..6,
        action in any::<String>(),
    ) {
        let mut case = sample();
        case.labels.primary = primary;
        case.labels.code = Some(CodeLabel { value, grade: grade.into(), purpose: None });
        case.labels.links.push(bento_corpus::LinkLabel { link, action, grade: None });
        let _ = check(&case);
    }

    #[test]
    fn importer_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..2048), name in "[a-z-]{1,24}") {
        let _ = convert(&holt(format!("{name}.eml")), &bytes);
    }

    #[test]
    fn importer_never_panics_on_mail_like_text(
        subject in any::<String>(),
        body in "(<[a-z/]{1,6}( [a-z]+=\"[^\"]{0,12}\")?>|&[a-z#0-9]{0,6};?|[^<&]{0,20}){0,40}",
        html in any::<bool>(),
    ) {
        let ctype = if html { "text/html" } else { "text/plain" };
        let eml = format!(
            "From: Example <no-reply@accounts.example.com>\nSubject: {subject}\nContent-Type: {ctype}; charset=utf-8\n\n{body}"
        );
        let _ = convert(&holt("otp-fuzz-en.eml".into()), eml.as_bytes());
    }
}
