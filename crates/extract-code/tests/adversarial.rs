//! Adversarial regression tests from the security review: each is named after the attack it
//! covers and failed on the code before its fix. Invented senders, brands and codes only.

use bento_extract::testing::{aligned, message};
use bento_extract::{
    Confidence, Entity, EntityValue, Extractor, Prepared, Provenance, verify_entities,
};
use bento_extract_code::CodeExtractor;
use bento_input::{
    BlockRole, HeaderSignal, MachineCode, MachineField, MessageInput, TextBlock, verify,
};
use bento_lexicon::Lexicon;

const SENDER: &str = "accounts.example.com";

fn run(input: &MessageInput) -> Vec<Entity> {
    assert_eq!(verify(input), Ok(()));
    let lexicon = Lexicon::embedded().unwrap();
    let prepared = Prepared::new(input, lexicon);
    let found = CodeExtractor::new().extract(&prepared);
    assert_eq!(verify_entities(input, &found), Ok(()));
    assert_eq!(found, CodeExtractor::new().extract(&prepared));
    found
}

fn codes(input: &MessageInput) -> Vec<String> {
    run(input)
        .into_iter()
        .filter_map(|e| match e.value {
            EntityValue::OneTimeCode { code, .. } => Some(code),
            _ => None,
        })
        .collect()
}

fn mail(subject: &str, body: &str) -> MessageInput {
    aligned(SENDER, subject, body)
}

fn blocks(subject: &str, texts: &[&str]) -> MessageInput {
    let mut input = mail(subject, "");
    input.blocks = texts
        .iter()
        .map(|t| TextBlock {
            text: (*t).to_string(),
            ..TextBlock::default()
        })
        .collect();
    input
}

fn machine(code: &str, covered: bool) -> MachineCode {
    MachineCode {
        field: MachineField::OneTimeCode,
        code: code.into(),
        origin: None,
        covered,
    }
}

const INVISIBLE: [char; 12] = [
    '\u{200D}', '\u{200C}', '\u{034F}', '\u{FE0F}', '\u{FE00}', '\u{3164}', '\u{FFA0}', '\u{180B}',
    '\u{115F}', '\u{0338}', '\u{20DD}', '\u{0301}',
];

#[test]
fn vuln_invisible_character_splits_a_code() {
    for c in INVISIBLE {
        for body in [
            format!("Your verification code is 48{c}2913"),
            format!("Your verification code is 4829{c}13"),
            format!("Your verification code is 482913{c}"),
            format!("Your verification code is {c}482913"),
        ] {
            let input = mail("Your verification code", &body);
            assert!(codes(&input).is_empty(), "U+{:04X}", u32::from(c));
        }
    }
}

#[test]
fn vuln_digit_lookalike_neighbour_shortens_a_code() {
    for c in ['๐', '๓', 'ㅇ', 'ᄋ', '丨', '〡', '○', '◯', '〇', '᠐', '߀'] {
        for body in [
            format!("Your verification code is 48291{c}"),
            format!("Your verification code is {c}48291"),
            format!("验证码是48291{c}"),
        ] {
            let input = mail("Your verification code", &body);
            assert!(codes(&input).is_empty(), "U+{:04X}", u32::from(c));
        }
    }
}

#[test]
fn vuln_lookalike_neighbour_caps_the_remaining_code() {
    let input = mail(
        "Your verification code",
        "Your verification code is 482913\nKeep 5520๐ handy",
    );
    let found = run(&input);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].confidence, Confidence::Possible);
    assert!(found[0].evidence.iter().any(|e| e == "lookalike_present"));
}

#[test]
fn honest_cjk_and_punctuation_neighbours_still_read() {
    for (body, code) in [
        ("验证码是123456，请勿泄露", "123456"),
        ("コードは482913です", "482913"),
        ("인증번호는 482913입니다", "482913"),
        ("Your verification code is “482913”.", "482913"),
        ("Ваш код подтверждения: «482913»", "482913"),
        ("您的验证码【482913】", "482913"),
        ("Your verification code is 482\u{2009}913", "482913"),
        ("Your verification code is 482\u{202F}913", "482913"),
        ("認証コード：４８２９１３", "482913"),
    ] {
        let input = mail("Code", body);
        assert_eq!(codes(&input), [code], "{body}");
    }
}

#[test]
fn vuln_uncovered_machine_header_overrides_the_visible_code() {
    let mut input = mail("Your verification code", "Your verification code is 482913");
    input.machine_codes = vec![machine("111111", false)];
    assert!(codes(&input).is_empty());

    let mut origin = mail("Sign in", "Use the code below.\n@example.com #482913");
    origin.machine_codes = vec![machine("111111", false)];
    assert!(codes(&origin).is_empty());

    let mut agrees = mail("Your verification code", "Your verification code is 482913");
    agrees.machine_codes = vec![machine("482913", false)];
    let found = run(&agrees);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].provenance, Provenance::MachineHeader);
    assert_eq!(found[0].confidence, Confidence::Likely);

    let mut covered = mail("Your verification code", "Your verification code is 482913");
    covered.machine_codes = vec![machine("739104", true)];
    assert_eq!(codes(&covered), ["739104"]);
}

#[test]
fn vuln_code_inside_a_url_without_scheme() {
    for body in [
        "Your verification code: open example.com/verify/482913",
        "Your verification code: accounts.example.com/v?code=482913",
        "Your verification code: /verify?code=482913",
        "Your verification code: example.com/v?a=1&code=482913",
        "Your verification code was sent to 482913@example.com",
        "Your verification code: 482913.accounts.example.com",
    ] {
        let input = mail("Your verification code", body);
        assert!(codes(&input).is_empty(), "{body}");
    }
    let honest = mail(
        "Your verification code",
        "Your verification code is 482913 at example.com/help",
    );
    assert_eq!(codes(&honest), ["482913"]);
    let date = mail("Your code", "Your code is 482913, valid until 25/11/2026");
    assert_eq!(codes(&date), ["482913"]);
}

#[test]
fn vuln_promo_code_phrased_as_your_code() {
    for (subject, body) in [
        (
            "Hello from Example Shop",
            "Use code 4821 at checkout for 20% off",
        ),
        (
            "Hello from Example Shop",
            "Your code K7P2QX gets you free shipping",
        ),
        ("Hello from Example Shop", "Your code:\nSPRING26\nShop now"),
        ("Flash sale: your code inside", "Your code: 4821"),
        ("Скидки до 50% и ваш код", "Ваш код: 7734"),
        (
            "Hello from Example Shop",
            "Ваш код 7734 при оформлении заказа",
        ),
    ] {
        let input = message(subject, body);
        assert!(codes(&input).is_empty(), "{subject} / {body}");
    }
    let honest = mail(
        "Your login code",
        "Your login code is 482913. Use promo code SAVE20 for 10% off.",
    );
    assert_eq!(codes(&honest), ["482913"]);
    let honest = mail(
        "Your verification code",
        "Your verification code is 482913. Shop now at Example!",
    );
    assert_eq!(codes(&honest), ["482913"]);
}

#[test]
fn vuln_text_forward_marker_not_flagged_by_the_pipeline() {
    for marker in [
        "---------- Forwarded message ---------",
        "-----Original Message-----",
        "Begin forwarded message:",
        "-------- Пересылаемое сообщение --------",
        "-------- Weitergeleitete Nachricht --------",
    ] {
        let input = blocks(
            "Fwd: Your verification code",
            &[
                "See below",
                marker,
                "From: Example <no-reply@example.com>",
                "Your verification code is 482913",
            ],
        );
        assert!(codes(&input).is_empty(), "{marker}");

        let origin = blocks("Fwd: code", &["See below", marker, "@example.com #482913"]);
        assert!(codes(&origin).is_empty(), "{marker}");
    }
    let real_above_fake = blocks(
        "Your verification code",
        &[
            "Your verification code is 482913",
            "---------- Forwarded message ---------",
            "Your verification code is 111111",
        ],
    );
    assert_eq!(codes(&real_above_fake), ["482913"]);
    let mention = blocks(
        "Your verification code",
        &[
            "This is not a forwarded message.",
            "Your verification code is 482913",
        ],
    );
    assert_eq!(codes(&mention), ["482913"]);
}

#[test]
fn vuln_single_mask_card_tail() {
    for body in [
        "Verification code for card *4821",
        "Verification code for card •4821",
        "Verification code for card …4821",
        "Verification code for card ..4821",
    ] {
        let input = mail("Payment", body);
        assert!(codes(&input).is_empty(), "{body}");
    }
    let bank = mail(
        "Покупка",
        "Карта *4821: покупка 499.00 RUB в Example Shop. Код подтверждения: 739102",
    );
    assert_eq!(codes(&bank), ["739102"]);
}

#[test]
fn subject_and_body_codes_that_differ_give_nothing() {
    let input = mail("Your code 111111", "Your verification code is 222222");
    assert!(codes(&input).is_empty());
}

#[test]
fn look_alikes_next_to_a_code_keyword_in_many_languages() {
    for body in [
        "Código de verificación: pedido nº 4829173",
        "Codice di verifica per l'ordine 4829173",
        "Code de vérification de la commande 4829173",
        "Kod weryfikacyjny zamówienia 4829173",
        "Doğrulama kodu sipariş no 4829173",
        "Bestätigungscode: Kundennummer 4829173",
        "验证码：订单号 4829173",
        "認証コード 注文番号 4829173",
        "인증번호 주문번호 4829173",
        "Your verification code expires on 2026-11-25",
        "Your verification code expires at 12:30",
        "Your verification code costs $ 1250",
        "Your verification code: call +1 5550 1234",
        "Код подтверждения отправлен на номер 8 800 555 35 35",
        "Код подтверждения действует до 25.11.2026",
        "Code de vérification: 75008 Paris, rue de l'Exemple",
        "Verification code: 50% off 4821 items",
        "Verification code version 10.0.19045",
    ] {
        let input = mail("Notice", body);
        assert!(codes(&input).is_empty(), "{body}");
    }
}

#[test]
fn pathological_lines_stay_bounded() {
    let unit_lines = [
        "1.2.",
        "12:3",
        "** ",
        "+1 ",
        "x 1",
        "code 1",
        "/v?c=1",
        "a@1.",
        "\u{200D}1",
        "๐1",
    ];
    for unit in unit_lines {
        let line = unit.repeat(60 * 1024 / unit.len());
        let mut input = mail("Your verification code", "");
        input.blocks = (0..4)
            .map(|_| TextBlock {
                text: line.clone(),
                ..TextBlock::default()
            })
            .collect();
        let _ = run(&input);
        let lexicon = Lexicon::embedded().unwrap();
        let steps = CodeExtractor::new().explain(&Prepared::new(&input, lexicon));
        assert!(steps.len() <= 8_193);
    }
}

#[test]
fn explain_names_the_new_rules_without_values() {
    let mut conflict = mail("Your verification code", "Your verification code is 482913");
    conflict.machine_codes = vec![machine("739104", false)];
    let cases: Vec<(MessageInput, &str)> = vec![
        (
            mail(
                "Your verification code",
                "Your verification code is 48\u{200D}2913",
            ),
            "refused:neighbour",
        ),
        (conflict, "machine:text_conflict"),
        (
            message("Flash sale: your code inside", "Your code: 4821"),
            "outcome:promo_subject",
        ),
        (
            message("Hello from Example Shop", "Use code 4821 at checkout"),
            "sale_context",
        ),
        (
            mail(
                "Your verification code",
                "Your verification code: example.com/v/482913",
            ),
            "in_url",
        ),
        (
            mail("Payment", "Verification code for card *4821"),
            "masked_number",
        ),
        (
            blocks(
                "Fwd: Your verification code",
                &[
                    "---------- Forwarded message ---------",
                    "Your verification code is 482913",
                ],
            ),
            "forwarded",
        ),
    ];
    let lexicon = Lexicon::embedded().unwrap();
    for (input, rule) in cases {
        let steps = CodeExtractor::new().explain(&Prepared::new(&input, lexicon));
        assert!(steps.iter().any(|s| s.rule == rule), "{rule}");
        let printed = format!("{steps:?}");
        for value in ["482913", "2913", "4821", "739104", "example.com"] {
            assert!(
                !printed.contains(value),
                "{rule}: a value in the explanation"
            );
        }
    }
}

#[test]
fn a_code_after_a_brand_name_in_the_sentence_is_likely() {
    let found = run(&mail(
        "Код для входа в Форс Кофе",
        "Добрый день, Ольга!\nВаш код для входа в Форс Кофе: 345703. Срок действия кода истекает через 5 минут.",
    ));
    assert_eq!(found.len(), 1);
    let entity = found.first().map(|e| (&e.value, e.confidence));
    assert!(
        matches!(entity, Some((EntityValue::OneTimeCode { code, .. }, Confidence::Likely)) if code == "345703"),
        "a brand name between the keyword and the code still reads as Likely"
    );
}

#[test]
fn door_codes_in_personal_mail_give_no_code() {
    for body in [
        "Hi Robin,\nThe door code is 4265, and the Wi-Fi password is on the fridge.\nSee you soon,\nCasey",
        "Привет, Пётр!\nКод от домофона — 7045, а пароль от Wi-Fi на холодильнике.\nДо встречи,\nСергей",
    ] {
        assert!(codes(&message("Re: Saturday", body)).is_empty());
    }
    assert!(codes(&message("Door code for Saturday", "It is 4265.")).is_empty());
}

fn purpose_evidence(input: &MessageInput) -> (Option<bento_extract::CodePurpose>, bool) {
    let found = run(input);
    let entity = found.first();
    let purpose = entity.and_then(|e| match &e.value {
        EntityValue::OneTimeCode { purpose, .. } => Some(*purpose),
        _ => None,
    });
    let near = entity.is_some_and(|e| e.evidence.iter().any(|r| r == "purpose_transaction_near"));
    (purpose, near)
}

#[test]
fn vuln_transaction_phrase_elsewhere_claims_the_nearby_exemption() {
    use bento_extract::CodePurpose::Transaction;
    let attack = blocks(
        "Confirm your payment",
        &["Use this code to sign in to Woodgrove Bank:", "731846"],
    );
    assert_eq!(purpose_evidence(&attack), (Some(Transaction), false));
    let attack_ru = blocks(
        "Подтверждение платежа",
        &["Код для входа в Вудгроув Банк:", "731846"],
    );
    assert_eq!(purpose_evidence(&attack_ru), (Some(Transaction), false));
    let honest = blocks(
        "Confirm your payment",
        &[
            "Your security code to authorize the payment of 80.25 USD to Fourth Coffee:",
            "697587",
        ],
    );
    assert_eq!(purpose_evidence(&honest), (Some(Transaction), true));
    let honest_ru = blocks(
        "Подтвердите оплату",
        &[
            "Код для подтверждения операции на сумму 4 320,00 ₽ в Fourth Coffee:",
            "140744",
        ],
    );
    assert_eq!(purpose_evidence(&honest_ru), (Some(Transaction), true));
}

#[test]
fn a_forwarded_subject_keyword_never_lifts_a_code() {
    let own = blocks(
        "Your verification code",
        &["Hello,", "Your code:", "731846"],
    );
    let lifted = run(&own);
    assert!(lifted[0].evidence.iter().any(|e| e == "subject_keyword"));
    let mut forwarded = own.clone();
    forwarded.blocks.push(TextBlock {
        text: "From a friend".into(),
        below_forward: true,
        ..TextBlock::default()
    });
    let found = run(&forwarded);
    assert!(!found[0].evidence.iter().any(|e| e == "subject_keyword"));
    assert_eq!(i32::from(lifted[0].score) - i32::from(found[0].score), 50);
}

fn lifted(input: &MessageInput) -> (u16, bool) {
    let found = run(input);
    let entity = found.first().expect("a code");
    (
        entity.score,
        entity.evidence.iter().any(|e| e == "subject_keyword"),
    )
}

#[test]
fn vuln_reply_or_forward_subject_keyword_lifts_a_code() {
    let body = [
        "Hello,",
        "Your code:",
        "731846",
        "It expires in 10 minutes.",
    ];
    let (own, bonus) = lifted(&blocks("Your verification code", &body));
    assert!(bonus);
    for (i, subject) in [
        "Fwd: Your verification code",
        "FW: Your verification code",
        "Re: Your verification code",
        "AW: Your verification code",
        "[External] RE: Your verification code",
        "Пересл.: Код подтверждения",
        "Re[3]: Код подтверждения",
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            lifted(&blocks(subject, &body)),
            (own - 50, false),
            "subject {i}"
        );
    }
    let mut reply = blocks("Your verification code", &body);
    reply.header.insert(HeaderSignal::Reply);
    assert_eq!(lifted(&reply), (own - 50, false));
    let mut quoting = blocks("Your verification code", &body);
    quoting.blocks.push(TextBlock {
        text: "On Monday you wrote: the code never arrived".into(),
        role: BlockRole::Quote,
        ..TextBlock::default()
    });
    assert_eq!(lifted(&quoting), (own - 50, false));
    assert_eq!(
        lifted(&blocks("Recovery: your verification code", &body)),
        (own, true)
    );
}

#[test]
fn vuln_transaction_phrase_in_a_text_footer_claims_the_nearby_exemption() {
    use bento_extract::CodePurpose::Transaction;
    let attack = blocks(
        "Hello",
        &[
            "Use this code to sign in to Woodgrove Bank:",
            "731846",
            "© 2026 Example. We never ask for codes by phone for a payment.",
        ],
    );
    assert_eq!(purpose_evidence(&attack), (Some(Transaction), false));
    let attack_ru = blocks(
        "Здравствуйте",
        &[
            "Код для входа в Вудгроув Банк:",
            "731846",
            "© 2026 Пример. Мы никогда не просим код для подтверждения операции.",
        ],
    );
    assert_eq!(purpose_evidence(&attack_ru), (Some(Transaction), false));
    let honest = blocks(
        "Hello",
        &[
            "Your security code to authorize the payment of 80.25 USD to Fourth Coffee:",
            "697587",
            "© 2026 Example.",
        ],
    );
    assert_eq!(purpose_evidence(&honest), (Some(Transaction), true));
}

#[test]
fn vuln_subject_with_another_code_lifts_the_body_code() {
    let body = [
        "Hello,",
        "Your code:",
        "731846",
        "It expires in 10 minutes.",
    ];
    let emphasised = |subject: &str| {
        let mut input = blocks(subject, &body);
        input.blocks[2].emphasis = true;
        input
    };
    let (own, bonus) = lifted(&emphasised("Your verification code"));
    assert!(bonus);
    let other = "Your code: we look forward to welcoming you back 4821";
    assert_eq!(codes(&emphasised(other)), ["731846"]);
    assert_eq!(lifted(&emphasised(other)), (own - 50, false));
    assert_eq!(
        lifted(&emphasised(
            "Код подтверждения внутри, хорошего дня, увидимся в 4821"
        )),
        (own - 50, false)
    );
    assert_eq!(
        lifted(&emphasised("Your verification code for order 4821")),
        (own, true),
        "a refused subject value is no disagreement"
    );
}

#[test]
fn vuln_sign_in_code_with_a_payment_beside_it_claims_the_nearby_exemption() {
    use bento_extract::CodePurpose::Transaction;
    for (case, (subject, lines)) in [
        (
            "Your sign-in code",
            &[
                "Use this code to sign in to Woodgrove Bank:",
                "731846",
                "Your last payment of 49.90 EUR was approved.",
            ][..],
        ),
        (
            "Hello",
            &[
                "Use this code to reset your password at Woodgrove Bank:",
                "731846",
                "Your last purchase of 12.00 EUR is shown in the app.",
            ][..],
        ),
        (
            "Your sign-in code",
            &[
                "Your code for Woodgrove Bank, for the payment of 49.90 EUR:",
                "731846",
            ][..],
        ),
        (
            "Здравствуйте",
            &[
                "Код для входа в Вудгроув Банк:",
                "731846",
                "Последний платёж на сумму 1 499,00 ₽ выполнен.",
            ][..],
        ),
        (
            "Hello",
            &[
                "Sign in to Woodgrove Bank with the code below. It works on the website and in the app, on every device you use, for the next ten minutes only:",
                "731846",
                "Your last payment of 49.90 EUR was approved.",
            ][..],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let attack = blocks(subject, lines);
        assert_eq!(
            purpose_evidence(&attack),
            (Some(Transaction), false),
            "case {case}"
        );
    }
    let honest = blocks(
        "Confirm your payment",
        &[
            "Your security code to authorize the payment of 80.25 USD to Fourth Coffee:",
            "697587",
            "The code expires in 10 minutes.",
        ],
    );
    assert_eq!(purpose_evidence(&honest), (Some(Transaction), true));
    let honest_ru = blocks(
        "Подтверждение оплаты",
        &[
            "Код для подтверждения оплаты 1 499,00 ₽ в Форс Кофе:",
            "697587",
        ],
    );
    assert_eq!(purpose_evidence(&honest_ru), (Some(Transaction), true));
}
