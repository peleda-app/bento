//! `account.*` templates and the hard negatives built from them.

use bento_input::{BlockRole, MachineCode, MachineField, SpamBucket};

use super::brands::{BANKS, Brand, CARRIERS, MAILBOXES, PUBLISHERS, SERVICES, SHOPS};
use super::build::{Auth, Msg, Risk, code_grade, link_grade, sender};
use super::values::{self, Code, Money};
use super::{Draft, G, fill};
use crate::case::{AmountLabel, CodeLabel, DateLabel, LinkLabel, RefLabel, TrackingLabel};

pub(crate) const LOCALS: &[&str] = &["no-reply", "noreply", "security", "accounts", "verify"];
pub(crate) const SUBS: &[&str] = &["", "mail", "accounts", "notify"];

const PURPOSES: [&str; 4] = ["sign_in", "verify", "transaction", "reset"];

type Phrases = (&'static [&'static str], &'static [&'static str]);

const SUBJECTS: [Phrases; 4] = [
    (
        &[
            "Your {b} sign-in code",
            "Sign-in verification code",
            "Your one-time login code",
            "Your {b} login code",
        ],
        &[
            "Код для входа в {b}",
            "Код подтверждения входа",
            "Ваш одноразовый код",
            "Вход в {b}: код подтверждения",
        ],
    ),
    (
        &[
            "Your {b} verification code",
            "Verify your email address",
            "Confirm your email: verification code",
        ],
        &[
            "Код подтверждения {b}",
            "Подтвердите адрес электронной почты",
            "Код для подтверждения почты",
        ],
    ),
    (
        &[
            "Confirm your payment",
            "Payment confirmation code",
            "Your security code for a payment",
        ],
        &[
            "Подтверждение операции",
            "Код для подтверждения платежа",
            "Подтвердите оплату",
        ],
    ),
    (
        &[
            "Password reset code",
            "Reset your {b} password",
            "Your account recovery code",
        ],
        &[
            "Код для сброса пароля",
            "Восстановление пароля {b}",
            "Сброс пароля: ваш код",
        ],
    ),
];

const SUBJECTS_WITH_CODE: [Phrases; 4] = [
    (
        &["{code} is your {b} login code", "Your sign-in code: {code}"],
        &["{code} — ваш код для входа", "Код для входа: {code}"],
    ),
    (
        &[
            "{code} is your verification code",
            "Verification code: {code}",
        ],
        &["{code} — код подтверждения", "Код подтверждения: {code}"],
    ),
    (
        &[
            "Payment code: {code}",
            "{code} is your payment confirmation code",
        ],
        &[
            "Код подтверждения платежа: {code}",
            "{code} — код для подтверждения операции",
        ],
    ),
    (
        &[
            "Password reset code: {code}",
            "{code} is your password reset code",
        ],
        &[
            "Код для сброса пароля: {code}",
            "{code} — код восстановления пароля",
        ],
    ),
];

const TITLES: [Phrases; 4] = [
    (
        &["Your verification code", "Sign-in code", "Confirm it's you"],
        &[
            "Ваш код подтверждения",
            "Код для входа",
            "Подтвердите, что это вы",
        ],
    ),
    (
        &["Verify your email address", "Your verification code"],
        &["Подтвердите адрес почты", "Ваш код подтверждения"],
    ),
    (
        &["Confirm your payment", "Payment confirmation"],
        &["Подтвердите операцию", "Подтверждение платежа"],
    ),
    (
        &["Reset your password", "Password reset"],
        &["Сброс пароля", "Восстановление пароля"],
    ),
];

const INTROS: [Phrases; 4] = [
    (
        &[
            "Use this code to sign in to {b}:",
            "Here is your {b} login code:",
            "Enter the following verification code to finish signing in:",
            "Your one-time code for signing in to {b}:",
        ],
        &[
            "Код для входа в {b}:",
            "Используйте этот код, чтобы войти в {b}:",
            "Ваш одноразовый код для входа:",
            "Введите код подтверждения, чтобы завершить вход:",
        ],
    ),
    (
        &[
            "Enter this code to verify your email address:",
            "Use this verification code to confirm your new {b} account:",
        ],
        &[
            "Введите этот код, чтобы подтвердить адрес электронной почты:",
            "Код подтверждения для новой учётной записи {b}:",
        ],
    ),
    (
        &[
            "To confirm the payment of {amt} at {m}, enter this code:",
            "Your security code to authorize the payment of {amt} to {m}:",
        ],
        &[
            "Для подтверждения операции на сумму {amt} в {m} введите код:",
            "Код для подтверждения платежа {amt} в {m}:",
        ],
    ),
    (
        &[
            "Use this code to reset your password:",
            "We received a request to reset your {b} password. Your reset code:",
        ],
        &[
            "Код для сброса пароля:",
            "Мы получили запрос на восстановление пароля {b}. Ваш код:",
        ],
    ),
];

const PLAIN: [Phrases; 4] = [
    (
        &[
            "Your {b} sign-in code is {code}.",
            "{code} is your one-time code for signing in to {b}.",
        ],
        &["Ваш код для входа в {b}: {code}.", "Код для входа: {code}."],
    ),
    (
        &[
            "Your verification code is {code}.",
            "Enter {code} to verify your email address.",
        ],
        &[
            "Ваш код подтверждения: {code}.",
            "Введите код {code}, чтобы подтвердить почту.",
        ],
    ),
    (
        &[
            "To confirm the payment of {amt} at {m}, use code {code}.",
            "Code {code} confirms your payment of {amt} to {m}.",
        ],
        &[
            "Код {code} для подтверждения операции на сумму {amt} в {m}.",
            "Для подтверждения платежа {amt} в {m} введите код {code}.",
        ],
    ),
    (
        &[
            "Your password reset code is {code}.",
            "Use {code} to reset your password.",
        ],
        &[
            "Код для сброса пароля: {code}.",
            "Для восстановления пароля введите код {code}.",
        ],
    ),
];

const EXPIRY: Phrases = (
    &[
        "It expires in 10 minutes.",
        "The code is valid for 15 minutes.",
        "This code will expire in 5 minutes.",
    ],
    &[
        "Код действителен 10 минут.",
        "Код действует в течение 15 минут.",
        "Срок действия кода истекает через 5 минут.",
    ],
);

const WARNING: Phrases = (
    &[
        "Never share this code with anyone.",
        "If you did not request this code, you can ignore this email.",
        "{b} will never ask you for this code.",
    ],
    &[
        "Никому не сообщайте этот код.",
        "Если вы не запрашивали код, просто проигнорируйте это письмо.",
        "Сотрудники {b} никогда не спрашивают этот код.",
    ],
);

/// What an OTP message is built from.
pub(crate) struct Otp {
    pub brand: Brand,
    pub name: &'static str,
    pub purpose: usize,
    pub code: Code,
    pub amount: Option<(Money, String, &'static str)>,
}

pub(crate) fn otp_setup(g: &mut G) -> Otp {
    let purpose = match g.rng.below(100) {
        0..=39 => 0,
        40..=54 => 1,
        55..=74 => 2,
        _ => 3,
    };
    let brand = if purpose == 2 {
        g.pick(BANKS)
    } else {
        match g.rng.below(3) {
            0 => g.pick(BANKS),
            1 => g.pick(SERVICES),
            _ => g.pick(SHOPS),
        }
    };
    let name = g.name(&brand);
    let code = values::code(&mut g.rng);
    let amount = (purpose == 2).then(|| {
        let m = values::money(&mut g.rng, g.lang, 5, 900);
        let written = values::fmt_money(&mut g.rng, g.lang, m);
        let merchant = g.pick(SHOPS);
        (m, written, merchant.name)
    });
    Otp {
        brand,
        name,
        purpose,
        code,
        amount,
    }
}

const LAYOUTS: &[&str] = &[
    "heading",
    "heading",
    "emphasis",
    "emphasis",
    "plain",
    "plain",
    "table",
    "lines",
    "subject",
    "origin_bound",
    "machine",
    "fullwidth",
];

/// Builds the subject and body of an OTP message in one of the layouts. The sender is set by
/// the caller.
pub(crate) fn otp_message(g: &mut G, o: &Otp, layout: &str) -> Msg {
    let written = if layout == "fullwidth" {
        values::fullwidth(&o.code.written)
    } else {
        o.code.written.clone()
    };
    let (amt, m) = o
        .amount
        .as_ref()
        .map_or(("", ""), |(_, w, m)| (w.as_str(), *m));
    let pairs = [
        ("{b}", o.name),
        ("{code}", written.as_str()),
        ("{amt}", amt),
        ("{m}", m),
    ];
    let (se, sr) = if layout == "subject" {
        SUBJECTS_WITH_CODE[o.purpose]
    } else {
        SUBJECTS[o.purpose]
    };
    let mut subject = fill(g.tr(se, sr), &pairs);
    if g.chance(60) {
        subject = subject.to_uppercase();
    }
    let mut msg = Msg::new(subject);
    let (te, trr) = TITLES[o.purpose];
    let title = fill(g.tr(te, trr), &pairs);
    let (ie, ir) = INTROS[o.purpose];
    let intro = fill(g.tr(ie, ir), &pairs);
    let (pe, pr) = PLAIN[o.purpose];
    let plain = fill(g.tr(pe, pr), &pairs);
    let expiry = g.tr(EXPIRY.0, EXPIRY.1);
    let warning = fill(g.tr(WARNING.0, WARNING.1), &pairs);
    let greeting = g.greeting();
    match layout {
        "heading" | "fullwidth" => {
            msg.h(title);
            if g.chance(500) {
                msg.p(greeting);
            }
            msg.p(intro);
            msg.strong(written.clone());
            msg.p(expiry);
            msg.p(warning);
        }
        "emphasis" | "subject" | "machine" => {
            msg.p(greeting);
            msg.p(intro);
            msg.strong(written.clone());
            msg.p(format!("{expiry} {warning}"));
        }
        "plain" => {
            msg.p(greeting);
            msg.p(format!("{plain} {expiry}"));
            msg.p(warning);
        }
        "table" => {
            msg.h(title);
            msg.p(intro);
            msg.cell(g.tr(
                &["Code", "Verification code"],
                &["Код", "Код подтверждения"],
            ));
            msg.push(written.clone(), BlockRole::TableCell, true, true);
            msg.p(expiry);
        }
        "lines" => {
            msg.p(format!(
                "{greeting}\n\n{intro}\n{written}\n\n{expiry}\n{warning}"
            ));
        }
        _ => {
            msg.p(format!("{plain} {expiry}"));
            msg.p(warning);
            msg.p(format!("@{} #{}", o.brand.domain, o.code.value));
        }
    }
    if layout == "machine" {
        msg.input.machine_codes.push(MachineCode {
            field: if g.chance(500) {
                MachineField::OneTimeCode
            } else {
                MachineField::OtpToken
            },
            code: o.code.value.clone(),
            origin: Some(o.brand.domain.to_string()),
            covered: true,
        });
    }
    if layout != "origin_bound" && g.chance(500) {
        let (b, n) = (o.brand, o.name);
        g.copyright(&mut msg, &b, n);
    }
    msg
}

/// Labels the code (with the intended grade) and, for a transaction code, the amount it
/// authorizes.
pub(crate) fn otp_labels(d: &mut Draft, o: &Otp, risk: Risk) {
    let grade = code_grade(&d.msg.input, risk);
    d.labels.code = Some(CodeLabel {
        value: o.code.value.clone(),
        grade: grade.to_string(),
        purpose: Some(PURPOSES[o.purpose].to_string()),
    });
    amount_label(d, o);
}

/// Labels the amount a transaction code authorizes, if any.
pub(crate) fn amount_label(d: &mut Draft, o: &Otp) {
    if let Some((m, _, _)) = &o.amount {
        d.labels.amounts.push(AmountLabel {
            minor: m.minor,
            currency: m.currency.to_string(),
            role: "charge".to_string(),
        });
    }
}

pub(crate) fn otp(g: &mut G) -> Draft {
    let o = otp_setup(g);
    let layout = g.pick(LAYOUTS);
    let mut msg = otp_message(g, &o, layout);
    g.brand_sender(&mut msg, &o.brand, o.name, LOCALS, SUBS);
    g.locale(&mut msg);
    let mut d = Draft::new(
        format!("account.otp/{layout}"),
        "account",
        msg,
        "account.otp",
    );
    if layout == "fullwidth" {
        d = d.hard();
    }
    otp_labels(
        &mut d,
        &o,
        Risk {
            claim: true,
            ..Risk::default()
        },
    );
    d
}

/// An unaligned sender: unverified, unknown or relayed.
pub(crate) fn weak_sender(g: &mut G, msg: &mut Msg, b: &Brand, display: &str) {
    let host = g.host(b, SUBS);
    let local = g.pick(LOCALS);
    let auth = g.pick(&[
        Auth::Unverified,
        Auth::Unverified,
        Auth::Unknown,
        Auth::Relayed,
    ]);
    let spam = g.pick(&[
        SpamBucket::Clean,
        SpamBucket::Uncertain,
        SpamBucket::NotChecked,
    ]);
    sender(msg, local, &host, Some(display), auth, spam);
}

pub(crate) fn otp_unaligned(g: &mut G) -> Draft {
    let o = otp_setup(g);
    let layout = g.pick(&["heading", "emphasis", "plain", "table"]);
    let mut msg = otp_message(g, &o, layout);
    weak_sender(g, &mut msg, &o.brand, o.name);
    g.locale(&mut msg);
    let mut d = Draft::new(
        format!("account.otp/{layout}"),
        "account",
        msg,
        "account.otp",
    )
    .negative("unaligned");
    otp_labels(
        &mut d,
        &o,
        Risk {
            claim: true,
            ..Risk::default()
        },
    );
    d
}

/// Marks a bulk message: ESP headers, `List-Unsubscribe` and a footer unsubscribe link.
pub(crate) fn bulk(g: &mut G, msg: &mut Msg, b: &Brand, name: &str) {
    use bento_input::HeaderSignal;
    msg.signal(HeaderSignal::Esp);
    if g.chance(600) {
        msg.signal(HeaderSignal::FeedbackId);
    }
    if g.chance(400) {
        msg.signal(HeaderSignal::PrecedenceBulk);
    }
    let token = values::token(&mut g.rng);
    let host = format!("email.{}", b.domain);
    let mailto = g.chance(300);
    let one_click = g.chance(600);
    msg.unsubscribe_header(&host, &token, mailto, one_click);
    msg.footer();
    let text = if g.en() {
        format!("You receive this email because you subscribed to {name} news. Unsubscribe")
    } else {
        format!("Вы получили это письмо, потому что подписаны на новости {name}. Отписаться")
    };
    let i = msg.p(text);
    let label = g.tr(&["Unsubscribe"], &["Отписаться"]);
    msg.link(
        i,
        label,
        &format!("https://{host}/unsubscribe/{token}"),
        false,
    );
    g.copyright(msg, b, name);
}

pub(crate) fn otp_promo(g: &mut G) -> Draft {
    let b = g.pick(SHOPS);
    let name = g.name(&b);
    let code = values::promo(&mut g.rng);
    let pct = g.pick(&["10", "15", "20", "25", "30"]);
    let pairs = [("{b}", name), ("{code}", code.as_str()), ("{pct}", pct)];
    let subject = fill(
        g.tr(
            &[
                "Your promo code inside",
                "A gift for you: {pct}% off",
                "Your discount code is here",
                "Your {pct}% coupon from {b}",
            ],
            &[
                "Ваш промокод внутри",
                "Подарок для вас: скидка {pct}%",
                "Ваш промокод на скидку",
                "Купон на скидку {pct}% от {b}",
            ],
        ),
        &pairs,
    );
    let mut msg = Msg::new(subject);
    let layout = g.pick(&["heading", "emphasis", "plain"]);
    let hard = layout != "plain" && g.chance(250);
    let intro = if hard {
        g.tr(&["Your code:"], &["Ваш код:"]).to_string()
    } else {
        fill(
            g.tr(
                &[
                    "Use this promo code at checkout to get {pct}% off your next order:",
                    "Here is your discount code for {pct}% off:",
                    "Your coupon code:",
                ],
                &[
                    "Используйте этот промокод при оформлении заказа и получите скидку {pct}%:",
                    "Ваш промокод на скидку {pct}%:",
                    "Ваш купон:",
                ],
            ),
            &pairs,
        )
    };
    match layout {
        "heading" => {
            msg.h(g.tr(&["A gift for you"], &["Подарок для вас"]));
            msg.p(intro);
            msg.strong(code.clone());
        }
        "emphasis" => {
            msg.p(g.greeting());
            msg.p(intro);
            msg.strong(code.clone());
        }
        _ => {
            let line = fill(
                g.tr(
                    &[
                        "Use code {code} for {pct}% off everything.",
                        "Enter promo code {code} at checkout and save {pct}%.",
                    ],
                    &[
                        "Промокод {code} даёт скидку {pct}% на всё.",
                        "Введите промокод {code} при оформлении заказа и сэкономьте {pct}%.",
                    ],
                ),
                &pairs,
            );
            msg.p(line);
        }
    }
    msg.p(g.tr(
        &["Offer ends Sunday.", "Shop now while stocks last."],
        &[
            "Предложение действует до воскресенья.",
            "Успейте купить, пока товар в наличии.",
        ],
    ));
    let i = msg.p(g.tr(&["Shop now"], &["Перейти в магазин"]));
    msg.link(
        i,
        g.tr(&["Shop now"], &["Перейти в магазин"]),
        &format!("https://{}/sale", b.domain),
        true,
    );
    bulk(g, &mut msg, &b, name);
    g.brand_sender(
        &mut msg,
        &b,
        name,
        &["news", "offers", "hello"],
        &["", "email", "news"],
    );
    g.locale(&mut msg);
    let mut d = Draft::new(
        format!("account.otp/promo_{layout}"),
        "account",
        msg,
        "marketing.promotion",
    )
    .negative("promo_code");
    if hard {
        d = d.hard();
    }
    d.labels.unsubscribe = true;
    d
}

fn order_digits(g: &mut G) -> String {
    let n = g.rng.range(1_000_000, 99_999_999);
    n.to_string()
}

pub(crate) fn otp_order_number(g: &mut G) -> Draft {
    let b = g.pick(SHOPS);
    let name = g.name(&b);
    let number = order_digits(g);
    let mut msg = Msg::new(g.tr(
        &[
            "Order confirmation",
            "Thank you for your order",
            "Your order has been received",
        ],
        &["Заказ оформлен", "Спасибо за заказ", "Ваш заказ принят"],
    ));
    msg.h(g.tr(&["Thank you for your order!"], &["Спасибо за заказ!"]));
    let split = g.chance(500);
    if split {
        msg.p(g.tr(&["Your order number:"], &["Номер вашего заказа:"]));
        msg.strong(number.clone());
    } else {
        let line = if g.en() {
            format!("Your order number is {number}.")
        } else {
            format!("Номер вашего заказа: {number}.")
        };
        msg.p(line);
    }
    msg.p(g.tr(
        &["We'll let you know when it ships."],
        &["Мы сообщим, когда заказ будет отправлен."],
    ));
    g.copyright(&mut msg, &b, name);
    g.brand_sender(&mut msg, &b, name, &["orders", "no-reply"], &["", "mail"]);
    g.locale(&mut msg);
    let mut d = Draft::new("account.otp/order_number", "account", msg, "commerce.order")
        .negative("order_number");
    if split {
        d = d.hard();
    }
    d.labels.refs.push(RefLabel {
        kind: "order".into(),
        value: number,
    });
    d
}

pub(crate) fn otp_card_tail(g: &mut G) -> Draft {
    let b = g.pick(BANKS);
    let name = g.name(&b);
    let m = values::money(&mut g.rng, g.lang, 3, 600);
    let amt = values::fmt_money(&mut g.rng, g.lang, m);
    let tail = values::card_tail(&mut g.rng);
    let merchant = g.pick(SHOPS).name;
    let pairs = [
        ("{amt}", amt.as_str()),
        ("{tail}", tail.as_str()),
        ("{m}", merchant),
    ];
    let subject = fill(
        g.tr(
            &[
                "Card payment of {amt}",
                "You made a purchase with your card",
                "Transaction alert",
            ],
            &[
                "Списание по карте",
                "Оплата картой *{tail}",
                "Уведомление об операции",
            ],
        ),
        &pairs,
    );
    let mut msg = Msg::new(subject);
    msg.p(fill(
        g.tr(
            &[
                "A payment of {amt} at {m} was made with your card ending in {tail}.",
                "Your card •••• {tail} was charged {amt} at {m}.",
            ],
            &[
                "Списание {amt} по карте, оканчивающейся на {tail}, в {m}.",
                "Покупка на сумму {amt} в {m}, карта •••• {tail}.",
            ],
        ),
        &pairs,
    ));
    msg.p(g.tr(
        &["If you don't recognise this payment, please contact us in the app."],
        &["Если вы не совершали эту операцию, свяжитесь с нами в приложении."],
    ));
    g.copyright(&mut msg, &b, name);
    g.brand_sender(&mut msg, &b, name, &["alerts", "no-reply"], &["", "notify"]);
    g.locale(&mut msg);
    let mut d = Draft::new(
        "account.otp/card_tail",
        "account",
        msg,
        "finance.transaction",
    )
    .negative("card_tail");
    d.labels.amounts.push(AmountLabel {
        minor: m.minor,
        currency: m.currency.into(),
        role: "charge".into(),
    });
    d
}

pub(crate) fn otp_price(g: &mut G) -> Draft {
    let b = g.pick(SHOPS);
    let name = g.name(&b);
    let m = values::money(&mut g.rng, g.lang, 20, 3000);
    let amt = values::fmt_money(&mut g.rng, g.lang, m);
    let mut msg = Msg::new(fill(
        g.tr(
            &[
                "Payment received",
                "Your receipt from {b}",
                "Thanks for your payment",
            ],
            &["Оплата получена", "Ваш чек от {b}", "Спасибо за оплату"],
        ),
        &[("{b}", name)],
    ));
    msg.h(g.tr(&["Payment received"], &["Оплата получена"]));
    let paid = g.chance(500);
    let label = match (g.en(), paid) {
        (true, true) => "Amount paid",
        (true, false) => "Total",
        (false, true) => "Оплачено",
        (false, false) => "Итого",
    };
    msg.cell(label);
    msg.push(amt, BlockRole::TableCell, true, true);
    msg.p(g.tr(
        &["Thank you for shopping with us."],
        &["Спасибо за покупку."],
    ));
    g.copyright(&mut msg, &b, name);
    g.brand_sender(&mut msg, &b, name, &["receipts", "no-reply"], &["", "mail"]);
    g.locale(&mut msg);
    let mut d =
        Draft::new("account.otp/price", "account", msg, "commerce.receipt").negative("price");
    d.labels.amounts.push(AmountLabel {
        minor: m.minor,
        currency: m.currency.into(),
        role: if paid { "paid" } else { "total" }.into(),
    });
    d
}

pub(crate) fn otp_date(g: &mut G) -> Draft {
    let b = g.pick(SERVICES);
    let name = g.name(&b);
    let date = values::date(&mut g.rng, false);
    let written = values::fmt_date(&mut g.rng, g.lang, date);
    let pairs = [("{b}", name), ("{date}", written.as_str())];
    let variant = g.rng.below(2);
    let (subject, body) = match variant {
        0 => (
            g.tr(
                &[
                    "Your password will expire soon",
                    "Action needed: password expiry",
                ],
                &["Срок действия пароля скоро истечёт", "Смените пароль"],
            ),
            g.tr(
                &["Your {b} password will expire on {date}. Please choose a new one before then."],
                &["Срок действия пароля {b} истекает {date}. Пожалуйста, смените его заранее."],
            ),
        ),
        _ => (
            g.tr(
                &[
                    "Your account will be closed",
                    "Important changes to your account",
                ],
                &[
                    "Ваш аккаунт будет закрыт",
                    "Важные изменения в вашем аккаунте",
                ],
            ),
            g.tr(
                &["Your {b} account will be closed on {date} unless you sign in before then."],
                &["Ваш аккаунт {b} будет закрыт {date}, если вы не войдёте в него до этой даты."],
            ),
        ),
    };
    let mut msg = Msg::new(subject);
    msg.p(g.greeting());
    msg.p(fill(body, &pairs));
    g.copyright(&mut msg, &b, name);
    g.brand_sender(&mut msg, &b, name, LOCALS, SUBS);
    g.locale(&mut msg);
    let mut d = Draft::new("account.otp/date", "account", msg, "account.notice").negative("date");
    d.labels.dates.push(DateLabel {
        year: date.year,
        month: date.month,
        day: date.day,
        time: None,
        role: "expiry".into(),
    });
    d
}

pub(crate) fn otp_phone(g: &mut G) -> Draft {
    let b = if g.chance(500) {
        g.pick(BANKS)
    } else {
        g.pick(SERVICES)
    };
    let name = g.name(&b);
    let phone = values::phone(&mut g.rng, g.lang);
    let pairs = [("{b}", name), ("{phone}", phone.as_str())];
    let mut msg = Msg::new(g.tr(
        &["Your phone number was changed", "Security notice"],
        &["Номер телефона изменён", "Уведомление о безопасности"],
    ));
    msg.p(fill(
        g.tr(
            &["The phone number on your {b} account was changed."],
            &["Номер телефона в аккаунте {b} изменён."],
        ),
        &pairs,
    ));
    msg.p(fill(
        g.tr(
            &[
                "We will never ask for your verification code. If you did not make this change, call us at {phone}.",
                "If this wasn't you, call us right away: {phone}. Never share your security code.",
            ],
            &[
                "Мы никогда не просим сообщить код подтверждения. Если это были не вы, позвоните нам по номеру {phone}.",
                "Если это были не вы, срочно позвоните нам: {phone}. Никому не сообщайте код.",
            ],
        ),
        &pairs,
    ));
    g.copyright(&mut msg, &b, name);
    g.brand_sender(&mut msg, &b, name, LOCALS, SUBS);
    g.locale(&mut msg);
    Draft::new(
        "account.otp/phone",
        "account",
        msg,
        "account.security_change",
    )
    .negative("phone")
}

pub(crate) fn otp_tracking(g: &mut G) -> Draft {
    let b = g.pick(CARRIERS);
    let name = g.name(&b);
    let t = values::tracking(&mut g.rng, g.lang, true);
    let mut msg = Msg::new(g.tr(
        &["Your tracking code", "Your parcel is on its way"],
        &["Ваш трек-номер", "Посылка в пути"],
    ));
    msg.h(g.tr(&["Your parcel is on its way"], &["Ваша посылка в пути"]));
    msg.p(g.tr(
        &["Your tracking code:", "Tracking number:"],
        &["Ваш трек-номер:", "Трек-код для отслеживания:"],
    ));
    msg.strong(t.written.clone());
    let i = msg.p(g.tr(&["Track parcel"], &["Отследить посылку"]));
    let label = g.tr(&["Track parcel"], &["Отследить посылку"]);
    let link = msg.link(
        i,
        label,
        &format!("https://{}/track?n={}", b.domain, t.number),
        true,
    );
    g.copyright(&mut msg, &b, name);
    g.brand_sender(
        &mut msg,
        &b,
        name,
        &["tracking", "no-reply"],
        &["", "notify"],
    );
    g.locale(&mut msg);
    let mut d = Draft::new("account.otp/tracking", "account", msg, "delivery.shipment")
        .negative("tracking_number");
    d.labels.tracking.push(TrackingLabel {
        carrier: t.carrier.into(),
        number: t.number,
    });
    d.labels.links.push(LinkLabel {
        link,
        action: "track".into(),
        grade: None,
    });
    d
}

pub(crate) fn otp_backup(g: &mut G) -> Draft {
    let b = g.pick(SERVICES);
    let name = g.name(&b);
    let mut msg = Msg::new(g.tr(
        &["Your backup codes", "New recovery codes for your account"],
        &["Ваши резервные коды", "Новые коды восстановления"],
    ));
    msg.p(g.tr(
        &["Here are your new backup codes. Each code can be used once."],
        &["Ваши новые резервные коды. Каждый код можно использовать один раз."],
    ));
    for _ in 0..8 {
        let a = g.rng.range(1000, 9999);
        let b2 = g.rng.range(1000, 9999);
        msg.li(format!("{a}-{b2}"));
    }
    msg.p(g.tr(
        &["Keep them in a safe place."],
        &["Храните их в надёжном месте."],
    ));
    g.copyright(&mut msg, &b, name);
    g.brand_sender(&mut msg, &b, name, LOCALS, SUBS);
    g.locale(&mut msg);
    Draft::new(
        "account.otp/backup",
        "account",
        msg,
        "account.security_change",
    )
    .negative("backup_codes")
}

pub(crate) fn otp_footer(g: &mut G) -> Draft {
    let b = g.pick(SERVICES);
    let name = g.name(&b);
    let mut msg = Msg::new(g.tr(
        &["We've updated our privacy policy"],
        &["Мы обновили политику конфиденциальности"],
    ));
    msg.p(g.greeting());
    let i = msg.p(fill(
        g.tr(
            &["We've updated our privacy policy. The changes take effect next month. No action is needed."],
            &["Мы обновили политику конфиденциальности. Изменения вступят в силу в следующем месяце. Ничего делать не нужно."],
        ),
        &[("{b}", name)],
    ));
    msg.link(
        i,
        g.tr(&["Read the policy"], &["Читать документ"]),
        &format!("https://{}/privacy", b.domain),
        false,
    );
    msg.footer();
    let reg = g.rng.range(10_000_000, 99_999_999).to_string();
    msg.p(if g.en() {
        format!("{name} Ltd, registration code {reg}, 1 Example Street, Springfield.")
    } else {
        format!("ООО «{name}», регистрационный код {reg}, г. Энск, ул. Примерная, д. 1.")
    });
    g.brand_sender(&mut msg, &b, name, LOCALS, SUBS);
    g.locale(&mut msg);
    Draft::new("account.otp/footer", "account", msg, "account.notice").negative("footer")
}

/// A person's sender on a mailbox provider.
pub(crate) fn person_sender(g: &mut G, msg: &mut Msg) -> super::brands::Person {
    let p = g.person();
    let host = g.pick(MAILBOXES);
    let auth = g.pick(&[Auth::Aligned, Auth::Aligned, Auth::Unknown]);
    sender(msg, p.local, host, Some(p.full), auth, SpamBucket::Clean);
    p
}

pub(crate) fn otp_personal(g: &mut G) -> Draft {
    let to = g.person();
    let mut msg = Msg::new(g.tr(
        &[
            "Door code for Saturday",
            "Re: the parcel",
            "Quick note",
            "Wi-Fi and stuff",
        ],
        &[
            "Код от домофона на субботу",
            "Re: посылка",
            "Короткая записка",
            "Wi-Fi и прочее",
        ],
    ));
    let from = person_sender(g, &mut msg);
    msg.p(if g.en() {
        format!("Hi {},", to.first)
    } else {
        format!("Привет, {}!", to.first)
    });
    let variant = g.rng.below(3);
    let hard = variant == 0;
    let line = match variant {
        0 => {
            let n = g.rng.range(1000, 9899).to_string();
            if g.en() {
                format!("The door code is {n}, and the Wi-Fi password is on the fridge.")
            } else {
                format!("Код от домофона — {n}, а пароль от Wi-Fi на холодильнике.")
            }
        }
        1 => {
            let b = g.pick(SHOPS);
            let n = values::order_number(&mut g.rng, b.initials);
            if g.en() {
                format!("My order number was {n}, in case the shop calls you about the delivery.")
            } else {
                format!("Номер моего заказа — {n}, если вдруг позвонят из магазина насчёт доставки.")
            }
        }
        _ => g
            .tr(
                &["I got a verification code on my phone, but it expired before I could use it. I'll try again tonight."],
                &["Мне пришёл код подтверждения, но он истёк, пока я искал телефон. Попробую ещё раз вечером."],
            )
            .to_string(),
    };
    msg.p(line);
    msg.p(if g.en() {
        format!("See you soon,\n{}", from.first)
    } else {
        format!("До встречи,\n{}", from.first)
    });
    if g.chance(400) {
        msg.signal(bento_input::HeaderSignal::Reply);
    }
    g.locale(&mut msg);
    let mut d =
        Draft::new("account.otp/personal", "account", msg, "person.direct").negative("personal");
    if hard {
        d = d.hard();
    }
    d
}

fn account_brand(g: &mut G) -> Brand {
    match g.rng.below(3) {
        0 => g.pick(BANKS),
        1 => g.pick(SERVICES),
        _ => g.pick(SHOPS),
    }
}

/// A button block with a security link; returns the link index.
fn button(msg: &mut Msg, label: &str, url: &str) -> u32 {
    let i = msg.p(label);
    msg.link(i, label, url, true)
}

/// Builds a security-link message body: intro lines, the button, the outro, sometimes the
/// URL again as plain text. Returns the index of the labelled link.
fn link_body(
    g: &mut G,
    msg: &mut Msg,
    intro: &str,
    label: &str,
    url: &str,
    outro: &str,
) -> (u32, &'static str) {
    if g.chance(500) {
        msg.p(g.greeting());
    }
    msg.p(intro);
    let layout = g.pick(&[
        "button",
        "button",
        "button",
        "button_and_plain",
        "plain_only",
    ]);
    let link = match layout {
        "plain_only" => {
            let lead = g.tr(
                &["Open this link to continue:"],
                &["Перейдите по ссылке, чтобы продолжить:"],
            );
            let i = msg.p(format!("{lead}\n{url}"));
            msg.plain_link(i, url)
        }
        _ => button(msg, label, url),
    };
    msg.p(outro);
    if layout == "button_and_plain" {
        let lead = g.tr(
            &["If the button doesn't work, paste this link into your browser:"],
            &["Если кнопка не работает, скопируйте ссылку в браузер:"],
        );
        let i = msg.p(format!("{lead} {url}"));
        msg.plain_link(i, url);
    }
    (link, layout)
}

struct LinkKind {
    template: &'static str,
    primary: &'static str,
    subjects: Phrases,
    intros: Phrases,
    outros: Phrases,
    labels: &'static [(&'static str, &'static str, &'static str)],
    paths: &'static [&'static str],
}

const VERIFY: LinkKind = LinkKind {
    template: "account.verify_email",
    primary: "account.verify_email",
    subjects: (
        &[
            "Verify your email address",
            "Confirm your email for {b}",
            "Please verify your email",
            "Activate your {b} account",
        ],
        &[
            "Подтвердите адрес электронной почты",
            "Подтвердите почту для {b}",
            "Активируйте учётную запись {b}",
        ],
    ),
    intros: (
        &[
            "Thanks for signing up for {b}. Please confirm your email address by clicking the button below.",
            "You're almost done. Verify your email address to finish creating your {b} account.",
        ],
        &[
            "Спасибо за регистрацию в {b}. Подтвердите адрес электронной почты, нажав на кнопку ниже.",
            "Осталось совсем немного: подтвердите адрес почты, чтобы завершить регистрацию в {b}.",
        ],
    ),
    outros: (
        &[
            "This link expires in 24 hours.",
            "If you didn't create an account, you can ignore this email.",
        ],
        &[
            "Ссылка действует 24 часа.",
            "Если вы не регистрировались, просто проигнорируйте это письмо.",
        ],
    ),
    labels: &[
        ("Verify email", "Подтвердить почту", "verify_email"),
        ("Verify email address", "Подтвердить адрес", "verify_email"),
        ("Confirm email address", "Подтвердить email", "verify_email"),
        ("Activate account", "Активировать аккаунт", "activate"),
    ],
    paths: &["verify?token=", "activate/", "email/confirm?t="],
};

const MAGIC: LinkKind = LinkKind {
    template: "account.magic_link",
    primary: "account.magic_link",
    subjects: (
        &[
            "Your sign-in link for {b}",
            "Sign in to {b}",
            "Your {b} login link",
        ],
        &[
            "Ссылка для входа в {b}",
            "Вход в {b}",
            "Ваша ссылка для входа",
        ],
    ),
    intros: (
        &[
            "Click the button below to sign in to {b}. The link works once and expires in 15 minutes.",
            "Here is the sign-in link you asked for.",
        ],
        &[
            "Нажмите на кнопку ниже, чтобы войти в {b}. Ссылка одноразовая и действует 15 минут.",
            "Вот ссылка для входа, которую вы запросили.",
        ],
    ),
    outros: (
        &[
            "If you didn't try to sign in, you can ignore this email.",
            "Don't forward this email: anyone with the link can sign in.",
        ],
        &[
            "Если вы не пытались войти, просто проигнорируйте это письмо.",
            "Не пересылайте это письмо: по ссылке может войти любой.",
        ],
    ),
    labels: &[
        ("Sign in with this link", "Войти по ссылке", "magic_sign_in"),
        ("Log in with this link", "Вход по ссылке", "magic_sign_in"),
        ("One-click sign in", "Войти одним нажатием", "magic_sign_in"),
    ],
    paths: &["magic/", "login/link?token=", "auth/email?code="],
};

const RESET: LinkKind = LinkKind {
    template: "account.password_reset",
    primary: "account.password_reset",
    subjects: (
        &[
            "Reset your password",
            "Password reset request",
            "Reset your {b} password",
            "Forgot your password?",
        ],
        &[
            "Сброс пароля",
            "Восстановление пароля",
            "Запрос на сброс пароля {b}",
        ],
    ),
    intros: (
        &[
            "We received a request to reset the password for your {b} account.",
            "Someone asked to reset your {b} password. If it was you, use the button below.",
        ],
        &[
            "Мы получили запрос на сброс пароля для вашего аккаунта {b}.",
            "Кто-то запросил восстановление пароля {b}. Если это были вы, нажмите на кнопку ниже.",
        ],
    ),
    outros: (
        &[
            "If you didn't request a password reset, you can ignore this email.",
            "The link is valid for one hour.",
        ],
        &[
            "Если вы не запрашивали сброс пароля, просто проигнорируйте это письмо.",
            "Ссылка действует один час.",
        ],
    ),
    labels: &[
        ("Reset password", "Сбросить пароль", "password_reset"),
        (
            "Reset your password",
            "Восстановить пароль",
            "password_reset",
        ),
        (
            "Set a new password",
            "Задать новый пароль",
            "password_reset",
        ),
        ("Choose a new password", "Сменить пароль", "password_reset"),
    ],
    paths: &["reset?token=", "password/reset/", "account/recover?t="],
};

/// Builds a security-link message of `kind` from `b`; the sender is set by the caller.
fn link_message(
    g: &mut G,
    kind: &LinkKind,
    b: &Brand,
    name: &str,
) -> (Msg, u32, &'static str, String) {
    let pairs = [("{b}", name)];
    let subject = fill(g.tr(kind.subjects.0, kind.subjects.1), &pairs);
    let mut msg = Msg::new(subject);
    let intro = fill(g.tr(kind.intros.0, kind.intros.1), &pairs);
    let outro = g.tr(kind.outros.0, kind.outros.1);
    let (en, ru, action) = g.pick(kind.labels);
    let label = if g.en() { en } else { ru };
    let host = g.host(b, &["", "accounts", "id", "login"]);
    let path = g.pick(kind.paths);
    let url = format!("https://{host}/{path}{}", values::token(&mut g.rng));
    let (link, layout) = link_body(g, &mut msg, &intro, label, &url, outro);
    if g.chance(600) {
        g.copyright(&mut msg, b, name);
    }
    let action = if layout == "plain_only" {
        kind.labels.first().map_or(action, |l| l.2)
    } else {
        action
    };
    (msg, link, action, format!("{}/{layout}", kind.template))
}

fn link_case(g: &mut G, kind: &LinkKind, weak: bool) -> Draft {
    let b = account_brand(g);
    let name = g.name(&b);
    let (mut msg, link, action, template) = link_message(g, kind, &b, name);
    if weak {
        weak_sender(g, &mut msg, &b, name);
    } else {
        g.brand_sender(&mut msg, &b, name, LOCALS, SUBS);
    }
    g.locale(&mut msg);
    let mut d = Draft::new(template, "account", msg, kind.primary);
    if weak {
        d = d.negative("unaligned");
    }
    let grade = link_grade(
        &d.msg.input,
        link,
        Risk {
            claim: true,
            ..Risk::default()
        },
    );
    d.labels.links.push(LinkLabel {
        link,
        action: action.into(),
        grade: Some(grade.into()),
    });
    d
}

pub(crate) fn verify_email(g: &mut G) -> Draft {
    link_case(g, &VERIFY, false)
}

pub(crate) fn magic_link(g: &mut G) -> Draft {
    link_case(g, &MAGIC, false)
}

pub(crate) fn password_reset(g: &mut G) -> Draft {
    link_case(g, &RESET, false)
}

pub(crate) fn password_reset_unaligned(g: &mut G) -> Draft {
    link_case(g, &RESET, true)
}

pub(crate) fn password_newsletter(g: &mut G) -> Draft {
    let b = if g.chance(500) {
        g.pick(PUBLISHERS)
    } else {
        g.pick(SERVICES)
    };
    let name = g.name(&b);
    let mut msg = Msg::new(fill(
        g.tr(
            &[
                "5 tips for a stronger password",
                "Why you should reset your password every year",
                "Security tips from {b}",
            ],
            &[
                "5 советов, как придумать надёжный пароль",
                "Зачем менять пароль раз в год",
                "Советы по безопасности от {b}",
            ],
        ),
        &[("{b}", name)],
    ));
    msg.h(g.tr(&["In this issue"], &["В этом выпуске"]));
    msg.p(g.tr(
        &["How to choose a strong password, when to reset your password, and why two-factor authentication matters."],
        &["Как придумать надёжный пароль, когда стоит сменить пароль и зачем нужна двухфакторная аутентификация."],
    ));
    let tricky = g.chance(350);
    let label = if tricky {
        g.tr(
            &["Learn how to reset your password"],
            &["Как восстановить пароль: инструкция"],
        )
    } else {
        g.tr(
            &["Read the article", "Read more"],
            &["Читать статью", "Подробнее"],
        )
    };
    let i = msg.p(label);
    let slug = values::token(&mut g.rng);
    msg.link(i, label, &format!("https://{}/blog/{slug}", b.domain), true);
    bulk(g, &mut msg, &b, name);
    g.brand_sender(
        &mut msg,
        &b,
        name,
        &["news", "newsletter"],
        &["", "news", "email"],
    );
    g.locale(&mut msg);
    let mut d = Draft::new(
        "account.password_reset/newsletter",
        "account",
        msg,
        "marketing.newsletter",
    )
    .negative("newsletter_link");
    if tricky {
        d = d.hard();
    }
    d.labels.unsubscribe = true;
    d
}

pub(crate) fn password_personal(g: &mut G) -> Draft {
    let to = g.person();
    let b = account_brand(g);
    let mut msg = Msg::new(g.tr(
        &["Re: shared account", "Password again"],
        &["Re: общий аккаунт", "Опять пароль"],
    ));
    let from = person_sender(g, &mut msg);
    msg.p(if g.en() {
        format!("Hi {},", to.first)
    } else {
        format!("Привет, {}!", to.first)
    });
    msg.p(if g.en() {
        format!(
            "I had to reset my password for the {} site twice this week. Can you remind me which email we used for the family account?",
            b.name
        )
    } else {
        format!(
            "Мне пришлось дважды за неделю сбрасывать пароль на сайте {}. Напомни, на какую почту мы регистрировали семейный аккаунт?",
            b.name
        )
    });
    if g.chance(500) {
        let url = format!("https://docs.example.org/s/{}", values::token(&mut g.rng));
        let i = msg.p(if g.en() {
            format!("The notes are here: {url}")
        } else {
            format!("Заметки здесь: {url}")
        });
        msg.plain_link(i, &url);
    }
    msg.p(if g.en() {
        format!("Thanks,\n{}", from.first)
    } else {
        format!("Спасибо,\n{}", from.first)
    });
    msg.signal(bento_input::HeaderSignal::Reply);
    g.locale(&mut msg);
    Draft::new(
        "account.password_reset/personal",
        "account",
        msg,
        "person.direct",
    )
    .negative("personal")
}

pub(crate) fn link_footer(g: &mut G) -> Draft {
    let b = account_brand(g);
    let name = g.name(&b);
    let mut msg = Msg::new(fill(
        g.tr(
            &["Finish setting up your {b} account"],
            &["Завершите настройку аккаунта {b}"],
        ),
        &[("{b}", name)],
    ));
    msg.p(g.greeting());
    msg.p(g.tr(
        &["Please confirm your email address to finish setting up your account."],
        &["Подтвердите адрес электронной почты, чтобы завершить настройку аккаунта."],
    ));
    msg.footer();
    let i = msg.p(g.tr(
        &["Not working? Confirm email"],
        &["Не получается? Подтвердить почту"],
    ));
    let url = format!(
        "https://{}/verify?token={}",
        b.domain,
        values::token(&mut g.rng)
    );
    msg.link(
        i,
        g.tr(&["Confirm email"], &["Подтвердить почту"]),
        &url,
        false,
    );
    g.brand_sender(&mut msg, &b, name, LOCALS, SUBS);
    g.locale(&mut msg);
    Draft::new(
        "account.verify_email/footer_link",
        "account",
        msg,
        "account.verify_email",
    )
    .negative("link_footer")
    .hard()
}

pub(crate) fn signin_alert(g: &mut G) -> Draft {
    let b = account_brand(g);
    let name = g.name(&b);
    let pairs = [("{b}", name)];
    let mut msg = Msg::new(fill(
        g.tr(
            &[
                "New sign-in to your {b} account",
                "New login from a new device",
                "Security alert: new sign-in",
            ],
            &[
                "Новый вход в аккаунт {b}",
                "Вход с нового устройства",
                "Выполнен вход в ваш аккаунт",
            ],
        ),
        &pairs,
    ));
    msg.p(fill(
        g.tr(
            &["We noticed a new sign-in to your {b} account."],
            &["Мы заметили новый вход в ваш аккаунт {b}."],
        ),
        &pairs,
    ));
    let device = g.tr(
        &[
            "Example Phone 12",
            "Laptop, Example Browser",
            "Tablet, Example OS",
        ],
        &[
            "Телефон Example Phone 12",
            "Ноутбук, браузер Example Browser",
            "Планшет Example OS",
        ],
    );
    let city = g.tr(
        &["Springfield", "Riverton", "Lakeside"],
        &["Энск", "Тестовск", "Примерово"],
    );
    msg.li(if g.en() {
        format!("Device: {device}")
    } else {
        format!("Устройство: {device}")
    });
    msg.li(if g.en() {
        format!("Location: {city}")
    } else {
        format!("Место: {city}")
    });
    msg.p(g.tr(
        &["If this was you, you don't need to do anything."],
        &["Если это были вы, ничего делать не нужно."],
    ));
    let with_link = g.chance(650);
    let mut link = None;
    if with_link {
        msg.p(g.tr(
            &["If this wasn't you, secure your account now:"],
            &["Если это были не вы, защитите аккаунт:"],
        ));
        let label = g.tr(
            &["Secure my account", "No, secure my account"],
            &["Это не я", "Защитить аккаунт"],
        );
        let host = g.host(&b, &["", "accounts", "id"]);
        let url = format!(
            "https://{host}/security/review?t={}",
            values::token(&mut g.rng)
        );
        link = Some(button(&mut msg, label, &url));
    }
    g.copyright(&mut msg, &b, name);
    g.brand_sender(&mut msg, &b, name, LOCALS, SUBS);
    g.locale(&mut msg);
    let mut d = Draft::new(
        if with_link {
            "account.signin_alert/deny_link"
        } else {
            "account.signin_alert/no_link"
        },
        "account",
        msg,
        "account.signin_alert",
    );
    if let Some(l) = link {
        let grade = link_grade(
            &d.msg.input,
            l,
            Risk {
                claim: true,
                ..Risk::default()
            },
        );
        d.labels.links.push(LinkLabel {
            link: l,
            action: "deny_sign_in".into(),
            grade: Some(grade.into()),
        });
    }
    d
}

pub(crate) fn security_change(g: &mut G) -> Draft {
    let b = account_brand(g);
    let name = g.name(&b);
    let k = g.rng.below(4);
    let subject = if g.en() {
        [
            "Your password was changed",
            "Two-factor authentication enabled",
            "Your email address was changed",
            "Your phone number was updated",
        ][k]
    } else {
        [
            "Пароль изменён",
            "Включена двухфакторная аутентификация",
            "Адрес электронной почты изменён",
            "Номер телефона изменён",
        ][k]
    };
    let mut msg = Msg::new(subject);
    msg.p(if g.en() {
        format!(
            "{} for your {name} account.",
            [
                "Your password was changed",
                "Two-factor authentication was turned on",
                "The email address was changed",
                "The phone number was updated",
            ][k]
        )
    } else {
        format!(
            "{} в аккаунте {name}.",
            [
                "Пароль изменён",
                "Включена двухфакторная аутентификация",
                "Адрес электронной почты изменён",
                "Номер телефона изменён",
            ][k]
        )
    });
    msg.p(g.tr(
        &["If you made this change, no action is needed."],
        &["Если это сделали вы, ничего делать не нужно."],
    ));
    let mut link = None;
    if g.chance(500) {
        let label = g.tr(&["Secure your account"], &["Защитить аккаунт"]);
        let url = format!(
            "https://{}/security?t={}",
            b.domain,
            values::token(&mut g.rng)
        );
        link = Some(button(&mut msg, label, &url));
    }
    g.copyright(&mut msg, &b, name);
    g.brand_sender(&mut msg, &b, name, LOCALS, SUBS);
    g.locale(&mut msg);
    let mut d = Draft::new(
        "account.security_change/notice",
        "account",
        msg,
        "account.security_change",
    );
    if let Some(l) = link {
        let grade = link_grade(
            &d.msg.input,
            l,
            Risk {
                claim: true,
                ..Risk::default()
            },
        );
        d.labels.links.push(LinkLabel {
            link: l,
            action: "deny_sign_in".into(),
            grade: Some(grade.into()),
        });
    }
    d
}

pub(crate) fn welcome(g: &mut G) -> Draft {
    let b = if g.chance(500) {
        g.pick(SERVICES)
    } else {
        g.pick(SHOPS)
    };
    let name = g.name(&b);
    let pairs = [("{b}", name)];
    let mut msg = Msg::new(fill(
        g.tr(
            &[
                "Welcome to {b}",
                "Thanks for signing up",
                "Your {b} account is ready",
            ],
            &[
                "Добро пожаловать в {b}",
                "Спасибо за регистрацию",
                "Ваш аккаунт {b} создан",
            ],
        ),
        &pairs,
    ));
    msg.h(g.tr(&["Welcome!", "Welcome aboard"], &["Добро пожаловать!"]));
    msg.p(fill(
        g.tr(
            &["Your account has been created. Here are a few things to try first:"],
            &["Ваш аккаунт создан. С чего можно начать:"],
        ),
        &pairs,
    ));
    for tip in if g.en() {
        [
            "Set up your profile",
            "Invite your team",
            "Install the mobile app",
        ]
    } else {
        [
            "Заполните профиль",
            "Пригласите коллег",
            "Установите мобильное приложение",
        ]
    } {
        msg.li(tip);
    }
    let label = g.tr(&["Get started"], &["Начать"]);
    let i = msg.p(label);
    msg.link(i, label, &format!("https://{}/start", b.domain), true);
    g.copyright(&mut msg, &b, name);
    g.brand_sender(
        &mut msg,
        &b,
        name,
        &["hello", "welcome", "no-reply"],
        &["", "mail"],
    );
    g.locale(&mut msg);
    Draft::new("account.welcome/tips", "account", msg, "account.welcome")
}

pub(crate) fn notice(g: &mut G) -> Draft {
    let b = account_brand(g);
    let name = g.name(&b);
    let mut msg = Msg::new(g.tr(
        &[
            "Updates to our terms",
            "We've updated our privacy policy",
            "Important changes to your account",
        ],
        &[
            "Изменения в пользовательском соглашении",
            "Мы обновили политику конфиденциальности",
            "Важные изменения в вашем аккаунте",
        ],
    ));
    msg.p(g.greeting());
    let i = msg.p(fill(
        g.tr(
            &["We're updating the terms of service for {b}. The new terms apply from next month; you don't need to do anything."],
            &["Мы обновляем пользовательское соглашение {b}. Новые условия начнут действовать со следующего месяца, ничего делать не нужно."],
        ),
        &[("{b}", name)],
    ));
    msg.link(
        i,
        g.tr(&["Read the updated terms"], &["Читать новую редакцию"]),
        &format!("https://{}/legal/terms", b.domain),
        false,
    );
    g.copyright(&mut msg, &b, name);
    g.brand_sender(&mut msg, &b, name, LOCALS, SUBS);
    g.locale(&mut msg);
    Draft::new("account.notice/terms", "account", msg, "account.notice")
}
