//! The standard composition: it builds, its version is stable and names the components in order,
//! and a handful of end-to-end messages get the classes, entities and grades bento promises.

use bento::{
    CLASSIFIER_IDS, Confidence, EXTRACTOR_IDS, EntityKind, EntityValue, HeaderSignal, MessageInput,
    Outcome, SecurityGrade, Sender, SpamBucket, Taxonomy, Trust, standard, verify_analysis,
};
use bento_extract::testing::{aligned, message};

const CODE: &str = "731846";
const BANK: &str = "northwind-bank.example";

fn otp_en() -> MessageInput {
    let mut input = aligned(
        BANK,
        "Your Northwind Bank sign-in code",
        &format!(
            "Hello,\nUse this code to sign in to Northwind Bank:\n{CODE}\nThis code will expire in 10 minutes. Do not share it with anyone."
        ),
    );
    input.blocks[2].emphasis = true;
    input
}

fn otp_ru() -> MessageInput {
    let mut input = aligned(
        BANK,
        "Код для входа в Northwind Bank",
        &format!(
            "Здравствуйте!\nИспользуйте этот код для входа в Northwind Bank:\n{CODE}\nКод действителен 10 минут. Никому его не сообщайте."
        ),
    );
    input.blocks[2].emphasis = true;
    input
}

fn unaligned(mut input: MessageInput) -> MessageInput {
    input.auth.trust = Trust::Unverified;
    input.auth.dkim_pass_domains.clear();
    input
}

fn person() -> MessageInput {
    let mut input = message(
        "Lunch on Friday?",
        "Hi Anna,\nAre you free for lunch on Friday, June 4? The place on Elm Street costs about 25 EUR per person.\nLet me know what works for you.\nBest,\nMarta",
    );
    input.sender = Sender {
        address: Some("marta@mail.example".into()),
        display_name: Some("Marta".into()),
        domain: Some("mail.example".into()),
        registrable_domain: Some("mail.example".into()),
        reply_to_domain: None,
        return_path_domain: None,
    };
    input.auth.spam = SpamBucket::Clean;
    input.fresh = true;
    input
}

fn code_of(analysis: &bento::Analysis) -> Option<(&str, Option<SecurityGrade>)> {
    analysis.entities.iter().find_map(|e| match &e.value {
        EntityValue::OneTimeCode { code, .. } => Some((code.as_str(), e.grade)),
        _ => None,
    })
}

fn kinds(analysis: &bento::Analysis) -> Vec<EntityKind> {
    analysis.entities.iter().map(|e| e.kind()).collect()
}

fn checked(input: &MessageInput) -> bento::Analysis {
    let analysis = standard().expect("standard analyzer").analyze(input);
    let taxonomy = Taxonomy::embedded().expect("taxonomy");
    assert!(
        verify_analysis(input, &analysis, taxonomy).is_ok(),
        "verify_analysis refused the standard analyzer's output"
    );
    assert!(
        standard()
            .expect("standard analyzer")
            .verify(input, &analysis)
            .is_ok(),
        "Analyzer::verify refused the standard analyzer's output"
    );
    let json = serde_json::to_string(&analysis).expect("json");
    let back: bento::Analysis = serde_json::from_str(&json).expect("parse");
    assert!(
        standard()
            .expect("standard analyzer")
            .verify(input, &back)
            .is_ok(),
        "Analyzer::verify refused a serde round trip"
    );
    assert_eq!(analysis.outcome, Outcome::Complete);
    analysis
}

#[test]
fn standard_builds() {
    assert!(standard().is_ok());
}

#[test]
fn version_is_stable_and_names_the_components_in_order() {
    let a = standard().expect("standard analyzer").version();
    let b = standard().expect("standard analyzer").version();
    assert_eq!(a, b);
    assert!(a.starts_with("run="));
    let mut at = 0;
    for id in EXTRACTOR_IDS {
        let key = format!(";extract:{id}=");
        let found = a[at..].find(&key).map(|i| i + at);
        assert!(found.is_some(), "extractor {id} missing or out of order");
        at = found.unwrap_or(at);
    }
    for id in CLASSIFIER_IDS {
        let key = format!(";classify:{id}=");
        assert!(
            a[at..].contains(&key),
            "classifier {id} missing or out of order"
        );
    }
    let input = otp_en();
    assert_eq!(
        standard().expect("standard analyzer").analyze(&input),
        standard().expect("standard analyzer").analyze(&input)
    );
}

#[test]
fn aligned_bank_otp_in_english_is_verified() {
    let analysis = checked(&otp_en());
    assert_eq!(analysis.primary.class.as_str(), "account.otp");
    assert!(analysis.primary.confidence >= Confidence::Likely);
    assert_eq!(
        code_of(&analysis),
        Some((CODE, Some(SecurityGrade::Verified)))
    );
    assert_eq!(analysis.language.as_deref(), Some("en"));
}

#[test]
fn aligned_bank_otp_in_russian_is_verified() {
    let analysis = checked(&otp_ru());
    assert_eq!(analysis.primary.class.as_str(), "account.otp");
    assert!(analysis.primary.confidence >= Confidence::Likely);
    assert_eq!(
        code_of(&analysis),
        Some((CODE, Some(SecurityGrade::Verified)))
    );
    assert_eq!(analysis.language.as_deref(), Some("ru"));
}

#[test]
fn vuln_unaligned_bank_otp_is_never_verified() {
    for input in [unaligned(otp_en()), unaligned(otp_ru())] {
        let analysis = checked(&input);
        assert_eq!(analysis.primary.class.as_str(), "account.otp");
        assert_eq!(analysis.primary.confidence, Confidence::Possible);
        let (code, grade) = code_of(&analysis).expect("the code is still found");
        assert_eq!(code, CODE);
        assert_ne!(grade, Some(SecurityGrade::Verified));
    }
}

#[test]
fn vuln_suspicious_spam_bucket_otp_is_never_verified() {
    let mut input = otp_en();
    input.auth.spam = SpamBucket::Suspicious;
    let analysis = checked(&input);
    assert_eq!(
        code_of(&analysis).and_then(|(_, g)| g),
        Some(SecurityGrade::Suspicious)
    );
}

#[test]
fn promo_mail_gives_no_code() {
    let mut input = aligned(
        "fabrikam-shop.example",
        "Spring sale: 20% off everything",
        "Our spring sale starts today!\nUse promo code SPRING27 at checkout for 20% off.\nShop now",
    );
    input.header.insert(HeaderSignal::PrecedenceBulk);
    let analysis = checked(&input);
    assert_eq!(analysis.primary.class.family(), "marketing");
    assert!(!kinds(&analysis).contains(&EntityKind::OneTimeCode));
}

#[test]
fn shipped_mail_gives_tracking() {
    for (subject, body, number) in [
        (
            "Your order has shipped",
            "Good news: your order has shipped.\nTracking number: 1ZFBKTJK5932233276\nEstimated delivery: Wednesday, June 2, 2027",
            "1ZFBKTJK5932233276",
        ),
        (
            "Ваш заказ отправлен",
            "Хорошие новости: ваш заказ отправлен.\nТрек-номер: 20464105359298\nОжидаемая дата доставки: 2 июня 2027",
            "20464105359298",
        ),
    ] {
        let analysis = checked(&aligned("contoso-parcels.example", subject, body));
        assert_eq!(analysis.primary.class.as_str(), "delivery.shipment");
        let tracking: Vec<&str> = analysis
            .entities
            .iter()
            .filter_map(|e| match &e.value {
                EntityValue::Tracking { number, .. } => Some(number.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(tracking, vec![number]);
        assert!(analysis.entities.iter().all(|e| e.grade.is_none()));
    }
}

#[test]
fn personal_mail_is_person_direct_with_dates_and_amounts_only() {
    let analysis = checked(&person());
    assert_eq!(analysis.primary.class.as_str(), "person.direct");
    assert!(analysis.primary.confidence >= Confidence::Likely);
    assert!(
        kinds(&analysis)
            .iter()
            .all(|k| matches!(k, EntityKind::Amount | EntityKind::DateTime)),
        "personal mail gave kinds {:?}",
        kinds(&analysis)
    );
}
