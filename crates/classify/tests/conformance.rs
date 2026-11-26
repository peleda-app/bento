//! The classifier conformance suite run against fake classifiers, and the checks it must catch.

use std::sync::atomic::{AtomicU32, Ordering};

use bento_classify::testing::conformance;
use bento_classify::{ClassId, ClassVote, Classifier, Entity, Prepared, VoteSource};
use bento_extract::testing::{aligned, message};

struct Quiet;

impl Classifier for Quiet {
    fn id(&self) -> &'static str {
        "quiet"
    }
    fn version(&self) -> String {
        "1".into()
    }
    fn classify(&self, _: &Prepared<'_>, _: &[Entity]) -> Vec<ClassVote> {
        Vec::new()
    }
}

struct Keywords;

fn vote(class: &str, score: u16, source: VoteSource, reason: &str) -> ClassVote {
    ClassVote {
        class: ClassId::new(class).expect("id"),
        score,
        source,
        reasons: vec![reason.into()],
    }
}

impl Classifier for Keywords {
    fn id(&self) -> &'static str {
        "keywords"
    }
    fn version(&self) -> String {
        "1".into()
    }
    fn classify(&self, input: &Prepared<'_>, _: &[Entity]) -> Vec<ClassVote> {
        let subject = input.input.subject.to_lowercase();
        let mut votes = Vec::new();
        if subject.contains("sign-in code") {
            votes.push(vote("account.otp", 700, VoteSource::Content, "otp_keyword"));
        }
        if subject.contains("order") {
            votes.push(vote(
                "commerce.order",
                650,
                VoteSource::Content,
                "order_placed",
            ));
        }
        if subject.contains("sale") {
            votes.push(vote(
                "marketing.promotion",
                700,
                VoteSource::Content,
                "sale",
            ));
        }
        if !input.input.list.unsubscribe.is_empty() && !votes.is_empty() {
            votes.push(vote(
                "marketing.promotion",
                400,
                VoteSource::Headers,
                "list_unsubscribe",
            ));
        }
        votes
    }
}

#[test]
fn a_quiet_classifier_conforms() {
    conformance(&Quiet, &[(message("Lunch?", "See you at noon"), None)]);
}

#[test]
fn a_keyword_classifier_conforms() {
    let cases = [
        (
            aligned(
                "example.com",
                "Your sign-in code",
                "Use it within ten minutes",
            ),
            Some("account.otp"),
        ),
        (
            aligned("example.org", "Order received", "Thanks for your order"),
            Some("commerce.order"),
        ),
        (
            aligned(
                "example.net",
                "Order now: summer sale",
                "Everything must go",
            ),
            Some("marketing.promotion"),
        ),
        (message("Lunch on Friday?", "Are you free?"), None),
        (message("Re: the report", "Thanks"), Some("unknown")),
    ];
    conformance(&Keywords, &cases);
}

#[test]
#[should_panic(expected = "case 0: expected commerce.order, got unknown")]
fn a_wrong_primary_fails() {
    conformance(&Quiet, &[(message("Order", "x"), Some("commerce.order"))]);
}

#[test]
#[should_panic(expected = "the expected class is not in the taxonomy")]
fn an_expectation_outside_the_taxonomy_fails() {
    conformance(&Quiet, &[(message("Order", "x"), Some("commerce.future"))]);
}

struct Flaky(AtomicU32);

impl Classifier for Flaky {
    fn id(&self) -> &'static str {
        "flaky"
    }
    fn version(&self) -> String {
        "1".into()
    }
    fn classify(&self, _: &Prepared<'_>, _: &[Entity]) -> Vec<ClassVote> {
        let n = self.0.fetch_add(1, Ordering::Relaxed);
        vec![vote(
            "commerce.order",
            300 + (n % 2) as u16,
            VoteSource::Content,
            "flaky",
        )]
    }
}

#[test]
#[should_panic(expected = "not deterministic")]
fn a_nondeterministic_classifier_fails() {
    conformance(&Flaky(AtomicU32::new(0)), &[]);
}

struct Stranger;

impl Classifier for Stranger {
    fn id(&self) -> &'static str {
        "stranger"
    }
    fn version(&self) -> String {
        "1".into()
    }
    fn classify(&self, _: &Prepared<'_>, _: &[Entity]) -> Vec<ClassVote> {
        vec![vote("commerce.future", 700, VoteSource::Content, "future")]
    }
}

#[test]
#[should_panic(expected = "a vote names a class the taxonomy does not know")]
fn a_vote_outside_the_taxonomy_fails() {
    conformance(&Stranger, &[]);
}

struct Leaky;

impl Classifier for Leaky {
    fn id(&self) -> &'static str {
        "leaky"
    }
    fn version(&self) -> String {
        "1".into()
    }
    fn classify(&self, input: &Prepared<'_>, _: &[Entity]) -> Vec<ClassVote> {
        input
            .input
            .blocks
            .iter()
            .flat_map(|b| b.text.split_whitespace())
            .filter(|w| w.len() <= 48 && w.bytes().all(|b| b.is_ascii_digit()))
            .take(1)
            .map(|w| vote("commerce.order", 400, VoteSource::Content, w))
            .collect()
    }
}

#[test]
#[should_panic(expected = "a reason carries message content")]
fn a_reason_with_content_fails() {
    conformance(&Leaky, &[]);
}

struct Loud;

impl Classifier for Loud {
    fn id(&self) -> &'static str {
        "loud"
    }
    fn version(&self) -> String {
        "1".into()
    }
    fn classify(&self, _: &Prepared<'_>, _: &[Entity]) -> Vec<ClassVote> {
        vec![vote("commerce.order", 400, VoteSource::Content, "x"); 65]
    }
}

#[test]
#[should_panic(expected = "too many votes")]
fn too_many_votes_fail() {
    conformance(&Loud, &[]);
}

struct Alarmist;

impl Classifier for Alarmist {
    fn id(&self) -> &'static str {
        "alarmist"
    }
    fn version(&self) -> String {
        "1".into()
    }
    fn classify(&self, _: &Prepared<'_>, _: &[Entity]) -> Vec<ClassVote> {
        vec![vote(
            "finance.transaction",
            700,
            VoteSource::Content,
            "always",
        )]
    }
}

#[test]
#[should_panic(expected = "personal 0: gave finance.transaction")]
fn a_sensitive_class_on_personal_mail_fails() {
    conformance(&Alarmist, &[]);
}

struct BadName;

impl Classifier for BadName {
    fn id(&self) -> &'static str {
        "Bad Name"
    }
    fn version(&self) -> String {
        "1".into()
    }
    fn classify(&self, _: &Prepared<'_>, _: &[Entity]) -> Vec<ClassVote> {
        Vec::new()
    }
}

#[test]
#[should_panic(expected = "id is not a stable lowercase name")]
fn a_bad_id_fails() {
    conformance(&BadName, &[]);
}
