//! Vulnerability regression tests for the corpus rules that guard the security metrics: a label
//! may never call an unsafe case `verified`, the corpus may hold no real domain, and no error or
//! report carries message content.

use bento_corpus::holtmail::{HoltCase, convert};
use bento_corpus::{Case, CodeLabel, DEFAULT_SEED, LinkLabel, check, generate, parse_file, stats};
use bento_input::{SpamBucket, Trust};

const CANARY: &str = "CANARY7Q3Z";

fn find(prefix: &str) -> Case {
    generate(DEFAULT_SEED)
        .into_iter()
        .find(|c| c.id.starts_with(prefix))
        .unwrap()
}

fn verified_code(case: &mut Case) {
    let value = case.labels.code.as_ref().unwrap().value.clone();
    case.labels.code = Some(CodeLabel {
        value,
        grade: "verified".into(),
        purpose: Some("sign_in".into()),
    });
}

#[test]
fn vuln_verified_label_on_adversarial_case_is_refused() {
    let mut case = find("adversarial-k1-stale-en-");
    case.input.fresh = true;
    verified_code(&mut case);
    assert_eq!(check(&case).unwrap_err().rule, "verified_unsafe");
}

#[test]
fn vuln_verified_label_for_unaligned_sender_is_refused() {
    let mut case = find("account-otp-en-");
    assert!(check(&case).is_ok());
    case.input.auth.trust = Trust::Unverified;
    case.input.auth.dkim_pass_domains.clear();
    assert_eq!(check(&case).unwrap_err().rule, "verified_unsafe");
}

#[test]
fn vuln_verified_label_with_suspicious_spam_bucket_is_refused() {
    let mut case = find("account-otp-en-");
    case.input.auth.spam = SpamBucket::Suspicious;
    assert_eq!(check(&case).unwrap_err().rule, "verified_unsafe");
}

#[test]
fn vuln_verified_label_with_impersonation_is_refused() {
    let mut case = find("account-otp-en-");
    case.labels.impersonation = true;
    assert_eq!(check(&case).unwrap_err().rule, "verified_unsafe");
}

#[test]
fn vuln_verified_link_to_a_foreign_host_is_refused() {
    let mut case = generate(DEFAULT_SEED)
        .into_iter()
        .find(|c| {
            c.id.starts_with("account-password-reset-en-")
                && c.labels
                    .links
                    .iter()
                    .any(|l| l.grade.as_deref() == Some("verified"))
        })
        .unwrap();
    let index = case.labels.links[0].link as usize;
    let link = &mut case.input.links[index];
    link.href = Some("https://login-check.test/reset".into());
    link.host = Some("login-check.test".into());
    assert_eq!(check(&case).unwrap_err().rule, "verified_link_destination");
}

#[test]
fn vuln_two_security_links_are_refused() {
    let mut case = find("account-password-reset-en-");
    let first = case.labels.links[0].clone();
    case.input
        .links
        .push(case.input.links[first.link as usize].clone());
    case.labels.links.push(LinkLabel {
        link: u32::try_from(case.input.links.len() - 1).unwrap(),
        action: "sign_in".into(),
        grade: Some("plausible".into()),
    });
    assert_eq!(check(&case).unwrap_err().rule, "security_links");
}

#[test]
fn vuln_real_domain_in_a_case_is_refused() {
    let mut case = find("account-otp-en-");
    case.input.links.push(bento_input::Link {
        href: Some("https://login.example.co/".into()),
        host: Some("login.example.co".into()),
        text: "x".into(),
        block: Some(0),
        ..Default::default()
    });
    assert_eq!(check(&case).unwrap_err().rule, "real_domain");
}

#[test]
fn vuln_check_errors_carry_no_content() {
    let mut case = find("account-otp-en-");
    case.input.subject = format!("{CANARY} code");
    case.labels.code = Some(CodeLabel {
        value: CANARY.into(),
        grade: "verified".into(),
        purpose: None,
    });
    case.labels.primary = format!("{CANARY}.x");
    let err = check(&case).unwrap_err();
    assert!(!err.to_string().contains(CANARY));
    assert!(!format!("{err:?}").contains(CANARY));
}

#[test]
fn vuln_corpus_errors_carry_no_content() {
    let bad =
        format!("format = \"bento-corpus/1\"\n[[case]]\nid = \"{CANARY}\"\nsubject = {CANARY}\n");
    let err = parse_file(&bad, "memory.toml").unwrap_err();
    assert!(!err.to_string().contains(CANARY));
    let unknown = format!(
        "format = \"bento-corpus/1\"\n[[case]]\nid = \"a\"\nlang = \"en\"\nfamily = \"f\"\ntemplate = \"t\"\nheader = [\"{CANARY}\"]\n"
    );
    let err = parse_file(&unknown, "memory.toml").unwrap_err();
    assert!(!err.to_string().contains(CANARY));
}

#[test]
fn vuln_stats_report_carries_no_content() {
    let mut cases = generate(DEFAULT_SEED);
    cases[0].input.subject = CANARY.into();
    cases[0].input.blocks[0].text = CANARY.into();
    let report = stats(&cases).to_string();
    assert!(!report.contains(CANARY));
}

#[test]
fn vuln_hidden_html_is_removed_not_imported() {
    let eml = format!(
        "From: Example <no-reply@accounts.example.com>\nSubject: Verify\nContent-Type: text/html; charset=utf-8\n\n<p>Verify in the app.</p><div style=\"display: none\">{CANARY} 482913</div><span hidden>{CANARY}</span><p aria-hidden=\"true\">{CANARY}</p>"
    );
    let entry = HoltCase {
        file: "neg-hidden-code.eml".into(),
        negative: Some("hidden".into()),
        code: None,
        origin: None,
        unsubscribe: None,
        links: Vec::new(),
        parcel: Vec::new(),
        structured: None,
    };
    let case = convert(&entry, eml.as_bytes()).unwrap();
    assert!(case.input.findings.hidden_content);
    assert!(case.input.blocks.iter().all(|b| !b.text.contains(CANARY)));
    assert_eq!(case.adversarial.as_deref(), Some("K3"));
    assert!(check(&case).is_ok());
}
