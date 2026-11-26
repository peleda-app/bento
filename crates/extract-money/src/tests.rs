#![allow(clippy::indexing_slicing)]

use bento_extract::testing::message;
use bento_extract::{AmountRole, Confidence, Entity, EntityValue, Location, Prepared};
use bento_input::{BlockRole, MessageInput, TextBlock};
use bento_lexicon::{Concept, Lang, Lexicon};

use crate::data::{CONTEXT, CURRENCIES, Data};
use crate::{MoneyExtractor, SCORE_PLAIN, SCORE_ROLE};
use bento_extract::Extractor;

fn lexicon() -> &'static Lexicon {
    Lexicon::embedded().unwrap()
}

fn extractor() -> MoneyExtractor {
    MoneyExtractor::new(lexicon()).unwrap()
}

fn run(input: &MessageInput) -> Vec<Entity> {
    extractor().extract(&Prepared::new(input, lexicon()))
}

fn amounts(input: &MessageInput) -> Vec<(i64, String, AmountRole)> {
    run(input)
        .into_iter()
        .filter_map(|e| match e.value {
            EntityValue::Amount {
                minor,
                currency,
                role,
            } => Some((minor, currency, role)),
            _ => None,
        })
        .collect()
}

fn body(text: &str) -> Vec<(i64, String, AmountRole)> {
    amounts(&message("", text))
}

fn one(minor: i64, currency: &str, role: AmountRole) -> Vec<(i64, String, AmountRole)> {
    vec![(minor, currency.to_string(), role)]
}

const U: AmountRole = AmountRole::Unknown;

#[test]
fn embedded_tables_parse() {
    let data = Data::parse(CURRENCIES, CONTEXT).unwrap();
    assert_eq!(data.hash.len(), 12);
    assert!(
        data.currencies
            .iter()
            .any(|c| c.code == "JPY" && c.minor == 0)
    );
    assert!(
        data.currencies
            .iter()
            .any(|c| c.code == "KWD" && c.minor == 3)
    );
    assert!(!data.iso.contains_key("try"));
    assert!(!data.iso.contains_key("php"));
    assert!(data.iso.contains_key("eur"));
    let lengths: Vec<usize> = data.symbols.iter().map(|s| s.folded.len()).collect();
    assert!(lengths.windows(2).all(|w| w[0] >= w[1]));
}

#[test]
fn every_currency_word_is_a_lexicon_money_phrase() {
    let data = Data::parse(CURRENCIES, CONTEXT).unwrap();
    let lexicon = lexicon();
    for word in data.words.keys() {
        let found = Lang::ALL
            .iter()
            .filter(|l| **l != Lang::Any)
            .any(|&l| lexicon.phrases(Concept::Money, l).any(|p| p == word));
        assert!(found, "a currency word is not a lexicon money phrase");
    }
}

#[test]
fn lexicon_money_words_are_mapped_or_known_to_name_no_currency() {
    const NO_CURRENCY: [&str; 1] = ["pesos"];
    let data = Data::parse(CURRENCIES, CONTEXT).unwrap();
    for &lang in Lang::ALL.iter().filter(|l| **l != Lang::Any) {
        for phrase in lexicon().phrases(Concept::Money, lang) {
            assert!(
                data.words.contains_key(phrase) || NO_CURRENCY.contains(&phrase),
                "a lexicon money word of {} is not mapped",
                lang.code()
            );
        }
    }
}

#[test]
fn role_refinements_are_amount_total_phrases() {
    let data = Data::parse(CURRENCIES, CONTEXT).unwrap();
    for phrase in data.paid.iter().chain(&data.charge) {
        let found = Lang::ALL.iter().any(|&l| {
            lexicon()
                .phrases(Concept::AmountTotal, l)
                .any(|p| p == phrase)
        });
        assert!(found, "a role phrase is not an amount_total phrase");
    }
}

#[test]
fn broken_tables_are_refused_by_rule() {
    let currency = |body: &str| format!("format = \"bento-currencies/1\"\n{body}");
    let cases: &[(String, &str)] = &[
        ("not toml".into(), "currencies_syntax"),
        (
            "format = \"x\"\n[currencies.USD]\nminor = 2".into(),
            "currencies_format",
        ),
        (currency(""), "currencies_syntax"),
        (currency("[currencies.usd]\nminor = 2"), "currency_code"),
        (currency("[currencies.USD]\nminor = 5"), "minor_units"),
        (
            currency("[currencies.USD]\nminor = 2\nsymbols = [\"\"]"),
            "symbol",
        ),
        (
            currency("[currencies.USD]\nminor = 2\nsymbols = [\"$12\"]"),
            "symbol",
        ),
        (
            currency("[currencies.USD]\nminor = 2\nsymbols = [\"abcde\"]"),
            "symbol",
        ),
        (
            currency(
                "[currencies.USD]\nminor = 2\nsymbols = [\"$\"]\n[currencies.CAD]\nminor = 2\nsymbols = [\"$\"]",
            ),
            "symbol_duplicate",
        ),
        (
            currency(
                "[currencies.USD]\nminor = 2\nsymbols = [\"eur\"]\n[currencies.EUR]\nminor = 2",
            ),
            "symbol_duplicate",
        ),
        (
            currency("[currencies.USD]\nminor = 2\nwords = [\"Dollar\"]"),
            "currency_word",
        ),
        (
            currency(
                "[currencies.USD]\nminor = 2\nwords = [\"dollar\"]\n[currencies.CAD]\nminor = 2\nwords = [\"dollar\"]",
            ),
            "word_duplicate",
        ),
        (
            currency(
                "[currencies.USD]\nminor = 2\n[[language_symbols]]\nsymbol = \"$\"\nlang = \"es\"",
            ),
            "language_symbol",
        ),
        (
            currency(
                "[currencies.USD]\nminor = 2\nsymbols = [\"$\"]\n[[language_symbols]]\nsymbol = \"$\"\nlang = \"xx\"",
            ),
            "language_symbol",
        ),
        (
            currency(
                "[currencies.USD]\nminor = 2\nsymbols = [\"$\"]\n[[language_symbols]]\nsymbol = \"$\"\nlang = \"es\"\ncurrency = \"MXN\"",
            ),
            "language_symbol",
        ),
    ];
    for (table, rule) in cases {
        let err = Data::parse(table, CONTEXT).unwrap_err();
        assert_eq!(err.to_string(), format!("extractor table: {rule}"));
    }
    let context = |body: &str| format!("format = \"bento-money-context/2\"\n{body}");
    let bad_contexts: &[(String, &str)] = &[
        ("x".into(), "context_syntax"),
        (
            "format = \"y\"\n[roles]\npaid = []\ncharge = []".into(),
            "context_format",
        ),
        (
            context("[roles]\npaid = [\"Paid\"]\ncharge = []"),
            "role_phrase",
        ),
        (
            context("[roles]\npaid = [\"x\"]\ncharge = [\"x\"]"),
            "role_phrase",
        ),
        (
            context("[roles]\npaid = []\ncharge = []\n[forward]\nmarkers = []"),
            "context_syntax",
        ),
    ];
    for (table, rule) in bad_contexts {
        let err = Data::parse(CURRENCIES, table).unwrap_err();
        assert_eq!(err.to_string(), format!("extractor table: {rule}"));
    }
}

#[test]
fn version_names_algorithm_tables_and_lexicon() {
    let version = extractor().version();
    let parts: Vec<&str> = version.split('+').collect();
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0], crate::ALGORITHM.to_string());
    assert_eq!(parts[1].len(), 12);
    assert_eq!(parts[2], lexicon().version());
    let other = MoneyExtractor::with_tables(
        &CURRENCIES.replace("minor = 3", "minor = 2"),
        CONTEXT,
        lexicon(),
    )
    .unwrap();
    assert_ne!(other.version(), version);
}

#[test]
fn spec_examples() {
    assert_eq!(body("Betrag: 1.234,56 €"), one(123_456, "EUR", U));
    assert_eq!(
        body("Стоимость ремонта 1\u{a0}234,56 ₽"),
        one(123_456, "RUB", AmountRole::Total)
    );
    assert_eq!(
        body("Ремонт обойдётся в 1\u{2009}234,56 ₽"),
        one(123_456, "RUB", U)
    );
    assert_eq!(
        body("Ремонт обойдётся в 1\u{202f}234,56 ₽"),
        one(123_456, "RUB", U)
    );
    assert_eq!(body("The price is $1,234.56"), one(123_456, "USD", U));
    assert_eq!(body("お支払い ¥1,234"), one(1234, "JPY", U));
    assert_eq!(body("Kosten: 1'234.50 CHF"), one(123_450, "CHF", U));
    assert_eq!(body("It costs 1,234 €"), Vec::new());
}

#[test]
fn prefix_and_suffix_markers() {
    assert_eq!(body("Pay €12.50 today"), one(1250, "EUR", U));
    assert_eq!(body("Pay 12,50 € today"), one(1250, "EUR", U));
    assert_eq!(body("Pay 12,50€ today"), one(1250, "EUR", U));
    assert_eq!(body("Pay EUR 12.50 today"), one(1250, "EUR", U));
    assert_eq!(body("Pay 12.50 EUR today"), one(1250, "EUR", U));
    assert_eq!(body("Pay USD12.50 today"), one(1250, "USD", U));
    assert_eq!(body("Pay $ 5 today"), one(500, "USD", U));
    assert_eq!(body("Pay US$5 today"), one(500, "USD", U));
    assert_eq!(body("Pay C$5 today"), one(500, "CAD", U));
    assert_eq!(body("Pay CA$5 today"), one(500, "CAD", U));
    assert_eq!(body("Pay R$5,00 hoje"), one(500, "BRL", U));
    assert_eq!(body("Pay $100 USD today"), one(10_000, "USD", U));
    assert_eq!(body("Pay 50 zł dzisiaj"), one(5000, "PLN", U));
    assert_eq!(body("Сумма 300 грн"), one(30_000, "UAH", AmountRole::Total));
    assert_eq!(body("Ödeme 250 TL"), one(25_000, "TRY", U));
    assert_eq!(body("Ödeme 250 ₺"), one(25_000, "TRY", U));
}

#[test]
fn currency_words_after_the_amount() {
    assert_eq!(body("It was 20 dollars"), one(2000, "USD", U));
    assert_eq!(
        body("Смета вышла 45 000 рублей, обсудим."),
        one(4_500_000, "RUB", U)
    );
    assert_eq!(body("Это стоит 300 руб. в месяц"), one(30_000, "RUB", U));
    assert_eq!(body("Cuesta 20 euros"), one(2000, "EUR", U));
    assert_eq!(body("It was 20 EURO"), one(2000, "EUR", U));
    assert_eq!(body("Son 100 pesos"), Vec::new());
    assert_eq!(body("Это 1,5 млн рублей"), Vec::new());
    assert_eq!(body("Это 45 тыс. руб."), Vec::new());
}

#[test]
fn cjk_symbols_only_right_after_the_digits() {
    assert_eq!(body("合計1000円です"), one(1000, "JPY", U));
    assert_eq!(body("金额１２３元"), one(12_300, "CNY", U));
    assert_eq!(body("가격 5000원"), one(5000, "KRW", U));
    assert_eq!(body("合計1000 円です"), Vec::new());
    assert_eq!(body("円100"), Vec::new());
}

#[test]
fn yen_sign_follows_the_language() {
    assert_eq!(body("订单号 A1B2，金额 ¥1,234.50"), one(123_450, "CNY", U));
    assert_eq!(body("ご注文番号の合計 ¥1,234"), one(1234, "JPY", U));
}

#[test]
fn dollar_sign_names_nothing_in_spanish() {
    let input = message("Su pedido", "Total a pagar: $1.500,00\nnúmero de pedido");
    assert_eq!(amounts(&input), Vec::new());
}

#[test]
fn conflicting_markers_give_nothing() {
    assert_eq!(body("Pay €100 USD today"), Vec::new());
}

#[test]
fn shared_marker_goes_to_the_closer_number() {
    assert_eq!(body("Price 12 € 3 items"), one(1200, "EUR", U));
    assert_eq!(
        body("Was $5 $10 now"),
        vec![(500, "USD".into(), U), (1000, "USD".into(), U)]
    );
    assert_eq!(body("Born 2027 €12.50"), one(1250, "EUR", U));
}

#[test]
fn ambiguous_separators_need_a_hint() {
    assert_eq!(body("1,234 €"), Vec::new());
    assert_eq!(
        body("Subtotal $1,200.00, shipping $1,234"),
        vec![(120_000, "USD".into(), U), (123_400, "USD".into(), U)]
    );
    assert_eq!(
        body("Zwischensumme 12,50 €, Versand 1.234 €"),
        vec![(1250, "EUR".into(), U), (123_400, "EUR".into(), U)]
    );
    assert_eq!(
        body("Diesel 1,849 € pro Liter, Wäsche 12,50 €"),
        one(1250, "EUR", U)
    );
    assert_eq!(
        body("Gas $3.459 a gallon, wash $12.50"),
        one(1250, "USD", U)
    );
    assert_eq!(
        body("Total $12.50, fee 1.234,00 € and $1,234"),
        vec![
            (1250, "USD".into(), AmountRole::Total),
            (123_400, "EUR".into(), U)
        ]
    );
}

#[test]
fn language_guess_settles_a_single_separator() {
    assert_eq!(
        amounts(&message(
            "Your order",
            "Thank you for your order\nTotal: $1,234"
        )),
        one(123_400, "USD", AmountRole::Total)
    );
    assert_eq!(
        amounts(&message(
            "Ihre Bestellung",
            "Vielen Dank für Ihre Bestellung\nGesamtbetrag: 1.234 €"
        )),
        one(123_400, "EUR", AmountRole::Total)
    );
    assert_eq!(
        amounts(&message(
            "Ihre Bestellung",
            "Vielen Dank für Ihre Bestellung\nGesamtbetrag: 1,234 €"
        )),
        Vec::new()
    );
    assert_eq!(
        amounts(&message("Ваш заказ", "Спасибо за заказ\nИтого: 1.234 ₽")),
        Vec::new()
    );
}

#[test]
fn minor_units_follow_the_currency() {
    assert_eq!(body("Pay ¥1,234 now"), one(1234, "JPY", U));
    assert_eq!(body("Pay ¥1234 now"), one(1234, "JPY", U));
    assert_eq!(body("Pay ¥12.50 now"), Vec::new());
    assert_eq!(body("12.500 KWD"), Vec::new());
    assert_eq!(body("0.500 KWD"), one(500, "KWD", U));
    assert_eq!(body("1,234.500 KWD"), one(1_234_500, "KWD", U));
    assert_eq!(body("Pay ₹1,23,456.00 now"), one(12_345_600, "INR", U));
    assert_eq!(body("Pay $1,23,456.00 now"), Vec::new());
}

#[test]
fn roles_from_the_nearest_phrase() {
    assert_eq!(body("Total: $12.50"), one(1250, "USD", AmountRole::Total));
    assert_eq!(
        body("Amount due: $12.50"),
        one(1250, "USD", AmountRole::Due)
    );
    assert_eq!(body("Total due: $12.50"), one(1250, "USD", AmountRole::Due));
    assert_eq!(
        body("Amount paid: $12.50"),
        one(1250, "USD", AmountRole::Paid)
    );
    assert_eq!(
        body("Total charged $12.50"),
        one(1250, "USD", AmountRole::Charge)
    );
    assert_eq!(
        body("We refunded $12.50 to your card"),
        one(1250, "USD", AmountRole::Refund)
    );
    assert_eq!(
        body("$12.50 has been refunded"),
        one(1250, "USD", AmountRole::Refund)
    );
    assert_eq!(
        body("Refund amount: 12,50 €"),
        one(1250, "EUR", AmountRole::Refund)
    );
    assert_eq!(
        body("Сумма к оплате: 1 234,56 ₽"),
        one(123_456, "RUB", AmountRole::Due)
    );
    assert_eq!(body("Итого 500 ₽"), one(50_000, "RUB", AmountRole::Total));
    assert_eq!(
        body("Сумма возврата 500 ₽"),
        one(50_000, "RUB", AmountRole::Refund)
    );
    assert_eq!(
        body("Оплачено: 500 ₽"),
        one(50_000, "RUB", AmountRole::Paid)
    );
}

#[test]
fn a_role_phrase_belongs_to_the_nearest_amount_only() {
    assert_eq!(
        body("Total $12.00 incl. $2.00 tax"),
        vec![
            (1200, "USD".into(), AmountRole::Total),
            (200, "USD".into(), U)
        ]
    );
    assert_eq!(
        body("This purchase was a nice thing and the total came to $12.00"),
        one(1200, "USD", AmountRole::Total)
    );
    assert_eq!(
        body("The total of this very long order line is listed here: $12.00"),
        one(1200, "USD", U)
    );
}

#[test]
fn role_label_in_the_cell_before() {
    let mut input = message("", "Total:\n$12.50");
    assert_eq!(amounts(&input), one(1250, "USD", AmountRole::Total));
    input = message("", "Total items 3\n$12.50");
    assert_eq!(amounts(&input), one(1250, "USD", U));
}

#[test]
fn confidence_and_score_follow_the_role() {
    let found = run(&message("", "Total: $12.50\nShipping $3.00"));
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].confidence, Confidence::Likely);
    assert_eq!(found[0].score, SCORE_ROLE);
    assert_eq!(found[1].confidence, Confidence::Possible);
    assert_eq!(found[1].score, SCORE_PLAIN);
    assert!(found[0].evidence.iter().any(|e| e == "role:total"));
    assert!(found[0].evidence.iter().any(|e| e == "symbol"));
    assert!(
        found
            .iter()
            .all(|e| e.extractor == "money" && e.grade.is_none())
    );
}

#[test]
fn locations_cover_marker_and_digits() {
    let found = run(&message("", "Pay -€12.50 now"));
    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0].location,
        Location::Block {
            block: 0,
            start: 4,
            end: 11
        }
    );
    assert_eq!(
        found[0].value,
        EntityValue::Amount {
            minor: -1250,
            currency: "EUR".into(),
            role: U
        }
    );
    let found = run(&message("Receipt: 12,50 € paid", ""));
    assert_eq!(found[0].location, Location::Subject { start: 9, end: 16 });
}

#[test]
fn negative_amounts_only_with_a_sign_right_before() {
    assert_eq!(body("Discount: -$5.00"), one(-500, "USD", U));
    assert_eq!(body("Discount: $-5.00"), one(-500, "USD", U));
    assert_eq!(body("Rabatt: −5,00 €"), one(-500, "EUR", U));
    assert_eq!(body("Coffee – $4.50"), one(450, "USD", U));
    assert_eq!(body("From 10-20 €"), Vec::new());
    assert_eq!(body("From 12€-15€"), Vec::new());
    assert_eq!(body("From $12-$15"), Vec::new());
    assert_eq!(body("-12,00 € Rabatt"), one(-1200, "EUR", U));
    assert_eq!(body("Rabatt (-12,00 €)"), one(-1200, "EUR", U));
}

#[test]
fn hard_negatives_without_currency() {
    for text in [
        "Version 1.2.3 is out",
        "Call +7 495 123-45-67",
        "Order 123456 shipped",
        "Server 192.168.0.1 is down",
        "Price 1,234.56",
        "Page 12 of 13, 12/13",
        "Meeting at 12:30",
        "On 05.03.2027 we met",
        "Квартира 214, третий подъезд",
    ] {
        assert_eq!(body(text), Vec::new(), "a hard negative gave an amount");
    }
}

#[test]
fn hard_negatives_with_currency() {
    for text in [
        "Call +7 495 123 45 67 руб",
        "Order #12.50 €",
        "Order number: 1234 €",
        "Phone 8 800 555 35 35 ₽",
        "Version v1.2 €",
        "Ratio 50% €",
        "Rate 12.50€/12.75€",
        "From 12:30 €",
        "Salary $12k",
        "Raised $1.5M",
        "Paid 12.5 €",
        "Paid ٤٥ €",
        "Paid 4٥ €",
        "Paid 𝟒𝟓 €",
        "Pay XC$12 now",
        "USDT 100",
        "TRY 30 DAYS FREE",
        "PHP 8 released",
        "id=12.50€",
    ] {
        assert_eq!(body(text), Vec::new(), "a hard negative gave an amount");
    }
}

#[test]
fn full_width_digits_are_read() {
    assert_eq!(body("合計 ￥１，２３４"), one(1234, "JPY", U));
}

#[test]
fn only_own_text() {
    let block = |text: &str, f: fn(&mut TextBlock)| {
        let mut b = TextBlock {
            text: text.into(),
            ..TextBlock::default()
        };
        f(&mut b);
        b
    };
    let input = MessageInput {
        blocks: vec![
            block("Total: $1.00", |_| {}),
            block("Total: $2.00", |b| b.below_forward = true),
            block("Total: $3.00", |b| b.in_footer = true),
            block("Total: $4.00", |b| b.role = BlockRole::Quote),
            block("See https://example.com/pay?a=$5.00 here", |_| {}),
        ],
        ..MessageInput::default()
    };
    assert_eq!(amounts(&input), one(100, "USD", AmountRole::Total));
}

#[test]
fn text_markers_end_own_text() {
    for (i, marker) in [
        "---------- Forwarded message ---------",
        "~~~ Forwarded message ~~~",
        "—— Пересылаемое сообщение ——",
        "-------- Message dʼorigine --------",
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            body(&format!("Total: $1.00\n{marker}\nTotal: $2.00")),
            one(100, "USD", AmountRole::Total),
            "marker {i}"
        );
    }
    assert_eq!(
        body("Total: $1.00\n© 2027 Fabrikam Shop, 1 Main St, $3.00 off\nTotal: $2.00"),
        one(100, "USD", AmountRole::Total)
    );
}

#[test]
fn duplicates_keep_the_best() {
    let input = message("Receipt for $12.50", "Thanks!\nTotal: $12.50");
    let found = run(&input);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].provenance, bento_extract::Provenance::Text);
    assert_eq!(
        found[0].value,
        EntityValue::Amount {
            minor: 1250,
            currency: "USD".into(),
            role: AmountRole::Total
        }
    );
}

#[test]
fn at_most_four_with_roles_first() {
    let text = "Item $1.00\nItem $2.00\nItem $3.00\nItem $4.00\nItem $5.00\nTotal: $15.00";
    let found = amounts(&message("", text));
    assert_eq!(found.len(), 4);
    assert_eq!(found[0], (1500, "USD".into(), AmountRole::Total));
    assert_eq!(found[1].0, 100);
    assert_eq!(found[3].0, 300);
}

#[test]
fn candidate_cap_bounds_the_work() {
    let text = "$1 ".repeat(crate::MAX_CANDIDATES + 10);
    let input = message("", &text);
    let found = run(&input);
    assert!(found.len() <= crate::MAX_ENTITIES);
    let steps = extractor().explain(&Prepared::new(&input, lexicon()));
    assert!(steps.iter().any(|s| s.rule == "candidates_capped"));
}

#[test]
fn explain_carries_no_amounts() {
    let input = message(
        "Receipt 4821,39 €",
        "Total: $4821.39\nRefund 4821,39 €\nCall 4821 39 руб",
    );
    let steps = extractor().explain(&Prepared::new(&input, lexicon()));
    let text = format!("{steps:?}");
    assert!(!text.contains("4821"));
    assert!(!text.contains("Receipt"));
    assert!(steps.iter().any(|s| s.rule == "chosen"));
    assert!(
        steps
            .iter()
            .any(|s| s.rule == "role" && s.keyword.as_deref() == Some("total"))
    );
    assert!(
        steps
            .iter()
            .any(|s| s.skeleton.as_deref() == Some("ddddxdd"))
    );
}
