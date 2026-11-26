//! Cases shared by the conformance and fixture tests: every Holtmail `insight-code` fixture of
//! INSIGHTS §15 recreated by hand as a `MessageInput` (from the visible text of its `.eml`), the
//! Holtmail conformance samples, and the cases bento adds. Invented senders, brands and codes only.

#![allow(dead_code)]

use bento_extract::testing::{Case, aligned, message};
use bento_extract::{CodePurpose, Confidence, EntityValue, Provenance};
use bento_input::{
    BlockRole, ContentFindings, HeaderSignal, Link, MachineCode, MachineField, MessageInput,
    TextBlock, UnsubscribeTarget,
};

/// What a case expects beyond the value: how sure and from where.
#[derive(Debug, Clone, Copy)]
pub struct Expect {
    pub confidence: Confidence,
    pub provenance: Provenance,
}

pub struct Sample {
    pub name: &'static str,
    pub input: MessageInput,
    pub code: Option<EntityValue>,
    pub expect: Option<Expect>,
}

impl Sample {
    pub fn case(&self) -> Case {
        Case {
            name: self.name,
            input: self.input.clone(),
            expected: self.code.clone().into_iter().collect(),
        }
    }
}

pub fn code(
    code: &str,
    purpose: CodePurpose,
    origin: Option<&str>,
    expires: Option<u32>,
) -> Option<EntityValue> {
    Some(EntityValue::OneTimeCode {
        code: code.to_string(),
        purpose,
        origin: origin.map(str::to_string),
        expires_in_secs: expires,
    })
}

fn sample(name: &'static str, input: MessageInput, code: Option<EntityValue>) -> Sample {
    Sample {
        name,
        input,
        code,
        expect: None,
    }
}

fn sure(mut s: Sample, confidence: Confidence, provenance: Provenance) -> Sample {
    s.expect = Some(Expect {
        confidence,
        provenance,
    });
    s
}

const SENDER: &str = "accounts.example.com";

/// A message from the aligned test sender with these blocks.
pub fn mail(subject: &str, blocks: Vec<TextBlock>) -> MessageInput {
    let mut input = aligned(SENDER, subject, "");
    input.blocks = blocks;
    input
}

pub fn p(text: &str) -> TextBlock {
    TextBlock {
        text: text.into(),
        ..TextBlock::default()
    }
}

pub fn alone(text: &str) -> TextBlock {
    TextBlock {
        alone: true,
        ..p(text)
    }
}

pub fn strong(text: &str) -> TextBlock {
    TextBlock {
        emphasis: true,
        alone: true,
        ..p(text)
    }
}

pub fn heading(text: &str) -> TextBlock {
    TextBlock {
        role: BlockRole::Heading,
        ..p(text)
    }
}

pub fn footer(text: &str) -> TextBlock {
    TextBlock {
        in_footer: true,
        ..p(text)
    }
}

pub fn forwarded(text: &str) -> TextBlock {
    TextBlock {
        below_forward: true,
        ..p(text)
    }
}

fn with_signals(mut input: MessageInput, signals: &[HeaderSignal]) -> MessageInput {
    for &s in signals {
        input.header.insert(s);
    }
    input
}

fn newsletter(mut input: MessageInput) -> MessageInput {
    input.header.insert(HeaderSignal::Unsubscribe);
    input.list.unsubscribe = vec![UnsubscribeTarget::Https {
        url: "https://news.example.com/unsubscribe/u-7".into(),
    }];
    input
}

fn machine(code: &str, origin: Option<&str>, covered: bool) -> MachineCode {
    MachineCode {
        field: MachineField::OneTimeCode,
        code: code.into(),
        origin: origin.map(str::to_string),
        covered,
    }
}

use CodePurpose::{Reset, SignIn, Transaction, Unknown};
use Confidence::{Certain, Likely, Possible};

/// The Holtmail `insight-code` fixtures of INSIGHTS §15, from the visible text of each `.eml`.
pub fn fixtures() -> Vec<Sample> {
    vec![
        sure(
            sample(
                "otp-plain-en",
                mail(
                    "Your Example sign-in code",
                    vec![
                        p("Hi Ada,"),
                        p("Your verification code is:"),
                        alone("482913"),
                        p(
                            "It expires in 10 minutes. If you did not request it, you can ignore this message.",
                        ),
                        p("The Example team"),
                    ],
                ),
                code("482913", SignIn, None, Some(600)),
            ),
            Likely,
            Provenance::Text,
        ),
        sure(
            sample(
                "otp-ru-html-strong",
                mail(
                    "Код подтверждения",
                    vec![
                        p("Здравствуйте!"),
                        p("Ваш код подтверждения:"),
                        strong("738204"),
                        p("Код действует 10 минут. Никому его не сообщайте."),
                    ],
                ),
                code("738204", Unknown, None, Some(600)),
            ),
            Likely,
            Provenance::Text,
        ),
        sure(
            sample(
                "otp-split-dash",
                mail(
                    "Your security code",
                    vec![
                        p("Hello,"),
                        p("Use this security code to finish signing in:"),
                        alone("    482-913"),
                        p("The code works once."),
                    ],
                ),
                code("482913", SignIn, None, None),
            ),
            Likely,
            Provenance::Text,
        ),
        sure(
            sample(
                "otp-wicg-origin-bound",
                mail(
                    "Your Example code",
                    vec![
                        p("Your Example code is 482913."),
                        p("Don't share it with anyone."),
                        p("@example.com #482913"),
                    ],
                ),
                code("482913", Unknown, Some("example.com"), None),
            ),
            Certain,
            Provenance::OriginBound,
        ),
        sure(
            sample(
                "otp-near-order-number",
                mail(
                    "Confirm your payment",
                    vec![
                        p("Hi Ada,"),
                        p("Order #12345678 is waiting for your confirmation."),
                        p("Your verification code:"),
                        alone("604281"),
                        p("Enter it on the payment page."),
                    ],
                ),
                code("604281", Transaction, None, None),
            ),
            Likely,
            Provenance::Text,
        ),
        sure(
            sample(
                "otp-price-date-phone",
                mail(
                    "Verify your purchase",
                    vec![
                        p("Hi Ada,"),
                        p("You are paying $1250.00 to Example Store on 6 November 2026."),
                        p("Verification code:"),
                        alone("715309"),
                        p("Not you? Call us at +1 555 010 4477."),
                    ],
                ),
                code("715309", Transaction, None, None),
            ),
            Likely,
            Provenance::Text,
        ),
        sample(
            "otp-in-href-only",
            {
                let mut input = mail(
                    "Verify your email",
                    vec![
                        p("Click the button to verify your email address."),
                        p("Verify email"),
                    ],
                );
                input.links = vec![Link {
                    href: Some("https://accounts.example.com/verify?code=482913".into()),
                    host: Some("accounts.example.com".into()),
                    text: "Verify email".into(),
                    block: Some(1),
                    button_like: true,
                    ..Link::default()
                }];
                input
            },
            None,
        ),
        sample(
            "otp-in-href-only-text",
            mail(
                "Verify your email",
                vec![
                    p("Verify your email:"),
                    p("https://accounts.example.com/verify?code=482913"),
                ],
            ),
            None,
        ),
        sample(
            "otp-in-footer",
            mail(
                "Please verify your account",
                vec![
                    p("Hi Ada,"),
                    p("Please verify your account from the Example app."),
                    footer("--"),
                    footer("© 2026 Example Inc. Customer service code 5521"),
                ],
            ),
            None,
        ),
        sample(
            "otp-in-footer-text-marker",
            mail(
                "Please verify your account",
                vec![
                    p("Hi Ada,"),
                    p("Please verify your account from the Example app."),
                    p("--"),
                    p("© 2026 Example Inc. Customer service code 5521"),
                ],
            ),
            None,
        ),
        sure(
            sample(
                "otp-hex-color",
                mail(
                    "Your Example Design login code",
                    vec![
                        heading("Example Design"),
                        p("Your workspace accent colour is now #1a2b3c."),
                        p("Your login code:"),
                        strong("902817"),
                    ],
                ),
                code("902817", SignIn, None, None),
            ),
            Likely,
            Provenance::Text,
        ),
        sample(
            "otp-newsletter-year",
            newsletter(mail(
                "Changes to our code of conduct",
                vec![
                    p("Hello from Example News!"),
                    p("Our community code of conduct changes in January 2027."),
                    p("Read the new version on our site."),
                ],
            )),
            None,
        ),
        sample(
            "otp-tie-two-codes",
            mail(
                "Your codes",
                vec![
                    p("Your code is:"),
                    alone("381920"),
                    p("or use this code:"),
                    alone("502817"),
                ],
            ),
            None,
        ),
        sure(
            sample(
                "otp-zh-no-space",
                mail(
                    "【Example】验证码",
                    vec![p(
                        "【Example】您的验证码是592817，5分钟内有效。请勿泄露给他人。",
                    )],
                ),
                code("592817", Unknown, None, Some(300)),
            ),
            Likely,
            Provenance::Text,
        ),
        sure(
            sample(
                "otp-ja-fullwidth",
                mail(
                    "認証コードのお知らせ",
                    vec![
                        p("Example をご利用いただきありがとうございます。"),
                        p("認証コード：８７６５４３"),
                        p("このコードの有効期限は10分です。"),
                    ],
                ),
                code("876543", Unknown, None, Some(600)),
            ),
            Likely,
            Provenance::Text,
        ),
        sure(
            sample(
                "otp-ko",
                mail(
                    "[Example] 인증번호 안내",
                    vec![
                        p("[Example] 인증번호"),
                        alone("304918"),
                        p("위 인증번호를 입력해 주세요."),
                    ],
                ),
                code("304918", Unknown, None, None),
            ),
            Likely,
            Provenance::Text,
        ),
        sure(
            sample(
                "otp-subject-and-body-same",
                mail(
                    "482913 is your Example verification code",
                    vec![
                        p("Hi Ada,"),
                        p("Use 482913 to verify your email address."),
                        p("Thanks,"),
                        p("Example"),
                    ],
                ),
                code("482913", Unknown, None, None),
            ),
            Likely,
            Provenance::Text,
        ),
        sample(
            "otp-backup-codes",
            mail(
                "Your backup codes",
                vec![
                    p("Here are your backup codes. Keep them somewhere safe:"),
                    alone("48291736"),
                    alone("59302847"),
                    alone("60413958"),
                    alone("71524069"),
                    alone("82635170"),
                ],
            ),
            None,
        ),
        sample(
            "otp-promo-code-newsletter",
            newsletter(mail(
                "20% off this weekend",
                vec![
                    heading("Weekend sale"),
                    p("Use promo code SAVE2026 at checkout."),
                    footer("© 2026 Example News Ltd., 1 Example Street, Springfield. Unsubscribe"),
                ],
            )),
            None,
        ),
        sample(
            "otp-barcode-word",
            mail(
                "Your parcel is ready for pickup",
                vec![
                    p("Your parcel is ready. You can verify the contents at the counter."),
                    p("Barcode: 50192837"),
                    p("Barcode type: Code128"),
                ],
            ),
            None,
        ),
        sure(
            sample(
                "otp-css-in-style-block",
                mail(
                    "Your login code",
                    vec![
                        p("Your login code:"),
                        strong("739120"),
                        p("It expires in 5 minutes."),
                    ],
                ),
                code("739120", SignIn, None, Some(300)),
            ),
            Likely,
            Provenance::Text,
        ),
        sample(
            "otp-css-in-style-block-code-hidden",
            mail(
                "Your login code",
                vec![p("Your login code:"), p("It expires in 5 minutes.")],
            ),
            None,
        ),
        sure(
            sample(
                "otp-css-leaked-as-text",
                mail(
                    "Your login code",
                    vec![
                        p(
                            ".code{font-size:28px;letter-spacing:6px;color:#123456} .w{width:482913px}",
                        ),
                        p("Your login code:"),
                        strong("739120"),
                        p("It expires in 5 minutes."),
                    ],
                ),
                code("739120", SignIn, None, Some(300)),
            ),
            Likely,
            Provenance::Text,
        ),
        sample(
            "fwd-inline-otp",
            {
                let mut input = with_signals(
                    message("Fwd: Your code", ""),
                    &[HeaderSignal::ForwardMarker],
                );
                input.blocks = vec![
                    p("Hi Bob, can you check this?"),
                    forwarded("---------- Forwarded message ---------"),
                    forwarded("From: Example <no-reply@accounts.example.com>"),
                    forwarded("Subject: Your code"),
                    forwarded("Your verification code is:"),
                    TextBlock {
                        alone: true,
                        ..forwarded("482913")
                    },
                ];
                input
            },
            None,
        ),
        sure(
            sample(
                "otp-text-html-disagree",
                mail(
                    "Your verification code",
                    vec![p("Your verification code is"), strong("638291")],
                ),
                code("638291", Unknown, None, None),
            ),
            Likely,
            Provenance::Text,
        ),
    ]
}

/// The samples per language of Holtmail's conformance test.
pub fn languages() -> Vec<Sample> {
    let one = |name, subject, body: &str, value| sample(name, mail(subject, vec![p(body)]), value);
    vec![
        one(
            "lang-ru-plain",
            "Вход в аккаунт",
            "Ваш код: 5821",
            code("5821", SignIn, None, None),
        ),
        one(
            "lang-de",
            "Ihr Bestätigungscode",
            "Ihr Bestätigungscode lautet: 529174. Er ist 10 Minuten gültig.",
            code("529174", Unknown, None, Some(600)),
        ),
        one(
            "lang-fr",
            "Code de vérification",
            "Votre code de vérification est : 318402",
            code("318402", Unknown, None, None),
        ),
        one(
            "lang-es",
            "Tu código",
            "Tu código de verificación es 760215",
            code("760215", Unknown, None, None),
        ),
        one(
            "lang-pt",
            "Seu código",
            "Seu código de verificação é 904417. Não compartilhe.",
            code("904417", Unknown, None, None),
        ),
        one(
            "lang-it",
            "Codice di verifica",
            "Il tuo codice di verifica è 271863",
            code("271863", Unknown, None, None),
        ),
        one(
            "lang-tr",
            "Doğrulama",
            "Doğrulama kodunuz: 650921",
            code("650921", Unknown, None, None),
        ),
        one(
            "lang-pl",
            "Kod weryfikacyjny",
            "Twój kod weryfikacyjny to 447190",
            code("447190", Unknown, None, None),
        ),
    ]
}

/// One input-level case per hard negative and gate, from Holtmail and new in bento.
pub fn negatives() -> Vec<Sample> {
    let one = |name, subject, body: &str| {
        sample(name, mail(subject, body.lines().map(p).collect()), None)
    };
    vec![
        one(
            "neg-year-near-month",
            "Code of conduct",
            "Our code of conduct changes on 6 November 2026.",
        ),
        one(
            "neg-money",
            "Gift code applied",
            "Your code was applied. Total: $ 1250",
        ),
        one(
            "neg-phone",
            "Lost your code?",
            "Lost your code? Call +1 5550 1000.",
        ),
        one(
            "neg-postcode",
            "Your access code",
            "Your access code will be posted to 12 Example Street 94105.",
        ),
        one(
            "neg-reference-prefix",
            "Order update",
            "Order #48291736 shipped. Use the code from your app to track it.",
        ),
        one("neg-no-keyword", "Meeting", "Room 4512 at noon."),
        one(
            "otp-code-list",
            "Your sign-in codes",
            "Your sign-in codes:\n48291736\n90172245\n33861902",
        ),
        one(
            "neg-card-tail-dots",
            "Your security code",
            "Payment with card •••• 4821 was declined.\nThe security code is in the app.",
        ),
        one(
            "neg-card-tail-ending",
            "Verification needed",
            "Your card ending in 4821 needs a verification code.",
        ),
        one(
            "neg-time-shape",
            "Your appointment code",
            "Your appointment code is ready.\nArrive at 1430 h at the desk.",
        ),
        one(
            "neg-date-shape",
            "Your access code",
            "Your access code was changed on 2026-11-25 and on 25.11.2026.",
        ),
        one(
            "neg-date-shape-us",
            "Your access code",
            "Your access code expired on 11/25/2026.",
        ),
        one(
            "neg-version-shape",
            "Verification app",
            "The verification app version 10.0.19045 is out.",
        ),
        one(
            "neg-quantity-percent",
            "Your code",
            "Code: 2000 pcs shipped, 1500 % more next week.",
        ),
        one("neg-grouped-digits", "Your code", "Use 4829 13 to sign in"),
        one(
            "neg-cyrillic-lookalike",
            "Your verification code",
            "Your verification code is 48291З",
        ),
        one(
            "neg-mathematical-digits",
            "Your verification code",
            "Your verification code is 𝟒𝟖𝟐𝟗𝟏𝟑",
        ),
        one(
            "neg-confusable-letters",
            "Your verification code",
            "Your verification code is 4829l3",
        ),
        one(
            "neg-promo-en",
            "Weekend deal",
            "Your coupon code is 7734\nEnter the code at checkout.",
        ),
        one(
            "neg-promo-ru",
            "Скидки недели",
            "Ваш промокод: 7734\nВведите код при оформлении заказа.",
        ),
        sample(
            "neg-promo-en-bulk",
            with_signals(
                mail(
                    "Spring sale starts now",
                    vec![p("Your code: 482913, 20% off everything.")],
                ),
                &[HeaderSignal::Esp, HeaderSignal::Unsubscribe],
            ),
            None,
        ),
        sample(
            "neg-promo-ru-bulk",
            with_signals(
                mail(
                    "Только сегодня скидка 30%",
                    vec![p("Ваш код: 482913"), p("Успейте до конца дня.")],
                ),
                &[HeaderSignal::FeedbackId],
            ),
            None,
        ),
        sample(
            "neg-list-id",
            with_signals(
                mail("Your code", vec![p("Your code is 482913")]),
                &[HeaderSignal::ListId],
            ),
            None,
        ),
        sample(
            "neg-bulk-alphanumeric",
            with_signals(
                mail("Your code", vec![p("Your code is K7P2QX")]),
                &[HeaderSignal::PrecedenceBulk],
            ),
            None,
        ),
        sample(
            "neg-quoted",
            mail(
                "Re: your code",
                vec![
                    p("Thanks, it worked."),
                    TextBlock {
                        role: BlockRole::Quote,
                        ..p("Your verification code is 482913")
                    },
                ],
            ),
            None,
        ),
        sample(
            "neg-only-in-footer",
            mail(
                "Security settings",
                vec![
                    p("Your security code settings were updated."),
                    footer("©"),
                    footer("Example Inc. Support PIN 7744"),
                ],
            ),
            None,
        ),
        sample(
            "neg-machine-conflict",
            {
                let mut input = mail(
                    "Your verification code",
                    vec![p("Your verification code is 739104")],
                );
                input.machine_codes =
                    vec![machine("111111", None, true), machine("222222", None, true)];
                input
            },
            None,
        ),
    ]
}

/// Positive cases bento adds.
pub fn additions() -> Vec<Sample> {
    vec![
        sure(
            sample(
                "list-id-auto-submitted",
                with_signals(
                    mail("Your code", vec![p("Your code is 482913")]),
                    &[HeaderSignal::ListId, HeaderSignal::AutoSubmitted],
                ),
                code("482913", Unknown, None, None),
            ),
            Likely,
            Provenance::Text,
        ),
        sample(
            "bulk-digits-with-subject-keyword",
            with_signals(
                mail(
                    "Your verification code",
                    vec![p("Your verification code is 482913")],
                ),
                &[HeaderSignal::PrecedenceBulk],
            ),
            code("482913", Unknown, None, None),
        ),
        sample(
            "otp-hex-color-alphanumeric",
            mail(
                "Access code",
                vec![p("Your access code: K7P2QX"), p("Theme colour #a1b2c3.")],
            ),
            code("K7P2QX", Unknown, None, None),
        ),
        sure(
            sample(
                "full-width-digits",
                mail(
                    "Your verification code",
                    vec![p("Your verification code is ４８２９１３")],
                ),
                code("482913", Unknown, None, None),
            ),
            Likely,
            Provenance::Text,
        ),
        sure(
            sample(
                "machine-header-covered",
                {
                    let mut input = mail("Your code", vec![p("Your code is 482913")]);
                    input.machine_codes = vec![machine("482913", Some("example.com"), true)];
                    input
                },
                code("482913", Unknown, Some("example.com"), None),
            ),
            Certain,
            Provenance::MachineHeader,
        ),
        sure(
            sample(
                "machine-header-uncovered",
                {
                    let mut input =
                        mail("Sign in to Example", vec![p("Use the code from your app.")]);
                    input.machine_codes = vec![machine("K7P-2QX", None, false)];
                    input
                },
                code("K7P2QX", SignIn, None, None),
            ),
            Likely,
            Provenance::MachineHeader,
        ),
        sure(
            sample(
                "machine-covered-wins-over-uncovered",
                {
                    let mut input = mail("Your code", vec![p("Your code is 739104")]);
                    input.machine_codes = vec![
                        machine("111111", None, false),
                        machine("482913", Some("example.com"), true),
                    ];
                    input
                },
                code("482913", Unknown, Some("example.com"), None),
            ),
            Certain,
            Provenance::MachineHeader,
        ),
        sure(
            sample(
                "transaction-ru-amount",
                mail(
                    "Подтверждение операции",
                    vec![
                        p(
                            "Код для подтверждения операции на сумму 1 499,00 ₽ в магазине Example Shop:",
                        ),
                        strong("739104"),
                        p("Никому не сообщайте этот код."),
                    ],
                ),
                code("739104", Transaction, None, None),
            ),
            Likely,
            Provenance::Text,
        ),
        sure(
            sample(
                "expiry-ru",
                mail(
                    "Код для входа",
                    vec![
                        p("Ваш код для входа: 482913"),
                        p("Код действителен 10 минут."),
                    ],
                ),
                code("482913", SignIn, None, Some(600)),
            ),
            Likely,
            Provenance::Text,
        ),
        sample(
            "purpose-reset",
            mail(
                "Password reset",
                vec![p("Use code 482913 to reset your password.")],
            ),
            code("482913", Reset, None, None),
        ),
        sure(
            sample(
                "otp-subject-only",
                mail("482913 is your Example code", vec![p("Thanks.")]),
                code("482913", Unknown, None, None),
            ),
            Likely,
            Provenance::Subject,
        ),
        sure(
            sample(
                "origin-bound-above-footer",
                mail(
                    "Your Example code",
                    vec![
                        p("Your Example code is 482913."),
                        p("@example.com #482913"),
                        footer("© 2026 Example"),
                    ],
                ),
                code("482913", Unknown, Some("example.com"), None),
            ),
            Certain,
            Provenance::OriginBound,
        ),
        sure(
            sample(
                "otp-above-footer",
                mail(
                    "Your login code",
                    vec![
                        p("Your login code"),
                        strong("583920"),
                        p("Valid for 15 minutes."),
                        footer("Unsubscribe"),
                        footer("Example Inc., 1 Example Street, Springfield, support PIN 49007"),
                    ],
                ),
                code("583920", SignIn, None, Some(900)),
            ),
            Likely,
            Provenance::Text,
        ),
        sure(
            sample(
                "lookalike-present-caps-confidence",
                mail(
                    "Your verification code",
                    vec![p("Code: 𝟒𝟖𝟐𝟗𝟏𝟑"), p("Verification code:"), strong("739104")],
                ),
                code("739104", Unknown, None, None),
            ),
            Possible,
            Provenance::Text,
        ),
        sample(
            "hidden-content-near-code",
            {
                let mut input = mail(
                    "Your verification code",
                    vec![p("Your verification code:"), strong("482913")],
                );
                input.findings = ContentFindings {
                    hidden_content: true,
                    hidden_after: vec![0],
                };
                input
            },
            code("482913", Unknown, None, None),
        ),
    ]
}

pub fn all() -> Vec<Sample> {
    let mut out = fixtures();
    out.extend(languages());
    out.extend(negatives());
    out.extend(additions());
    out
}
