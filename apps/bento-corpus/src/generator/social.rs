//! `marketing.*`, `person.*`, `community.list` and `system.bounce` templates.

use bento_input::{BlockRole, HeaderSignal, SpamBucket};

use super::account::{bulk, person_sender};
use super::brands::{HOTELS, LISTS, MAILBOXES, PUBLISHERS, SERVICES, SHOPS};
use super::build::{Auth, Msg, sender};
use super::values;
use super::{Draft, G, fill};

const PCT: &[&str] = &["15", "20", "30", "40", "50"];

fn shop_items(g: &mut G) -> [&'static str; 3] {
    if g.en() {
        ["Rain jackets", "Board games", "Desk lamps"]
    } else {
        ["Дождевики", "Настольные игры", "Настольные лампы"]
    }
}

pub(crate) fn promotion(g: &mut G) -> Draft {
    let b = g.pick(SHOPS);
    let name = g.name(&b);
    let pct = g.pick(PCT);
    let pairs = [("{pct}", pct), ("{b}", name)];
    let mut msg = Msg::new(fill(
        g.tr(
            &[
                "Flash sale: up to {pct}% off",
                "Our spring sale starts now",
                "Exclusive offer for you",
                "Deal of the day at {b}",
            ],
            &[
                "Распродажа: скидки до {pct}%",
                "Весенняя распродажа уже началась",
                "Специальное предложение для вас",
                "Товар дня в {b}",
            ],
        ),
        &pairs,
    ));
    msg.h(fill(
        g.tr(&["Save up to {pct}%"], &["Скидки до {pct}%"]),
        &pairs,
    ));
    msg.p(g.tr(
        &["Only this week: our most popular items at the best prices of the season."],
        &["Только на этой неделе: самые популярные товары по лучшим ценам сезона."],
    ));
    for it in shop_items(g) {
        msg.li(it);
    }
    let label = g.tr(&["Shop now"], &["Перейти в магазин"]);
    let i = msg.p(label);
    msg.link(i, label, &format!("https://{}/sale", b.domain), true);
    bulk(g, &mut msg, &b, name);
    g.brand_sender(&mut msg, &b, name, &["news", "offers"], &["", "email"]);
    g.locale(&mut msg);
    let mut d = Draft::new(
        "marketing.promotion/sale",
        "marketing",
        msg,
        "marketing.promotion",
    );
    d.labels.unsubscribe = true;
    d
}

pub(crate) fn promo_code(g: &mut G) -> Draft {
    let b = g.pick(SHOPS);
    let name = g.name(&b);
    let pct = g.pick(PCT);
    let code = values::promo(&mut g.rng);
    let pairs = [("{pct}", pct), ("{b}", name), ("{code}", code.as_str())];
    let in_subject = g.chance(300);
    let subject = if in_subject {
        g.tr(
            &[
                "{pct}% off with code {code}",
                "Weekend sale: use code {code}",
            ],
            &[
                "Скидка {pct}% по промокоду {code}",
                "Распродажа выходного дня: промокод {code}",
            ],
        )
    } else {
        g.tr(
            &[
                "Your exclusive discount inside",
                "A little gift from {b}",
                "Flash sale for members",
            ],
            &[
                "Ваш персональный промокод",
                "Небольшой подарок от {b}",
                "Распродажа для своих",
            ],
        )
    };
    let mut msg = Msg::new(fill(subject, &pairs));
    let layout = g.pick(&["emphasis", "table", "inline", "bare"]);
    match layout {
        "emphasis" => {
            msg.h(fill(
                g.tr(&["{pct}% off everything"], &["Скидка {pct}% на всё"]),
                &pairs,
            ));
            msg.p(g.tr(
                &["Use this promo code at checkout:", "Your coupon code:"],
                &["Введите промокод при оформлении заказа:", "Ваш промокод:"],
            ));
            msg.strong(code.clone());
        }
        "table" => {
            msg.p(fill(
                g.tr(&["Your discount: {pct}%"], &["Ваша скидка: {pct}%"]),
                &pairs,
            ));
            msg.cell(g.tr(&["Promo code"], &["Промокод"]));
            msg.push(code.clone(), BlockRole::TableCell, true, true);
        }
        "inline" => {
            msg.p(fill(
                g.tr(
                    &[
                        "Use code {code} at checkout for {pct}% off your next order.",
                        "Enter voucher code {code} and save {pct}% until Sunday.",
                    ],
                    &[
                        "Промокод {code} даёт скидку {pct}% на следующий заказ.",
                        "Введите купон {code} и получите скидку {pct}% до воскресенья.",
                    ],
                ),
                &pairs,
            ));
        }
        _ => {
            msg.h(fill(
                g.tr(&["Sale: {pct}% off"], &["Распродажа: скидка {pct}%"]),
                &pairs,
            ));
            msg.p(g.tr(&["Your code:"], &["Ваш код:"]));
            msg.strong(code.clone());
        }
    }
    let label = g.tr(&["Shop now"], &["Перейти в магазин"]);
    let i = msg.p(label);
    msg.link(i, label, &format!("https://{}/sale", b.domain), true);
    bulk(g, &mut msg, &b, name);
    g.brand_sender(
        &mut msg,
        &b,
        name,
        &["news", "offers", "hello"],
        &["", "email"],
    );
    g.locale(&mut msg);
    let mut d = Draft::new(
        format!("marketing.promotion/code_{layout}"),
        "marketing",
        msg,
        "marketing.promotion",
    )
    .negative("promo_code");
    if layout == "bare" {
        d = d.hard();
    }
    d.labels.unsubscribe = true;
    d
}

pub(crate) fn promo_order_footer(g: &mut G) -> Draft {
    let mut d = promotion(g);
    let n = values::order_number(&mut g.rng, "FS");
    let text = if g.en() {
        format!("Your last order: {n}. Questions? Reply to this email.")
    } else {
        format!("Ваш последний заказ: {n}. Есть вопросы? Ответьте на это письмо.")
    };
    let msg = &mut d.msg;
    msg.footer();
    msg.p(text);
    d.template = "marketing.promotion/order_in_footer".into();
    d.negative("order_in_footer")
}

const TOPICS_EN: &[&str] = &[
    "designing calm spaces",
    "five books for autumn",
    "the history of maps",
    "how film restoration works",
];
const TOPICS_RU: &[&str] = &[
    "как создать спокойный интерьер",
    "пять книг на осень",
    "история географических карт",
    "как реставрируют фильмы",
];

pub(crate) fn newsletter(g: &mut G) -> Draft {
    let b = g.pick(PUBLISHERS);
    let name = g.name(&b);
    let topic = g.tr(TOPICS_EN, TOPICS_RU);
    let pairs = [("{b}", name), ("{topic}", topic)];
    let mut msg = Msg::new(fill(
        g.tr(
            &[
                "{b} weekly: {topic}",
                "This week's newsletter",
                "In this issue: {topic}",
                "Latest news from {b}",
            ],
            &[
                "{b}: еженедельная рассылка",
                "Рассылка этой недели",
                "В этом выпуске: {topic}",
                "Новости {b}",
            ],
        ),
        &pairs,
    ));
    msg.h(topic);
    msg.p(g.tr(
        &["This week we look at small changes that make a big difference, and answer your letters from last month."],
        &["На этой неделе рассказываем о небольших изменениях, которые многое меняют, и отвечаем на ваши письма за прошлый месяц."],
    ));
    for k in 0..3 {
        let title = if g.en() {
            [
                "An interview with our editor",
                "Reader questions",
                "What we're reading",
            ][k]
        } else {
            [
                "Интервью с редактором",
                "Вопросы читателей",
                "Что мы читаем",
            ][k]
        };
        let i = msg.li(title);
        let label = g.tr(&["Read more"], &["Читать"]);
        let slug = values::token(&mut g.rng);
        msg.link(
            i,
            label,
            &format!("https://{}/articles/{slug}", b.domain),
            false,
        );
    }
    bulk(g, &mut msg, &b, name);
    g.brand_sender(&mut msg, &b, name, &["newsletter", "news"], &["", "news"]);
    g.locale(&mut msg);
    let mut d = Draft::new(
        "marketing.newsletter/issue",
        "marketing",
        msg,
        "marketing.newsletter",
    );
    d.labels.unsubscribe = true;
    d
}

pub(crate) fn survey(g: &mut G) -> Draft {
    let b = match g.rng.below(3) {
        0 => g.pick(SHOPS),
        1 => g.pick(HOTELS),
        _ => g.pick(SERVICES),
    };
    let name = g.name(&b);
    let mut msg = Msg::new(g.tr(
        &[
            "How did we do?",
            "Rate your recent purchase",
            "Share your feedback",
            "Take our short survey",
        ],
        &[
            "Как мы справились?",
            "Оцените покупку",
            "Поделитесь мнением",
            "Пройдите короткий опрос",
        ],
    ));
    msg.p(fill(
        g.tr(
            &["Thanks for choosing {b}. Would you take two minutes to tell us about your experience?"],
            &["Спасибо, что выбрали {b}. Уделите две минуты, чтобы рассказать о своих впечатлениях?"],
        ),
        &[("{b}", name)],
    ));
    let label = g.tr(&["Take the survey"], &["Пройти опрос"]);
    let i = msg.p(label);
    msg.link(
        i,
        label,
        &format!("https://{}/survey/{}", b.domain, values::token(&mut g.rng)),
        true,
    );
    let is_bulk = g.chance(600);
    if is_bulk {
        bulk(g, &mut msg, &b, name);
    } else {
        g.copyright(&mut msg, &b, name);
    }
    g.brand_sender(&mut msg, &b, name, &["feedback", "no-reply"], &["", "mail"]);
    g.locale(&mut msg);
    let mut d = Draft::new(
        "marketing.survey/feedback",
        "marketing",
        msg,
        "marketing.survey",
    );
    d.labels.unsubscribe = is_bulk;
    d
}

const DIRECT_EN: &[(&str, &str)] = &[
    (
        "Dinner on Friday?",
        "Are we still on for dinner on Friday? I asked for a table by the window at the place near the river, around seven. Let me know if that works for you.",
    ),
    (
        "Photos from Saturday",
        "Here are the photos from Saturday. The one with the dog is my favourite. Can you send me yours when you get a chance?",
    ),
    (
        "Thanks!",
        "Thanks again for helping with the move. The new flat is finally starting to feel like home. Come over for tea next week?",
    ),
    (
        "The ladder",
        "Quick question: do you still have the ladder I lent you in spring? I need it this weekend for the garden.",
    ),
    (
        "Re: your draft",
        "I read the draft you sent. The second part is great, but I think the introduction could be shorter. Happy to talk it through tomorrow.",
    ),
    (
        "Weekend plans",
        "The forecast looks good for Sunday. Shall we take the bikes out to the lake? I can bring sandwiches if you bring the coffee.",
    ),
];

const DIRECT_RU: &[(&str, &str)] = &[
    (
        "Ужин в пятницу?",
        "Мы всё ещё ужинаем в пятницу? Я попросил столик у окна в том месте у реки, часов на семь. Напиши, удобно ли тебе.",
    ),
    (
        "Фото с субботы",
        "Отправляю фотографии с субботы. Та, что с собакой, — моя любимая. Пришли свои, когда будет время.",
    ),
    (
        "Спасибо!",
        "Ещё раз спасибо за помощь с переездом. Новая квартира наконец-то начинает казаться домом. Заходи на чай на следующей неделе?",
    ),
    (
        "Стремянка",
        "Быстрый вопрос: у тебя ещё та стремянка, которую я давал весной? Она нужна мне на выходных для сада.",
    ),
    (
        "Re: черновик",
        "Прочитала черновик, который ты прислал. Вторая часть отличная, а вступление, по-моему, можно сократить. Давай обсудим завтра.",
    ),
    (
        "Планы на выходные",
        "На воскресенье обещают хорошую погоду. Может, съездим на велосипедах к озеру? Я возьму бутерброды, а с тебя кофе.",
    ),
];

pub(crate) fn direct(g: &mut G) -> Draft {
    let to = g.person();
    let (subject, body) = if g.en() {
        g.pick(DIRECT_EN)
    } else {
        g.pick(DIRECT_RU)
    };
    let reply = g.chance(350);
    let mut msg = Msg::new(if reply && !subject.starts_with("Re:") {
        format!("Re: {subject}")
    } else {
        subject.to_string()
    });
    let from = person_sender(g, &mut msg);
    let style = g.rng.below(2);
    if style == 0 {
        msg.p(if g.en() {
            format!("Hi {},", to.first)
        } else {
            format!("Привет, {}!", to.first)
        });
        msg.p(body);
        msg.p(if g.en() {
            format!("Best,\n{}", from.first)
        } else {
            format!("Обнимаю,\n{}", from.first)
        });
    } else {
        let greeting = if g.en() {
            format!("Hi {},", to.first)
        } else {
            format!("Привет, {}!", to.first)
        };
        msg.p(format!("{greeting}\n\n{body}\n\n{}", from.first));
    }
    if reply {
        msg.signal(HeaderSignal::Reply);
        msg.p(if g.en() {
            format!("On Monday, {} wrote:", to.full)
        } else {
            format!("В понедельник {} написал(а):", to.full)
        });
        msg.quote(g.tr(
            &["Sounds good, let's decide on the details later this week."],
            &["Звучит отлично, детали обсудим ближе к концу недели."],
        ));
    }
    g.locale(&mut msg);
    Draft::new("person.direct/note", "person", msg, "person.direct")
}

pub(crate) fn auto_reply(g: &mut G) -> Draft {
    let p = g.person();
    let org = g.pick(&["example.com", "staff.example.net", "team.example.org"]);
    let orig = g.tr(
        &["Meeting next week", "Invoice question", "Project update"],
        &[
            "Встреча на следующей неделе",
            "Вопрос по счёту",
            "Новости по проекту",
        ],
    );
    let mut msg = Msg::new(fill(
        g.tr(
            &[
                "Automatic reply: {orig}",
                "Out of office",
                "Auto-reply: I'm on holiday",
            ],
            &[
                "Автоматический ответ: {orig}",
                "Автоответ: я в отпуске",
                "Нет на месте",
            ],
        ),
        &[("{orig}", orig)],
    ));
    sender(
        &mut msg,
        p.local,
        org,
        Some(p.full),
        Auth::Aligned,
        SpamBucket::Clean,
    );
    msg.signal(HeaderSignal::AutoSubmitted);
    msg.signal(HeaderSignal::AutoReplied);
    msg.p(if g.en() {
        format!(
            "I'm out of the office until Monday and have limited access to email. For urgent matters, please contact my colleague at team@{org}."
        )
    } else {
        format!(
            "Я в отпуске до понедельника и редко проверяю почту. По срочным вопросам пишите коллеге: team@{org}."
        )
    });
    msg.p(p.full);
    g.locale(&mut msg);
    Draft::new("person.auto_reply/away", "person", msg, "person.auto_reply")
}

const LIST_NAMES_RU: &[&str] = &[
    "Клуб астрономии",
    "Изучаем Rust",
    "Обмен рассадой",
    "Фотопрогулки",
];

const LIST_POSTS_EN: &[(&str, &str)] = &[
    (
        "Notes from the last meeting",
        "Thanks to everyone who came on Thursday. The notes are below; please add anything I missed before the next meeting.",
    ),
    (
        "Question about the next session",
        "Does anyone know whether the next session starts at the usual time? I'd like to bring a friend who is new to the group.",
    ),
    (
        "Spare tickets for the open day",
        "I have two spare passes for the open day on Saturday. Reply to the list if you'd like them, first come first served.",
    ),
];

const LIST_POSTS_RU: &[(&str, &str)] = &[
    (
        "Заметки с прошлой встречи",
        "Спасибо всем, кто пришёл в четверг. Заметки ниже, допишите, пожалуйста, если я что-то упустил.",
    ),
    (
        "Вопрос о следующем занятии",
        "Кто-нибудь знает, следующее занятие начнётся в обычное время? Хочу привести знакомую, она у нас впервые.",
    ),
    (
        "Лишние пропуска на день открытых дверей",
        "У меня есть два лишних пропуска на субботу. Пишите в рассылку, если нужны, кто первый — того и пропуск.",
    ),
];

pub(crate) fn list(g: &mut G) -> Draft {
    let li = g.rng.below(LISTS.len());
    let (local, en_name, host) = LISTS[li];
    let list_name = if g.en() { en_name } else { LIST_NAMES_RU[li] };
    let (topic, body) = if g.en() {
        g.pick(LIST_POSTS_EN)
    } else {
        g.pick(LIST_POSTS_RU)
    };
    let poster = g.person();
    let mut msg = Msg::new(format!("[{list_name}] {topic}"));
    let display = if g.en() {
        format!("{} via {list_name}", poster.full)
    } else {
        format!("{} через {list_name}", poster.full)
    };
    sender(
        &mut msg,
        local,
        host,
        Some(&display),
        Auth::Aligned,
        SpamBucket::Clean,
    );
    for s in [
        HeaderSignal::ListId,
        HeaderSignal::ListPost,
        HeaderSignal::PrecedenceBulk,
    ] {
        msg.signal(s);
    }
    let token = values::token(&mut g.rng);
    msg.unsubscribe_header(host, &token, true, false);
    msg.p(body);
    msg.p(poster.first);
    if g.chance(400) {
        msg.signal(HeaderSignal::Reply);
    }
    msg.footer();
    let i = msg.p(if g.en() {
        format!("You are receiving this because you are subscribed to {list_name}. Unsubscribe")
    } else {
        format!(
            "Вы получили это письмо, потому что подписаны на рассылку «{list_name}». Отписаться"
        )
    });
    let label = g.tr(&["Unsubscribe"], &["Отписаться"]);
    msg.link(
        i,
        label,
        &format!("https://{host}/unsubscribe/{token}"),
        false,
    );
    g.locale(&mut msg);
    let mut d = Draft::new("person.group/list_post", "person", msg, "person.group");
    d.labels.unsubscribe = true;
    d
}

pub(crate) fn bounce(g: &mut G) -> Draft {
    let host = g.pick(MAILBOXES);
    let to = g.person();
    let dest = format!(
        "{}@{}",
        to.local,
        g.pick(&["example.net", "post.test", "example.org"])
    );
    let orig = g.tr(
        &["Weekend plans", "Invoice question", "Photos"],
        &["Планы на выходные", "Вопрос по счёту", "Фотографии"],
    );
    let mut msg = Msg::new(fill(
        g.tr(
            &[
                "Delivery Status Notification (Failure)",
                "Undeliverable: {orig}",
                "Mail delivery failed: returning message to sender",
            ],
            &[
                "Сообщение не доставлено",
                "Не удалось доставить письмо: {orig}",
                "Уведомление о недоставке",
            ],
        ),
        &[("{orig}", orig)],
    ));
    let display = g.tr(&["Mail Delivery Subsystem"], &["Служба доставки почты"]);
    sender(
        &mut msg,
        "mailer-daemon",
        host,
        Some(display),
        Auth::Aligned,
        SpamBucket::Clean,
    );
    msg.signal(HeaderSignal::AutoSubmitted);
    msg.p(if g.en() {
        format!("Your message to {dest} couldn't be delivered.")
    } else {
        format!("Ваше сообщение для {dest} не доставлено.")
    });
    msg.p(g.tr(
        &["Reason: the recipient's mailbox is unavailable (550 5.1.1 user unknown)."],
        &["Причина: почтовый ящик получателя недоступен (550 5.1.1 user unknown)."],
    ));
    msg.p(g.tr(&["Original message:"], &["Исходное сообщение:"]));
    msg.quote(if g.en() {
        format!("Subject: {orig}")
    } else {
        format!("Тема: {orig}")
    });
    g.locale(&mut msg);
    Draft::new("system.bounce/dsn", "system", msg, "system.bounce")
}
