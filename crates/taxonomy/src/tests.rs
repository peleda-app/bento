use std::collections::BTreeSet;

use proptest::prelude::*;

use super::*;

const TABLE: &[(u16, &str, bool, Option<Topic>)] = &[
    (0, "unknown", false, None),
    (10, "person.direct", false, None),
    (11, "person.group", false, None),
    (12, "person.auto_reply", false, None),
    (20, "account.otp", true, None),
    (21, "account.verify_email", true, None),
    (22, "account.magic_link", true, None),
    (23, "account.password_reset", true, None),
    (24, "account.signin_alert", true, None),
    (25, "account.security_change", true, None),
    (26, "account.welcome", false, None),
    (27, "account.notice", false, None),
    (30, "commerce.order", false, Some(Topic::Purchases)),
    (31, "commerce.receipt", false, Some(Topic::Purchases)),
    (32, "commerce.refund", false, Some(Topic::Purchases)),
    (33, "commerce.subscription", false, Some(Topic::Purchases)),
    (34, "commerce.cart", false, Some(Topic::Purchases)),
    (40, "delivery.shipment", false, Some(Topic::Purchases)),
    (41, "delivery.issue", false, Some(Topic::Purchases)),
    (42, "delivery.pickup", false, Some(Topic::Purchases)),
    (50, "travel.flight", false, Some(Topic::Travel)),
    (51, "travel.lodging", false, Some(Topic::Travel)),
    (52, "travel.rail", false, Some(Topic::Travel)),
    (53, "travel.bus", false, Some(Topic::Travel)),
    (54, "travel.car", false, Some(Topic::Travel)),
    (55, "travel.ride", false, Some(Topic::Travel)),
    (56, "travel.itinerary", false, Some(Topic::Travel)),
    (60, "events.ticket", false, Some(Topic::Events)),
    (61, "events.reservation", false, Some(Topic::Events)),
    (62, "events.invitation", false, Some(Topic::Events)),
    (70, "finance.statement", true, Some(Topic::Finance)),
    (71, "finance.transaction", true, Some(Topic::Finance)),
    (72, "finance.bill", true, Some(Topic::Finance)),
    (73, "finance.investment", true, Some(Topic::Finance)),
    (74, "finance.tax", true, Some(Topic::Finance)),
    (80, "government.notice", true, Some(Topic::Government)),
    (81, "health.appointment", true, Some(Topic::Health)),
    (82, "education.notice", false, None),
    (83, "jobs.application", false, Some(Topic::Jobs)),
    (84, "jobs.alert", false, Some(Topic::Jobs)),
    (90, "social.notification", false, Some(Topic::Social)),
    (91, "social.digest", false, Some(Topic::Social)),
    (92, "community.forum", false, None),
    (93, "community.list", false, None),
    (100, "marketing.promotion", false, None),
    (101, "marketing.newsletter", false, None),
    (102, "marketing.survey", false, None),
    (110, "service.notification", false, None),
    (111, "service.support", false, None),
    (112, "system.bounce", false, None),
    (113, "system.report", false, None),
];

fn tax() -> &'static Taxonomy {
    Taxonomy::embedded().expect("embedded taxonomy")
}

fn id(s: &str) -> ClassId {
    ClassId::new(s).expect("valid id")
}

fn class(id: &str, code: u16, extra: &str) -> String {
    let family = id.split('.').next().unwrap_or(id);
    format!(
        "[[class]]\nid = \"{id}\"\ncode = {code}\nfamily = \"{family}\"\nsensitive = false\n\
         definition = \"A test class.\"\nkind = \"notification\"\ntopics = []\n{extra}\n"
    )
}

fn table(classes: &[String]) -> String {
    let mut text = String::from("version = \"1.0\"\n");
    text.push_str(&class("unknown", 0, ""));
    for c in classes {
        text.push_str(c);
    }
    text
}

fn class_rule(text: &str) -> Option<&'static str> {
    match Taxonomy::parse(text) {
        Err(TaxonomyError::Class { rule, .. }) => Some(rule),
        _ => None,
    }
}

#[test]
fn embedded_parses() {
    assert!(Taxonomy::embedded().is_ok());
}

#[test]
fn version_constant_matches_data() {
    assert_eq!(tax().version(), TAXONOMY_VERSION);
}

#[test]
fn table_matches_the_specification() {
    let got: Vec<(u16, &str, bool, Option<Topic>)> = tax()
        .classes()
        .iter()
        .map(|d| {
            (
                d.code,
                d.id.as_str(),
                d.sensitive,
                d.topics.first().copied(),
            )
        })
        .collect();
    assert_eq!(got, TABLE);
    assert!(tax().classes().iter().all(|d| d.topics.len() <= 1));
}

#[test]
fn ids_and_codes_are_unique() {
    let ids: BTreeSet<&str> = tax().classes().iter().map(|d| d.id.as_str()).collect();
    let codes: BTreeSet<u16> = tax().classes().iter().map(|d| d.code).collect();
    assert_eq!(ids.len(), tax().classes().len());
    assert_eq!(codes.len(), tax().classes().len());
}

#[test]
fn codes_are_below_the_reserved_range() {
    assert!(tax().classes().iter().all(|d| d.code < RESERVED_CODES));
}

#[test]
fn ids_are_valid_and_carry_their_family() {
    for def in tax().classes() {
        assert_eq!(ClassId::new(def.id.as_str()).as_ref(), Some(&def.id));
        assert_eq!(def.id.family(), def.family);
        assert!(def.id.as_str().len() <= MAX_CLASS_ID_BYTES);
    }
}

#[test]
fn sensitive_families_follow_the_table() {
    for def in tax().classes() {
        let expected = match def.family.as_str() {
            "finance" | "government" | "health" => true,
            "account" => !matches!(def.id.as_str(), "account.welcome" | "account.notice"),
            _ => false,
        };
        assert_eq!(def.sensitive, expected, "class {}", def.id);
        assert_eq!(tax().is_sensitive(&def.id), expected, "class {}", def.id);
    }
}

#[test]
fn sensitive_topics_imply_sensitive_classes() {
    for def in tax().classes() {
        if def.topics.iter().any(|t| t.is_sensitive()) {
            assert!(def.sensitive, "class {}", def.id);
        }
    }
}

#[test]
fn kinds_follow_the_insight_mapping() {
    for def in tax().classes() {
        let expected = match (def.family.as_str(), def.id.as_str()) {
            (_, "person.group" | "community.list") => KindHint::List,
            ("person", _) => KindHint::Personal,
            ("marketing", _) | (_, "social.digest") => KindHint::Bulk,
            _ => KindHint::Notification,
        };
        assert_eq!(def.kind, expected, "class {}", def.id);
    }
}

#[test]
fn unknown_is_code_zero_and_plain() {
    let unknown = tax().get(&ClassId::unknown()).expect("unknown");
    assert_eq!(unknown.code, 0);
    assert_eq!(unknown.family, "unknown");
    assert!(!unknown.sensitive && unknown.topics.is_empty());
    assert_eq!(tax().classes()[0].id, ClassId::unknown());
}

#[test]
fn classes_are_in_code_order() {
    let codes: Vec<u16> = tax().classes().iter().map(|d| d.code).collect();
    let mut sorted = codes.clone();
    sorted.sort_unstable();
    assert_eq!(codes, sorted);
}

#[test]
fn lookups_by_id_and_code_agree() {
    for def in tax().classes() {
        assert_eq!(tax().get(&def.id), Some(def));
        assert_eq!(tax().by_code(def.code), Some(def));
        assert_eq!(tax().resolve(&def.id), Some(def));
    }
    assert_eq!(tax().by_code(999), None);
    assert_eq!(tax().get(&id("future.class")), None);
    assert_eq!(tax().resolve(&id("future.class")), None);
}

#[test]
fn unknown_ids_are_not_sensitive() {
    assert!(!tax().is_sensitive(&ClassId::unknown()));
    assert!(!tax().is_sensitive(&id("finance.future_kind")));
}

#[test]
fn family_order_is_the_documented_one_and_covers_every_family() {
    assert_eq!(
        tax().family_order(),
        &[
            "account",
            "delivery",
            "travel",
            "commerce",
            "finance",
            "events",
            "government",
            "health",
            "jobs",
            "education",
            "social",
            "community",
            "service",
            "system",
            "person",
            "marketing",
            "unknown"
        ]
    );
    for def in tax().classes() {
        assert!(tax().family_rank(&def.family) < FAMILY_ORDER.len());
        assert!(tax().has_family(&def.family));
    }
    for family in FAMILY_ORDER {
        assert!(tax().has_family(family), "family {family} has no class");
    }
    assert!(tax().family_rank("account") < tax().family_rank("marketing"));
    assert_eq!(tax().family_rank("future"), FAMILY_ORDER.len());
}

#[test]
fn no_embedded_class_is_retired() {
    assert!(
        tax()
            .classes()
            .iter()
            .all(|d| d.deprecated.is_none() && d.successor.is_none())
    );
}

#[test]
fn fingerprint_is_stable_hex() {
    let a = Taxonomy::parse(EMBEDDED).expect("parse");
    assert_eq!(a.fingerprint(), tax().fingerprint());
    assert_eq!(a.fingerprint().len(), 16);
    assert!(a.fingerprint().bytes().all(|b| b.is_ascii_hexdigit()));
    let b = Taxonomy::parse(&format!("{EMBEDDED}\n# edit\n")).expect("parse");
    assert_ne!(a.fingerprint(), b.fingerprint());
}

#[test]
fn successor_chains_resolve() {
    let text = table(&[
        class(
            "commerce.old",
            30,
            "deprecated = \"1.0\"\nsuccessor = \"commerce.mid\"",
        ),
        class(
            "commerce.mid",
            31,
            "deprecated = \"0.9\"\nsuccessor = \"commerce.new\"",
        ),
        class("commerce.new", 32, ""),
        class("commerce.gone", 33, "deprecated = \"1.0\""),
    ]);
    let t = Taxonomy::parse(&text).expect("parse");
    assert_eq!(t.resolve(&id("commerce.old")).map(|d| d.code), Some(32));
    assert_eq!(t.resolve(&id("commerce.mid")).map(|d| d.code), Some(32));
    assert_eq!(t.resolve(&id("commerce.gone")).map(|d| d.code), Some(33));
    assert_eq!(t.get(&id("commerce.old")).map(|d| d.code), Some(30));
}

#[test]
fn sensitivity_follows_the_successor_chain() {
    let text = table(&[
        class(
            "finance.old",
            70,
            "deprecated = \"1.0\"\nsuccessor = \"finance.new\"",
        ),
        "[[class]]\nid = \"finance.new\"\ncode = 71\nfamily = \"finance\"\nsensitive = true\n\
         definition = \"A test class.\"\nkind = \"notification\"\ntopics = [\"finance\"]\n"
            .to_string(),
    ]);
    let t = Taxonomy::parse(&text).expect("parse");
    assert!(t.is_sensitive(&id("finance.old")));
    assert!(t.is_sensitive(&id("finance.new")));
}

#[test]
fn successor_cycles_are_refused() {
    let text = table(&[
        class(
            "commerce.a",
            30,
            "deprecated = \"1.0\"\nsuccessor = \"commerce.b\"",
        ),
        class(
            "commerce.b",
            31,
            "deprecated = \"1.0\"\nsuccessor = \"commerce.a\"",
        ),
    ]);
    assert_eq!(class_rule(&text), Some("successor_chain"));
}

#[test]
fn long_successor_chains_are_refused() {
    let mut classes = Vec::new();
    for i in 0..=MAX_SUCCESSOR_DEPTH + 1 {
        let name = format!("commerce.c{}", "x".repeat(i + 1));
        let next = format!("commerce.c{}", "x".repeat(i + 2));
        let extra = if i <= MAX_SUCCESSOR_DEPTH {
            format!("deprecated = \"1.0\"\nsuccessor = \"{next}\"")
        } else {
            String::new()
        };
        classes.push(class(&name, 30 + i as u16, &extra));
    }
    assert_eq!(class_rule(&table(&classes)), Some("successor_chain"));
}

#[test]
fn successor_rules_are_enforced() {
    let missing = table(&[class(
        "commerce.a",
        30,
        "deprecated = \"1.0\"\nsuccessor = \"commerce.b\"",
    )]);
    assert_eq!(class_rule(&missing), Some("successor_unknown"));
    let not_retired = table(&[
        class("commerce.a", 30, "successor = \"commerce.b\""),
        class("commerce.b", 31, ""),
    ]);
    assert_eq!(class_rule(&not_retired), Some("successor"));
    let to_self = table(&[class(
        "commerce.a",
        30,
        "deprecated = \"1.0\"\nsuccessor = \"commerce.a\"",
    )]);
    assert_eq!(class_rule(&to_self), Some("successor"));
    let bad = table(&[class(
        "commerce.a",
        30,
        "deprecated = \"1.0\"\nsuccessor = \"Commerce.B\"",
    )]);
    assert_eq!(class_rule(&bad), Some("successor"));
    let to_unknown = table(&[class(
        "commerce.a",
        30,
        "deprecated = \"1.0\"\nsuccessor = \"unknown\"",
    )]);
    assert_eq!(class_rule(&to_unknown), Some("successor"));
}

#[test]
fn deprecated_versions_are_checked() {
    let future = table(&[class("commerce.a", 30, "deprecated = \"1.1\"")]);
    assert_eq!(class_rule(&future), Some("deprecated"));
    let shape = table(&[class("commerce.a", 30, "deprecated = \"one\"")]);
    assert_eq!(class_rule(&shape), Some("deprecated"));
}

#[test]
fn parse_refuses_duplicates() {
    let ids = table(&[class("commerce.a", 30, ""), class("commerce.a", 31, "")]);
    assert_eq!(class_rule(&ids), Some("duplicate_id"));
    let codes = table(&[class("commerce.a", 30, ""), class("commerce.b", 30, "")]);
    assert_eq!(class_rule(&codes), Some("duplicate_code"));
    let unknown_twice = table(&[class("unknown", 0, "")]);
    assert_eq!(class_rule(&unknown_twice), Some("duplicate_id"));
}

#[test]
fn parse_refuses_bad_ids() {
    for bad in [
        "Commerce.order",
        "commerce",
        "commerce.",
        ".order",
        "commerce._order",
        "commerce.or__der",
        "a.b.c",
    ] {
        let text = table(&[class(bad, 30, "")]);
        assert_eq!(class_rule(&text), Some("id"), "id shape {}", bad.len());
    }
}

#[test]
fn parse_refuses_unknown_topics_kinds_and_fields() {
    let topic =
        table(&[class("commerce.a", 30, "").replace("topics = []", "topics = [\"weather\"]")]);
    assert_eq!(Taxonomy::parse(&topic), Err(TaxonomyError::Syntax));
    let kind = table(&[class("commerce.a", 30, "").replace("\"notification\"", "\"urgent\"")]);
    assert_eq!(Taxonomy::parse(&kind), Err(TaxonomyError::Syntax));
    let field = table(&[class("commerce.a", 30, "examples = []")]);
    assert_eq!(Taxonomy::parse(&field), Err(TaxonomyError::Syntax));
    let top = format!("extra = 1\n{}", table(&[]));
    assert_eq!(Taxonomy::parse(&top), Err(TaxonomyError::Syntax));
    let missing = table(&[class("commerce.a", 30, "").replace("topics = []\n", "")]);
    assert_eq!(Taxonomy::parse(&missing), Err(TaxonomyError::Syntax));
    assert_eq!(Taxonomy::parse("not toml ["), Err(TaxonomyError::Syntax));
}

#[test]
fn parse_refuses_broken_classes() {
    let range = table(&[class("commerce.a", 1000, "")]);
    assert_eq!(class_rule(&range), Some("code_range"));
    let family = table(&[
        class("commerce.a", 30, "").replace("family = \"commerce\"", "family = \"travel\"")
    ]);
    assert_eq!(class_rule(&family), Some("family"));
    let unlisted = table(&[class("weather.rain", 30, "")]);
    assert_eq!(class_rule(&unlisted), Some("family_order"));
    let definition = table(&[class("commerce.a", 30, "").replace("A test class.", "")]);
    assert_eq!(class_rule(&definition), Some("definition"));
    let no_stop = table(&[class("commerce.a", 30, "").replace("A test class.", "A test class")]);
    assert_eq!(class_rule(&no_stop), Some("definition"));
    let topics = table(&[
        class("commerce.a", 30, "").replace("topics = []", "topics = [\"travel\", \"travel\"]")
    ]);
    assert_eq!(class_rule(&topics), Some("topic_duplicate"));
    let gated =
        table(&[class("finance.a", 70, "").replace("topics = []", "topics = [\"finance\"]")]);
    assert_eq!(class_rule(&gated), Some("sensitive_topic"));
    let zero = table(&[class("commerce.a", 0, "")]);
    assert_eq!(class_rule(&zero), Some("unknown_code"));
}

#[test]
fn parse_refuses_broken_tables() {
    assert_eq!(
        Taxonomy::parse("version = \"1.0\"\n"),
        Err(TaxonomyError::Table("empty"))
    );
    let no_unknown = format!("version = \"1.0\"\n{}", class("commerce.a", 30, ""));
    assert_eq!(
        Taxonomy::parse(&no_unknown),
        Err(TaxonomyError::Table("no_unknown"))
    );
    assert_eq!(
        Taxonomy::parse(&table(&[]).replace("1.0", "1")),
        Err(TaxonomyError::Version)
    );
    assert_eq!(
        Taxonomy::parse(&table(&[]).replace("1.0", "1.x")),
        Err(TaxonomyError::Version)
    );
    assert_eq!(
        Taxonomy::parse(&"#".repeat(MAX_TEXT_BYTES + 1)),
        Err(TaxonomyError::Table("too_large"))
    );
    let sensitive_unknown = table(&[]).replace("sensitive = false", "sensitive = true");
    assert_eq!(class_rule(&sensitive_unknown), Some("unknown_shape"));
}

#[test]
fn errors_carry_no_table_text() {
    let text = table(&[class("commerce.a", 30, "").replace("A test class.", "SECRETWORD")]);
    let err = Taxonomy::parse(&text).expect_err("refused");
    assert!(!err.to_string().contains("SECRETWORD"));
    let syntax = Taxonomy::parse("SECRETWORD = [").expect_err("refused");
    assert!(!syntax.to_string().contains("SECRETWORD"));
}

#[test]
fn class_id_shapes() {
    for good in [
        "unknown",
        "a.b",
        "account.password_reset",
        "multi_word.sub_type_x",
    ] {
        assert!(ClassId::new(good).is_some(), "{good}");
    }
    for bad in [
        "", "unknown.", "a", "a.", ".b", "a.b.c", "A.b", "a.b_", "a._b", "a.b__c", "a-b.c", "a.b ",
        "а.b",
    ] {
        assert!(ClassId::new(bad).is_none(), "shape {}", bad.len());
    }
    let long = format!("a.{}", "b".repeat(MAX_CLASS_ID_BYTES - 2));
    assert!(ClassId::new(&long).is_some());
    let too_long = format!("a.{}", "b".repeat(MAX_CLASS_ID_BYTES - 1));
    assert!(ClassId::new(&too_long).is_none());
}

#[test]
fn class_id_parts() {
    assert_eq!(id("account.otp").family(), "account");
    assert_eq!(ClassId::unknown().family(), "unknown");
    assert!(ClassId::unknown().is_unknown());
    assert!(!id("account.otp").is_unknown());
    assert_eq!(id("account.otp").to_string(), "account.otp");
}

#[test]
fn class_id_serde_is_a_checked_string() {
    let json = serde_json::to_string(&id("delivery.shipment")).expect("serialize");
    assert_eq!(json, "\"delivery.shipment\"");
    let back: ClassId = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, id("delivery.shipment"));
    assert!(serde_json::from_str::<ClassId>("\"Not An Id\"").is_err());
}

#[test]
fn topics_and_kinds_keep_their_names_and_bits() {
    let bits: Vec<(u32, &str)> = Topic::ALL.iter().map(|t| (t.bit(), t.name())).collect();
    assert_eq!(
        bits,
        [
            (0, "purchases"),
            (1, "travel"),
            (2, "finance"),
            (3, "health"),
            (4, "social"),
            (5, "jobs"),
            (6, "events"),
            (7, "government")
        ]
    );
    for t in Topic::ALL {
        assert_eq!(Topic::from_name(t.name()), Some(*t));
        assert_eq!(Topic::from_bit(t.bit()), Some(*t));
        assert_eq!(
            serde_json::to_string(t).expect("serialize"),
            format!("\"{}\"", t.name())
        );
    }
    for k in KindHint::ALL {
        assert_eq!(KindHint::from_name(k.name()), Some(*k));
        assert_eq!(
            serde_json::to_string(k).expect("serialize"),
            format!("\"{}\"", k.name())
        );
    }
    assert_eq!(Topic::from_bit(8), None);
}

proptest! {
    #[test]
    fn class_id_new_never_panics(s in ".*") {
        let _ = ClassId::new(&s);
    }

    #[test]
    fn class_id_accepts_the_grammar(s in "[a-z]{1,10}(_[a-z]{1,10}){0,2}\\.[a-z]{1,10}(_[a-z]{1,10}){0,2}") {
        prop_assert_eq!(ClassId::new(&s).is_some(), s.len() <= MAX_CLASS_ID_BYTES);
    }

    #[test]
    fn class_id_round_trips(s in "[a-z_.]{0,60}") {
        if let Some(id) = ClassId::new(&s) {
            prop_assert_eq!(id.as_str(), s.as_str());
            prop_assert!(id.family().len() <= s.len());
        }
    }

    #[test]
    fn parse_never_panics(s in ".{0,400}") {
        let _ = Taxonomy::parse(&s);
    }

    #[test]
    fn parse_is_deterministic(cut in 0usize..4096) {
        let end = EMBEDDED.len().min(cut);
        let end = (0..=end).rev().find(|&i| EMBEDDED.is_char_boundary(i)).unwrap_or(0);
        let a = Taxonomy::parse(&EMBEDDED[..end]);
        let b = Taxonomy::parse(&EMBEDDED[..end]);
        prop_assert_eq!(a, b);
    }
}
