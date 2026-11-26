use std::collections::{BTreeMap, BTreeSet};

use super::*;
use Concept::*;
use bento_text::{fold_chars, fold_str};

const EMBEDDED_VERSION: &str = "c74084280b67";

/// Concepts that are the same in every language and have only `any` phrases.
const NEUTRAL: &[(Concept, &str)] = &[(NotCode, "format names are the same in every language")];

/// `(umbrella, parts)`: every phrase of a part is also a phrase of the umbrella, in its language.
const SUPERSETS: &[(Concept, &[Concept], &str)] = &[(
    Reference,
    &[OrderRef, InvoiceRef, BookingRef, TicketRef, Tracking],
    "extract-code reads reference alone as the reference_prefix negative",
)];

/// Pairs of concepts of one group that may hold the same phrase.
const SHARED: &[(Concept, Concept, &str)] = &[
    (
        OtpKeyword,
        PurposeSignIn,
        "a sign-in code names a code and its purpose",
    ),
    (
        OtpKeyword,
        PurposeTransaction,
        "a transaction code names a code and its purpose",
    ),
    (
        OtpKeyword,
        PurposeReset,
        "a reset code names a code and its purpose",
    ),
    (
        Reference,
        ParcelNegative,
        "order and invoice words mark a reference for codes and a non-parcel for tracking",
    ),
    (
        Reference,
        PurposeTransaction,
        "\"transaction\" marks a reference and a code's purpose; position decides",
    ),
    (
        Phone,
        ParcelNegative,
        "a phone word makes a nearby number a phone number, not a parcel",
    ),
    (
        OrderRef,
        ParcelNegative,
        "an order prefix makes a nearby number an order number, not a parcel",
    ),
    (
        InvoiceRef,
        ParcelNegative,
        "an invoice prefix makes a nearby number an invoice number, not a parcel",
    ),
    (
        Promo,
        ParcelNegative,
        "a gift card number is neither a one-time code nor a parcel",
    ),
];

/// `(hidden, hider)`: a Values phrase of `hider` may contain a phrase of `hidden` and hide it.
/// Nothing may hide a purpose phrase: a transaction code must never lose its purpose.
const HIDES: &[(Concept, Concept, &str)] = &[
    (OtpKeyword, Promo, "a promo code is not a one-time code"),
    (
        OtpKeyword,
        BackupCode,
        "a list of backup codes gives no code",
    ),
    (OtpKeyword, Address, "a postal code is not a one-time code"),
    (OtpKeyword, Tracking, "a tracking code is a parcel number"),
    (
        OtpKeyword,
        Reference,
        "a booking or tracking code is a reference",
    ),
    (OtpKeyword, BookingRef, "a booking code is a reference"),
    (
        Reference,
        CardTail,
        "a masked card tail is read by card_tail",
    ),
    (
        ParcelNegative,
        PurposeReset,
        "an account recovery phrase names a code's purpose, not an account number",
    ),
    (
        Reference,
        PurposeTransaction,
        "a purpose phrase around a reference word announces a code",
    ),
    (
        Month,
        Weekday,
        "the month character in a CJK weekday name is no month",
    ),
    (AmountTotal, AmountDue, "\"total due\" is an amount due"),
    (AmountTotal, AmountRefund, "\"total refund\" is a refund"),
];

fn lexicon(text: &str) -> Lexicon {
    Lexicon::compile(&[("test.toml", text)]).unwrap()
}

fn embedded() -> &'static Lexicon {
    Lexicon::embedded().unwrap()
}

fn spans(hits: &Hits, concept: Concept) -> Vec<(u32, u32)> {
    let mut spans: Vec<(u32, u32)> = hits.of(concept).iter().map(|h| (h.start, h.end)).collect();
    spans.dedup();
    spans
}

fn found(text: &str, concept: Concept) -> bool {
    embedded().scan(&fold_chars(text)).any(concept)
}

fn listed(list: &[(Concept, Concept, &str)], a: Concept, b: Concept) -> bool {
    list.iter()
        .any(|&(x, y, _)| (x, y) == (a, b) || (x, y) == (b, a))
}

fn within_superset(a: Concept, b: Concept) -> bool {
    SUPERSETS.iter().any(|(umbrella, parts, _)| {
        (*umbrella == a && parts.contains(&b)) || (*umbrella == b && parts.contains(&a))
    })
}

fn raw_tables() -> Vec<(&'static str, Table)> {
    EMBEDDED
        .iter()
        .map(|(name, text)| (*name, toml::from_str(text).unwrap()))
        .collect()
}

#[test]
fn embedded_compiles_with_a_stable_version() {
    let lex = embedded();
    assert_eq!(lex.version().len(), 12);
    assert!(lex.version().bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(Lexicon::compile(EMBEDDED).unwrap().version(), lex.version());
    assert_eq!(
        lex.version(),
        EMBEDDED_VERSION,
        "embedded tables changed: update EMBEDDED_VERSION in review"
    );
}

#[test]
fn whole_words_and_substrings() {
    let lex = lexicon("[otp_keyword]\nen = [\"code\"]\nzh = [\"验证码\"]\n");
    let hits = lex.scan(&fold_chars("Codes and code; 您的验证码是"));
    assert_eq!(spans(&hits, OtpKeyword), vec![(10, 14), (18, 21)]);
}

#[test]
fn spaced_phrases_match_next_to_cjk() {
    let lex = lexicon("[otp_keyword]\nen = [\"pin\"]\nja = [\"コード\"]\n");
    let hits = lex.scan(&fold_chars("PINコード, pinned, spin"));
    let langs: Vec<(u32, Lang)> = hits
        .of(OtpKeyword)
        .iter()
        .map(|h| (h.start, h.lang))
        .collect();
    assert_eq!(langs, vec![(0, Lang::En), (3, Lang::Ja)]);
}

#[test]
fn longer_hit_of_another_concept_in_the_group_wins() {
    let lex = lexicon("[otp_keyword]\nen = [\"code\"]\n[promo]\nen = [\"promo code\"]\n");
    let hits = lex.scan(&fold_chars("Promo code SAVE20, your code 1234"));
    assert_eq!(hits.of(Promo).len(), 1);
    let code: Vec<u32> = hits.of(OtpKeyword).iter().map(|h| h.start).collect();
    assert_eq!(code, vec![24]);
    assert_eq!(
        hits.nearest(OtpKeyword, 29, 33, 80).map(|(d, _)| d),
        Some(1)
    );
    assert_eq!(hits.nearest(Promo, 29, 33, 10), None);
}

#[test]
fn other_groups_do_not_compete() {
    let lex = lexicon("[otp_keyword]\nen = [\"code\"]\n[sale]\nen = [\"promo code\"]\n");
    let hits = lex.scan(&fold_chars("promo code"));
    assert!(hits.any(Sale));
    assert!(hits.any(OtpKeyword));
}

#[test]
fn suffix_phrases_end_compounds() {
    let lex = lexicon("[address]\nde = [\"-straße\"]\n");
    let hits = lex.scan(&fold_chars("Musterstraße 12, Straße 3, straßenbahn"));
    assert_eq!(spans(&hits, Address), vec![(6, 12), (17, 23)]);
}

#[test]
fn spelling_variants_match_and_report_the_written_phrase() {
    let lex = lexicon(
        "[link_view_order]\nit = [\"visualizza l'ordine\"]\n[order_placed]\nru = [\"заказ подтверждён\"]\n\
         [address]\nde = [\"-straße\"]\n",
    );
    for text in [
        "Visualizza l’ordine",
        "visualizza l'ordine",
        "visualizza lʼordine",
    ] {
        let hits = lex.scan(&fold_chars(text));
        assert_eq!(hits.of(LinkViewOrder).len(), 1, "apostrophe variant");
        assert_eq!(
            lex.phrase(hits.of(LinkViewOrder)[0].phrase),
            "visualizza l'ordine"
        );
    }
    for text in ["Заказ подтверждён", "ЗАКАЗ ПОДТВЕРЖДЕН"] {
        assert!(lex.scan(&fold_chars(text)).any(OrderPlaced), "ё variant");
    }
    let hits = lex.scan(&fold_chars("HAUPTSTRASSE 5, Hauptstraße 5"));
    assert_eq!(spans(&hits, Address), vec![(5, 12), (21, 27)]);
    assert_eq!(
        lex.phrases(Address, Lang::De).collect::<Vec<_>>(),
        vec!["straße"]
    );
}

#[test]
fn phrases_are_put_in_nfc() {
    let lex = lexicon("[promo]\nfr = [\"re\u{301}duction\"]\n");
    assert!(lex.scan(&fold_chars("Réduction")).any(Promo));
    assert_eq!(
        lex.phrases(Promo, Lang::Fr).collect::<Vec<_>>(),
        vec!["réduction"]
    );
}

#[test]
fn refuses_unknown_keys_and_bad_phrases() {
    assert!(matches!(
        Lexicon::compile(&[("t", "[nope]\nen = [\"x\"]\n")]),
        Err(LexiconError::UnknownConcept { .. })
    ));
    assert!(matches!(
        Lexicon::compile(&[("t", "[promo]\nxx = [\"x\"]\n")]),
        Err(LexiconError::UnknownLanguage { .. })
    ));
    assert!(matches!(
        Lexicon::compile(&[("t", "[promo]\nen = [\"  \"]\n")]),
        Err(LexiconError::PhraseLength { .. })
    ));
    let long = format!("[promo]\nen = [\"{}\"]\n", "a".repeat(MAX_PHRASE_CHARS + 1));
    assert!(matches!(
        Lexicon::compile(&[("t", &long)]),
        Err(LexiconError::PhraseLength { .. })
    ));
    assert!(matches!(
        Lexicon::compile(&[
            ("a", "[promo]\nen = [\"x\"]\n"),
            ("b", "[promo]\nen = [\"y\"]\n")
        ]),
        Err(LexiconError::Duplicate { .. })
    ));
    assert!(matches!(
        Lexicon::compile(&[("t", "promo = 1")]),
        Err(LexiconError::Syntax { .. })
    ));
}

#[test]
fn errors_name_schema_keys_never_phrases() {
    let err = Lexicon::compile(&[("t", "[promo]\nen = [\"\"]\n")]).unwrap_err();
    assert_eq!(
        err.to_string(),
        "lexicon t: bad phrase length in `promo`.en"
    );
    let err = Lexicon::compile(&[("t", "[promo]\nen = \"CANARY7Q3Z\"\n")]).unwrap_err();
    assert!(!err.to_string().contains("CANARY7Q3Z"));
}

#[test]
fn version_follows_content() {
    let a = lexicon("[promo]\nen = [\"coupon\"]\n");
    let b = lexicon("[promo]\nen = [\"coupons\"]\n");
    assert_ne!(a.version(), b.version());
    assert_eq!(
        a.version(),
        lexicon("[promo]\nen = [\"coupon\"]\n").version()
    );
}

#[test]
fn hostile_repetition_is_bounded() {
    let lex = lexicon("[otp_keyword]\nen = [\"a\", \"aa\", \"aaa\"]\nzh = [\"码\", \"码码\"]\n");
    let text: Vec<char> = "码".repeat(200_000).chars().collect();
    let hits = lex.scan(&text);
    assert!(hits.of(OtpKeyword).len() <= MAX_HITS);
    let text: Vec<char> = "a ".repeat(100_000).chars().collect();
    assert!(lex.scan(&text).of(OtpKeyword).len() <= MAX_HITS);
}

#[test]
fn language_counts() {
    let lex = lexicon("[otp_keyword]\nen = [\"code\"]\nru = [\"код\"]\n");
    let counts = lex.scan(&fold_chars("код code код")).language_counts();
    assert_eq!(counts.get(&Lang::Ru), Some(&2));
    assert_eq!(counts.get(&Lang::En), Some(&1));
}

#[test]
fn every_concept_has_en_and_ru() {
    let lex = embedded();
    for &concept in Concept::ALL {
        if let Some((_, reason)) = NEUTRAL.iter().find(|(c, _)| *c == concept) {
            let langs: Vec<Lang> = lex.languages(concept).collect();
            assert_eq!(
                langs,
                vec![Lang::Any],
                "{} is neutral: {reason}",
                concept.name()
            );
            continue;
        }
        for lang in Lang::FULL {
            assert!(
                lex.phrases(concept, *lang).next().is_some(),
                "{} has no {} phrases",
                concept.name(),
                lang.code()
            );
        }
    }
}

#[test]
fn classes_have_8_to_25_phrases_in_full_languages() {
    let lex = embedded();
    for &concept in Concept::ALL.iter().filter(|c| c.group() == Group::Classes) {
        for lang in Lang::FULL {
            let n = lex.phrases(concept, *lang).count();
            assert!(
                (8..=25).contains(&n),
                "{}.{} has {n} phrases",
                concept.name(),
                lang.code()
            );
        }
    }
}

#[test]
fn no_phrase_twice_in_a_concept_and_language() {
    let lex = embedded();
    for &concept in Concept::ALL {
        for lang in lex.languages(concept) {
            let phrases: Vec<&str> = lex.phrases(concept, lang).collect();
            let mut seen = BTreeSet::new();
            for phrase in &phrases {
                assert!(
                    seen.insert(*phrase),
                    "{}.{}: `{phrase}` twice",
                    concept.name(),
                    lang.code()
                );
            }
            for phrase in &phrases {
                let chars: Vec<char> = phrase.chars().collect();
                for variant in variants(&chars) {
                    let variant: String = variant.into_iter().collect();
                    assert!(
                        variant == *phrase || !seen.contains(variant.as_str()),
                        "{}.{}: `{variant}` is a spelling variant of `{phrase}`; the compiler adds it",
                        concept.name(),
                        lang.code()
                    );
                }
            }
        }
    }
}

#[test]
fn a_phrase_in_two_concepts_of_a_group_needs_a_reason() {
    let lex = embedded();
    let mut owners: BTreeMap<(usize, &str), BTreeSet<Concept>> = BTreeMap::new();
    for &concept in Concept::ALL {
        for lang in lex.languages(concept) {
            for phrase in lex.phrases(concept, lang) {
                owners
                    .entry((concept.group() as usize, phrase))
                    .or_default()
                    .insert(concept);
            }
        }
    }
    for ((_, phrase), concepts) in owners {
        let concepts: Vec<Concept> = concepts.into_iter().collect();
        for (i, &a) in concepts.iter().enumerate() {
            for &b in &concepts[i + 1..] {
                assert!(
                    listed(SHARED, a, b) || within_superset(a, b),
                    "`{phrase}` is in {} and {} without a listed reason",
                    a.name(),
                    b.name()
                );
            }
        }
    }
    for &(a, b, reason) in SHARED {
        assert!(a.group() == b.group() && !reason.is_empty());
    }
}

#[test]
fn umbrella_concepts_hold_every_phrase_of_their_parts() {
    let lex = embedded();
    for &(umbrella, parts, reason) in SUPERSETS {
        assert!(!reason.is_empty());
        for &part in parts {
            assert_eq!(part.group(), umbrella.group());
            for lang in lex.languages(part) {
                let have: BTreeSet<&str> = lex.phrases(umbrella, lang).collect();
                for phrase in lex.phrases(part, lang) {
                    assert!(
                        have.contains(phrase),
                        "{}.{} lacks `{phrase}` of {}",
                        umbrella.name(),
                        lang.code(),
                        part.name()
                    );
                }
            }
        }
    }
}

#[test]
fn values_phrases_hide_others_only_where_listed() {
    for &(hidden, hider, reason) in HIDES {
        assert!(
            hidden.group() == Group::Values && hider.group() == Group::Values && !reason.is_empty()
        );
        assert!(
            !matches!(hidden, PurposeSignIn | PurposeTransaction | PurposeReset),
            "nothing may hide a purpose phrase"
        );
    }
    let lex = embedded();
    let mut problems = Vec::new();
    for &hider in Concept::ALL.iter().filter(|c| c.group() == Group::Values) {
        for lang in lex.languages(hider) {
            for phrase in lex.phrases(hider, lang) {
                let chars: Vec<char> = phrase.chars().collect();
                let len = u32::try_from(chars.len()).unwrap();
                let raw = lex.raw_hits(&chars);
                let full: BTreeSet<Concept> = raw
                    .iter()
                    .filter(|h| (h.start, h.end) == (0, len))
                    .map(|h| h.concept)
                    .collect();
                for hit in raw.iter().filter(|h| (h.start, h.end) != (0, len)) {
                    let hidden = hit.concept;
                    if hidden == hider || hidden.group() != Group::Values || full.contains(&hidden)
                    {
                        continue;
                    }
                    if HIDES.iter().any(|&(a, b, _)| (a, b) == (hidden, hider)) {
                        continue;
                    }
                    problems.push(format!(
                        "{}.{} `{phrase}` hides {} `{}`",
                        hider.name(),
                        lang.code(),
                        hidden.name(),
                        lex.phrase(hit.phrase)
                    ));
                }
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn every_phrase_is_found_on_its_own() {
    let lex = embedded();
    for (_, table) in raw_tables() {
        for (name, langs) in table {
            let concept = Concept::from_name(&name).unwrap();
            if concept.group() == Group::Markers {
                continue;
            }
            for (code, phrases) in langs {
                let lang = Lang::from_code(&code).unwrap();
                for phrase in phrases {
                    let text = match phrase.strip_prefix('-') {
                        Some(body) => format!("zz x{body} zz"),
                        None => format!("zz {phrase} zz"),
                    };
                    let hits = lex.scan(&fold_chars(&text));
                    assert!(
                        hits.of(concept).iter().any(|h| h.lang == lang),
                        "{name}.{code}: `{phrase}` is not found on its own"
                    );
                }
            }
        }
    }
}

#[test]
fn data_files_are_written_folded_and_clean() {
    for (file, table) in raw_tables() {
        for (name, langs) in table {
            for (code, phrases) in langs {
                for phrase in phrases {
                    let body = phrase.strip_prefix('-').unwrap_or(&phrase);
                    let at = format!("{file} {name}.{code} `{phrase}`");
                    assert_eq!(phrase.trim(), phrase, "{at}: surrounding space");
                    assert!(
                        !phrase.contains("  ") && !phrase.chars().any(char::is_control),
                        "{at}: spacing"
                    );
                    assert_eq!(body.nfc().collect::<String>(), body, "{at}: not NFC");
                    assert_eq!(fold_str(body), body, "{at}: not written folded");
                    assert!(
                        !phrase.contains(['\u{2019}', '\u{02BC}']),
                        "{at}: write the ASCII apostrophe"
                    );
                    if code == "any" {
                        assert!(
                            body.chars().count() <= 16,
                            "{at}: neutral phrases are short marks"
                        );
                    } else {
                        assert!(
                            body.chars().any(char::is_alphabetic),
                            "{at}: a language phrase needs a letter"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn files_hold_their_group_in_concept_order() {
    let groups = [
        ("values.toml", Group::Values),
        ("links.toml", Group::Links),
        ("classes.toml", Group::Classes),
        ("markers.toml", Group::Markers),
    ];
    for (file, text) in EMBEDDED {
        let group = groups
            .iter()
            .find(|(f, _)| f == file)
            .map(|(_, g)| *g)
            .unwrap();
        let order: Vec<Concept> = text
            .lines()
            .filter_map(|line| line.strip_prefix('[').and_then(|l| l.strip_suffix(']')))
            .map(|name| Concept::from_name(name).unwrap())
            .collect();
        let expected: Vec<Concept> = Concept::ALL
            .iter()
            .copied()
            .filter(|c| c.group() == group)
            .collect();
        assert_eq!(order, expected, "{file}: sections out of concept order");
    }
}

#[test]
fn holtmail_matcher_behaviours_hold_on_the_embedded_data() {
    let lex = embedded();

    let hits = lex.scan(&fold_chars("Promo code SAVE20, your code 1234"));
    assert_eq!(spans(&hits, Promo).first(), Some(&(0, 10)));
    assert_eq!(spans(&hits, OtpKeyword), vec![(24, 28)]);

    let hits = lex.scan(&fold_chars("Code postal : 75001"));
    assert!(hits.any(Address));
    assert!(!hits.any(OtpKeyword), "code postal is an address");

    let hits = lex.scan(&fold_chars("プロモーションコード：SPRING"));
    assert!(hits.of(Promo).iter().any(|h| h.lang == Lang::Ja));
    assert!(
        !hits.any(OtpKeyword),
        "a promotion code is not a code keyword"
    );

    let hits = lex.scan(&fold_chars("Musterstraße 12, Straßenbahn, HAUPTSTRASSE 3"));
    assert_eq!(spans(&hits, Address), vec![(6, 12), (35, 42)]);

    let hits = lex.scan(&fold_chars("您的验证码是123456"));
    assert_eq!(spans(&hits, OtpKeyword), vec![(2, 5)]);

    let hits = lex.scan(&fold_chars("barcode encoder codex decode"));
    assert!(!hits.any(OtpKeyword), "code keywords are whole words");

    let hits = lex.scan(&fold_chars("Here are your backup codes"));
    assert!(hits.any(BackupCode) && !hits.any(OtpKeyword));

    for personal in [
        "The door code is 4265",
        "Door code for Saturday",
        "Код от домофона — 7045",
    ] {
        let hits = lex.scan(&fold_chars(personal));
        assert!(
            hits.any(BackupCode) && !hits.any(OtpKeyword),
            "a door code is not a one-time code"
        );
    }

    let hits = lex.scan(&fold_chars("Tracking code: 1Z999AA10123456784"));
    assert!(hits.any(Tracking) && hits.any(Reference) && !hits.any(OtpKeyword));

    let hits = lex.scan(&fold_chars("Код бронирования: X7K2PQ"));
    assert!(hits.any(BookingRef) && !hits.any(OtpKeyword));

    let hits = lex.scan(&fold_chars("Ваш код для подтверждения операции: 4821"));
    assert!(hits.any(OtpKeyword) && hits.any(PurposeTransaction));

    let hits = lex.scan(&fold_chars("Your password reset code is 4821"));
    assert!(hits.any(OtpKeyword) && hits.any(PurposeReset));

    let hits = lex.scan(&fold_chars("Order number 48213, order #77"));
    assert!(hits.any(Reference) && hits.any(OrderRef) && hits.any(ParcelNegative));
}

#[test]
fn longest_link_label_wins() {
    let lex = embedded();
    let hits = lex.scan(&fold_chars("Confirm your email"));
    assert!(hits.any(LinkVerify) && !hits.any(LinkConfirm));
    let hits = lex.scan(&fold_chars("Yes, it was me"));
    assert!(hits.any(LinkApproveSignIn) && !hits.any(LinkDenySignIn));
    let hits = lex.scan(&fold_chars("No, it wasn’t me"));
    assert!(hits.any(LinkDenySignIn) && !hits.any(LinkApproveSignIn));
    let hits = lex.scan(&fold_chars("Это был не я"));
    assert!(hits.any(LinkDenySignIn) && !hits.any(LinkApproveSignIn));
    let hits = lex.scan(&fold_chars("Да, это я"));
    assert!(hits.any(LinkApproveSignIn) && !hits.any(LinkDenySignIn));
    let hits = lex.scan(&fold_chars("Save to Google Pay"));
    assert!(hits.any(LinkWalletSave) && !hits.any(LinkPay));
    let hits = lex.scan(&fold_chars("Abmelden"));
    assert!(hits.any(LinkUnsubscribe) && !hits.any(LinkSignIn));
}

#[test]
fn class_phrases_prefer_the_specific_class() {
    let lex = embedded();
    let hits = lex.scan(&fold_chars(
        "Mail delivery failed: returning message to sender",
    ));
    assert!(hits.any(Bounce) && !hits.any(DeliveryIssue));
    let hits = lex.scan(&fold_chars("Письмо не доставлено"));
    assert!(hits.any(Bounce) && !hits.any(Delivered));
    let hits = lex.scan(&fold_chars("Your package could not be delivered"));
    assert!(hits.any(DeliveryIssue) && !hits.any(Delivered));
    let hits = lex.scan(&fold_chars("Приглашение на собеседование"));
    assert!(hits.any(JobApplication) && !hits.any(Invitation));
    for (text, concept) in [
        ("Thank you for your order", OrderPlaced),
        ("Спасибо за заказ", OrderPlaced),
        ("Ваш заказ отменен", Refund),
        ("Your order has shipped", Shipped),
        ("Посылка доставлена", Delivered),
        ("New sign-in to your account", SigninAlert),
        ("Выполнен вход в ваш аккаунт", SigninAlert),
        ("We’ve updated our privacy policy", AccountNotice),
        ("Automatic reply: out of office", AutoReply),
    ] {
        assert!(found(text, concept), "{} sample", concept.name());
    }
}

const SAMPLES: &[(Concept, Lang, &str)] = &[
    (OtpKeyword, Lang::En, "Your verification code is 482913"),
    (OtpKeyword, Lang::Ru, "Ваш код подтверждения: 482913"),
    (OtpKeyword, Lang::De, "Ihr Bestätigungscode lautet 482913"),
    (
        OtpKeyword,
        Lang::Fr,
        "Votre code de vérification est 482913",
    ),
    (OtpKeyword, Lang::Es, "Tu código de verificación es 482913"),
    (OtpKeyword, Lang::Pt, "Seu código de verificação é 482913"),
    (OtpKeyword, Lang::It, "Il tuo codice di verifica è 482913"),
    (OtpKeyword, Lang::Pl, "Twój kod weryfikacyjny to 482913"),
    (OtpKeyword, Lang::Tr, "Doğrulama kodunuz: 482913"),
    (OtpKeyword, Lang::Zh, "您的验证码是482913"),
    (OtpKeyword, Lang::Ja, "認証コードは482913です"),
    (OtpKeyword, Lang::Ko, "인증번호는 482913입니다"),
    (BackupCode, Lang::En, "Here are your backup codes"),
    (BackupCode, Lang::Ru, "Сохраните резервные коды"),
    (BackupCode, Lang::De, "Ihre Sicherungscodes"),
    (BackupCode, Lang::Fr, "Vos codes de secours"),
    (BackupCode, Lang::Es, "Tus códigos de respaldo"),
    (BackupCode, Lang::Pt, "Seus códigos de backup"),
    (BackupCode, Lang::It, "I tuoi codici di backup"),
    (BackupCode, Lang::Pl, "Twoje kody zapasowe"),
    (BackupCode, Lang::Tr, "Yedek kodlar hazır"),
    (BackupCode, Lang::Zh, "您的备用码"),
    (BackupCode, Lang::Ja, "バックアップコードを保存してください"),
    (BackupCode, Lang::Ko, "백업 코드를 저장하세요"),
    (Promo, Lang::En, "Use promo code SAVE20"),
    (Promo, Lang::Ru, "Ваш промокод: SAVE20"),
    (Promo, Lang::De, "Ihr Gutscheincode: SAVE20"),
    (Promo, Lang::Fr, "Votre code promo : SAVE20"),
    (Promo, Lang::Es, "Tu código promocional: SAVE20"),
    (Promo, Lang::Pt, "Use o cupom SAVE20"),
    (Promo, Lang::It, "Il tuo codice sconto: SAVE20"),
    (Promo, Lang::Pl, "Twój kod rabatowy: SAVE20"),
    (Promo, Lang::Tr, "Promosyon kodu: SAVE20"),
    (Promo, Lang::Zh, "优惠码：SAVE20"),
    (Promo, Lang::Ja, "プロモーションコード：SAVE20"),
    (Promo, Lang::Ko, "쿠폰 코드: SAVE20"),
    (Reference, Lang::Any, "Item № 4821"),
    (Reference, Lang::En, "Your order 48213 is confirmed"),
    (Reference, Lang::Ru, "Ваш заказ 48213 принят"),
    (Reference, Lang::De, "Ihre Bestellnummer 48213"),
    (Reference, Lang::Fr, "Votre commande 48213"),
    (Reference, Lang::Es, "Tu pedido 48213"),
    (Reference, Lang::Pt, "Sua encomenda 48213"),
    (Reference, Lang::It, "Il tuo ordine 48213"),
    (Reference, Lang::Nl, "Uw bestelnummer is 48213"),
    (Reference, Lang::Pl, "Twoje zamówienie 48213"),
    (Reference, Lang::Tr, "Siparişiniz 48213"),
    (Reference, Lang::Zh, "订单48213"),
    (Reference, Lang::Ja, "注文48213"),
    (Reference, Lang::Ko, "주문 48213"),
    (Month, Lang::En, "on 12 March 2027"),
    (Month, Lang::Ru, "12 марта 2027 года"),
    (Month, Lang::De, "am 12. März 2027"),
    (Month, Lang::Fr, "le 12 mars 2027"),
    (Month, Lang::Es, "el 12 de marzo de 2027"),
    (Month, Lang::Pt, "em 12 de março de 2027"),
    (Month, Lang::It, "il 12 marzo 2027"),
    (Month, Lang::Pl, "12 marca 2027"),
    (Month, Lang::Tr, "12 Mart 2027"),
    (Month, Lang::Zh, "2027年3月12日"),
    (Month, Lang::Ja, "2027年3月12日"),
    (Month, Lang::Ko, "2027년 3월 12일"),
    (Weekday, Lang::En, "See you on Friday"),
    (Weekday, Lang::Ru, "Встречаемся в пятницу"),
    (Weekday, Lang::De, "Bis Freitag"),
    (Weekday, Lang::Fr, "À vendredi"),
    (Weekday, Lang::Es, "Nos vemos el viernes"),
    (Weekday, Lang::Pt, "Até sexta-feira"),
    (Weekday, Lang::It, "Ci vediamo venerdì"),
    (Weekday, Lang::Nl, "Tot vrijdag"),
    (Weekday, Lang::Pl, "Do zobaczenia w piątek"),
    (Weekday, Lang::Tr, "Cuma günü görüşürüz"),
    (Weekday, Lang::Zh, "星期五见"),
    (Weekday, Lang::Ja, "金曜日に会いましょう"),
    (Weekday, Lang::Ko, "금요일에 만나요"),
    (Money, Lang::Any, "Total 49.90 €"),
    (Money, Lang::En, "49 dollars"),
    (Money, Lang::Ru, "4500 рублей"),
    (Money, Lang::De, "49 Euro"),
    (Money, Lang::Fr, "49 euros"),
    (Money, Lang::Es, "49 dólares"),
    (Money, Lang::Pt, "49 reais"),
    (Money, Lang::It, "49 euro"),
    (Money, Lang::Pl, "49 złotych"),
    (Money, Lang::Tr, "49 lira"),
    (Money, Lang::Zh, "49美元"),
    (Address, Lang::En, "12 Example Street"),
    (Address, Lang::Ru, "ул. Примерная, 12"),
    (Address, Lang::De, "Musterstraße 12"),
    (Address, Lang::Fr, "12 rue Exemple"),
    (Address, Lang::Es, "Calle Ejemplo 12"),
    (Address, Lang::Pt, "Rua Exemplo 12"),
    (Address, Lang::It, "Piazza Esempio 12"),
    (Address, Lang::Pl, "ul. Przykładowa 12"),
    (Address, Lang::Tr, "Örnek Caddesi 12"),
    (Address, Lang::Zh, "示例路12号"),
    (Address, Lang::Any, "〒100-0001"),
    (Address, Lang::Ja, "東京都千代田区1丁目"),
    (Address, Lang::Ko, "우편번호 01234"),
    (Footer, Lang::Any, "© 2027 Example Ltd"),
    (Footer, Lang::En, "Unsubscribe from these emails"),
    (Footer, Lang::Ru, "Отписаться от рассылки"),
    (Footer, Lang::De, "Newsletter abmelden"),
    (Footer, Lang::Fr, "Se désabonner"),
    (Footer, Lang::Es, "Darse de baja"),
    (Footer, Lang::Pt, "Cancelar inscrição"),
    (Footer, Lang::It, "Annulla iscrizione"),
    (Footer, Lang::Pl, "Wypisz się"),
    (Footer, Lang::Tr, "Abonelikten çık"),
    (Footer, Lang::Zh, "退订"),
    (Footer, Lang::Ja, "配信停止はこちら"),
    (Footer, Lang::Ko, "수신거부"),
    (NotCode, Lang::Any, "Barcode format code128"),
    (CardTail, Lang::En, "card ending in 4821"),
    (CardTail, Lang::Ru, "картой, оканчивающейся на 4821"),
    (CardTail, Lang::De, "Karte endet auf 4821"),
    (CardTail, Lang::Fr, "carte se terminant par 4821"),
    (CardTail, Lang::Es, "tarjeta terminada en 4821"),
    (CardTail, Lang::Pt, "cartão com final 4821"),
    (CardTail, Lang::It, "carta che termina con 4821"),
    (Phone, Lang::Any, "Tel: +1 555 0100"),
    (Phone, Lang::En, "Call us at 555 0100"),
    (Phone, Lang::Ru, "Телефон: 8 800 555 01 00"),
    (Phone, Lang::De, "Telefon: 0800 555 0100"),
    (Phone, Lang::Fr, "Téléphone : 01 23 45 67 89"),
    (Phone, Lang::Es, "Teléfono: 900 555 010"),
    (Phone, Lang::Pt, "Telefone: 0800 555 0100"),
    (Phone, Lang::It, "Telefono: 800 555 010"),
    (Phone, Lang::Nl, "Bel ons op 0800 555 0100"),
    (Phone, Lang::Pl, "Zadzwoń: 800 555 010"),
    (Phone, Lang::Tr, "Telefon: 0850 555 0100"),
    (Phone, Lang::Zh, "客服电话：400 555 0100"),
    (Phone, Lang::Ja, "電話番号：0120 555 010"),
    (Phone, Lang::Ko, "전화번호: 1588 0100"),
    (Validity, Lang::En, "This code is valid for 10 minutes"),
    (Validity, Lang::Ru, "Код действителен 5 минут"),
    (Validity, Lang::De, "Der Code ist 10 Minuten gültig"),
    (Validity, Lang::Fr, "Ce code est valable 10 minutes"),
    (Validity, Lang::Es, "El código es válido por 10 minutos"),
    (Validity, Lang::Pt, "O código é válido por 10 minutos"),
    (Validity, Lang::It, "Il codice è valido per 10 minuti"),
    (Validity, Lang::Pl, "Kod jest ważny przez 10 minut"),
    (Validity, Lang::Tr, "Kod 10 dakika geçerlidir"),
    (Validity, Lang::Zh, "5分钟内有效"),
    (Validity, Lang::Ja, "有効期限は10分です"),
    (Validity, Lang::Ko, "유효시간은 3분입니다"),
    (PurposeSignIn, Lang::En, "Use this code to sign in"),
    (PurposeSignIn, Lang::Ru, "Код для входа в аккаунт"),
    (PurposeSignIn, Lang::De, "Code zum Anmelden"),
    (PurposeSignIn, Lang::Fr, "Code de connexion"),
    (PurposeSignIn, Lang::Es, "Código para iniciar sesión"),
    (
        PurposeTransaction,
        Lang::En,
        "Enter this code to confirm the payment",
    ),
    (
        PurposeTransaction,
        Lang::Ru,
        "Код для подтверждения операции",
    ),
    (
        PurposeTransaction,
        Lang::De,
        "TAN zur Bestätigung der Zahlung",
    ),
    (
        PurposeTransaction,
        Lang::Fr,
        "Code pour confirmer le paiement",
    ),
    (
        PurposeTransaction,
        Lang::Es,
        "Código para confirmar el pago",
    ),
    (
        PurposeReset,
        Lang::En,
        "Use this code to reset your password",
    ),
    (PurposeReset, Lang::Ru, "Код для сброса пароля"),
    (PurposeReset, Lang::De, "Passwort vergessen? Code: 4821"),
    (
        PurposeReset,
        Lang::Fr,
        "Code pour réinitialiser votre mot de passe",
    ),
    (
        PurposeReset,
        Lang::Es,
        "Código para restablecer tu contraseña",
    ),
    (Tracking, Lang::En, "Tracking number: 1Z999"),
    (Tracking, Lang::Ru, "Трек-номер: RA123"),
    (Tracking, Lang::De, "Sendungsnummer: 00340"),
    (Tracking, Lang::Fr, "Numéro de suivi : 6A123"),
    (Tracking, Lang::Es, "Número de seguimiento: 123"),
    (Tracking, Lang::Pt, "Código de rastreio: AA123"),
    (Tracking, Lang::It, "Numero di tracciamento: 123"),
    (Tracking, Lang::Nl, "Track & Trace: 3S123"),
    (Tracking, Lang::Pl, "Numer przesyłki: 123"),
    (Tracking, Lang::Tr, "Takip numarası: 123"),
    (Tracking, Lang::Zh, "运单号：SF123"),
    (Tracking, Lang::Ja, "追跡番号：1234"),
    (Tracking, Lang::Ko, "운송장 번호: 1234"),
    (ParcelNegative, Lang::Any, "IBAN DE00 1234"),
    (ParcelNegative, Lang::En, "Account number 12345678"),
    (ParcelNegative, Lang::Ru, "Номер заказа 12345"),
    (ParcelNegative, Lang::De, "Rechnung 12345"),
    (ParcelNegative, Lang::Fr, "Facture 12345"),
    (ParcelNegative, Lang::Es, "Factura 12345"),
    (ParcelNegative, Lang::Pt, "Pedido 12345"),
    (ParcelNegative, Lang::It, "Fattura 12345"),
    (ParcelNegative, Lang::Pl, "Faktura 12345"),
    (ParcelNegative, Lang::Tr, "Sipariş no 12345"),
    (ParcelNegative, Lang::Zh, "订单12345"),
    (ParcelNegative, Lang::Ja, "注文12345"),
    (ParcelNegative, Lang::Ko, "주문 12345"),
    (OrderRef, Lang::En, "Order number: 48213"),
    (OrderRef, Lang::Ru, "Номер заказа: 48213"),
    (OrderRef, Lang::De, "Bestellnummer: 48213"),
    (OrderRef, Lang::Fr, "Numéro de commande : 48213"),
    (OrderRef, Lang::Es, "Número de pedido: 48213"),
    (OrderRef, Lang::Pt, "Número do pedido: 48213"),
    (OrderRef, Lang::It, "Numero ordine: 48213"),
    (OrderRef, Lang::Nl, "Ordernummer: 48213"),
    (OrderRef, Lang::Pl, "Numer zamówienia: 48213"),
    (OrderRef, Lang::Tr, "Sipariş numarası: 48213"),
    (OrderRef, Lang::Zh, "订单号：48213"),
    (OrderRef, Lang::Ja, "注文番号：48213"),
    (OrderRef, Lang::Ko, "주문번호: 48213"),
    (BookingRef, Lang::En, "Booking reference: X7K2PQ"),
    (BookingRef, Lang::Ru, "Код бронирования: X7K2PQ"),
    (BookingRef, Lang::De, "Buchungscode: X7K2PQ"),
    (BookingRef, Lang::Fr, "Référence de réservation : X7K2PQ"),
    (BookingRef, Lang::Es, "Localizador: X7K2PQ"),
    (BookingRef, Lang::Pt, "Código da reserva: X7K2PQ"),
    (BookingRef, Lang::It, "Codice di prenotazione: X7K2PQ"),
    (InvoiceRef, Lang::En, "Invoice number: 2027-0042"),
    (InvoiceRef, Lang::Ru, "Счёт № 42 от 12 марта"),
    (InvoiceRef, Lang::De, "Rechnungsnummer: 42"),
    (InvoiceRef, Lang::Fr, "Numéro de facture : 42"),
    (InvoiceRef, Lang::Es, "Número de factura: 42"),
    (InvoiceRef, Lang::Pt, "Número da fatura: 42"),
    (InvoiceRef, Lang::It, "Numero fattura: 42"),
    (InvoiceRef, Lang::Nl, "Factuurnummer: 42"),
    (InvoiceRef, Lang::Pl, "Numer faktury: 42"),
    (InvoiceRef, Lang::Tr, "Fatura no: 42"),
    (InvoiceRef, Lang::Zh, "发票号码：42"),
    (InvoiceRef, Lang::Ja, "請求書番号：42"),
    (TicketRef, Lang::En, "E-ticket number: 5552100000000"),
    (TicketRef, Lang::Ru, "Номер билета: 5552100000000"),
    (TicketRef, Lang::De, "Ticketnummer: 555"),
    (TicketRef, Lang::Fr, "Numéro de billet : 555"),
    (TicketRef, Lang::Es, "Número de billete: 555"),
    (TicketRef, Lang::Pt, "Número do bilhete: 555"),
    (TicketRef, Lang::It, "Numero del biglietto: 555"),
    (AmountTotal, Lang::En, "Total: $49.90"),
    (AmountTotal, Lang::Ru, "Итого: 4 500 ₽"),
    (AmountTotal, Lang::De, "Gesamtbetrag: 49,90 €"),
    (AmountTotal, Lang::Fr, "Montant total : 49,90 €"),
    (AmountTotal, Lang::Es, "Importe total: 49,90 €"),
    (AmountTotal, Lang::Pt, "Valor total: R$ 49,90"),
    (AmountTotal, Lang::It, "Importo totale: 49,90 €"),
    (AmountDue, Lang::En, "Amount due: $49.90"),
    (AmountDue, Lang::Ru, "К оплате: 4 500 ₽"),
    (AmountDue, Lang::De, "Offener Betrag: 49,90 €"),
    (AmountDue, Lang::Fr, "Montant à payer : 49,90 €"),
    (AmountDue, Lang::Es, "Importe a pagar: 49,90 €"),
    (AmountDue, Lang::Pt, "Valor a pagar: R$ 49,90"),
    (AmountDue, Lang::It, "Importo dovuto: 49,90 €"),
    (AmountRefund, Lang::En, "Refund amount: $49.90"),
    (AmountRefund, Lang::Ru, "Сумма возврата: 4 500 ₽"),
    (AmountRefund, Lang::De, "Rückerstattung: 49,90 €"),
    (AmountRefund, Lang::Fr, "Montant remboursé : 49,90 €"),
    (AmountRefund, Lang::Es, "Importe reembolsado: 49,90 €"),
    (AmountRefund, Lang::Pt, "Reembolso: R$ 49,90"),
    (AmountRefund, Lang::It, "Importo rimborsato: 49,90 €"),
];

#[test]
fn a_sample_sentence_per_values_concept_and_language_is_found() {
    let lex = embedded();
    for (i, &(concept, lang, text)) in SAMPLES.iter().enumerate() {
        let hits = lex.scan(&fold_chars(text));
        assert!(
            hits.of(concept).iter().any(|h| h.lang == lang),
            "sample {i}: no {} hit in {}",
            concept.name(),
            lang.code()
        );
    }
    for &concept in Concept::ALL.iter().filter(|c| c.group() == Group::Values) {
        for lang in lex.languages(concept) {
            assert!(
                SAMPLES.iter().any(|&(c, l, _)| (c, l) == (concept, lang)),
                "no sample sentence for {}.{}",
                concept.name(),
                lang.code()
            );
        }
    }
}

fn chars(text: &str) -> Vec<char> {
    fold_chars(text)
}

#[test]
fn every_marker_phrase_matches_its_rule() {
    let lex = embedded();
    for &lang in Lang::ALL {
        for phrase in lex.phrases(ForwardMarker, lang) {
            let framed = format!("---------- {phrase} ---------");
            assert!(
                lex.is_forward_marker_line(&chars(&framed)),
                "forward_marker.{}: `{phrase}` is no marker line",
                lang.code()
            );
            assert!(lex.is_forward_marker_line(&chars(phrase)));
            assert!(!lex.is_forward_marker_line(&chars(&format!("see the {phrase} below"))));
        }
        for phrase in lex.phrases(SubjectPrefix, lang) {
            assert!(
                lex.reply_or_forward_subject(&chars(&format!("{phrase}: x"))),
                "subject_prefix.{}: `{phrase}` is no prefix",
                lang.code()
            );
            assert!(!lex.reply_or_forward_subject(&chars(&format!("x {phrase}: x"))));
        }
    }
}

#[test]
fn markers_are_never_scanned() {
    let lex = embedded();
    let text = chars("---------- Forwarded message ---------\nFwd: Re: original message");
    let hits = lex.scan(&text);
    assert!(!hits.any(ForwardMarker) && !hits.any(SubjectPrefix));
    assert!(hits.language_counts().is_empty());
    let with = lexicon("[otp_keyword]\nen = [\"code\"]\n");
    let markers = Lexicon::compile(&[
        ("a.toml", "[otp_keyword]\nen = [\"code\"]\n"),
        (
            "b.toml",
            "[forward_marker]\nen = [\"a very long forward marker phrase indeed\"]\n",
        ),
    ])
    .unwrap();
    assert_eq!(with.max_phrase_chars(), markers.max_phrase_chars());
}

#[test]
fn forward_marker_lines_are_whole_lines_within_their_frame() {
    let lex = embedded();
    for (i, line) in [
        "---------- Forwarded message ---------",
        "-----Original Message-----",
        "Begin forwarded message:",
        "  *** Forwarded email ***  ",
        "____ Original message ____",
        "=== Forwarded message ===",
        "~~ Forwarded message ~~",
        "—— Пересылаемое сообщение ——",
        "– Original Message –",
        "> -----Original Message-----",
        ">> Begin forwarded message:",
        "-------- Message d'origine --------",
        "-------- Message d’origine --------",
        "-------- Message dʼorigine --------",
        "-------- Ursprüngliche Nachricht --------",
        "---- 转发的邮件 ----",
        "ＦＯＲＷＡＲＤＥＤ　ＭＥＳＳＡＧＥ",
    ]
    .into_iter()
    .enumerate()
    {
        assert!(lex.is_forward_marker_line(&chars(line)), "marker {i}");
    }
    for (i, line) in [
        "",
        "-----",
        "This is a forwarded message.",
        "forwarded message x",
        "Forwarded message from Alex",
        "# Original message",
        "[Original message]",
        "Original Message.",
        "forwardedmessage",
    ]
    .into_iter()
    .enumerate()
    {
        assert!(!lex.is_forward_marker_line(&chars(line)), "line {i}");
    }
    let long = format!("{}Original Message", "-".repeat(MAX_MARKER_LINE_CHARS));
    assert!(!lex.is_forward_marker_line(&chars(&long)));
    let edge = format!(
        "{}Original Message",
        "-".repeat(MAX_MARKER_LINE_CHARS - "original message".len())
    );
    assert!(lex.is_forward_marker_line(&chars(&edge)));
}

#[test]
fn the_first_forward_marker_line_is_found() {
    let lex = embedded();
    for (i, (text, at)) in [
        ("Hi\n---------- Forwarded message ---------\nx", Some(3)),
        ("Hi\nBegin forwarded message:\nx", Some(3)),
        ("-----Original Message-----", Some(0)),
        (
            "a\nb\n-- Original Message --\n-- Forwarded message --",
            Some(4),
        ),
        ("Hi\nThis is a forwarded message.\nx", None),
        ("Hi\nforwarded message x", None),
        ("", None),
        ("\n\n", None),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(lex.forward_marker_line(&chars(text)), at, "text {i}");
    }
}

#[test]
fn reply_and_forward_subject_prefixes() {
    let lex = embedded();
    let prefixed = |s: &str| lex.reply_or_forward_subject(&chars(s));
    let yes = [
        "Fwd: a",
        "FW: a",
        "fw : a",
        "Re: Fwd: a",
        "RE[2]: a",
        "Re(3): a",
        "[External] Fwd: a",
        "[EXT] [2] RE: a",
        "Пересл.: a",
        "AW: a",
        "WG: a",
        "TR: a",
        "RV: a",
        "Odp: a",
        "Antw: a",
        "转发：a",
        "回复: a",
        "Fwd:",
        " re:a",
        "Fwd.: a",
    ];
    for (i, subject) in yes.into_iter().enumerate() {
        assert!(prefixed(subject), "prefixed {i}");
    }
    let no = [
        "",
        "Your code",
        "Reset your password",
        "Refresh: a",
        "Reply needed: a",
        "Fwd a",
        "[Fwd: a",
        "re[x]: a",
        "re[]: a",
        "Your code: 1234",
        "Recovery: a",
        "rfw: a",
        "[unclosed tag Fwd: a",
    ];
    for (i, subject) in no.into_iter().enumerate() {
        assert!(!prefixed(subject), "own {i}");
    }
    let tag = format!("[{}] Fwd: a", "x".repeat(MAX_SUBJECT_TAG_CHARS));
    assert!(!prefixed(&tag));
    let tag = format!("[{}] Fwd: a", "x".repeat(MAX_SUBJECT_TAG_CHARS - 2));
    assert!(prefixed(&tag));
}

#[test]
fn marker_phrases_their_rule_cannot_match_are_refused() {
    let refused = |concept: &str, phrase: &str| {
        let text = format!("[{concept}]\nen = [\"{phrase}\"]\n");
        matches!(
            Lexicon::compile(&[("t", &text)]),
            Err(LexiconError::MarkerShape { .. })
        )
    };
    for phrase in [
        "-forwarded message",
        "forwarded message:",
        ": forwarded message",
        "forwarded message ~",
        "> original message",
        "original message —",
    ] {
        assert!(refused("forward_marker", phrase), "{phrase}");
    }
    assert!(!refused("forward_marker", "message d'origine"));
    for phrase in ["fw:", "f w", "fw.", "[fw", "(fw", "-fw", "abcdefghijklmnop"] {
        assert!(refused("subject_prefix", phrase), "{phrase}");
    }
    assert!(!refused("subject_prefix", "abcdefghijklmno"));
    assert!(matches!(
        Lexicon::compile(&[("t", "[subject_prefix]\nen = [\"\"]\n")]),
        Err(LexiconError::PhraseLength { .. })
    ));
    let err =
        Lexicon::compile(&[("t", "[subject_prefix]\nen = [\"CANARY: 7Q3Z\"]\n")]).unwrap_err();
    assert_eq!(
        err.to_string(),
        "lexicon t: bad marker phrase in `subject_prefix`.en"
    );
}

#[test]
fn markers_follow_their_table_and_the_version() {
    let plain = lexicon("[forward_marker]\nen = [\"original message\"]\n");
    let other = lexicon("[forward_marker]\nen = [\"forwarded message\"]\n");
    assert_ne!(plain.version(), other.version());
    assert!(plain.is_forward_marker_line(&chars("-- Original Message --")));
    assert!(!other.is_forward_marker_line(&chars("-- Original Message --")));
    assert!(!plain.reply_or_forward_subject(&chars("Fwd: a")));
    let prefix = lexicon("[subject_prefix]\nen = [\"fwd\"]\n");
    assert!(prefix.reply_or_forward_subject(&chars("Fwd: a")));
    assert!(!prefix.reply_or_forward_subject(&chars("Re: a")));
}

proptest::proptest! {
    #[test]
    fn marker_rules_never_panic_and_need_their_shape(s in "\\PC{0,200}") {
        let lex = embedded();
        let text = fold_chars(&s);
        if let Some(at) = lex.forward_marker_line(&text) {
            proptest::prop_assert!(at <= text.len());
            proptest::prop_assert!(at == 0 || text[at - 1] == '\n');
            let end = text[at..].iter().position(|&c| c == '\n').map_or(text.len(), |e| at + e);
            proptest::prop_assert!(lex.is_forward_marker_line(&text[at..end]));
        }
        if lex.reply_or_forward_subject(&text) {
            proptest::prop_assert!(text.contains(&':'));
        }
    }

    #[test]
    fn scan_never_panics_and_is_deterministic(s in "\\PC{0,128}") {
        let lex = embedded();
        let chars = fold_chars(&s);
        let hits = lex.scan(&chars);
        let again = lex.scan(&chars);
        for c in Concept::ALL {
            proptest::prop_assert_eq!(hits.of(*c), again.of(*c));
            for h in hits.of(*c) {
                proptest::prop_assert!(h.start < h.end && h.end as usize <= chars.len());
                proptest::prop_assert!(!lex.phrase(h.phrase).is_empty());
            }
        }
    }

    #[test]
    fn hits_survive_surrounding_noise(prefix in "[ .,;:!?\\n]{1,4}", suffix in "[ .,;:!?\\n]{1,4}") {
        let lex = embedded();
        let text = format!("{prefix}verification code{suffix}");
        let hits = lex.scan(&fold_chars(&text));
        proptest::prop_assert!(hits.any(OtpKeyword));
    }
}
