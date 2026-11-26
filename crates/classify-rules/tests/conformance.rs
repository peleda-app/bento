//! The classifier contract's conformance suite over invented messages: at least three English and
//! three Russian cases per family the rules cover, plus the suite's own personal-mail set and
//! hostile corpus. The suite passes no entities, so every case here is decided by lexicon
//! concepts, header signals and computed facts.

mod common;

use bento_classify::testing::conformance;
use bento_classify_rules::RulesClassifier;
use bento_extract::testing::aligned;
use bento_input::{HeaderSignal, MessageInput};
use common::{BULK, LIST, person, reply, with};

fn a(domain: &str, subject: &str, body: &str) -> MessageInput {
    aligned(domain, subject, body)
}

const AUTO_REPLY: &[HeaderSignal] = &[HeaderSignal::AutoSubmitted, HeaderSignal::AutoReplied];

fn cases() -> Vec<(MessageInput, Option<&'static str>)> {
    vec![
        // account, en
        (
            a(
                "northwind-bank.example",
                "Your verification code",
                "Your verification code is 482913\nIt expires in 10 minutes.",
            ),
            Some("account.otp"),
        ),
        (
            a(
                "contoso.example",
                "Reset your password",
                "We received a request to reset your password.\nUse the button below to set a new password.",
            ),
            Some("account.password_reset"),
        ),
        (
            a(
                "fabrikam.example",
                "Verify your email address",
                "Please verify your email address to finish creating your account.",
            ),
            Some("account.verify_email"),
        ),
        (
            a(
                "contoso.example",
                "New sign-in to your account",
                "We noticed a new sign-in from a new device.\nWas this you?",
            ),
            Some("account.signin_alert"),
        ),
        (
            a(
                "contoso.example",
                "Your sign-in link",
                "Here is your sign-in link. It works once.",
            ),
            Some("account.magic_link"),
        ),
        (
            a(
                "contoso.example",
                "Your password was changed",
                "Your password was changed today.\nIf this wasn't you, contact us.",
            ),
            Some("account.security_change"),
        ),
        (
            a(
                "fabrikam.example",
                "Welcome to Fabrikam Shop",
                "Thanks for signing up. Your account is ready.",
            ),
            Some("account.welcome"),
        ),
        (
            a(
                "fabrikam.example",
                "Updates to our terms",
                "We're updating our terms of service on 1 March.",
            ),
            Some("account.notice"),
        ),
        // account, ru
        (
            a(
                "northwind-bank.example",
                "Код подтверждения",
                "Ваш код подтверждения: 482913\nНикому не сообщайте этот код.",
            ),
            Some("account.otp"),
        ),
        (
            a(
                "contoso.example",
                "Сброс пароля",
                "Вы запросили сброс пароля.\nНажмите кнопку, чтобы задать новый пароль.",
            ),
            Some("account.password_reset"),
        ),
        (
            a(
                "fabrikam.example",
                "Подтвердите адрес электронной почты",
                "Чтобы завершить регистрацию, подтвердите почту.",
            ),
            Some("account.verify_email"),
        ),
        (
            a(
                "contoso.example",
                "Новый вход в аккаунт",
                "Выполнен вход с нового устройства.\nЭто были вы?",
            ),
            Some("account.signin_alert"),
        ),
        (
            a(
                "contoso.example",
                "Ссылка для входа",
                "Ваша ссылка для входа действует 15 минут.",
            ),
            Some("account.magic_link"),
        ),
        (
            a(
                "contoso.example",
                "Пароль изменён",
                "Ваш пароль был изменён.\nЕсли это были не вы, напишите нам.",
            ),
            Some("account.security_change"),
        ),
        (
            a(
                "fabrikam.example",
                "Добро пожаловать в Fabrikam",
                "Спасибо за регистрацию! Ваш аккаунт создан.",
            ),
            Some("account.welcome"),
        ),
        // commerce, en
        (
            a(
                "fabrikam.example",
                "Order confirmation",
                "Thank you for your order.\nWe're getting your order ready.",
            ),
            Some("commerce.order"),
        ),
        (
            a(
                "fabrikam.example",
                "Your receipt from Fabrikam Shop",
                "Payment received. Thank you for your purchase.",
            ),
            Some("commerce.receipt"),
        ),
        (
            a(
                "fabrikam.example",
                "Your refund has been processed",
                "We've issued a refund to your card.",
            ),
            Some("commerce.refund"),
        ),
        (
            a(
                "fabrikam.example",
                "Your subscription will renew soon",
                "Your subscription will renew automatically on 3 May.",
            ),
            Some("commerce.subscription"),
        ),
        (
            a(
                "fabrikam.example",
                "You left something behind",
                "Items in your cart are waiting for you.",
            ),
            Some("commerce.cart"),
        ),
        // commerce, ru
        (
            a(
                "fabrikam.example",
                "Заказ оформлен",
                "Спасибо за заказ!\nМы напишем, когда соберём его.",
            ),
            Some("commerce.order"),
        ),
        (
            a(
                "fabrikam.example",
                "Электронный чек",
                "Оплата прошла успешно. Спасибо за покупку.",
            ),
            Some("commerce.receipt"),
        ),
        (
            a(
                "fabrikam.example",
                "Возврат средств оформлен",
                "Деньги вернутся на карту в течение 5 дней.",
            ),
            Some("commerce.refund"),
        ),
        (
            a(
                "fabrikam.example",
                "Ваша подписка продлена",
                "Подписка продлена на месяц.",
            ),
            Some("commerce.subscription"),
        ),
        (
            a(
                "fabrikam.example",
                "Товары в корзине",
                "Вы кое-что забыли: товары ждут в корзине.",
            ),
            Some("commerce.cart"),
        ),
        // delivery, en
        (
            a(
                "contoso-parcels.example",
                "Your order has shipped",
                "Your package is on its way.",
            ),
            Some("delivery.shipment"),
        ),
        (
            a(
                "contoso-parcels.example",
                "Delivery attempt failed",
                "We missed you today. We will try again tomorrow.",
            ),
            Some("delivery.issue"),
        ),
        (
            a(
                "contoso-parcels.example",
                "Ready for pickup",
                "Your parcel is waiting at the pickup point.",
            ),
            Some("delivery.pickup"),
        ),
        (
            a(
                "contoso-parcels.example",
                "Your package has been delivered",
                "It was left at your door.",
            ),
            Some("delivery.shipment"),
        ),
        // delivery, ru
        (
            a(
                "contoso-parcels.example",
                "Заказ отправлен",
                "Посылка в пути, ожидаемая дата доставки 5 июня.",
            ),
            Some("delivery.shipment"),
        ),
        (
            a(
                "contoso-parcels.example",
                "Не удалось доставить посылку",
                "Курьер не застал вас дома.",
            ),
            Some("delivery.issue"),
        ),
        (
            a(
                "contoso-parcels.example",
                "Заказ готов к выдаче",
                "Заберите посылку в пункте выдачи до пятницы.",
            ),
            Some("delivery.pickup"),
        ),
        (
            a(
                "contoso-parcels.example",
                "Посылка доставлена",
                "Ваш заказ доставлен.",
            ),
            Some("delivery.shipment"),
        ),
        // travel, en
        (
            a(
                "example-air.example",
                "Your boarding pass",
                "Check in for your flight is open.\nDeparture gate: B12",
            ),
            Some("travel.flight"),
        ),
        (
            a(
                "northwind-hotels.example",
                "Hotel reservation confirmed",
                "Your upcoming stay: 2 nights.\nCheck-in date: 3 June",
            ),
            Some("travel.lodging"),
        ),
        (
            a(
                "example-rail.example",
                "Your train tickets",
                "Departure station: Central.\nCarriage 5, seat 42.",
            ),
            Some("travel.rail"),
        ),
        (
            a(
                "example-coach.example",
                "Your bus ticket",
                "Bus departure from the central bus station at 08:00.",
            ),
            Some("travel.bus"),
        ),
        (
            a(
                "contoso-cars.example",
                "Car rental confirmation",
                "Pick-up location: Airport, desk 3.",
            ),
            Some("travel.car"),
        ),
        (
            a(
                "example-rides.example",
                "Your ride receipt",
                "Thanks for riding with us.",
            ),
            Some("travel.ride"),
        ),
        // travel, ru
        (
            a(
                "example-air.example",
                "Посадочный талон",
                "Регистрация на рейс открыта.\nВремя вылета: 10:40",
            ),
            Some("travel.flight"),
        ),
        (
            a(
                "northwind-hotels.example",
                "Бронирование отеля",
                "Дата заезда: 3 июня.\nТип номера: стандарт.",
            ),
            Some("travel.lodging"),
        ),
        (
            a(
                "example-rail.example",
                "Билет на поезд",
                "Номер вагона: 5, место 42.",
            ),
            Some("travel.rail"),
        ),
        (
            a(
                "example-coach.example",
                "Билет на автобус",
                "Отправление автобуса в 08:00.",
            ),
            Some("travel.bus"),
        ),
        (
            a(
                "contoso-cars.example",
                "Аренда автомобиля",
                "Место получения автомобиля: аэропорт.",
            ),
            Some("travel.car"),
        ),
        (
            a(
                "example-rides.example",
                "Поездка завершена",
                "Спасибо за поездку! Стоимость поездки 450 ₽.",
            ),
            Some("travel.ride"),
        ),
        // events, en
        (
            a(
                "example-tickets.example",
                "Your tickets for Saturday",
                "Doors open at 19:00. Show your ticket at the entrance.",
            ),
            Some("events.ticket"),
        ),
        (
            a(
                "example-bistro.example",
                "Your table is booked",
                "Table for 2 on Friday at 20:00.",
            ),
            Some("events.reservation"),
        ),
        (
            a(
                "example.org",
                "You're invited: team picnic",
                "Please RSVP by Friday.",
            ),
            Some("events.invitation"),
        ),
        // events, ru
        (
            a(
                "example-tickets.example",
                "Билеты на концерт",
                "Начало мероприятия в 19:00. Покажите билет на входе.",
            ),
            Some("events.ticket"),
        ),
        (
            a(
                "example-bistro.example",
                "Столик забронирован",
                "Ваш столик на двоих ждёт вас в пятницу.",
            ),
            Some("events.reservation"),
        ),
        (
            a(
                "example.org",
                "Приглашение на встречу",
                "Приглашаем вас на встречу в пятницу.",
            ),
            Some("events.invitation"),
        ),
        // finance, en
        (
            a(
                "northwind-bank.example",
                "Your statement is ready",
                "Your monthly statement for May is available.",
            ),
            Some("finance.statement"),
        ),
        (
            a(
                "northwind-bank.example",
                "Transaction alert",
                "Your card was used for a purchase of 24.90 EUR.",
            ),
            Some("finance.transaction"),
        ),
        (
            a(
                "example-power.example",
                "Your bill is ready",
                "Amount due: 58.20 EUR. Due date: 15 June.",
            ),
            Some("finance.bill"),
        ),
        (
            a(
                "northwind-invest.example",
                "Trade confirmation",
                "Your market order was executed.",
            ),
            Some("finance.investment"),
        ),
        (
            a(
                "northwind-bank.example",
                "Your tax documents are ready",
                "Download the form for the last tax year.",
            ),
            Some("finance.tax"),
        ),
        // finance, ru
        (
            a(
                "northwind-bank.example",
                "Выписка по карте",
                "Ежемесячная выписка готова.",
            ),
            Some("finance.statement"),
        ),
        (
            a(
                "northwind-bank.example",
                "Списание средств",
                "Покупка по карте на сумму 1 250 ₽.",
            ),
            Some("finance.transaction"),
        ),
        (
            a(
                "example-power.example",
                "Счёт на оплату",
                "Срок оплаты до 15 июня.",
            ),
            Some("finance.bill"),
        ),
        (
            a(
                "northwind-invest.example",
                "Сделка исполнена",
                "Отчёт брокера доступен в приложении.",
            ),
            Some("finance.investment"),
        ),
        (
            a(
                "northwind-bank.example",
                "Налоговый вычет",
                "Справка для налоговой готова.",
            ),
            Some("finance.tax"),
        ),
        // government, en
        (
            a(
                "gov.example",
                "Visa application update",
                "Your visa application is being processed.",
            ),
            Some("government.notice"),
        ),
        (
            a(
                "gov.example",
                "Jury duty summons",
                "You have been selected for jury duty.",
            ),
            Some("government.notice"),
        ),
        (
            a(
                "gov.example",
                "Vehicle registration reminder",
                "Your vehicle registration expires next month.",
            ),
            Some("government.notice"),
        ),
        // government, ru
        (
            a(
                "gov.example",
                "Госуслуги: заявление принято",
                "Электронное заявление зарегистрировано.",
            ),
            Some("government.notice"),
        ),
        (
            a(
                "gov.example",
                "Штраф ГИБДД",
                "Оплатите штраф в течение 20 дней.",
            ),
            Some("government.notice"),
        ),
        (
            a(
                "gov.example",
                "Загранпаспорт готов",
                "Ваш загранпаспорт можно получить в МФЦ.",
            ),
            Some("government.notice"),
        ),
        // health, en
        (
            a(
                "example-clinic.example",
                "Appointment confirmation",
                "Your appointment with Dr. Lee is on Monday.",
            ),
            Some("health.appointment"),
        ),
        (
            a(
                "example-clinic.example",
                "Your test results are ready",
                "Open the patient portal to see them.",
            ),
            Some("health.appointment"),
        ),
        (
            a(
                "example-pharmacy.example",
                "Your prescription is ready",
                "Collect it at any time.",
            ),
            Some("health.appointment"),
        ),
        // health, ru
        (
            a(
                "example-clinic.example",
                "Вы записаны к врачу",
                "Запись на приём: понедельник, 10:00.",
            ),
            Some("health.appointment"),
        ),
        (
            a(
                "example-clinic.example",
                "Результаты анализов готовы",
                "Их можно посмотреть в личном кабинете.",
            ),
            Some("health.appointment"),
        ),
        (
            a(
                "example-clinic.example",
                "Напоминание о записи",
                "Приём врача завтра в 9:00.",
            ),
            Some("health.appointment"),
        ),
        // education, en
        (
            a(
                "example-university.example",
                "Enrollment confirmation",
                "You are enrolled in Statistics 101.",
            ),
            Some("education.notice"),
        ),
        (
            a(
                "example-school.example",
                "New assignment posted",
                "Hand it in by Friday.",
            ),
            Some("education.notice"),
        ),
        (
            a(
                "example-courses.example",
                "Certificate of completion",
                "Congratulations on finishing your course.",
            ),
            Some("education.notice"),
        ),
        // education, ru
        (
            a(
                "example-university.example",
                "Приказ о зачислении",
                "Вы зачислены на первый курс.",
            ),
            Some("education.notice"),
        ),
        (
            a(
                "example-school.example",
                "Новое домашнее задание",
                "Домашнее задание нужно сдать до пятницы.",
            ),
            Some("education.notice"),
        ),
        (
            a(
                "example-courses.example",
                "Расписание занятий",
                "Расписание на семестр обновлено.",
            ),
            Some("education.notice"),
        ),
        // jobs, en
        (
            a(
                "example-jobs.example",
                "Thank you for applying",
                "We received your application for the Analyst role.",
            ),
            Some("jobs.application"),
        ),
        (
            a(
                "example-jobs.example",
                "Interview invitation",
                "We would like to schedule an interview with you.",
            ),
            Some("jobs.application"),
        ),
        (
            a(
                "example-jobs.example",
                "New jobs for you",
                "Recommended jobs matching your profile.",
            ),
            Some("jobs.alert"),
        ),
        // jobs, ru
        (
            a(
                "example-jobs.example",
                "Спасибо за отклик",
                "Мы рассмотрели ваше резюме.",
            ),
            Some("jobs.application"),
        ),
        (
            a(
                "example-jobs.example",
                "Приглашение на собеседование",
                "Ждём вас на собеседование в четверг.",
            ),
            Some("jobs.application"),
        ),
        (
            a(
                "example-jobs.example",
                "Новые вакансии для вас",
                "Подборка вакансий по вашему запросу.",
            ),
            Some("jobs.alert"),
        ),
        // social, en
        (
            a(
                "example-social.example",
                "Sam mentioned you in a comment",
                "Sam mentioned you: see the comment.",
            ),
            Some("social.notification"),
        ),
        (
            a(
                "example-social.example",
                "You have a new follower",
                "Kim started following you.",
            ),
            Some("social.notification"),
        ),
        (
            a(
                "example-social.example",
                "Your weekly digest",
                "Here's what you missed this week.",
            ),
            Some("social.digest"),
        ),
        // social, ru
        (
            a(
                "example-social.example",
                "Дима упомянул вас",
                "Дима упомянул вас в комментарии.",
            ),
            Some("social.notification"),
        ),
        (
            a(
                "example-social.example",
                "Новый подписчик",
                "У вас новый подписчик.",
            ),
            Some("social.notification"),
        ),
        (
            a(
                "example-social.example",
                "Итоги недели",
                "Что вы пропустили за неделю.",
            ),
            Some("social.digest"),
        ),
        // community, en
        (
            a(
                "example-forge.example",
                "New reply in the thread",
                "Kim replied to the thread you follow.",
            ),
            Some("community.forum"),
        ),
        (
            a(
                "example-forge.example",
                "Pull request merged",
                "Your pull request was merged.",
            ),
            Some("community.forum"),
        ),
        (
            with(
                a(
                    "lists.example.org",
                    "Re: plans for the meetup",
                    "Saturday works better",
                ),
                LIST,
            ),
            Some("community.list"),
        ),
        // community, ru
        (
            a(
                "example-forum.example",
                "Новый ответ в теме",
                "Пользователь ответил в теме, на которую вы подписаны.",
            ),
            Some("community.forum"),
        ),
        (
            a(
                "example-forge.example",
                "Запрос на слияние",
                "Ваш запрос на слияние принят.",
            ),
            Some("community.forum"),
        ),
        (
            with(
                a(
                    "lists.example.org",
                    "Встреча в субботу",
                    "Предлагаю перенести на воскресенье",
                ),
                LIST,
            ),
            Some("community.list"),
        ),
        // service, en
        (
            a(
                "example-help.example",
                "Your support request has been received",
                "A support agent will reply within one day.",
            ),
            Some("service.support"),
        ),
        (
            a(
                "example-help.example",
                "Ticket resolved",
                "Your ticket has been resolved. Reply above this line to reopen.",
            ),
            Some("service.support"),
        ),
        (
            a(
                "example-app.example",
                "Weekly backup finished",
                "The backup of your files finished at 02:00.",
            ),
            Some("service.notification"),
        ),
        // service, ru
        (
            a(
                "example-help.example",
                "Ваше обращение зарегистрировано",
                "Номер обращения 4512. Служба поддержки ответит в течение дня.",
            ),
            Some("service.support"),
        ),
        (
            a(
                "example-help.example",
                "Обращение закрыто",
                "Ответ службы поддержки ниже.",
            ),
            Some("service.support"),
        ),
        (
            a(
                "example-app.example",
                "Резервная копия создана",
                "Резервная копия ваших файлов готова.",
            ),
            Some("service.notification"),
        ),
        // system, en
        (
            a(
                "mail.example.net",
                "Undeliverable: quarterly plan",
                "Your message wasn't delivered to the recipient.",
            ),
            Some("system.bounce"),
        ),
        (
            a(
                "mail.example.net",
                "Delivery Status Notification (Failure)",
                "Address not found. Recipient address rejected.",
            ),
            Some("system.bounce"),
        ),
        (
            a(
                "mail.example.net",
                "Mail delivery failed: returning message to sender",
                "This message was created automatically by mail software.",
            ),
            Some("system.bounce"),
        ),
        // system, ru
        (
            a(
                "mail.example.net",
                "Письмо не доставлено",
                "Адрес не найден.",
            ),
            Some("system.bounce"),
        ),
        (
            a(
                "mail.example.net",
                "Уведомление о недоставке",
                "Почтовый ящик недоступен.",
            ),
            Some("system.bounce"),
        ),
        (
            a(
                "mail.example.net",
                "Ошибка доставки почты",
                "Сообщение не доставлено: адрес не найден.",
            ),
            Some("system.bounce"),
        ),
        // person, en
        (
            reply(
                "Re: lunch on Friday",
                "Sounds good, see you at noon.\nI'll grab a spot near the office.",
            ),
            Some("person.direct"),
        ),
        (
            person(
                "Photos from the weekend",
                "Hi Sam,\nHere are the photos from Saturday. The kids loved the lake.\nTalk soon, Alex",
            ),
            Some("person.direct"),
        ),
        (
            with(
                person(
                    "Out of office",
                    "I am currently out of the office until Monday.",
                ),
                AUTO_REPLY,
            ),
            Some("person.auto_reply"),
        ),
        (
            with(
                reply(
                    "Re: meetup next week",
                    "I can bring the projector.\nDoes anyone have the keys to the hall?",
                ),
                LIST,
            ),
            Some("person.group"),
        ),
        // person, ru
        (
            reply(
                "Re: ремонт",
                "Хорошо, договорились.\nМастер придёт во вторник к десяти утра.",
            ),
            Some("person.direct"),
        ),
        (
            person(
                "Фотографии",
                "Привет!\nВот фотографии с дачи. Дети были в восторге от озера.\nОбнимаю, Саша",
            ),
            Some("person.direct"),
        ),
        (
            with(
                person(
                    "Автоответ: нахожусь в отпуске",
                    "Я в отпуске до 15 июня, отвечу после возвращения.",
                ),
                AUTO_REPLY,
            ),
            Some("person.auto_reply"),
        ),
        (
            with(
                reply(
                    "Re: встреча в субботу",
                    "Я принесу проектор.\nУ кого есть ключи от зала?",
                ),
                LIST,
            ),
            Some("person.group"),
        ),
        // marketing, en
        (
            with(
                a(
                    "fabrikam.example",
                    "Flash sale: 40% off everything",
                    "Shop now and save up to 40%.\nToday only.",
                ),
                BULK,
            ),
            Some("marketing.promotion"),
        ),
        (
            with(
                a(
                    "fabrikam.example",
                    "Our newsletter: what's new in June",
                    "In this issue: product updates and tips.",
                ),
                BULK,
            ),
            Some("marketing.newsletter"),
        ),
        (
            with(
                a(
                    "fabrikam.example",
                    "How did we do?",
                    "Please take our survey. It takes two minutes.",
                ),
                BULK,
            ),
            Some("marketing.survey"),
        ),
        // marketing, ru
        (
            with(
                a(
                    "fabrikam.example",
                    "Распродажа: скидки до 50%",
                    "Только сегодня! Успейте купить.",
                ),
                BULK,
            ),
            Some("marketing.promotion"),
        ),
        (
            with(
                a(
                    "fabrikam.example",
                    "Наша рассылка: что нового",
                    "В этом выпуске: обновления продукта.",
                ),
                BULK,
            ),
            Some("marketing.newsletter"),
        ),
        (
            with(
                a(
                    "fabrikam.example",
                    "Оцените заказ",
                    "Оставьте отзыв о покупке, это займёт минуту.",
                ),
                BULK,
            ),
            Some("marketing.survey"),
        ),
        // nothing qualifies
        (
            a(
                "example.com",
                "Monthly figures",
                "Figures attached as discussed",
            ),
            Some("service.notification"),
        ),
        (bento_extract::testing::message("Hello", "Hi"), None),
    ]
}

#[test]
fn conforms() {
    conformance(&RulesClassifier::embedded().unwrap(), &cases());
}

#[test]
fn every_covered_family_has_three_cases_per_language() {
    let cases = cases();
    let mut counts = std::collections::BTreeMap::<(&str, &str), usize>::new();
    for (input, class) in &cases {
        if let Some(class) = class {
            let family = class.split('.').next().unwrap_or_default();
            let cyrillic = input
                .subject
                .chars()
                .chain(input.blocks.iter().flat_map(|b| b.text.chars()))
                .any(|c| ('\u{400}'..='\u{4ff}').contains(&c));
            let lang = if cyrillic { "ru" } else { "en" };
            *counts.entry((family, lang)).or_default() += 1;
        }
    }
    for family in [
        "account",
        "commerce",
        "delivery",
        "travel",
        "events",
        "finance",
        "government",
        "health",
        "education",
        "jobs",
        "social",
        "community",
        "service",
        "system",
        "person",
        "marketing",
    ] {
        for lang in ["en", "ru"] {
            assert!(
                counts.get(&(family, lang)).copied().unwrap_or(0) >= 3,
                "family {family} has fewer than three {lang} cases"
            );
        }
    }
}
