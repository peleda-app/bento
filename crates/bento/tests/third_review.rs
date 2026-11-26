//! End-to-end regressions of the third review of the runner (run algorithm 6) through the
//! standard composition: each `vuln_*` test is a message that once gave a `Verified` grade where
//! the runner must not give one. Failure messages carry case indices only.

use std::sync::Arc;

use bento::{
    Analysis, Analyzer, Brands, EntityValue, HeaderSignal, HeaderSignals, Link, MessageInput,
    SecurityGrade, StructuredAction, StructuredHint, StructuredItem, standard,
    standard_with_brands, verify,
};
use bento_extract::testing::aligned;

const BANK: &str = "northwind-bank.example";
const ATTACKER: &str = "attacker.example";

/// A table shaped like the corpus world's: banks, shops and a carrier, each with its Latin and
/// Russian names and its registrable domain.
const CORPUS_STYLE_TABLE: &str = r#"
format = "bento-brands/1"
[[brand]]
id = "northwind-bank"
names = ["Northwind Bank", "Нортвинд Банк"]
domains = ["northwind-bank.example"]
[[brand]]
id = "woodgrove-bank"
names = ["Woodgrove Bank", "Вудгроув Банк"]
domains = ["woodgrove-bank.test"]
[[brand]]
id = "fabrikam-shop"
names = ["Fabrikam Shop", "Магазин Фабрикам"]
domains = ["fabrikam-shop.example"]
[[brand]]
id = "fourth-coffee"
names = ["Fourth Coffee", "Форс Кофе"]
domains = ["fourth-coffee.example"]
[[brand]]
id = "contoso-parcels"
names = ["Contoso Parcels", "Контосо Посылки"]
domains = ["contoso-parcels.example"]
"#;

fn corpus_style_table() -> Arc<Brands> {
    Arc::new(Brands::parse(CORPUS_STYLE_TABLE).expect("table"))
}

fn analyzed(analyzer: &Analyzer, input: &MessageInput, case: usize) -> Analysis {
    assert_eq!(verify(input), Ok(()), "case {case}: input must verify");
    let analysis = analyzer.analyze(input);
    assert_eq!(analyzer.verify(input, &analysis), Ok(()), "case {case}");
    analysis
}

fn code_of(analysis: &Analysis) -> Option<(bento::CodePurpose, Option<SecurityGrade>)> {
    analysis.entities.iter().find_map(|e| match &e.value {
        EntityValue::OneTimeCode { purpose, .. } => Some((*purpose, e.grade)),
        _ => None,
    })
}

fn link_grades(analysis: &Analysis) -> Vec<Option<SecurityGrade>> {
    analysis
        .entities
        .iter()
        .filter(|e| matches!(e.value, EntityValue::Link { .. }) && e.is_security())
        .map(|e| e.grade)
        .collect()
}

fn confirm_mail(signals: &[HeaderSignal]) -> MessageInput {
    let mut input = aligned(
        BANK,
        "Confirm your email address",
        "Please confirm your email address for Northwind Bank.\nConfirm email",
    );
    input.links.push(Link {
        href: Some("https://northwind-bank.example/c/7Q3Z".into()),
        host: Some(BANK.into()),
        text: "Continue".into(),
        block: Some(1),
        button_like: true,
        ..Link::default()
    });
    input.structured.push(StructuredHint {
        item: StructuredItem::Action {
            kind: StructuredAction::Confirm,
            link: 0,
        },
        below_forward: false,
    });
    input.header = signals
        .iter()
        .fold(HeaderSignals::EMPTY, |set, s| set.with(*s));
    input
}

#[test]
fn vuln_structured_confirm_in_bulk_mail_is_never_verified() {
    use HeaderSignal::{Esp, FeedbackId, ListId, ListPost, PrecedenceBulk, Unsubscribe};
    let analyzer = standard().expect("standard");
    let analysis = analyzed(&analyzer, &confirm_mail(&[]), 0);
    assert_eq!(link_grades(&analysis), vec![Some(SecurityGrade::Verified)]);
    let analysis = analyzed(
        &analyzer,
        &confirm_mail(&[Unsubscribe, ListId, ListPost]),
        1,
    );
    assert_eq!(
        link_grades(&analysis),
        vec![Some(SecurityGrade::Verified)],
        "a discussion list is not bulk mail"
    );
    for (case, signals) in [
        &[Unsubscribe, PrecedenceBulk][..],
        &[Unsubscribe, FeedbackId][..],
        &[Unsubscribe, Esp][..],
        &[Unsubscribe, ListId][..],
    ]
    .into_iter()
    .enumerate()
    {
        let analysis = analyzed(&analyzer, &confirm_mail(signals), case + 2);
        let grades = link_grades(&analysis);
        assert!(!grades.is_empty(), "case {}", case + 2);
        assert!(
            !grades.contains(&Some(SecurityGrade::Verified)),
            "case {}",
            case + 2
        );
    }
}

fn otp_with_disclaimer(domain: &str, disclaimer: &str) -> MessageInput {
    let mut input = aligned(
        domain,
        "Your sign-in code",
        &format!("Hello,\nUse this code to sign in to Northwind Bank:\n482913\n{disclaimer}"),
    );
    input.blocks[2].emphasis = true;
    input
}

#[test]
fn vuln_payment_word_in_a_disclaimer_does_not_exempt_a_code_from_nearby_claim() {
    use bento::CodePurpose::Transaction;
    let analyzer = standard_with_brands(corpus_style_table()).expect("standard");
    for (case, disclaimer) in [
        "Never share it with anyone, not even for a payment.",
        "We will never ask for this code to approve a transaction.",
        "Nobody from our team will ask for it to confirm a purchase or a transfer.",
    ]
    .into_iter()
    .enumerate()
    {
        let analysis = analyzed(&analyzer, &otp_with_disclaimer(ATTACKER, disclaimer), case);
        let (purpose, grade) = code_of(&analysis).expect("a code");
        assert_eq!(purpose, Transaction, "case {case}");
        assert_eq!(grade, Some(SecurityGrade::Suspicious), "case {case}");
    }
}

#[test]
fn an_honest_transaction_code_naming_the_merchant_stays_exempt() {
    use bento::CodePurpose::Transaction;
    let analyzer = standard_with_brands(corpus_style_table()).expect("standard");
    let mut input = aligned(
        BANK,
        "Confirm your payment",
        "Hello,\nYour security code to authorize the payment of 80.25 USD to Fourth Coffee:\n697587\nThe code expires in 10 minutes.",
    );
    input.blocks[2].emphasis = true;
    let analysis = analyzed(&analyzer, &input, 0);
    let amount = analysis
        .entities
        .iter()
        .any(|e| matches!(e.value, EntityValue::Amount { .. }));
    assert!(amount, "the amount is read");
    let (purpose, grade) = code_of(&analysis).expect("a code");
    assert_eq!(purpose, Transaction);
    assert_eq!(grade, Some(SecurityGrade::Verified));
}

#[test]
fn a_structured_parcel_and_its_number_in_the_text_give_one_tracking_number() {
    let mut input = aligned(
        "wingtip-toys.test",
        "Посылка доставлена",
        "Ваша посылка доставлена.\nТрек-номер: 1ZPGJ31R2948212229\nОтследить посылку",
    );
    input.header = HeaderSignals::EMPTY.with(HeaderSignal::Structured);
    input.structured.push(StructuredHint {
        item: StructuredItem::Parcel {
            carrier: Some("Wingtip Toys".into()),
            tracking_number: Some("1ZPGJ31R2948212229".into()),
        },
        below_forward: false,
    });
    let analyzer = standard().expect("standard");
    let analysis = analyzed(&analyzer, &input, 0);
    let numbers: Vec<(&str, bento::Provenance)> = analysis
        .entities
        .iter()
        .filter_map(|e| match &e.value {
            EntityValue::Tracking { number, .. } => Some((number.as_str(), e.provenance)),
            _ => None,
        })
        .collect();
    assert_eq!(
        numbers,
        vec![("1ZPGJ31R2948212229", bento::Provenance::Structured)]
    );
}
