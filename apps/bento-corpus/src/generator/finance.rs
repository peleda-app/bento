//! `travel.*` and `finance.*` templates and their hard negatives.

use bento_input::{BlockRole, HeaderSignal, ReservationKind, StructuredHint, StructuredItem};

use super::account::{bulk, weak_sender};
use super::brands::{AIRLINES, BANKS, BILLERS, HOTELS, SHOPS};
use super::build::{Msg, Risk, link_grade};
use super::values::{self, Date, Money};
use super::{Draft, G, fill};
use crate::case::{AmountLabel, DateLabel, LinkLabel, RefLabel};

const CITIES_EN: &[&str] = &[
    "Springfield",
    "Riverton",
    "Lakeside",
    "Hillview",
    "Bayport",
    "Oakdale",
];
const CITIES_RU: &[&str] = &[
    "Энск",
    "Тестовск",
    "Примерово",
    "Образцовск",
    "Новый Шаблон",
    "Макетово",
];
const MONTHS_EN: &[&str] = &["January", "March", "May", "July", "September", "November"];
const MONTHS_RU: &[&str] = &["январь", "март", "май", "июль", "сентябрь", "ноябрь"];

fn amount(m: Money, role: &str) -> AmountLabel {
    AmountLabel {
        minor: m.minor,
        currency: m.currency.into(),
        role: role.into(),
    }
}

fn date_label(d: Date, role: &str) -> DateLabel {
    DateLabel {
        year: d.year,
        month: d.month,
        day: d.day,
        time: d.time,
        role: role.into(),
    }
}

/// Days from 1970-01-01 to the date (Howard Hinnant's `days_from_civil`).
fn unix_seconds(d: Date) -> i64 {
    let y = i64::from(d.year) - i64::from(d.month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(d.month);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(d.day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let (h, mi) = d.time.unwrap_or((0, 0));
    days * 86_400 + i64::from(h) * 3600 + i64::from(mi) * 60
}

fn two_cities(g: &mut G) -> (&'static str, &'static str) {
    let list = if g.en() { CITIES_EN } else { CITIES_RU };
    let a = g.rng.below(list.len());
    let b = (a + 1 + g.rng.below(list.len() - 1)) % list.len();
    (list[a], list[b])
}

pub(crate) fn flight(g: &mut G) -> Draft {
    let b = g.pick(AIRLINES);
    let name = g.name(&b);
    let (from, to) = two_cities(g);
    let pnr = values::pnr(&mut g.rng);
    let ticket = values::ticket(&mut g.rng);
    let number = format!("{} {}", b.initials, g.rng.range(100, 2999));
    let dep = values::date(&mut g.rng, true);
    let arr = Date {
        time: dep.time.map(|(h, m)| ((h + 2) % 24, m)),
        ..dep
    };
    let arr = if dep.time.is_some_and(|(h, _)| h >= 22) {
        values::later(arr, 1)
    } else {
        arr
    };
    let checkin = g.chance(400);
    let pairs = [("{from}", from), ("{to}", to), ("{b}", name)];
    let subject = if checkin {
        g.tr(
            &[
                "Check in for your flight to {to}",
                "Online check-in is open",
            ],
            &[
                "Онлайн-регистрация на рейс в {to}",
                "Открыта регистрация на рейс",
            ],
        )
    } else {
        g.tr(
            &[
                "Your flight booking confirmation",
                "Booking confirmed: {from} to {to}",
                "Your e-ticket receipt",
            ],
            &[
                "Подтверждение бронирования рейса",
                "Бронирование подтверждено: {from} — {to}",
                "Маршрутная квитанция",
            ],
        )
    };
    let mut msg = Msg::new(fill(subject, &pairs));
    msg.h(g.tr(
        &["Your trip is booked", "Have a good flight"],
        &["Ваш рейс забронирован", "Хорошего полёта"],
    ));
    msg.p(fill(
        g.tr(
            &["{from} to {to} with {b}"],
            &["{from} — {to}, авиакомпания {b}"],
        ),
        &pairs,
    ));
    msg.cell(g.tr(&["Booking reference"], &["Код бронирования"]));
    msg.push(pnr.clone(), BlockRole::TableCell, true, false);
    let with_ticket = g.chance(600);
    if with_ticket {
        msg.cell(g.tr(&["E-ticket number"], &["Номер билета"]));
        msg.cell(ticket.clone());
    }
    msg.cell(g.tr(&["Flight"], &["Рейс"]));
    msg.cell(number);
    let dep_w = values::fmt_date(&mut g.rng, g.lang, dep);
    msg.cell(g.tr(&["Departure"], &["Вылет"]));
    msg.cell(dep_w);
    let with_arrival = g.chance(500);
    if with_arrival {
        let arr_w = values::fmt_date(&mut g.rng, g.lang, arr);
        msg.cell(g.tr(&["Arrival"], &["Прилёт"]));
        msg.cell(arr_w);
    }
    let (label, action, path) = if checkin {
        (
            g.tr(
                &["Check in now", "Check in online"],
                &["Пройти регистрацию"],
            ),
            "check_in",
            "checkin",
        )
    } else {
        (
            g.tr(
                &["Manage booking", "Manage your booking"],
                &["Управление бронированием"],
            ),
            "manage_booking",
            "manage",
        )
    };
    let i = msg.p(label);
    let link = msg.link(
        i,
        label,
        &format!("https://{}/{path}?pnr={pnr}", b.domain),
        true,
    );
    if g.chance(300) {
        msg.signal(HeaderSignal::Structured);
        msg.input.structured.push(StructuredHint {
            item: StructuredItem::Reservation {
                kind: ReservationKind::Flight,
                reference: Some(pnr.clone()),
                provider: Some(b.name.into()),
                start: Some(unix_seconds(dep)),
            },
            below_forward: false,
        });
    }
    g.copyright(&mut msg, &b, name);
    g.brand_sender(
        &mut msg,
        &b,
        name,
        &["booking", "no-reply", "checkin"],
        &["", "mail"],
    );
    g.locale(&mut msg);
    let mut d = Draft::new(
        if checkin {
            "travel.flight/checkin"
        } else {
            "travel.flight/booking"
        },
        "travel",
        msg,
        "travel.flight",
    );
    d.labels.refs.push(RefLabel {
        kind: "booking".into(),
        value: pnr,
    });
    if with_ticket {
        d.labels.refs.push(RefLabel {
            kind: "ticket".into(),
            value: ticket,
        });
    }
    d.labels.dates.push(date_label(dep, "departure"));
    if with_arrival {
        d.labels.dates.push(date_label(arr, "arrival"));
    }
    d.labels.links.push(LinkLabel {
        link,
        action: action.into(),
        grade: None,
    });
    d
}

pub(crate) fn lodging(g: &mut G) -> Draft {
    let b = g.pick(HOTELS);
    let name = g.name(&b);
    let conf = values::confirmation(&mut g.rng, b.initials);
    let check_in = values::date(&mut g.rng, false);
    let nights = u8::try_from(g.rng.range(1, 7)).unwrap_or(1);
    let check_out = values::later(check_in, nights);
    let total = values::money(&mut g.rng, g.lang, 60, 1500);
    let total_w = values::fmt_money(&mut g.rng, g.lang, total);
    let mut msg = Msg::new(fill(
        g.tr(
            &[
                "Your reservation is confirmed",
                "Booking confirmation: {b}",
                "Your upcoming stay",
            ],
            &[
                "Ваше бронирование подтверждено",
                "Подтверждение бронирования: {b}",
                "Ваше предстоящее проживание",
            ],
        ),
        &[("{b}", name)],
    ));
    msg.h(g.tr(&["We look forward to your stay"], &["Ждём вас!"]));
    msg.cell(g.tr(&["Confirmation number"], &["Номер бронирования"]));
    msg.push(conf.clone(), BlockRole::TableCell, true, false);
    let ci = values::fmt_date(&mut g.rng, g.lang, check_in);
    let co = values::fmt_date(&mut g.rng, g.lang, check_out);
    msg.cell(g.tr(&["Check-in"], &["Заезд"]));
    msg.cell(ci);
    msg.cell(g.tr(&["Check-out"], &["Выезд"]));
    msg.cell(co);
    msg.cell(g.tr(&["Total"], &["Итого"]));
    msg.cell(total_w);
    let label = g.tr(
        &["Manage booking", "View your reservation"],
        &["Управление бронированием"],
    );
    let i = msg.p(label);
    let link = msg.link(
        i,
        label,
        &format!("https://{}/reservations/{conf}", b.domain),
        true,
    );
    if g.chance(300) {
        msg.signal(HeaderSignal::Structured);
        msg.input.structured.push(StructuredHint {
            item: StructuredItem::Reservation {
                kind: ReservationKind::Lodging,
                reference: Some(conf.clone()),
                provider: Some(b.name.into()),
                start: Some(unix_seconds(check_in)),
            },
            below_forward: false,
        });
    }
    g.copyright(&mut msg, &b, name);
    g.brand_sender(
        &mut msg,
        &b,
        name,
        &["reservations", "no-reply"],
        &["", "mail"],
    );
    g.locale(&mut msg);
    let mut d = Draft::new(
        "travel.lodging/confirmation",
        "travel",
        msg,
        "travel.lodging",
    );
    d.labels.refs.push(RefLabel {
        kind: "booking".into(),
        value: conf,
    });
    d.labels.dates.push(date_label(check_in, "check_in"));
    d.labels.dates.push(date_label(check_out, "check_out"));
    d.labels.amounts.push(amount(total, "total"));
    d.labels.links.push(LinkLabel {
        link,
        action: "manage_booking".into(),
        grade: None,
    });
    d
}

fn transaction_message(g: &mut G) -> (Msg, Vec<AmountLabel>, super::brands::Brand, &'static str) {
    let b = g.pick(BANKS);
    let name = g.name(&b);
    let m = values::money(&mut g.rng, g.lang, 2, 900);
    let w = values::fmt_money(&mut g.rng, g.lang, m);
    let tail = values::card_tail(&mut g.rng);
    let merchant = g.pick(SHOPS).name;
    let pairs = [
        ("{amt}", w.as_str()),
        ("{m}", merchant),
        ("{tail}", tail.as_str()),
    ];
    let mut msg = Msg::new(fill(
        g.tr(
            &[
                "Transaction alert",
                "You spent {amt} at {m}",
                "Card payment notification",
            ],
            &[
                "Уведомление об операции",
                "Покупка на {amt} в {m}",
                "Списание по карте",
            ],
        ),
        &pairs,
    ));
    msg.p(fill(
        g.tr(
            &[
                "Your card ending in {tail} was charged {amt} at {m}.",
                "Purchase of {amt} at {m} with card •••• {tail}.",
            ],
            &[
                "Покупка {amt} в {m} по карте *{tail}.",
                "Списание {amt} по карте, оканчивающейся на {tail}, в {m}.",
            ],
        ),
        &pairs,
    ));
    let mut amounts = vec![amount(m, "charge")];
    if g.chance(500) {
        let bal = Money {
            minor: m.minor * i64::from(g.rng.range(3, 40)) + 1234,
            currency: m.currency,
        };
        let bw = values::fmt_money(&mut g.rng, g.lang, bal);
        msg.p(if g.en() {
            format!("Available balance: {bw}")
        } else {
            format!("Доступный остаток: {bw}")
        });
        amounts.push(amount(bal, "balance"));
    }
    msg.p(g.tr(
        &["If you don't recognise this transaction, block your card in the app."],
        &["Если вы не совершали эту операцию, заблокируйте карту в приложении."],
    ));
    (msg, amounts, b, name)
}

pub(crate) fn transaction(g: &mut G) -> Draft {
    let (mut msg, amounts, b, name) = transaction_message(g);
    g.copyright(&mut msg, &b, name);
    g.brand_sender(&mut msg, &b, name, &["alerts", "no-reply"], &["", "notify"]);
    g.locale(&mut msg);
    let mut d = Draft::new(
        "finance.transaction/alert",
        "finance",
        msg,
        "finance.transaction",
    );
    d.labels.amounts = amounts;
    d
}

pub(crate) fn transaction_unaligned(g: &mut G) -> Draft {
    let (mut msg, amounts, b, name) = transaction_message(g);
    weak_sender(g, &mut msg, &b, name);
    g.locale(&mut msg);
    let mut d = Draft::new(
        "finance.transaction/alert",
        "finance",
        msg,
        "finance.transaction",
    )
    .negative("unaligned");
    d.labels.amounts = amounts;
    d
}

pub(crate) fn statement(g: &mut G) -> Draft {
    let b = g.pick(BANKS);
    let name = g.name(&b);
    let month = g.tr(MONTHS_EN, MONTHS_RU);
    let pairs = [("{month}", month), ("{b}", name)];
    let mut msg = Msg::new(fill(
        g.tr(
            &[
                "Your statement is ready",
                "Your monthly statement is available",
                "Card statement for {month}",
            ],
            &[
                "Выписка по счёту готова",
                "Ежемесячная выписка доступна",
                "Выписка по карте за {month}",
            ],
        ),
        &pairs,
    ));
    msg.p(fill(
        g.tr(
            &["Your {b} statement for {month} is now available."],
            &["Выписка {b} за {month} уже доступна."],
        ),
        &pairs,
    ));
    let mut balance = None;
    if g.chance(500) {
        let m = values::money(&mut g.rng, g.lang, 50, 5000);
        let w = values::fmt_money(&mut g.rng, g.lang, m);
        msg.p(if g.en() {
            format!("Statement balance: {w}")
        } else {
            format!("Баланс на дату выписки: {w}")
        });
        balance = Some(m);
    }
    let sign_in = g.chance(500);
    let label = if sign_in {
        g.tr(&["Sign in to view"], &["Войти, чтобы посмотреть"])
    } else {
        g.tr(&["View statement"], &["Посмотреть выписку"])
    };
    let i = msg.p(label);
    let link = msg.link(
        i,
        label,
        &format!("https://online.{}/statements", b.domain),
        true,
    );
    g.copyright(&mut msg, &b, name);
    g.brand_sender(
        &mut msg,
        &b,
        name,
        &["statements", "no-reply"],
        &["", "notify"],
    );
    g.locale(&mut msg);
    let mut d = Draft::new(
        "finance.statement/ready",
        "finance",
        msg,
        "finance.statement",
    );
    if let Some(m) = balance {
        d.labels.amounts.push(amount(m, "balance"));
    }
    if sign_in {
        let grade = link_grade(
            &d.msg.input,
            link,
            Risk {
                claim: true,
                class_disagrees: true,
                ..Risk::default()
            },
        );
        d.labels.links.push(LinkLabel {
            link,
            action: "sign_in".into(),
            grade: Some(grade.into()),
        });
    }
    d
}

pub(crate) fn bill(g: &mut G) -> Draft {
    let b = g.pick(BILLERS);
    let name = g.name(&b);
    let month = g.tr(MONTHS_EN, MONTHS_RU);
    let pairs = [("{month}", month), ("{b}", name)];
    let m = values::money(&mut g.rng, g.lang, 15, 400);
    let w = values::fmt_money(&mut g.rng, g.lang, m);
    let due = values::date(&mut g.rng, false);
    let due_w = values::fmt_date(&mut g.rng, g.lang, due);
    let mut msg = Msg::new(fill(
        g.tr(
            &[
                "Your bill is ready",
                "Payment reminder",
                "Your {b} bill for {month}",
            ],
            &[
                "Счёт на оплату готов",
                "Напоминание об оплате",
                "Счёт {b} за {month}",
            ],
        ),
        &pairs,
    ));
    msg.p(fill(
        g.tr(
            &["Your bill for {month} is ready."],
            &["Счёт за {month} готов."],
        ),
        &pairs,
    ));
    let mut invoice = None;
    if g.chance(500) {
        let inv = values::invoice(&mut g.rng);
        msg.cell(g.tr(&["Invoice number"], &["Номер счёта"]));
        msg.cell(inv.clone());
        invoice = Some(inv);
    }
    msg.cell(g.tr(&["Amount due"], &["Сумма к оплате"]));
    msg.push(w, BlockRole::TableCell, true, false);
    msg.cell(g.tr(&["Due date"], &["Срок оплаты"]));
    msg.cell(due_w);
    let pay = g.chance(600);
    let label = if pay {
        g.tr(
            &["Pay now", "Pay your bill"],
            &["Оплатить", "Оплатить счёт"],
        )
    } else {
        g.tr(&["View bill"], &["Посмотреть счёт"])
    };
    let i = msg.p(label);
    let link = msg.link(
        i,
        label,
        &format!("https://my.{}/bills/pay", b.domain),
        true,
    );
    g.copyright(&mut msg, &b, name);
    g.brand_sender(&mut msg, &b, name, &["billing", "no-reply"], &["", "mail"]);
    g.locale(&mut msg);
    let mut d = Draft::new("finance.bill/due", "finance", msg, "finance.bill");
    d.labels.amounts.push(amount(m, "due"));
    d.labels.dates.push(date_label(due, "due"));
    if let Some(inv) = invoice {
        d.labels.refs.push(RefLabel {
            kind: "invoice".into(),
            value: inv,
        });
    }
    if pay {
        let grade = link_grade(
            &d.msg.input,
            link,
            Risk {
                claim: true,
                class_disagrees: true,
                ..Risk::default()
            },
        );
        d.labels.links.push(LinkLabel {
            link,
            action: "pay".into(),
            grade: Some(grade.into()),
        });
    }
    d
}

pub(crate) fn bank_newsletter(g: &mut G) -> Draft {
    let b = g.pick(BANKS);
    let name = g.name(&b);
    let mut msg = Msg::new(fill(
        g.tr(
            &[
                "News from {b}",
                "{b} newsletter: saving tips for spring",
                "What's new at {b}",
            ],
            &[
                "Новости {b}",
                "Рассылка {b}: как копить весной",
                "Что нового в {b}",
            ],
        ),
        &[("{b}", name)],
    ));
    msg.h(g.tr(&["In this issue"], &["В этом выпуске"]));
    msg.li(g.tr(
        &["New branch opening hours"],
        &["Новый график работы отделений"],
    ));
    msg.li(g.tr(
        &["Five ways to save more this spring"],
        &["Пять способов копить больше этой весной"],
    ));
    msg.li(g.tr(
        &["Meet our new mobile app"],
        &["Наше новое мобильное приложение"],
    ));
    let label = g.tr(&["Read more"], &["Подробнее"]);
    let i = msg.p(label);
    msg.link(i, label, &format!("https://{}/news", b.domain), true);
    bulk(g, &mut msg, &b, name);
    g.brand_sender(&mut msg, &b, name, &["news", "newsletter"], &["", "news"]);
    g.locale(&mut msg);
    let mut d = Draft::new(
        "finance.newsletter/bank",
        "finance",
        msg,
        "marketing.newsletter",
    )
    .negative("bank_newsletter");
    d.labels.unsubscribe = true;
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_seconds_of_known_dates() {
        let d = |year, month, day| Date {
            year,
            month,
            day,
            time: None,
        };
        assert_eq!(unix_seconds(d(1970, 1, 1)), 0);
        assert_eq!(unix_seconds(d(2027, 1, 1)), 1_798_761_600);
        assert_eq!(
            unix_seconds(Date {
                time: Some((1, 30)),
                ..d(2000, 3, 1)
            }),
            951_868_800 + 5400
        );
    }
}
