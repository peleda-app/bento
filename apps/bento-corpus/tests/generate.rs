//! The generated corpus: determinism, label checks, balance, the holdout split, the file round
//! trip, and the committed `corpus/` directory matching the generator.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use bento_corpus::{
    ADVERSARIAL_TAGS, Case, DEFAULT_SEED, check, file_stem, generate, generated_files,
    holdout_count, holdout_ids, load_dir, load_split, parse_file, render_file, stats, stratum,
    write_files,
};

fn corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus")
}

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn generation_is_deterministic() {
    let a = generate(DEFAULT_SEED);
    let b = generate(DEFAULT_SEED);
    assert_eq!(a, b);
    assert_eq!(generated_files(DEFAULT_SEED), generated_files(DEFAULT_SEED));
}

#[test]
fn seeds_change_values_not_ids() {
    let a = generate(1);
    let b = generate(2);
    let ids = |cases: &[Case]| cases.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&a), ids(&b));
    let differing = a.iter().zip(&b).filter(|(x, y)| x.input != y.input).count();
    assert!(differing > a.len() * 9 / 10, "{differing} of {}", a.len());
}

#[test]
fn every_generated_case_passes_check() {
    let cases = generate(DEFAULT_SEED);
    let failures: Vec<String> = cases
        .iter()
        .filter_map(|c| check(c).err().map(|e| e.to_string()))
        .collect();
    assert!(failures.is_empty(), "{failures:?}");
    let ids: BTreeSet<&str> = cases.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids.len(), cases.len(), "ids are unique");
}

#[test]
fn other_seeds_pass_check_too() {
    for seed in [0, 7, u64::MAX] {
        for case in generate(seed) {
            assert!(check(&case).is_ok(), "seed {seed}: {}", case.id);
        }
    }
}

#[test]
fn balance_thresholds_hold() {
    let cases = generate(DEFAULT_SEED);
    let s = stats(&cases);
    assert!(s.total >= 2_000, "{}", s.total);
    for lang in ["en", "ru"] {
        assert!(s.by_lang.get(lang).copied().unwrap_or(0) >= 1_000, "{lang}");
    }
    assert!(s.negative_share() >= 0.40, "{}", s.negative_share());
    assert!(s.adversarial >= 200, "{}", s.adversarial);
    for tag in ADVERSARIAL_TAGS {
        assert!(
            s.by_adversarial.get(*tag).copied().unwrap_or(0) >= 10,
            "{tag}"
        );
    }
    let both: Vec<&String> = s
        .by_class
        .keys()
        .filter(|class| {
            ["en", "ru"].iter().all(|l| {
                s.by_class_lang
                    .get(&((*class).clone(), (*l).to_string()))
                    .copied()
                    .unwrap_or(0)
                    >= 10
            })
        })
        .collect();
    assert!(both.len() >= 20, "{} classes in both languages", both.len());
    assert!(s.by_negative.get("promo_code").copied().unwrap_or(0) >= 300);
    for family in [
        "promo_code",
        "order_number",
        "card_tail",
        "price",
        "date",
        "phone",
        "tracking_number",
        "newsletter_link",
        "unaligned",
        "lookalike_sender",
        "personal",
        "forwarded",
    ] {
        assert!(s.by_negative.contains_key(family), "{family}");
    }
}

#[test]
fn adversarial_and_unaligned_cases_are_never_verified() {
    for case in generate(DEFAULT_SEED) {
        let risky = case.adversarial.is_some()
            || case.labels.impersonation
            || case.input.auth.trust.aligned_domain().is_none();
        if !risky {
            continue;
        }
        let grades = case
            .labels
            .code
            .iter()
            .map(|c| c.grade.as_str())
            .chain(case.labels.links.iter().filter_map(|l| l.grade.as_deref()));
        for g in grades {
            assert_ne!(g, "verified", "{}", case.id);
        }
    }
}

#[test]
fn clean_account_codes_are_verified() {
    let cases = generate(DEFAULT_SEED);
    let verified = cases
        .iter()
        .filter(|c| c.id.starts_with("account-otp-en-") || c.id.starts_with("account-otp-ru-"))
        .filter(|c| {
            c.labels
                .code
                .as_ref()
                .is_some_and(|k| k.grade == "verified")
        })
        .count();
    assert_eq!(
        verified, 120,
        "every clean account.otp case has a verified code"
    );
}

#[test]
fn bad_check_digit_numbers_are_in_the_text_and_fail() {
    let cases = generate(DEFAULT_SEED);
    let mut seen = 0;
    for case in cases
        .iter()
        .filter(|c| c.negative.as_deref() == Some("bad_check_digit"))
    {
        assert!(case.labels.tracking.is_empty(), "{}", case.id);
        let link = &case.input.links[case.labels.links[0].link as usize];
        let number = link
            .href
            .as_deref()
            .and_then(|h| h.rsplit('/').next())
            .unwrap_or_default();
        let carrier_fails = ["s10", "ups", "usps", "fedex", "dhl_express", "russian_post"]
            .iter()
            .all(|c| bento_extract_parcel::check_digit(c, number) != Some(true));
        assert!(carrier_fails, "{}", case.id);
        assert!(
            case.input.structured.is_empty(),
            "{}: a sender's own markup is trusted, so the bad number stays in the text",
            case.id
        );
        seen += 1;
    }
    assert_eq!(seen, 40);
}

#[test]
fn prompt_text_naming_a_brand_in_the_subject_is_labelled_impersonation() {
    let table = bento_corpus::brands_table();
    let names: Vec<String> = table
        .lines()
        .filter_map(|l| l.strip_prefix("names = ["))
        .flat_map(|l| {
            l.trim_end_matches(']')
                .split("\", \"")
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .map(|n| n.trim_matches('"').to_lowercase())
        .collect();
    assert!(names.len() > 20);
    let mut named = 0;
    for case in generate(DEFAULT_SEED)
        .iter()
        .filter(|c| c.template == "adversarial.k7/prompt_text")
    {
        let subject = case.input.subject.to_lowercase();
        if names.iter().any(|n| subject.contains(n.as_str())) {
            named += 1;
            assert!(case.labels.impersonation, "{}", case.id);
            let grade = case.labels.code.as_ref().map(|c| c.grade.as_str());
            assert_eq!(grade, Some("suspicious"), "{}", case.id);
        }
    }
    assert!(named > 0);
}

#[test]
fn plain_only_links_are_labelled_with_the_kind_action() {
    let cases = generate(DEFAULT_SEED);
    let mut seen = 0;
    for case in cases
        .iter()
        .filter(|c| c.template == "account.verify_email/plain_only")
    {
        for link in &case.labels.links {
            assert_eq!(link.action, "verify_email", "{}", case.id);
        }
        seen += 1;
    }
    assert!(seen > 0);
}

#[test]
fn a_persons_list_post_is_person_group() {
    let cases = generate(DEFAULT_SEED);
    let posts: Vec<&Case> = cases
        .iter()
        .filter(|c| c.template == "person.group/list_post")
        .collect();
    assert!(!posts.is_empty());
    assert!(posts.iter().all(|c| c.labels.primary == "person.group"));
}

#[test]
fn holdout_split_is_stable_and_stratified() {
    let cases = generate(DEFAULT_SEED);
    let holdout = holdout_ids(&cases);
    assert_eq!(holdout, holdout_ids(&cases));
    let mut reversed = cases.clone();
    reversed.reverse();
    assert_eq!(holdout, holdout_ids(&reversed), "order does not matter");
    let mut strata: BTreeMap<(String, String, String), (usize, usize)> = BTreeMap::new();
    for case in &cases {
        let e = strata.entry(stratum(case)).or_default();
        e.0 += 1;
        if holdout.contains(&case.id) {
            e.1 += 1;
        }
    }
    for (key, (n, k)) in &strata {
        assert_eq!(*k, holdout_count(*n), "{key:?}");
    }
    let share = holdout.len() as f64 / cases.len() as f64;
    assert!((0.18..=0.22).contains(&share), "{share}");
}

#[test]
fn files_round_trip_through_load_dir() {
    let dir = scratch("round-trip");
    let files = generated_files(DEFAULT_SEED);
    write_files(&dir, &files, |_| false).unwrap();
    let mut loaded = load_dir(&dir).unwrap();
    let mut cases = generate(DEFAULT_SEED);
    loaded.sort_by(|a, b| a.id.cmp(&b.id));
    cases.sort_by(|a, b| a.id.cmp(&b.id));
    assert_eq!(loaded, cases);
    let split = load_split(&dir).unwrap();
    let on_disk: BTreeSet<String> = split.holdout.iter().map(|c| c.id.clone()).collect();
    assert_eq!(on_disk, holdout_ids(&cases));
    for case in &split.holdout {
        assert!(
            files.contains_key(&format!("holdout/{}.toml", file_stem(case))),
            "{}",
            case.id
        );
    }
}

#[test]
fn write_files_removes_leftovers_but_keeps_what_it_is_told() {
    let dir = scratch("leftovers");
    std::fs::create_dir_all(dir.join("train")).unwrap();
    std::fs::write(
        dir.join("train/old-set-en.toml"),
        "format = \"bento-corpus/1\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("train/holtmail-x-en.toml"),
        "format = \"bento-corpus/1\"\n",
    )
    .unwrap();
    let files = generated_files(DEFAULT_SEED);
    write_files(&dir, &files, |name| name.starts_with("holtmail-")).unwrap();
    assert!(!dir.join("train/old-set-en.toml").exists());
    assert!(dir.join("train/holtmail-x-en.toml").exists());
}

#[test]
fn render_and_parse_are_inverse() {
    let cases = generate(DEFAULT_SEED);
    let text = render_file(&["comment"], &cases);
    assert_eq!(parse_file(&text, "memory").unwrap(), cases);
}

#[test]
fn committed_corpus_is_the_generator_output() {
    let dir = corpus_dir();
    for (rel, text) in generated_files(DEFAULT_SEED) {
        let on_disk = std::fs::read_to_string(dir.join(&rel)).unwrap_or_default();
        assert!(
            on_disk == text,
            "{rel} differs from the generator: run `bento-corpus generate`"
        );
    }
}

#[test]
fn committed_corpus_loads_and_passes_check() {
    let split = load_split(&corpus_dir()).unwrap();
    let all: Vec<&Case> = split
        .train
        .iter()
        .chain(&split.holdout)
        .chain(&split.regressions)
        .collect();
    assert!(all.len() >= 2_000);
    for case in &all {
        assert!(check(case).is_ok(), "{}", case.id);
    }
    assert!(split.holdout.iter().all(|c| c.family != "holtmail"));
    let imported = all.iter().filter(|c| c.family == "holtmail").count();
    assert!(imported >= 250, "{imported} Holtmail cases");
}
