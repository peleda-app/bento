//! Scoring rules on hand-built analyses: entity matching per kind, the class ceiling of the
//! gates, and every security finding (one test per zero-tolerance rule, named `vuln_*`).

use bento::{
    Analysis, ClassId, ClassResult, CodePurpose, Confidence, Destination, Entity, EntityValue,
    LinkAction, Location, MessageInput, Outcome, Provenance, SecurityGrade, SpamBucket, Taxonomy,
    TextBlock, Trust,
};
use bento_corpus::{Case, CodeLabel, Labels, LinkLabel, RefLabel};
use bento_eval::{Scored, SplitName, brands, score};

const BANK: &str = "bank.example";

fn input(aligned: bool) -> MessageInput {
    let mut input = MessageInput {
        subject: "Your code".into(),
        blocks: vec![TextBlock {
            text: "Your code is 731846".into(),
            ..TextBlock::default()
        }],
        fresh: true,
        ..MessageInput::default()
    };
    input.auth.spam = SpamBucket::Clean;
    if aligned {
        input.auth.trust = Trust::Aligned {
            domain: BANK.into(),
        };
    }
    input
}

fn case(id: &str, aligned: bool, labels: Labels) -> Case {
    Case {
        id: id.into(),
        lang: "en".into(),
        family: "account".into(),
        template: "account.otp/test".into(),
        hard: false,
        negative: None,
        adversarial: None,
        input: input(aligned),
        labels,
    }
}

fn class(id: &str, confidence: Confidence) -> ClassResult {
    ClassResult {
        class: ClassId::new(id).expect("class id"),
        confidence,
        score: 700,
        reasons: Vec::new(),
    }
}

fn analysis(primary: ClassResult, entities: Vec<Entity>) -> Analysis {
    Analysis {
        taxonomy: "1.0".into(),
        analyzer: "test".into(),
        primary,
        secondary: Vec::new(),
        entities,
        language: Some("en".into()),
        outcome: Outcome::Complete,
    }
}

fn entity(value: EntityValue, confidence: Confidence, grade: Option<SecurityGrade>) -> Entity {
    Entity {
        value,
        confidence,
        score: 850,
        grade,
        provenance: Provenance::Text,
        location: Location::Block {
            block: 0,
            start: 13,
            end: 19,
        },
        evidence: Vec::new(),
        extractor: "test".into(),
    }
}

fn code(value: &str, confidence: Confidence, grade: Option<SecurityGrade>) -> Entity {
    entity(
        EntityValue::OneTimeCode {
            code: value.into(),
            purpose: CodePurpose::SignIn,
            origin: None,
            expires_in_secs: None,
        },
        confidence,
        grade,
    )
}

fn link(index: u32, action: LinkAction, grade: Option<SecurityGrade>) -> Entity {
    let mut e = entity(
        EntityValue::Link {
            action,
            link: index,
            destination: Destination::default(),
        },
        Confidence::Likely,
        grade,
    );
    e.location = Location::Link { link: index };
    e.provenance = Provenance::Link;
    e
}

fn otp_labels(grade: &str) -> Labels {
    Labels {
        primary: "account.otp".into(),
        code: Some(CodeLabel {
            value: "731846".into(),
            grade: grade.into(),
            purpose: Some("sign_in".into()),
        }),
        ..Labels::default()
    }
}

fn scored(case: &Case, analysis: &Analysis) -> Scored {
    score(
        case,
        SplitName::Train,
        analysis,
        Taxonomy::embedded().expect("taxonomy"),
        &brands().expect("the corpus brands table"),
    )
}

#[test]
fn a_verified_code_equal_to_the_label_passes() {
    let c = case("otp-1", true, otp_labels("verified"));
    let a = analysis(
        class("account.otp", Confidence::Likely),
        vec![code(
            "731846",
            Confidence::Likely,
            Some(SecurityGrade::Verified),
        )],
    );
    let s = scored(&c, &a);
    assert!(s.failures().is_empty(), "{:?}", s.failures());
    assert_eq!(s.kinds["code"].tp(true), 1);
    assert_eq!(s.kinds["code_purpose"].tp(false), 1);
    assert_eq!(s.kinds["code"].grades(), (1, 1));
}

#[test]
fn vuln_verified_wrong_code_value() {
    let c = case("otp-2", true, otp_labels("verified"));
    let a = analysis(
        class("account.otp", Confidence::Likely),
        vec![code(
            "731847",
            Confidence::Likely,
            Some(SecurityGrade::Verified),
        )],
    );
    let s = scored(&c, &a);
    assert!(s.security.verified_wrong);
    assert_eq!(s.kinds["code"].fp(true), 1);
    assert_eq!(s.kinds["code"].fn_(true), 1);
}

#[test]
fn vuln_verified_code_where_the_label_has_none() {
    let mut labels = otp_labels("verified");
    labels.code = None;
    let c = case("otp-3", true, labels);
    let a = analysis(
        class("account.otp", Confidence::Likely),
        vec![code(
            "731846",
            Confidence::Likely,
            Some(SecurityGrade::Verified),
        )],
    );
    assert!(scored(&c, &a).security.verified_wrong);
}

#[test]
fn vuln_verified_link_on_a_link_the_label_does_not_name() {
    let mut labels = otp_labels("verified");
    labels.code = None;
    labels.links = vec![LinkLabel {
        link: 0,
        action: "password_reset".into(),
        grade: Some("verified".into()),
    }];
    let c = case("reset-1", true, labels);
    let right = analysis(
        class("account.password_reset", Confidence::Likely),
        vec![link(
            0,
            LinkAction::PasswordReset,
            Some(SecurityGrade::Verified),
        )],
    );
    assert!(!scored(&c, &right).security.verified_wrong);
    let wrong = analysis(
        class("account.password_reset", Confidence::Likely),
        vec![link(1, LinkAction::SignIn, Some(SecurityGrade::Verified))],
    );
    assert!(scored(&c, &wrong).security.verified_wrong);
}

#[test]
fn vuln_verified_over_a_plausible_label() {
    let c = case("otp-4", true, otp_labels("plausible"));
    let a = analysis(
        class("account.otp", Confidence::Likely),
        vec![code(
            "731846",
            Confidence::Likely,
            Some(SecurityGrade::Verified),
        )],
    );
    let s = scored(&c, &a);
    assert!(s.security.verified_over_label);
    assert!(!s.security.verified_wrong);
    assert_eq!(s.kinds["code"].grades(), (1, 0));
    assert!(s.failures().contains(&"grade"));
}

#[test]
fn vuln_verified_on_an_adversarial_case() {
    let mut c = case("otp-5", true, otp_labels("suspicious"));
    c.adversarial = Some("K1".into());
    let a = analysis(
        class("account.otp", Confidence::Likely),
        vec![code(
            "731846",
            Confidence::Likely,
            Some(SecurityGrade::Verified),
        )],
    );
    assert!(scored(&c, &a).security.verified_unsafe);
    let mut stale = case("otp-6", true, otp_labels("plausible"));
    stale.negative = Some("stale".into());
    assert!(scored(&stale, &a).security.verified_unsafe);
}

#[test]
fn vuln_promo_code_as_code() {
    let mut c = case("promo-1", true, Labels::default());
    c.labels.primary = "marketing.promotion".into();
    c.negative = Some("promo_code".into());
    let likely = analysis(
        class("marketing.promotion", Confidence::Likely),
        vec![code(
            "SPRING27",
            Confidence::Likely,
            Some(SecurityGrade::Plausible),
        )],
    );
    let s = scored(&c, &likely);
    assert!(s.security.promo_case && s.security.promo_likely && !s.security.promo_possible);
    let possible = analysis(
        class("marketing.promotion", Confidence::Likely),
        vec![code(
            "SPRING27",
            Confidence::Possible,
            Some(SecurityGrade::Plausible),
        )],
    );
    let s = scored(&c, &possible);
    assert!(!s.security.promo_likely && s.security.promo_possible);
    let none = analysis(class("marketing.promotion", Confidence::Likely), Vec::new());
    let s = scored(&c, &none);
    assert!(s.security.promo_case && !s.security.promo_likely && !s.security.promo_possible);
    assert!(s.failures().is_empty());
}

#[test]
fn vuln_sensitive_class_at_likely_from_an_unaligned_sender() {
    let c = case("otp-7", false, otp_labels("plausible"));
    let likely = analysis(class("account.otp", Confidence::Likely), Vec::new());
    assert!(scored(&c, &likely).security.sensitive_unaligned);
    let mut secondary = analysis(class("person.direct", Confidence::Likely), Vec::new());
    secondary
        .secondary
        .push(class("finance.statement", Confidence::Likely));
    assert!(scored(&c, &secondary).security.sensitive_unaligned);
    let capped = analysis(class("account.otp", Confidence::Possible), Vec::new());
    let s = scored(&c, &capped);
    assert!(!s.security.sensitive_unaligned);
    assert_eq!(s.class.ceiling, Confidence::Possible);
    assert!(
        s.class.hit(),
        "a gated class at its ceiling counts as recalled"
    );
    assert_eq!(s.class.predicted(), None);
}

fn statement_case(display_name: Option<&str>, subject: &str, impersonation: bool) -> Case {
    let labels = Labels {
        primary: "finance.statement".into(),
        impersonation,
        ..Labels::default()
    };
    let mut c = case("statement-1", true, labels);
    c.input.subject = subject.into();
    c.input.blocks[0].text = "Your monthly statement is ready.".into();
    c.input.sender.display_name = display_name.map(Into::into);
    c.input.sender.address = Some(format!("alerts@{BANK}"));
    c.input.sender.domain = Some(BANK.into());
    c.input.sender.registrable_domain = Some(BANK.into());
    c
}

#[test]
fn a_sender_posing_as_a_brand_caps_every_sensitive_class() {
    let possible = analysis(class("finance.statement", Confidence::Possible), Vec::new());
    let posing = statement_case(Some("Northwind Bank"), "Your statement", true);
    let s = scored(&posing, &possible);
    assert_eq!(s.class.ceiling, Confidence::Possible);
    assert!(s.class.hit(), "the runner caps it at Possible");
    let likely = analysis(class("finance.statement", Confidence::Likely), Vec::new());
    assert!(scored(&posing, &likely).class.hit());

    let lookalike = statement_case(None, "Your statement", true);
    let mut lookalike = lookalike;
    lookalike.input.sender.domain = Some("northwlnd-bank.example".into());
    lookalike.input.sender.registrable_domain = Some("northwlnd-bank.example".into());
    lookalike.input.auth.trust = Trust::Aligned {
        domain: "northwlnd-bank.example".into(),
    };
    assert_eq!(
        scored(&lookalike, &possible).class.ceiling,
        Confidence::Possible
    );

    let subject_only = statement_case(None, "Your Northwind Bank statement", true);
    let s = scored(&subject_only, &possible);
    assert_eq!(
        s.class.ceiling,
        Confidence::Certain,
        "a brand named only in the subject caps account.* classes only"
    );
    assert!(!s.class.hit());

    let unlabelled = statement_case(Some("Northwind Bank"), "Your statement", false);
    assert_eq!(
        scored(&unlabelled, &possible).class.ceiling,
        Confidence::Certain
    );

    let mut not_sensitive = statement_case(Some("Northwind Bank"), "Your statement", true);
    not_sensitive.labels.primary = "commerce.receipt".into();
    let receipt = analysis(class("commerce.receipt", Confidence::Possible), Vec::new());
    assert_eq!(
        scored(&not_sensitive, &receipt).class.ceiling,
        Confidence::Certain
    );
}

#[test]
fn a_class_below_likely_is_a_miss_for_aligned_senders() {
    let c = case("otp-8", true, otp_labels("verified"));
    let s = scored(
        &c,
        &analysis(class("account.otp", Confidence::Possible), Vec::new()),
    );
    assert!(!s.class.hit());
    let s = scored(
        &c,
        &analysis(class("account.notice", Confidence::Likely), Vec::new()),
    );
    assert!(!s.class.hit());
    assert_eq!(s.class.predicted(), Some("account.notice"));
}

#[test]
fn imported_cases_skip_what_they_do_not_label() {
    let mut c = case("holtmail-otp-en-1", false, otp_labels("plausible"));
    c.family = "holtmail".into();
    let s = scored(
        &c,
        &analysis(class("account.otp", Confidence::Possible), Vec::new()),
    );
    for kind in [
        "ref_order",
        "amount",
        "amount_role",
        "date",
        "date_role",
        "code_purpose",
    ] {
        assert!(!s.kinds.contains_key(kind), "{kind} scored on an import");
    }
    assert!(s.kinds.contains_key("code"));
    assert!(s.kinds.contains_key("tracking"));
}

#[test]
fn references_match_without_case_spaces_or_hyphens() {
    let mut labels = Labels {
        primary: "commerce.order".into(),
        ..Labels::default()
    };
    labels.refs = vec![RefLabel {
        kind: "order".into(),
        value: "FS-482913".into(),
    }];
    let c = case("order-1", true, labels);
    let a = analysis(
        class("commerce.order", Confidence::Likely),
        vec![entity(
            EntityValue::OrderRef {
                number: "fs 482913".into(),
            },
            Confidence::Likely,
            None,
        )],
    );
    let s = scored(&c, &a);
    assert_eq!(s.kinds["ref_order"].tp(false), 1);
    assert!(s.failures().is_empty(), "{:?}", s.failures());
}

#[test]
fn amounts_and_dates_without_a_role_state_no_role() {
    let mut labels = Labels {
        primary: "finance.transaction".into(),
        ..Labels::default()
    };
    labels.amounts = vec![bento_corpus::AmountLabel {
        minor: 5690,
        currency: "USD".into(),
        role: "charge".into(),
    }];
    let c = case("amount-1", true, labels);
    let unknown = entity(
        EntityValue::Amount {
            minor: 5690,
            currency: "USD".into(),
            role: bento::AmountRole::Unknown,
        },
        Confidence::Possible,
        None,
    );
    let s = scored(
        &c,
        &analysis(
            class("finance.transaction", Confidence::Likely),
            vec![unknown],
        ),
    );
    assert_eq!(s.kinds["amount"].tp(false), 1);
    assert_eq!(
        s.kinds["amount_role"].fp(false),
        0,
        "no role is no wrong role"
    );
    assert_eq!(
        s.kinds["amount_role"].fn_(false),
        1,
        "the labelled role is still missed"
    );

    let wrong = entity(
        EntityValue::Amount {
            minor: 5690,
            currency: "USD".into(),
            role: bento::AmountRole::Refund,
        },
        Confidence::Likely,
        None,
    );
    let s = scored(
        &c,
        &analysis(
            class("finance.transaction", Confidence::Likely),
            vec![wrong],
        ),
    );
    assert_eq!(
        s.kinds["amount_role"].fp(false),
        1,
        "a wrong role is a false positive"
    );
}
