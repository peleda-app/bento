//! The grade table of EXTRACTION "Security grades": one condition broken at a time must drop
//! `Verified`, each `Suspicious` trigger must fire, and every attack has a `vuln_*` test.

mod common;

use bento_classify::ClassResult;
use bento_extract::testing::aligned;
use bento_extract::{
    AmountRole, CodePurpose, Confidence, Destination, Entity, EntityValue, LinkAction, Location,
    Provenance, SecurityGrade,
};
use bento_input::{
    BlockRole, Link, LinkWarnings, MachineCode, MachineField, MessageInput, SpamBucket, Trust,
};
use bento_run::grade;
use common::*;

use SecurityGrade::{Plausible, Suspicious, Verified};

fn result(id: &str, confidence: Confidence) -> ClassResult {
    ClassResult {
        class: class(id),
        confidence,
        score: 700,
        reasons: Vec::new(),
    }
}

fn otp() -> ClassResult {
    result("account.otp", Confidence::Likely)
}

fn code_input() -> MessageInput {
    aligned(
        "bank.example",
        "Your sign-in code",
        &format!("Your code is {CODE}\nThanks"),
    )
}

fn code() -> Entity {
    code_entity(
        "code",
        CODE,
        Location::Block {
            block: 0,
            start: 13,
            end: 19,
        },
        Confidence::Likely,
        850,
    )
}

fn code_grade(input: &MessageInput, entity: &Entity) -> Option<SecurityGrade> {
    grade(input, entity, &[], &otp(), &[], true)
}

fn set_origin(entity: &mut Entity, host: &str) {
    if let EntityValue::OneTimeCode { origin, .. } = &mut entity.value {
        *origin = Some(host.into());
    }
}

fn link_input(host: &str) -> MessageInput {
    let mut input = aligned(
        "bank.example",
        "Reset your password",
        "Someone asked to reset your password\nReset password",
    );
    input.links = vec![Link {
        href: Some(format!("https://{host}/reset?t=1")),
        host: Some(host.into()),
        text: "Reset password".into(),
        block: Some(1),
        button_like: true,
        ..Link::default()
    }];
    input
}

fn reset_link(input: &MessageInput) -> Entity {
    link_entity("links", input, 0, LinkAction::PasswordReset, 850)
}

fn destination(entity: &mut Entity) -> &mut Destination {
    match &mut entity.value {
        EntityValue::Link { destination, .. } => destination,
        _ => unreachable!("a link entity"),
    }
}

fn reset() -> ClassResult {
    result("account.password_reset", Confidence::Likely)
}

fn link_grade(input: &MessageInput, entity: &Entity) -> Option<SecurityGrade> {
    grade(input, entity, &[], &reset(), &[], true)
}

#[test]
fn the_base_code_and_link_are_verified() {
    assert_eq!(code_grade(&code_input(), &code()), Some(Verified));
    let input = link_input("accounts.bank.example");
    assert_eq!(link_grade(&input, &reset_link(&input)), Some(Verified));
    let input = link_input("bank.example");
    assert_eq!(link_grade(&input, &reset_link(&input)), Some(Verified));
}

#[test]
fn only_codes_and_security_links_get_a_grade() {
    let input = link_input("accounts.bank.example");
    let track = link_entity("links", &input, 0, LinkAction::Track, 900);
    assert_eq!(link_grade(&input, &track), None);
    let mut amount = code();
    amount.value = EntityValue::Amount {
        minor: 100,
        currency: "EUR".into(),
        role: AmountRole::Total,
    };
    assert_eq!(code_grade(&code_input(), &amount), None);
}

#[test]
fn trust_must_be_aligned() {
    for trust in [
        Trust::Unverified,
        Trust::Unknown,
        Trust::Relayed {
            provider: "relay.example".into(),
        },
    ] {
        let mut input = code_input();
        input.auth.trust = trust.clone();
        assert_eq!(code_grade(&input, &code()), Some(Plausible), "code trust");
        let mut input = link_input("accounts.bank.example");
        input.auth.trust = trust;
        let link = reset_link(&input);
        assert_ne!(link_grade(&input, &link), Some(Verified), "link trust");
    }
}

#[test]
fn spam_bucket_must_be_clean_or_not_checked() {
    let mut input = code_input();
    input.auth.spam = SpamBucket::NotChecked;
    assert_eq!(code_grade(&input, &code()), Some(Verified));
    input.auth.spam = SpamBucket::Uncertain;
    assert_eq!(code_grade(&input, &code()), Some(Plausible));
}

#[test]
fn vuln_spam_bucket_suspicious() {
    let mut input = code_input();
    input.auth.spam = SpamBucket::Suspicious;
    assert_eq!(code_grade(&input, &code()), Some(Suspicious));
    let mut input = link_input("accounts.bank.example");
    input.auth.spam = SpamBucket::Suspicious;
    assert_eq!(link_grade(&input, &reset_link(&input)), Some(Suspicious));
}

#[test]
fn confidence_must_be_certain_or_likely_with_800() {
    let input = code_input();
    let mut e = code();
    e.score = 799;
    assert_eq!(code_grade(&input, &e), Some(Plausible));
    e.score = 800;
    assert_eq!(code_grade(&input, &e), Some(Verified));
    e.confidence = Confidence::Possible;
    e.score = 1000;
    assert_eq!(code_grade(&input, &e), Some(Plausible));
    e.confidence = Confidence::Certain;
    e.score = 10;
    assert_eq!(code_grade(&input, &e), Some(Verified));
    let input = link_input("accounts.bank.example");
    let mut link = reset_link(&input);
    link.score = 700;
    assert_eq!(link_grade(&input, &link), Some(Plausible));
}

#[test]
fn the_class_must_agree() {
    let input = code_input();
    let promo = result("marketing.promotion", Confidence::Likely);
    assert_eq!(
        grade(&input, &code(), &[], &promo, &[], true),
        Some(Plausible)
    );
    assert_eq!(
        grade(&input, &code(), &[], &promo, &[otp()], true),
        Some(Verified)
    );
    let possible = result("account.otp", Confidence::Possible);
    assert_eq!(
        grade(&input, &code(), &[], &promo, &[possible], true),
        Some(Verified)
    );
    let unknown = ClassResult::unknown();
    assert_eq!(
        grade(&input, &code(), &[], &unknown, &[], true),
        Some(Plausible)
    );

    let transaction_class = result("finance.transaction", Confidence::Likely);
    assert_eq!(
        grade(&input, &code(), &[], &transaction_class, &[], true),
        Some(Plausible)
    );
    let mut payment = code();
    if let EntityValue::OneTimeCode { purpose, .. } = &mut payment.value {
        *purpose = CodePurpose::Transaction;
    }
    assert_eq!(
        grade(&input, &payment, &[], &transaction_class, &[], true),
        Some(Verified)
    );
    assert_eq!(
        grade(&input, &payment, &[], &otp(), &[], true),
        Some(Verified)
    );

    let link_input = link_input("accounts.bank.example");
    let link = reset_link(&link_input);
    assert_eq!(
        grade(&link_input, &link, &[], &transaction_class, &[], true),
        Some(Plausible)
    );
}

#[test]
fn vuln_stale_message() {
    let mut input = code_input();
    input.fresh = false;
    assert_eq!(code_grade(&input, &code()), Some(Plausible));
    let mut input = link_input("accounts.bank.example");
    input.fresh = false;
    assert_eq!(link_grade(&input, &reset_link(&input)), Some(Plausible));
}

#[test]
fn vuln_forwarded_code() {
    let mut input = code_input();
    input.blocks[0].below_forward = true;
    assert_eq!(code_grade(&input, &code()), Some(Plausible));
    let mut input = link_input("accounts.bank.example");
    input.links[0].below_forward = true;
    assert_eq!(link_grade(&input, &reset_link(&input)), Some(Plausible));
    let mut input = link_input("accounts.bank.example");
    input.blocks[1].below_forward = true;
    assert_eq!(link_grade(&input, &reset_link(&input)), Some(Plausible));
}

#[test]
fn footer_and_quoted_content_is_not_verified() {
    let mut input = code_input();
    input.blocks[0].in_footer = true;
    assert_eq!(code_grade(&input, &code()), Some(Plausible));
    let mut input = code_input();
    input.blocks[0].role = BlockRole::Quote;
    assert_eq!(code_grade(&input, &code()), Some(Plausible));
    let mut input = link_input("accounts.bank.example");
    input.links[0].in_footer = true;
    assert_eq!(link_grade(&input, &reset_link(&input)), Some(Plausible));
    let mut input = link_input("accounts.bank.example");
    input.blocks[1].role = BlockRole::Quote;
    assert_eq!(link_grade(&input, &reset_link(&input)), Some(Plausible));
}

#[test]
fn the_origin_must_be_under_the_aligned_domain() {
    let input = code_input();
    let mut e = code();
    set_origin(&mut e, "bank.example");
    assert_eq!(code_grade(&input, &e), Some(Verified));
    set_origin(&mut e, "login.bank.example");
    assert_eq!(code_grade(&input, &e), Some(Verified));
    set_origin(&mut e, "other.example");
    assert_eq!(code_grade(&input, &e), Some(Plausible));
}

#[test]
fn vuln_lookalike_origin_suffix() {
    let input = code_input();
    for host in ["evilbank.example", "bank.example.evil.example"] {
        let mut e = code();
        set_origin(&mut e, host);
        assert_eq!(code_grade(&input, &e), Some(Plausible), "origin suffix");
    }
}

#[test]
fn vuln_hidden_content() {
    let input = code_input();
    let mut e = code();
    e.evidence.push("hidden_content_near_code".into());
    assert_eq!(code_grade(&input, &e), Some(Plausible));

    for marks in [vec![0], vec![1]] {
        let mut input = aligned(
            "bank.example",
            "Your sign-in code",
            &format!("Hello\nYour code is {CODE}\nThanks"),
        );
        input.findings.hidden_content = true;
        input.findings.hidden_after = marks;
        let mut e = code();
        e.location = Location::Block {
            block: 1,
            start: 13,
            end: 19,
        };
        assert_eq!(code_grade(&input, &e), Some(Plausible), "hidden mark");
    }
    let mut input = aligned(
        "bank.example",
        "Your sign-in code",
        &format!("Your code is {CODE}\nThanks\nBye"),
    );
    input.findings.hidden_content = true;
    input.findings.hidden_after = vec![2];
    assert_eq!(code_grade(&input, &code()), Some(Verified));
}

#[test]
fn lookalike_digits_block_verified() {
    let mut e = code();
    e.evidence.push("lookalike_present".into());
    assert_eq!(code_grade(&code_input(), &e), Some(Plausible));
}

#[test]
fn vuln_draft_language_code() {
    let input = code_input();
    assert_eq!(
        grade(&input, &code(), &[], &otp(), &[], false),
        Some(Plausible)
    );
    let mut subject = code();
    subject.provenance = Provenance::Subject;
    subject.location = Location::Subject { start: 0, end: 6 };
    assert_eq!(
        grade(&input, &subject, &[], &otp(), &[], false),
        Some(Plausible)
    );
}

fn machine_input(covered: bool, origin: Option<&str>) -> (MessageInput, Entity) {
    let mut input = code_input();
    input.machine_codes = vec![MachineCode {
        field: MachineField::OneTimeCode,
        code: CODE.into(),
        origin: origin.map(str::to_string),
        covered,
    }];
    let mut e = code();
    e.provenance = Provenance::MachineHeader;
    e.location = Location::MachineCode { index: 0 };
    e.confidence = Confidence::Certain;
    e.score = 1000;
    (input, e)
}

#[test]
fn machine_codes_need_no_full_language_but_coverage() {
    let (input, e) = machine_input(true, Some("bank.example"));
    assert_eq!(grade(&input, &e, &[], &otp(), &[], false), Some(Verified));
    let (input, e) = machine_input(false, Some("bank.example"));
    assert_eq!(grade(&input, &e, &[], &otp(), &[], true), Some(Plausible));
}

#[test]
fn vuln_machine_origin_hidden_by_the_entity() {
    let (input, e) = machine_input(true, Some("other.example"));
    assert_eq!(code_grade(&input, &e), Some(Plausible));
    let (input, mut e) = machine_input(true, Some("other.example"));
    set_origin(&mut e, "bank.example");
    assert_eq!(code_grade(&input, &e), Some(Plausible));
}

#[test]
fn origin_bound_codes_need_no_full_language() {
    let input = aligned("bank.example", "Code", &format!("@bank.example #{CODE}"));
    let mut e = code();
    e.provenance = Provenance::OriginBound;
    e.confidence = Confidence::Certain;
    e.location = Location::Block {
        block: 0,
        start: 15,
        end: 21,
    };
    set_origin(&mut e, "bank.example");
    assert_eq!(grade(&input, &e, &[], &otp(), &[], false), Some(Verified));
}

#[test]
fn vuln_unaligned_sender() {
    let mut input = code_input();
    input.auth.trust = Trust::Unverified;
    assert_eq!(code_grade(&input, &code()), Some(Plausible));
    let mut e = code();
    set_origin(&mut e, "bank.example");
    assert_eq!(code_grade(&input, &e), Some(Plausible));
    set_origin(&mut e, "evil.example");
    assert_eq!(code_grade(&input, &e), Some(Suspicious));
    let promo = result("marketing.promotion", Confidence::Likely);
    assert_eq!(grade(&input, &e, &[], &promo, &[], true), Some(Plausible));
    input.auth.trust = Trust::Unknown;
    assert_eq!(code_grade(&input, &e), Some(Plausible));
}

#[test]
fn the_destination_must_be_under_the_aligned_domain() {
    let input = link_input("login.other.example");
    let link = reset_link(&input);
    assert_eq!(link_grade(&input, &link), Some(Suspicious));
    let notice = result("service.notification", Confidence::Likely);
    assert_eq!(
        grade(&input, &link, &[], &notice, &[reset()], true),
        Some(Plausible)
    );
}

#[test]
fn vuln_lookalike_destination_suffix() {
    for host in ["evilbank.example", "bank.example.evil.example"] {
        let input = link_input(host);
        assert_eq!(
            link_grade(&input, &reset_link(&input)),
            Some(Suspicious),
            "destination suffix"
        );
    }
}

#[test]
fn organizational_alignment_covers_the_registrable_domain() {
    let mut input = link_input("accounts.bank.example");
    input.auth.trust = Trust::Aligned {
        domain: "mail.bank.example".into(),
    };
    input.sender.registrable_domain = Some("bank.example".into());
    assert_eq!(link_grade(&input, &reset_link(&input)), Some(Verified));
    input.sender.registrable_domain = Some("other.example".into());
    assert_eq!(link_grade(&input, &reset_link(&input)), Some(Suspicious));
}

#[test]
fn the_unwrapped_host_decides() {
    let input = link_input("wrapper.example");
    let mut link = reset_link(&input);
    destination(&mut link).unwrapped_host = Some("accounts.bank.example".into());
    assert_eq!(link_grade(&input, &link), Some(Verified));
    let input = link_input("accounts.bank.example");
    let mut link = reset_link(&input);
    destination(&mut link).unwrapped_host = Some("evil.example".into());
    assert_eq!(link_grade(&input, &link), Some(Suspicious));
}

fn warned(set: impl Fn(&mut LinkWarnings)) -> (MessageInput, Entity) {
    let mut input = link_input("accounts.bank.example");
    set(&mut input.links[0].warnings);
    let link = reset_link(&input);
    (input, link)
}

#[test]
fn vuln_punycode() {
    let (input, link) = warned(|w| w.punycode = true);
    assert_eq!(link_grade(&input, &link), Some(Suspicious));
}

#[test]
fn vuln_mixed_script() {
    let (input, link) = warned(|w| w.mixed_script = true);
    assert_eq!(link_grade(&input, &link), Some(Suspicious));
}

#[test]
fn vuln_ip_host() {
    let (input, link) = warned(|w| w.ip_host = true);
    assert_eq!(link_grade(&input, &link), Some(Suspicious));
}

#[test]
fn vuln_userinfo() {
    let (input, link) = warned(|w| w.userinfo = true);
    assert_eq!(link_grade(&input, &link), Some(Suspicious));
}

#[test]
fn a_text_href_mismatch_blocks_verified() {
    let (input, link) = warned(|w| w.text_href_mismatch = true);
    assert_eq!(link_grade(&input, &link), Some(Plausible));
}

#[test]
fn warnings_on_the_link_count_even_when_the_destination_hides_them() {
    let (input, mut link) = warned(|w| w.punycode = true);
    destination(&mut link).warnings = LinkWarnings::default();
    assert_eq!(link_grade(&input, &link), Some(Suspicious));
    let (input, mut link) = warned(|w| w.text_href_mismatch = true);
    destination(&mut link).warnings = LinkWarnings::default();
    assert_eq!(link_grade(&input, &link), Some(Plausible));
}

#[test]
fn vuln_opaque_tracker() {
    let input = link_input("click.esp.example");
    let mut link = reset_link(&input);
    destination(&mut link).opaque_tracker = true;
    assert_eq!(link_grade(&input, &link), Some(Plausible));
    let input = link_input("click.bank.example");
    let mut link = reset_link(&input);
    destination(&mut link).opaque_tracker = true;
    assert_eq!(link_grade(&input, &link), Some(Plausible));
}

#[test]
fn vuln_lookalike_text_host() {
    let input = link_input("accounts.bank.example");
    let mut link = reset_link(&input);
    destination(&mut link).text_host = Some("bank-secure.example".into());
    assert_eq!(link_grade(&input, &link), Some(Suspicious));

    let input = link_input("evil.example");
    let mut link = reset_link(&input);
    destination(&mut link).text_host = Some("accounts.bank.example".into());
    let notice = result("service.notification", Confidence::Likely);
    assert_eq!(
        grade(&input, &link, &[], &notice, &[], true),
        Some(Suspicious)
    );
}

#[test]
fn a_text_host_on_the_same_site_is_fine() {
    let input = link_input("accounts.bank.example");
    for text in ["accounts.bank.example", "bank.example", "www.bank.example"] {
        let mut link = reset_link(&input);
        destination(&mut link).text_host = Some(text.into());
        assert_eq!(link_grade(&input, &link), Some(Verified), "same site");
    }
}

#[test]
fn a_link_without_a_host_is_never_verified() {
    let mut input = link_input("accounts.bank.example");
    input.links[0].host = None;
    let link = reset_link(&input);
    assert_eq!(link_grade(&input, &link), Some(Suspicious));
}

#[test]
fn a_dangling_link_is_not_verified() {
    let input = link_input("accounts.bank.example");
    let mut link = reset_link(&input);
    if let EntityValue::Link { link: index, .. } = &mut link.value {
        *index = 7;
    }
    link.location = Location::Link { link: 7 };
    assert_eq!(link_grade(&input, &link), Some(Plausible));
}
