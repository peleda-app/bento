//! `commerce.*` and `delivery.*` templates and their hard negatives.

use bento_input::{BlockRole, HeaderSignal, Money as InputMoney, StructuredHint, StructuredItem};

use super::account::{bulk, person_sender};
use super::brands::{Brand, CARRIERS, PUBLISHERS, SERVICES, SHOPS};
use super::build::{Msg, Risk, link_grade};
use super::values::{self, Money, Tracking};
use super::{Draft, G, fill};
use crate::case::{AmountLabel, DateLabel, Labels, LinkLabel, RefLabel, TrackingLabel};

const ITEMS_EN: &[&str] = &[
    "Ceramic mug",
    "Wool socks, 2 pairs",
    "Desk lamp",
    "Notebook, A5",
    "Board game",
    "Coffee beans, 1 kg",
    "Rain jacket",
    "Puzzle, 1000 pieces",
];
const ITEMS_RU: &[&str] = &[
    "Керамическая кружка",
    "Шерстяные носки, 2 пары",
    "Настольная лампа",
    "Блокнот А5",
    "Настольная игра",
    "Кофе в зёрнах, 1 кг",
    "Дождевик",
    "Пазл на 1000 деталей",
];

fn item(g: &mut G) -> &'static str {
    g.tr(ITEMS_EN, ITEMS_RU)
}

fn amount(m: Money, role: &str) -> AmountLabel {
    AmountLabel {
        minor: m.minor,
        currency: m.currency.into(),
        role: role.into(),
    }
}

fn order_ref(n: &str) -> RefLabel {
    RefLabel {
        kind: "order".into(),
        value: n.into(),
    }
}

fn date_label(d: values::Date, role: &str) -> DateLabel {
    DateLabel {
        year: d.year,
        month: d.month,
        day: d.day,
        time: d.time,
        role: role.into(),
    }
}

fn input_money(m: Money) -> InputMoney {
    InputMoney {
        minor: m.minor,
        currency: m.currency.into(),
    }
}

pub(crate) fn order(g: &mut G) -> Draft {
    let b = g.pick(SHOPS);
    let name = g.name(&b);
    let n = values::order_number(&mut g.rng, b.initials);
    let total = values::money(&mut g.rng, g.lang, 8, 900);
    let total_w = values::fmt_money(&mut g.rng, g.lang, total);
    let pairs = [("{b}", name), ("{n}", n.as_str())];
    let mut msg = Msg::new(fill(
        g.tr(
            &[
                "Order confirmation #{n}",
                "Thank you for your order",
                "Your {b} order {n} is confirmed",
                "We've received your order",
            ],
            &[
                "Заказ №{n} оформлен",
                "Спасибо за заказ",
                "Ваш заказ {n} подтверждён",
                "Мы получили ваш заказ",
            ],
        ),
        &pairs,
    ));
    msg.h(g.tr(
        &["Thank you for your order!", "Order confirmed"],
        &["Спасибо за заказ!", "Заказ подтверждён"],
    ));
    msg.p(fill(
        g.tr(
            &["Order number: {n}", "Your order number is {n}."],
            &["Номер заказа: {n}", "Номер вашего заказа: {n}."],
        ),
        &pairs,
    ));
    for _ in 0..g.rng.range(1, 3) {
        msg.cell(item(g));
        msg.cell(g.tr(&["Qty: 1"], &["Кол-во: 1"]));
    }
    msg.cell(g.tr(&["Total"], &["Итого"]));
    msg.push(total_w, BlockRole::TableCell, true, false);
    let label = g.tr(
        &["View order", "View your order"],
        &["Посмотреть заказ", "Детали заказа"],
    );
    let i = msg.p(label);
    let link = msg.link(i, label, &format!("https://{}/orders/{n}", b.domain), true);
    if g.chance(300) {
        msg.signal(HeaderSignal::Structured);
        msg.input.structured.push(StructuredHint {
            item: StructuredItem::Order {
                number: Some(n.clone()),
                merchant: Some(b.name.into()),
                total: Some(input_money(total)),
            },
            below_forward: false,
        });
    }
    g.copyright(&mut msg, &b, name);
    g.brand_sender(
        &mut msg,
        &b,
        name,
        &["orders", "no-reply", "shop"],
        &["", "mail"],
    );
    g.locale(&mut msg);
    let mut d = Draft::new(
        "commerce.order/confirmation",
        "commerce",
        msg,
        "commerce.order",
    );
    d.labels.refs.push(order_ref(&n));
    d.labels.amounts.push(amount(total, "total"));
    d.labels.links.push(LinkLabel {
        link,
        action: "view_order".into(),
        grade: None,
    });
    d
}

fn receipt_body(g: &mut G, msg: &mut Msg, labels: &mut Labels) {
    msg.h(g.tr(
        &["Payment received", "Your receipt"],
        &["Оплата получена", "Ваш чек"],
    ));
    msg.p(g.tr(
        &["We've received your payment. Thank you!"],
        &["Мы получили вашу оплату. Спасибо!"],
    ));
    if g.chance(500) {
        let inv = values::invoice(&mut g.rng);
        msg.cell(g.tr(&["Invoice number"], &["Номер счёта"]));
        msg.cell(inv.clone());
        labels.refs.push(RefLabel {
            kind: "invoice".into(),
            value: inv,
        });
    } else {
        let n = values::order_number(&mut g.rng, "RC");
        msg.cell(g.tr(&["Order number"], &["Номер заказа"]));
        msg.cell(n.clone());
        labels.refs.push(order_ref(&n));
    }
    let m = values::money(&mut g.rng, g.lang, 3, 400);
    let w = values::fmt_money(&mut g.rng, g.lang, m);
    let paid = g.chance(500);
    msg.cell(match (g.en(), paid) {
        (true, true) => "Amount paid",
        (true, false) => "Total",
        (false, true) => "Оплачено",
        (false, false) => "Итого",
    });
    msg.push(w, BlockRole::TableCell, true, false);
    labels
        .amounts
        .push(amount(m, if paid { "paid" } else { "total" }));
    let tail = values::card_tail(&mut g.rng);
    msg.cell(g.tr(&["Payment method"], &["Способ оплаты"]));
    msg.cell(if g.en() {
        format!("Card •••• {tail}")
    } else {
        format!("Карта •••• {tail}")
    });
}

pub(crate) fn receipt(g: &mut G) -> Draft {
    let b = if g.chance(600) {
        g.pick(SHOPS)
    } else {
        g.pick(SERVICES)
    };
    let name = g.name(&b);
    let mut msg = Msg::new(fill(
        g.tr(
            &[
                "Your receipt from {b}",
                "Payment receipt",
                "Thanks for your purchase",
                "Receipt for your payment",
            ],
            &[
                "Ваш чек от {b}",
                "Чек об оплате",
                "Спасибо за покупку",
                "Электронный чек",
            ],
        ),
        &[("{b}", name)],
    ));
    let mut labels = Labels::default();
    receipt_body(g, &mut msg, &mut labels);
    g.copyright(&mut msg, &b, name);
    g.brand_sender(
        &mut msg,
        &b,
        name,
        &["receipts", "billing", "no-reply"],
        &["", "mail"],
    );
    g.locale(&mut msg);
    let mut d = Draft::new(
        "commerce.receipt/table",
        "commerce",
        msg,
        "commerce.receipt",
    );
    d.labels.refs = labels.refs;
    d.labels.amounts = labels.amounts;
    d
}

pub(crate) fn receipt_forwarded(g: &mut G) -> Draft {
    let to = g.person();
    let b = g.pick(SHOPS);
    let mut msg = Msg::new(fill(
        g.tr(&["Fwd: Your receipt from {b}"], &["Fwd: Ваш чек от {b}"]),
        &[("{b}", b.name)],
    ));
    let from = person_sender(g, &mut msg);
    msg.p(if g.en() {
        format!(
            "Hi {}, here's the receipt for the tickets. Could you send me half when you have a minute?",
            to.first
        )
    } else {
        format!(
            "Привет, {}! Пересылаю чек за билеты. Переведи, пожалуйста, половину, когда будет минутка.",
            to.first
        )
    });
    msg.p(from.first);
    msg.forward(g.tr(
        &[
            "---------- Forwarded message ---------",
            "Begin forwarded message:",
        ],
        &[
            "-------- Пересылаемое сообщение --------",
            "---------- Forwarded message ---------",
        ],
    ));
    receipt_body(g, &mut msg, &mut Labels::default());
    g.locale(&mut msg);
    let mut d = Draft::new(
        "commerce.receipt/forwarded",
        "commerce",
        msg,
        "person.direct",
    )
    .negative("forwarded");
    d.labels.secondary.push("commerce.receipt".into());
    d
}

pub(crate) fn refund(g: &mut G) -> Draft {
    let b = g.pick(SHOPS);
    let name = g.name(&b);
    let n = values::order_number(&mut g.rng, b.initials);
    let m = values::money(&mut g.rng, g.lang, 5, 500);
    let w = values::fmt_money(&mut g.rng, g.lang, m);
    let pairs = [("{n}", n.as_str()), ("{amt}", w.as_str())];
    let mut msg = Msg::new(fill(
        g.tr(
            &[
                "Your refund has been processed",
                "Refund confirmation",
                "We've issued a refund for order {n}",
            ],
            &[
                "Возврат средств оформлен",
                "Подтверждение возврата",
                "Возврат по заказу {n}",
            ],
        ),
        &pairs,
    ));
    msg.p(g.greeting());
    msg.p(fill(
        g.tr(
            &[
                "We've issued a refund of {amt} for your order {n}.",
                "Your return was received. Refund amount: {amt} (order number {n}).",
            ],
            &[
                "Мы оформили возврат {amt} по заказу {n}.",
                "Мы получили ваш возврат. Сумма возврата: {amt} (номер заказа {n}).",
            ],
        ),
        &pairs,
    ));
    msg.p(g.tr(
        &["The money will appear on your card within 5 to 10 business days."],
        &["Деньги поступят на карту в течение 5–10 рабочих дней."],
    ));
    g.copyright(&mut msg, &b, name);
    g.brand_sender(&mut msg, &b, name, &["returns", "no-reply"], &["", "mail"]);
    g.locale(&mut msg);
    let mut d = Draft::new("commerce.refund/notice", "commerce", msg, "commerce.refund");
    d.labels.refs.push(order_ref(&n));
    d.labels.amounts.push(amount(m, "refund"));
    d
}

pub(crate) fn subscription(g: &mut G) -> Draft {
    let b = if g.chance(500) {
        g.pick(PUBLISHERS)
    } else {
        g.pick(SERVICES)
    };
    let name = g.name(&b);
    let date = values::date(&mut g.rng, false);
    let dw = values::fmt_date(&mut g.rng, g.lang, date);
    let m = values::money(&mut g.rng, g.lang, 3, 30);
    let w = values::fmt_money(&mut g.rng, g.lang, m);
    let pairs = [
        ("{b}", name),
        ("{date}", dw.as_str()),
        ("{amt}", w.as_str()),
    ];
    let mut msg = Msg::new(g.tr(
        &[
            "Your subscription will renew soon",
            "Subscription renewal reminder",
            "Your free trial ends soon",
        ],
        &[
            "Ваша подписка скоро продлится",
            "Напоминание о продлении подписки",
            "Пробный период скоро закончится",
        ],
    ));
    msg.p(g.greeting());
    msg.p(fill(
        g.tr(
            &["Your {b} Premium subscription will renew automatically on {date}. You will be charged {amt}."],
            &["Подписка {b} Премиум автоматически продлится {date}. С карты будет списано {amt}."],
        ),
        &pairs,
    ));
    let label = g.tr(&["Manage subscription"], &["Управлять подпиской"]);
    let i = msg.p(label);
    msg.link(
        i,
        label,
        &format!("https://{}/account/subscription", b.domain),
        true,
    );
    g.copyright(&mut msg, &b, name);
    g.brand_sender(&mut msg, &b, name, &["billing", "no-reply"], &["", "mail"]);
    g.locale(&mut msg);
    let mut d = Draft::new(
        "commerce.subscription/renewal",
        "commerce",
        msg,
        "commerce.subscription",
    );
    d.labels.dates.push(date_label(date, "due"));
    d.labels.amounts.push(amount(m, "charge"));
    d
}

pub(crate) fn cart(g: &mut G) -> Draft {
    let b = g.pick(SHOPS);
    let name = g.name(&b);
    let it = item(g);
    let mut msg = Msg::new(fill(
        g.tr(
            &[
                "You left something in your cart",
                "Your cart is waiting",
                "Back in stock: {item}",
            ],
            &[
                "Вы забыли товары в корзине",
                "Ваша корзина ждёт",
                "Снова в наличии: {item}",
            ],
        ),
        &[("{item}", it)],
    ));
    msg.p(g.tr(
        &["Still thinking it over? The items in your cart are waiting for you."],
        &["Ещё думаете? Товары в вашей корзине ждут вас."],
    ));
    msg.li(it);
    let label = g.tr(&["Return to cart"], &["Вернуться в корзину"]);
    let i = msg.p(label);
    msg.link(i, label, &format!("https://{}/cart", b.domain), true);
    bulk(g, &mut msg, &b, name);
    g.brand_sender(&mut msg, &b, name, &["hello", "shop"], &["", "email"]);
    g.locale(&mut msg);
    let mut d = Draft::new("commerce.cart/reminder", "commerce", msg, "commerce.cart");
    d.labels.unsubscribe = true;
    d
}

fn track_link(g: &mut G, msg: &mut Msg, b: &Brand, number: &str) -> u32 {
    let label = g.tr(
        &["Track your package", "Track parcel", "Track shipment"],
        &["Отследить посылку", "Отследить заказ"],
    );
    let i = msg.p(label);
    msg.link(
        i,
        label,
        &format!("https://{}/track/{number}", b.domain),
        true,
    )
}

/// A shipment message with tracking number `t`; returns the draft with labels for the number,
/// the track link, the delivery date and the order number.
/// A shipping notice for `t`. Only a number that passes its check digit (`valid`) is also given as
/// a structured `ParcelDelivery`: a sender's own markup is trusted, so a bad-check-digit negative
/// keeps its number in the text alone.
fn shipment_with(g: &mut G, t: Tracking, valid: bool, template: &str) -> Draft {
    let b = if g.chance(500) {
        g.pick(CARRIERS)
    } else {
        g.pick(SHOPS)
    };
    let name = g.name(&b);
    let status = g.rng.below(4);
    let subject = if g.en() {
        [
            "Your order has shipped",
            "Your parcel is on its way",
            "Out for delivery today",
            "Your package has been delivered",
        ][status]
    } else {
        [
            "Ваш заказ отправлен",
            "Посылка в пути",
            "Курьер уже в пути",
            "Посылка доставлена",
        ][status]
    };
    let mut msg = Msg::new(subject);
    let mut order = None;
    let line = if g.en() {
        [
            "Good news: your order has shipped.",
            "Your parcel is in transit.",
            "Your parcel is out for delivery today.",
            "Your parcel was delivered.",
        ][status]
    } else {
        [
            "Хорошие новости: ваш заказ отправлен.",
            "Ваша посылка в пути.",
            "Сегодня курьер доставит вашу посылку.",
            "Ваша посылка доставлена.",
        ][status]
    };
    msg.p(line);
    if g.chance(400) {
        let n = values::order_number(&mut g.rng, b.initials);
        msg.p(if g.en() {
            format!("Order number: {n}")
        } else {
            format!("Номер заказа: {n}")
        });
        order = Some(n);
    }
    match g.rng.below(3) {
        0 => {
            msg.p(if g.en() {
                format!("Tracking number: {}", t.written)
            } else {
                format!("Трек-номер: {}", t.written)
            });
        }
        1 => {
            msg.cell(g.tr(&["Tracking number"], &["Номер отслеживания"]));
            msg.push(t.written.clone(), BlockRole::TableCell, true, false);
        }
        _ => {
            msg.p(g.tr(&["Your tracking number:"], &["Ваш трек-номер:"]));
            msg.strong(t.written.clone());
        }
    }
    let mut date = None;
    if status < 2 && g.chance(600) {
        let dt = values::date(&mut g.rng, false);
        let w = values::fmt_date(&mut g.rng, g.lang, dt);
        msg.p(if g.en() {
            format!("Estimated delivery: {w}")
        } else {
            format!("Ожидаемая дата доставки: {w}")
        });
        date = Some(dt);
    }
    let link = track_link(g, &mut msg, &b, &t.number);
    if g.chance(250) && valid {
        msg.signal(HeaderSignal::Structured);
        msg.input.structured.push(StructuredHint {
            item: StructuredItem::Parcel {
                carrier: Some(b.name.into()),
                tracking_number: Some(t.number.clone()),
            },
            below_forward: false,
        });
    }
    g.copyright(&mut msg, &b, name);
    g.brand_sender(
        &mut msg,
        &b,
        name,
        &["shipping", "tracking", "no-reply"],
        &["", "notify"],
    );
    g.locale(&mut msg);
    let mut d = Draft::new(template.to_string(), "delivery", msg, "delivery.shipment");
    d.labels.links.push(LinkLabel {
        link,
        action: "track".into(),
        grade: None,
    });
    if let Some(n) = order {
        d.labels.refs.push(order_ref(&n));
    }
    if let Some(dt) = date {
        d.labels.dates.push(date_label(dt, "delivery"));
    }
    d
}

pub(crate) fn shipment(g: &mut G) -> Draft {
    let t = values::tracking(&mut g.rng, g.lang, true);
    let mut d = shipment_with(g, t.clone(), true, "delivery.shipment/status");
    d.labels.tracking.push(TrackingLabel {
        carrier: t.carrier.into(),
        number: t.number,
    });
    d
}

pub(crate) fn shipment_bad_check(g: &mut G) -> Draft {
    let t = values::tracking(&mut g.rng, g.lang, false);
    shipment_with(g, t, false, "delivery.shipment/bad_check").negative("bad_check_digit")
}

pub(crate) fn shipment_order_number(g: &mut G) -> Draft {
    let b = g.pick(SHOPS);
    let name = g.name(&b);
    let body = format!(
        "{}{}",
        g.rng.range(1, 9),
        g.rng.range(1_000_000_000, 1_999_999_999)
    );
    let n = format!("{body}{}", values::fedex12_check(&body));
    let mut msg = Msg::new(g.tr(
        &["Order confirmation", "Your order is confirmed"],
        &["Заказ оформлен", "Ваш заказ подтверждён"],
    ));
    msg.p(g.tr(
        &["Thanks for shopping with us. We're preparing your order."],
        &["Спасибо за покупку. Мы собираем ваш заказ."],
    ));
    msg.p(if g.en() {
        format!("Order number: {n}")
    } else {
        format!("Номер заказа: {n}")
    });
    msg.p(g.tr(
        &["We'll send the tracking details when it ships."],
        &["Мы пришлём данные для отслеживания, когда заказ будет отправлен."],
    ));
    g.copyright(&mut msg, &b, name);
    g.brand_sender(&mut msg, &b, name, &["orders", "no-reply"], &["", "mail"]);
    g.locale(&mut msg);
    let mut d = Draft::new(
        "delivery.shipment/order_number",
        "delivery",
        msg,
        "commerce.order",
    )
    .negative("parcel_order_number")
    .hard();
    d.labels.refs.push(order_ref(&n));
    d
}

pub(crate) fn shipment_phone(g: &mut G) -> Draft {
    let b = g.pick(CARRIERS);
    let name = g.name(&b);
    let body = format!(
        "{}{}",
        g.rng.range(1, 9),
        g.rng.range(10_000_000, 99_999_999)
    );
    let phone = format!("{body}{}", values::dhl_check(&body));
    let mut msg = Msg::new(g.tr(
        &["The courier could not reach you"],
        &["Курьер не смог до вас дозвониться"],
    ));
    msg.p(g.tr(
        &["Our courier tried to call you about your delivery today."],
        &["Сегодня наш курьер пытался связаться с вами по поводу доставки."],
    ));
    msg.p(if g.en() {
        format!("Please call the courier back: {phone}")
    } else {
        format!("Перезвоните, пожалуйста, курьеру по телефону {phone}")
    });
    g.copyright(&mut msg, &b, name);
    g.brand_sender(
        &mut msg,
        &b,
        name,
        &["courier", "no-reply"],
        &["", "notify"],
    );
    g.locale(&mut msg);
    Draft::new("delivery.issue/phone", "delivery", msg, "delivery.issue")
        .negative("parcel_phone")
        .hard()
}

pub(crate) fn delivery_issue(g: &mut G) -> Draft {
    let b = g.pick(CARRIERS);
    let name = g.name(&b);
    let t = values::tracking(&mut g.rng, g.lang, true);
    let kind = g.rng.below(3);
    let subject = if g.en() {
        [
            "Delivery attempt failed",
            "Your parcel is held at customs",
            "Delivery delayed",
        ][kind]
    } else {
        [
            "Не удалось доставить посылку",
            "Посылка задержана на таможне",
            "Доставка задерживается",
        ][kind]
    };
    let mut msg = Msg::new(subject);
    msg.p(if g.en() {
        [
            "We tried to deliver your parcel today, but nobody was home.",
            "Your parcel is waiting for customs clearance.",
            "Your parcel is delayed because of bad weather.",
        ][kind]
    } else {
        [
            "Сегодня мы пытались доставить вашу посылку, но никого не было дома.",
            "Ваша посылка ожидает таможенного оформления.",
            "Ваша посылка задерживается из-за погодных условий.",
        ][kind]
    });
    msg.p(if g.en() {
        format!("Tracking number: {}", t.written)
    } else {
        format!("Трек-номер: {}", t.written)
    });
    let mut due = None;
    let mut pay = None;
    if kind == 1 {
        let m = values::money(&mut g.rng, g.lang, 5, 80);
        let w = values::fmt_money(&mut g.rng, g.lang, m);
        msg.p(if g.en() {
            format!("Amount due: {w}")
        } else {
            format!("К оплате: {w}")
        });
        due = Some(m);
        let label = g.tr(&["Pay now"], &["Оплатить"]);
        let i = msg.p(label);
        pay = Some(msg.link(
            i,
            label,
            &format!("https://{}/customs/{}", b.domain, t.number),
            true,
        ));
    } else {
        let label = g.tr(&["Reschedule delivery"], &["Перенести доставку"]);
        let i = msg.p(label);
        msg.link(i, label, &format!("https://{}/reschedule", b.domain), true);
    }
    g.copyright(&mut msg, &b, name);
    g.brand_sender(
        &mut msg,
        &b,
        name,
        &["no-reply", "support"],
        &["", "notify"],
    );
    g.locale(&mut msg);
    let mut d = Draft::new(
        format!("delivery.issue/{}", ["missed", "customs", "delayed"][kind]),
        "delivery",
        msg,
        "delivery.issue",
    );
    d.labels.tracking.push(TrackingLabel {
        carrier: t.carrier.into(),
        number: t.number,
    });
    if let Some(m) = due {
        d.labels.amounts.push(amount(m, "due"));
    }
    if let Some(l) = pay {
        let grade = link_grade(
            &d.msg.input,
            l,
            Risk {
                claim: true,
                class_disagrees: true,
                ..Risk::default()
            },
        );
        d.labels.links.push(LinkLabel {
            link: l,
            action: "pay".into(),
            grade: Some(grade.into()),
        });
    }
    d
}

pub(crate) fn pickup(g: &mut G) -> Draft {
    let b = g.pick(CARRIERS);
    let name = g.name(&b);
    let until = values::date(&mut g.rng, false);
    let uw = values::fmt_date(&mut g.rng, g.lang, until);
    let mut msg = Msg::new(g.tr(
        &[
            "Your parcel is ready for pickup",
            "Ready for collection at your pickup point",
            "Your order is waiting at the parcel locker",
        ],
        &[
            "Посылка готова к выдаче",
            "Заказ ожидает в пункте выдачи",
            "Заказ доставлен в постамат",
        ],
    ));
    msg.p(g.tr(
        &["Your parcel has arrived at the pickup point."],
        &["Ваша посылка прибыла в пункт выдачи."],
    ));
    msg.p(g.tr(
        &["Address: 12 Example Road, Springfield"],
        &["Адрес: г. Энск, ул. Примерная, д. 12"],
    ));
    msg.p(if g.en() {
        format!("Please collect it by {uw}.")
    } else {
        format!("Заберите посылку до {uw}.")
    });
    let mut tracking = None;
    if g.chance(500) {
        let t = values::tracking(&mut g.rng, g.lang, true);
        msg.p(if g.en() {
            format!("Tracking number: {}", t.written)
        } else {
            format!("Трек-номер: {}", t.written)
        });
        tracking = Some(t);
    }
    g.copyright(&mut msg, &b, name);
    g.brand_sender(&mut msg, &b, name, &["pickup", "no-reply"], &["", "notify"]);
    g.locale(&mut msg);
    let mut d = Draft::new("delivery.pickup/point", "delivery", msg, "delivery.pickup");
    d.labels.dates.push(date_label(until, "expiry"));
    if let Some(t) = tracking {
        d.labels.tracking.push(TrackingLabel {
            carrier: t.carrier.into(),
            number: t.number,
        });
    }
    d
}
