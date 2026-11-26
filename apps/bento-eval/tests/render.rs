//! What the eval prints: reports, the JSON report, the baseline, the snapshot and gate messages
//! never carry message content, and holdout failures are refused without `--reveal` and never
//! show values (`vuln_*`).

use bento::{SpamBucket, TextBlock, Trust};
use bento_corpus::{Case, CodeLabel, Labels, Split, load_split};
use bento_eval::{
    Baseline, RenderError, SplitName, analyzer, default_corpus_dir, gate, render_failures,
    render_report, run, run_with, snapshot,
};

const CANARY: &str = "CANARY7Q3Z";

fn canary_case(id: &str) -> Case {
    let mut input = bento::MessageInput {
        subject: format!("Your {CANARY} verification code"),
        blocks: vec![
            TextBlock {
                text: format!("Your verification code for {CANARY} is:"),
                ..TextBlock::default()
            },
            TextBlock {
                text: "Q7Z3K9".into(),
                emphasis: true,
                alone: true,
                ..TextBlock::default()
            },
        ],
        fresh: true,
        ..bento::MessageInput::default()
    };
    input.auth.trust = Trust::Unverified;
    input.auth.spam = SpamBucket::Clean;
    Case {
        id: id.into(),
        lang: "en".into(),
        family: "account".into(),
        template: "account.otp/canary".into(),
        hard: false,
        negative: None,
        adversarial: None,
        input,
        labels: Labels {
            primary: "account.otp".into(),
            code: Some(CodeLabel {
                value: CANARY.into(),
                grade: "plausible".into(),
                purpose: Some("sign_in".into()),
            }),
            ..Labels::default()
        },
    }
}

fn canary_run() -> bento_eval::Run {
    let split = Split {
        train: vec![canary_case("canary-train-0001")],
        holdout: vec![canary_case("canary-holdout-0001")],
        regressions: Vec::new(),
    };
    run_with(&analyzer().expect("the corpus analyzer"), &split).expect("evaluates")
}

#[test]
fn vuln_holdout_failures_are_refused_without_reveal() {
    let r = canary_run();
    assert_eq!(
        render_failures(&r.scored, SplitName::Holdout, None, false),
        Err(RenderError::HoldoutHidden)
    );
    assert_eq!(
        render_failures(&r.scored, SplitName::Train, Some("nonsense"), false),
        Err(RenderError::UnknownKind)
    );
}

#[test]
fn vuln_holdout_values_are_never_printed() {
    let r = canary_run();
    let revealed = render_failures(&r.scored, SplitName::Holdout, None, true).expect("revealed");
    assert!(revealed.contains("canary-holdout-0001"));
    assert!(!revealed.contains(CANARY));
    assert!(!revealed.contains("Q7Z3K9"));
    let train = render_failures(&r.scored, SplitName::Train, None, false).expect("train");
    assert!(train.contains("canary-train-0001"));
    assert!(
        train.contains(CANARY),
        "train failures show expected values"
    );
}

#[test]
fn vuln_reports_carry_no_content() {
    let r = canary_run();
    for reveal in [false, true] {
        let text = render_report(&r.report, &r.scored, reveal);
        assert!(!text.contains(CANARY));
        assert!(!text.contains("Q7Z3K9"));
        assert_eq!(text.contains("canary-holdout-0001"), reveal);
    }
    let json = serde_json::to_string(&r.report).expect("json");
    assert!(!json.contains(CANARY) && !json.contains("canary-"));
    let baseline = Baseline::of(&r.report).to_json();
    assert!(!baseline.contains(CANARY) && !baseline.contains("canary-"));
    let snap = snapshot(&r.scored);
    assert!(!snap.contains(CANARY) && !snap.contains("Q7Z3K9"));
    let (failures, _) = gate(&r.report, &Baseline::default());
    for f in failures {
        assert!(!f.to_string().contains(CANARY));
    }
}

#[test]
fn vuln_holdout_subjects_never_reach_the_report() {
    let split = load_split(&default_corpus_dir()).expect("the corpus loads");
    let r = run(&default_corpus_dir()).expect("the corpus evaluates");
    let report = render_report(&r.report, &r.scored, true);
    let failures = render_failures(&r.scored, SplitName::Holdout, None, true).expect("revealed");
    for case in &split.holdout {
        let subject = case.input.subject.as_str();
        if subject.chars().count() >= 12 && subject.contains(' ') {
            assert!(
                !report.contains(subject),
                "case {}: subject in report",
                case.id
            );
            assert!(
                !failures.contains(subject),
                "case {}: subject in failures",
                case.id
            );
        }
        if let Some(code) = &case.labels.code {
            assert!(
                !failures.contains(&format!("{} (", code.value)),
                "case {}: code in failures",
                case.id
            );
        }
    }
}

fn explain_output(id: &str) -> (bool, String) {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_bento-eval"))
        .args(["explain", "--id", id])
        .output()
        .expect("bento-eval runs");
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    (out.status.success(), text)
}

#[test]
fn vuln_explain_refuses_holdout_cases() {
    let split = load_split(&default_corpus_dir()).expect("corpus loads");
    let case = split.holdout.first().expect("a holdout case");
    let (ok, text) = explain_output(&case.id);
    assert!(!ok, "holdout cases are never explained");
    assert!(!text.contains(&case.input.subject));
}

#[test]
fn vuln_explain_prints_rule_names_without_content() {
    let split = load_split(&default_corpus_dir()).expect("corpus loads");
    let case = split
        .train
        .iter()
        .find(|c| c.labels.code.is_some() && c.family != "holtmail")
        .expect("a train code case");
    let (ok, text) = explain_output(&case.id);
    assert!(ok);
    assert!(text.contains("vote "), "classifier votes are listed");
    let code = case
        .labels
        .code
        .as_ref()
        .map(|c| c.value.clone())
        .unwrap_or_default();
    assert!(!code.is_empty() && !text.contains(&code), "no code value");
    assert!(!text.contains(&case.input.subject), "no subject");
    for block in &case.input.blocks {
        if block.text.chars().count() > 12 {
            assert!(!text.contains(&block.text), "no body text");
        }
    }
}
