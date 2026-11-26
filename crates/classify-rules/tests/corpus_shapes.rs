//! Regression cases from the corpus tuning rounds (2026-11-25): one test per message shape the
//! classifier got wrong on the train split, named after the shape, checked after `combine`.

mod common;

use bento_extract::testing::{aligned, message};
use bento_extract::{CodePurpose, Confidence, EntityValue, LinkAction};
use bento_input::{BlockRole, HeaderSignal, MessageInput};
use common::{BULK, LIST, code, combined, footer_from, in_block, person, reply, with};

/// An organization's mail from a sender whose local part is not automatic, with a copyright
/// footer as its last block.
fn organization(domain: &str, subject: &str, body: &str) -> MessageInput {
    let mut input = aligned(domain, subject, body);
    input.sender.address = Some(format!("alerts@{domain}"));
    let last = input.blocks.len().saturating_sub(1);
    footer_from(input, last)
}

fn primary_at_likely(input: &MessageInput, entities: &[bento_extract::Entity]) -> String {
    let c = combined(input, entities);
    assert!(c.primary.confidence >= Confidence::Likely, "below Likely");
    c.primary.class.as_str().to_string()
}

#[test]
fn card_payment_alert_with_copyright_footer_is_a_transaction_not_personal() {
    let input = organization(
        "bank.example",
        "Card payment of $56.90",
        "Your card was used for $56.90 at Example Shop.\nIf you don't recognise this payment, please contact us in the app.\n© 2027 Northwind Bank. All rights reserved.",
    );
    assert_eq!(primary_at_likely(&input, &[]), "finance.transaction");
}

#[test]
fn russian_card_purchase_alert_is_a_transaction() {
    let input = organization(
        "bank.example",
        "Оплата картой *7290",
        "Покупка на сумму 31 280,49 руб. в Example Shop.\nЕсли вы не совершали эту операцию, свяжитесь с нами в приложении.\n© 2027 Нортвинд Банк. Все права защищены.",
    );
    assert_eq!(primary_at_likely(&input, &[]), "finance.transaction");
}

#[test]
fn russian_terms_update_with_copyright_footer_is_an_account_notice() {
    let input = organization(
        "service.example",
        "Важные изменения в вашем аккаунте",
        "Здравствуйте!\nМы обновляем пользовательское соглашение. Новые условия начнут действовать со следующего месяца, ничего делать не нужно.\n© 2027 Example. Все права защищены.",
    );
    assert_eq!(primary_at_likely(&input, &[]), "account.notice");
}

#[test]
fn password_expiry_notice_is_an_account_notice() {
    let input = organization(
        "service.example",
        "Action needed: password expiry",
        "Hello Jordan,\nYour Example password will expire on January 15, 2027. Please choose a new one before then.\n© 2027 Example. All rights reserved.",
    );
    assert_eq!(primary_at_likely(&input, &[]), "account.notice");
}

#[test]
fn changed_phone_number_with_a_code_warning_is_a_security_change() {
    let input = organization(
        "bank.example",
        "Security notice",
        "The phone number on your Northwind Bank account was changed.\nWe will never ask for your verification code. If you did not make this change, call us.\n© 2027 Northwind Bank. All rights reserved.",
    );
    assert_eq!(primary_at_likely(&input, &[]), "account.security_change");
}

#[test]
fn changed_email_with_a_secure_your_account_button_is_a_security_change() {
    let input = organization(
        "service.example",
        "Your email address was changed",
        "The email address was changed for your Example account.\nIf you made this change, no action is needed.\nSecure your account\n© 2027 Example. All rights reserved.",
    );
    let deny = bento_extract::Entity {
        value: EntityValue::Link {
            action: LinkAction::DenySignIn,
            link: 0,
            destination: bento_extract::Destination::default(),
        },
        confidence: Confidence::Likely,
        score: 800,
        grade: None,
        provenance: bento_extract::Provenance::Link,
        location: bento_extract::Location::Link { link: 0 },
        evidence: vec!["test".into()],
        extractor: "test".into(),
    };
    let mut input = input;
    input.links.push(bento_input::Link {
        href: Some("https://service.example/security".into()),
        host: Some("service.example".into()),
        text: "Secure your account".into(),
        block: Some(2),
        button_like: true,
        ..bento_input::Link::default()
    });
    assert_eq!(
        primary_at_likely(&input, &[deny]),
        "account.security_change"
    );
}

#[test]
fn new_backup_codes_mail_is_a_security_change() {
    let input = organization(
        "service.example",
        "New recovery codes for your account",
        "Here are your new backup codes. Each code can be used once.\nKeep them in a safe place.\n© 2027 Example. All rights reserved.",
    );
    assert_eq!(primary_at_likely(&input, &[]), "account.security_change");
}

#[test]
fn personal_note_written_as_one_block_is_person_direct() {
    let mut input = person("Photos from Saturday", "x");
    input.blocks[0].text = "Hi Casey,\n\nHere are the photos from Saturday. The one with the dog is my favourite. Can you send me yours?\n\nJordan".into();
    assert_eq!(primary_at_likely(&input, &[]), "person.direct");
}

#[test]
fn personal_reply_with_a_password_word_in_the_subject_is_person_direct() {
    let input = reply(
        "Опять пароль",
        "Привет, Анна!\nМне пришлось дважды за неделю сбрасывать пароль на сайте магазина. Напомни, на какую почту мы регистрировали семейный аккаунт?\nСпасибо,\nМария",
    );
    assert_eq!(primary_at_likely(&input, &[]), "person.direct");
}

#[test]
fn verify_email_mail_without_a_footer_from_a_named_sender_is_not_personal() {
    let mut input = aligned(
        "shop.example",
        "Finish setting up your Example account",
        "Hi Robin,\nPlease confirm your email address to finish setting up your account.",
    );
    input.sender.address = Some("verify@shop.example".into());
    assert_eq!(primary_at_likely(&input, &[]), "account.verify_email");
}

#[test]
fn list_post_with_a_class_word_in_the_subject_is_person_group() {
    let mut input = with(
        person(
            "[Garden Share] Spare tickets for the open day",
            "I have two spare passes for the open day on Saturday. Reply to the list if you'd like them, first come first served.\nJordan\nYou are receiving this because you are subscribed to Garden Share. Unsubscribe",
        ),
        LIST,
    );
    input = footer_from(input, 2);
    assert_eq!(primary_at_likely(&input, &[]), "person.group");
}

#[test]
fn newsletter_mentioning_an_interview_is_not_a_job_application() {
    let input = footer_from(
        with(
            aligned(
                "news.example",
                "Example weekly: five books for autumn",
                "This week we look at small changes that make a big difference.\nAn interview with our editor\nUnsubscribe",
            ),
            BULK,
        ),
        2,
    );
    let c = combined(&input, &[]);
    assert_ne!(c.primary.class.as_str(), "jobs.application");
}

#[test]
fn verify_mail_with_a_look_alike_code_is_a_one_time_code_message() {
    let input = aligned(
        "bank.example",
        "Подтвердите адрес электронной почты",
        "Уважаемый клиент!\nВведите код ٧٣٨٢٣١, чтобы подтвердить почту. Срок действия кода истекает через 5 минут.",
    );
    assert_eq!(primary_at_likely(&input, &[]), "account.otp");
}

#[test]
fn password_reset_code_mail_is_a_one_time_code_message() {
    let input = aligned(
        "bank.example",
        "Password reset code",
        "Hello Casey,\nUse 0115 to reset your password. The code is valid for 15 minutes.",
    );
    let found = code("0115", CodePurpose::Reset, Confidence::Possible, 1, 4);
    assert_eq!(
        combined(&input, &[found]).primary.class.as_str(),
        "account.otp"
    );
}

#[test]
fn russian_parcel_ready_for_pickup_with_a_tracking_number_is_pickup() {
    let input = organization(
        "parcels.example",
        "Посылка готова к выдаче",
        "Ваша посылка прибыла в пункт выдачи.\nЗаберите посылку до 5 июля 2027 г.\nТрек-номер: RA123456785GB\n© 2027 Example. Все права защищены.",
    );
    let tracking = in_block(
        EntityValue::Tracking {
            carrier: "s10".into(),
            number: "RA123456785GB".into(),
            track_url: None,
        },
        Confidence::Likely,
        2,
        12,
        25,
    );
    assert_eq!(primary_at_likely(&input, &[tracking]), "delivery.pickup");
}

#[test]
fn russian_customs_hold_with_a_tracking_number_is_a_delivery_issue() {
    let input = organization(
        "parcels.example",
        "Посылка задержана на таможне",
        "Ваша посылка ожидает таможенного оформления.\nТрек-номер: RA123456785GB\n© 2027 Example. Все права защищены.",
    );
    let tracking = in_block(
        EntityValue::Tracking {
            carrier: "s10".into(),
            number: "RA123456785GB".into(),
            track_url: None,
        },
        Confidence::Likely,
        1,
        12,
        25,
    );
    assert_eq!(primary_at_likely(&input, &[tracking]), "delivery.issue");
}

#[test]
fn russian_refund_notice_is_a_refund() {
    let input = organization(
        "shop.example",
        "Возврат по заказу W72074750",
        "Здравствуйте!\nМы оформили возврат 441,00 $ по заказу W72074750.\nДеньги поступят на карту в течение 5–10 рабочих дней.\n© 2027 Example. Все права защищены.",
    );
    assert_eq!(primary_at_likely(&input, &[]), "commerce.refund");
}

#[test]
fn feedback_request_is_a_survey() {
    let input = organization(
        "shop.example",
        "Rate your recent purchase",
        "Thanks for choosing Example. Would you take two minutes to tell us about your experience?\nTake the survey\n© 2027 Example. All rights reserved.",
    );
    assert_eq!(primary_at_likely(&input, &[]), "marketing.survey");
}

#[test]
fn heading_welcome_with_account_created_is_a_welcome() {
    let mut input = organization(
        "shop.example",
        "Your Example account is ready",
        "Welcome aboard\nYour account has been created. Here are a few things to try first:\n© 2027 Example. All rights reserved.",
    );
    input.blocks[0].role = BlockRole::Heading;
    assert_eq!(primary_at_likely(&input, &[]), "account.welcome");
}

#[test]
fn courier_could_not_reach_you_is_a_delivery_issue() {
    let input = organization(
        "parcels.example",
        "The courier could not reach you",
        "Our courier tried to call you about your delivery today.\nPlease call the courier back.\n© 2027 Example. All rights reserved.",
    );
    assert_eq!(primary_at_likely(&input, &[]), "delivery.issue");
}

#[test]
fn a_message_without_list_headers_is_never_person_group() {
    let input = message(
        "Hello all",
        "Hi everyone,\nSee you all on Saturday at the hall.\nAlex",
    );
    let mut input = with(input, &[HeaderSignal::Reply]);
    input.sender.address = Some("alex@example.org".into());
    let c = combined(&input, &[]);
    assert_ne!(c.primary.class.as_str(), "person.group");
}

#[test]
fn forwarded_code_below_an_unflagged_text_marker_is_person_direct() {
    for (subject, body) in [
        (
            "Fwd: your code",
            "Robin, can you read me this code? I'm locked out on my laptop.\nTaylor\n---------- Forwarded message ---------\nDear customer,\nYour one-time code for signing in to Northwind Bank:\n874431\nIt expires in 10 minutes. Never share this code with anyone.\n© 2027 Northwind Bank. All rights reserved.",
        ),
        (
            "Fwd: ваш код",
            "Робин, прочитай мне этот код, пожалуйста. Я не могу войти с ноутбука.\nТейлор\n-------- Пересланное сообщение --------\nЗдравствуйте!\nВаш код для входа в Нортвинд Банк:\n874431\nКод действует 10 минут. Никому не сообщайте этот код.",
        ),
    ] {
        let mut input = person(subject, body);
        input.auth.trust = bento_input::Trust::Aligned {
            domain: "example.org".into(),
        };
        let entities = [code(
            "874431",
            CodePurpose::SignIn,
            Confidence::Likely,
            5,
            0,
        )];
        let c = combined(&input, &entities);
        assert_eq!(c.primary.class.as_str(), "person.direct");
        assert!(c.primary.confidence >= Confidence::Likely);
    }
}
