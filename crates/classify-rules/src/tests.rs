use bento_classify::{ClassVote, Classifier, MAX_VOTES, verify_votes};
use bento_extract::testing::{aligned, message};
use bento_extract::{
    AmountRole, BookingScheme, CodePurpose, Confidence, Destination, Entity, EntityValue,
    LinkAction, Location, Prepared, Provenance,
};
use bento_input::{
    BlockRole, HeaderSignal, Link, MachineCode, MachineField, MessageInput, ReservationKind,
    StructuredHint, StructuredItem, TextBlock,
};
use bento_lexicon::{Concept, Lexicon};

use super::*;
use crate::data::Rules;

fn lexicon() -> &'static Lexicon {
    Lexicon::embedded().unwrap()
}

fn rules() -> RulesClassifier {
    RulesClassifier::embedded().unwrap()
}

fn run(input: &MessageInput, entities: &[Entity]) -> Vec<ClassVote> {
    rules().classify(&Prepared::new(input, lexicon()), entities)
}

fn fired(input: &MessageInput, entities: &[Entity]) -> Vec<Fired> {
    rules().explain(&Prepared::new(input, lexicon()), entities)
}

fn vote<'v>(votes: &'v [ClassVote], rule: &str) -> Option<&'v ClassVote> {
    votes
        .iter()
        .find(|v| v.reasons.first().is_some_and(|r| r == rule))
}

fn score(votes: &[ClassVote], rule: &str) -> Option<u16> {
    vote(votes, rule).map(|v| v.score)
}

fn block(text: &str) -> TextBlock {
    TextBlock {
        text: text.into(),
        ..TextBlock::default()
    }
}

fn entity(value: EntityValue, confidence: Confidence, location: Location) -> Entity {
    Entity {
        value,
        confidence,
        score: 800,
        grade: None,
        provenance: Provenance::Text,
        location,
        evidence: Vec::new(),
        extractor: "test".into(),
    }
}

fn code(confidence: Confidence, purpose: CodePurpose, block: u32) -> Entity {
    entity(
        EntityValue::OneTimeCode {
            code: "482913".into(),
            purpose,
            origin: None,
            expires_in_secs: None,
        },
        confidence,
        Location::Block {
            block,
            start: 0,
            end: 6,
        },
    )
}

fn link_entity(action: LinkAction, link: u32) -> Entity {
    entity(
        EntityValue::Link {
            action,
            link,
            destination: Destination::default(),
        },
        Confidence::Likely,
        Location::Link { link },
    )
}

fn with_link(mut input: MessageInput, link: Link) -> MessageInput {
    input.links.push(link);
    input
}

fn plain_link() -> Link {
    Link {
        href: Some("https://example.com/a".into()),
        host: Some("example.com".into()),
        text: "Open".into(),
        block: Some(0),
        ..Link::default()
    }
}

const BASE: &str = r#"
format = "bento-class-rules/2"
lead_chars = 1024
forward_cap = 500
automated_senders = ["noreply"]

[zones]
subject = 1000
heading = 900
lead = 800
body = 550
footer = 400

[[set]]
name = "bulk"
all = [{ header = "unsubscribe" }]

[[rule]]
name = "shipped_text"
class = "delivery.shipment"
source = "content"
score = 750
concepts = ["shipped"]
"#;

fn parse(text: &str) -> Result<Rules, ClassifyError> {
    Rules::parse(text, Taxonomy::embedded().unwrap())
}

fn refused(text: &str) -> &'static str {
    match parse(text) {
        Err(ClassifyError::Data(rule)) => rule,
        Err(other) => panic!("unexpected error kind {other:?}"),
        Ok(_) => panic!("accepted"),
    }
}

fn with_rule(rule: &str) -> String {
    format!("{BASE}\n[[rule]]\n{rule}\n")
}

#[test]
fn embedded_rules_load_and_name_their_rules() {
    let c = rules();
    assert_eq!(c.id(), ID);
    let names: Vec<&str> = c.rule_names().collect();
    assert!(names.len() > 50);
    assert!(names.iter().all(|n| bento_classify::is_reason(n)));
    assert!(!names.contains(&FORWARDED));
}

#[test]
fn version_names_algorithm_rules_lexicon_and_taxonomy() {
    let v = rules().version();
    let parts: Vec<&str> = v.split('+').collect();
    assert_eq!(parts.len(), 4);
    assert_eq!(parts.first().copied(), Some("4"));
    assert_eq!(parts.get(1).map(|p| p.len()), Some(12));
    assert_eq!(parts.get(2).copied(), Some(lexicon().version()));
    assert_eq!(
        parts.get(3).copied(),
        Some(Taxonomy::embedded().unwrap().fingerprint())
    );
    let other = RulesClassifier::with_rules(BASE, lexicon()).unwrap();
    assert_ne!(other.version(), v);
}

#[test]
fn base_file_parses() {
    let r = parse(BASE).unwrap();
    assert_eq!(r.rules.len(), 1);
    assert_eq!(r.hash.len(), 12);
}

#[test]
fn unknown_class_is_refused() {
    let text = BASE.replace("delivery.shipment", "delivery.teleport");
    assert_eq!(refused(&text), "unknown_class");
    assert_eq!(
        refused(&BASE.replace("\"delivery.shipment\"", "\"unknown\"")),
        "unknown_class"
    );
    assert_eq!(
        refused(&BASE.replace("\"delivery.shipment\"", "\"Delivery\"")),
        "unknown_class"
    );
}

#[test]
fn unknown_concept_is_refused() {
    assert_eq!(
        refused(&BASE.replace("[\"shipped\"]", "[\"boarding\"]")),
        "unknown_concept"
    );
    let rule = with_rule(
        r#"name = "x"
class = "travel.flight"
source = "content"
score = 100
all = [{ concept = "reset_keyword" }]"#,
    );
    assert_eq!(refused(&rule), "unknown_concept");
}

#[test]
fn marker_concepts_are_refused() {
    for name in ["forward_marker", "subject_prefix"] {
        assert_eq!(
            refused(&BASE.replace("[\"shipped\"]", &format!("[\"{name}\"]"))),
            "marker_concept",
            "{name} in concepts"
        );
        let rule = with_rule(&format!(
            r#"name = "x"
class = "travel.flight"
source = "content"
score = 100
all = [{{ concept = "{name}" }}]"#
        ));
        assert_eq!(refused(&rule), "marker_concept", "{name} in a condition");
        let none = with_rule(&format!(
            r#"name = "x"
class = "travel.flight"
source = "content"
score = 100
concepts = ["flight"]
none = [{{ concept = "{name}" }}]"#
        ));
        assert_eq!(refused(&none), "marker_concept", "{name} in none");
        let set = BASE.replace(
            "[[rule]]",
            &format!("[[set]]\nname = \"m\"\nany = [{{ concept = \"{name}\" }}]\n\n[[rule]]"),
        );
        assert_eq!(refused(&set), "marker_concept", "{name} in a set");
    }
}

#[test]
fn scores_above_1000_or_zero_are_refused() {
    assert_eq!(
        refused(&BASE.replace("score = 750", "score = 1001")),
        "score"
    );
    assert_eq!(refused(&BASE.replace("score = 750", "score = 0")), "score");
    assert_eq!(
        refused(&BASE.replace("score = 750", "score = 70000")),
        "syntax"
    );
    assert!(parse(&BASE.replace("score = 750", "score = 1000")).is_ok());
}

#[test]
fn unknown_fields_and_bad_syntax_are_refused() {
    assert_eq!(refused(&format!("{BASE}\nextra = 1\n")), "syntax");
    assert_eq!(
        refused(&BASE.replace(
            "concepts = [\"shipped\"]",
            "concepts = [\"shipped\"]\nregex = \"a.*\""
        )),
        "syntax"
    );
    assert_eq!(refused("not toml at all ["), "syntax");
    assert_eq!(
        refused(&BASE.replace("bento-class-rules/2", "bento-class-rules/1")),
        "format"
    );
    let text = " ".repeat(MAX_TEXT_BYTES + 1);
    assert_eq!(refused(&text), "too_long");
}

#[test]
fn sources_are_closed() {
    for bad in ["domain", "model", "headerz"] {
        assert_eq!(
            refused(&BASE.replace("source = \"content\"", &format!("source = \"{bad}\""))),
            "source"
        );
    }
    assert_eq!(
        refused(&BASE.replace("source = \"content\"", "source = \"structured\"")),
        "structured_source"
    );
    assert_eq!(
        refused(&BASE.replace("source = \"content\"", "source = \"headers\"")),
        "headers_source"
    );
}

#[test]
fn footer_zone_is_marketing_only() {
    let text = BASE.replace(
        "concepts = [\"shipped\"]",
        "concepts = [\"shipped\"]\nzones = [\"footer\"]",
    );
    assert_eq!(refused(&text), "footer_zone");
    let cond = with_rule(
        r#"name = "x"
class = "travel.flight"
source = "content"
score = 100
all = [{ concept = "flight", in = ["footer"] }]"#,
    );
    assert_eq!(refused(&cond), "footer_zone");
    let ok = with_rule(
        r#"name = "x"
class = "marketing.promotion"
source = "content"
score = 100
concepts = ["sale"]
zones = ["footer"]
none = [{ concept = "flight", in = ["footer"] }]"#,
    );
    assert!(parse(&ok).is_ok());
    let set = BASE.replace(
        "all = [{ header = \"unsubscribe\" }]",
        "all = [{ concept = \"sale\", in = [\"footer\"] }]",
    );
    assert_eq!(refused(&set), "footer_zone");
}

#[test]
fn conditions_take_exactly_one_kind() {
    for (cond, rule) in [
        (r#"{ header = "esp", fact = "prose" }"#, "condition"),
        (r#"{ }"#, "condition"),
        (r#"{ header = "esp", in = ["subject"] }"#, "condition"),
        (r#"{ header = "esp", min = "likely" }"#, "condition"),
        (r#"{ header = "nope" }"#, "header"),
        (r#"{ fact = "nope" }"#, "fact"),
        (r#"{ set = "later" }"#, "set"),
        (r#"{ group = "nouns" }"#, "group"),
        (r#"{ structured = "reservation:spaceship" }"#, "structured"),
        (r#"{ structured = "action" }"#, "structured"),
        (r#"{ entity = "phone_number" }"#, "entity"),
        (
            r#"{ entity = "tracking", purpose = "transaction" }"#,
            "entity",
        ),
        (
            r#"{ entity = "one_time_code", action = "track" }"#,
            "entity",
        ),
        (r#"{ entity = "link", action = "teleport" }"#, "entity"),
        (r#"{ entity = "amount", scheme = "pnr" }"#, "entity"),
        (
            r#"{ entity = "one_time_code", min = "certain", max = "possible" }"#,
            "entity",
        ),
        (r#"{ entity = "one_time_code", min = "sure" }"#, "entity"),
        (r#"{ concept = "flight", in = ["header"] }"#, "zone"),
        (r#"{ concept = "flight", in = [] }"#, "zone"),
    ] {
        let text = with_rule(&format!(
            "name = \"x\"\nclass = \"travel.flight\"\nsource = \"content\"\nscore = 100\nall = [{cond}]"
        ));
        assert_eq!(refused(&text), rule, "condition {cond}");
    }
}

#[test]
fn sets_may_only_name_earlier_sets() {
    let text = BASE.replace(
        "[[set]]\nname = \"bulk\"\nall = [{ header = \"unsubscribe\" }]",
        "[[set]]\nname = \"a\"\nall = [{ set = \"b\" }]\n\n[[set]]\nname = \"b\"\nall = [{ header = \"esp\" }]",
    );
    assert_eq!(refused(&text), "set");
    let selfref = BASE.replace(
        "all = [{ header = \"unsubscribe\" }]",
        "all = [{ set = \"bulk\" }]",
    );
    assert_eq!(refused(&selfref), "set");
    let dup = format!("{BASE}\n[[set]]\nname = \"bulk\"\nall = [{{ header = \"esp\" }}]\n");
    assert_eq!(refused(&dup), "set_name");
    let empty = BASE.replace(
        "all = [{ header = \"unsubscribe\" }]",
        "none = [{ header = \"unsubscribe\" }]",
    );
    assert_eq!(refused(&empty), "set_empty");
}

#[test]
fn rule_names_are_reasons_unique_and_not_reserved() {
    for bad in ["Shipped", "forwarded", "unaligned_sensitive", "a b", ""] {
        assert_eq!(
            refused(&BASE.replace("\"shipped_text\"", &format!("\"{bad}\""))),
            "rule_name"
        );
    }
    let dup = with_rule(
        r#"name = "shipped_text"
class = "travel.flight"
source = "content"
score = 100
concepts = ["flight"]"#,
    );
    assert_eq!(refused(&dup), "rule_name");
}

#[test]
fn rules_need_evidence_and_zones_need_concepts() {
    let none_only = with_rule(
        r#"name = "x"
class = "travel.flight"
source = "content"
score = 100
none = [{ header = "esp" }]"#,
    );
    assert_eq!(refused(&none_only), "no_evidence");
    let zones = with_rule(
        r#"name = "x"
class = "travel.flight"
source = "content"
score = 100
zones = ["subject"]
all = [{ header = "esp" }]"#,
    );
    assert_eq!(refused(&zones), "zone");
}

#[test]
fn file_level_values_are_checked() {
    assert_eq!(
        refused(&BASE.replace("forward_cap = 500", "forward_cap = 600")),
        "forward_cap"
    );
    assert_eq!(
        refused(&BASE.replace("lead_chars = 1024", "lead_chars = 0")),
        "lead_chars"
    );
    assert_eq!(
        refused(&BASE.replace("heading = 900", "heading = 1000")),
        "zones"
    );
    assert_eq!(
        refused(&BASE.replace("footer = 400", "footer = 600")),
        "zones"
    );
    assert_eq!(
        refused(&BASE.replace("[\"noreply\"]", "[\"NoReply\"]")),
        "automated_senders"
    );
    assert_eq!(
        refused(&BASE.replace("[\"noreply\"]", "[\"noreply\", \"noreply\"]")),
        "automated_senders"
    );
    let markers = BASE.replace(
        "automated_senders = [\"noreply\"]",
        "automated_senders = [\"noreply\"]\nforward_markers = [\"original message\"]",
    );
    assert_eq!(refused(&markers), "syntax");
    let no_rules = BASE
        .split("[[rule]]")
        .next()
        .unwrap_or_default()
        .to_string();
    assert_eq!(refused(&no_rules), "rules");
}

#[test]
fn errors_carry_no_file_text() {
    let canary = "CANARY7Q3Z";
    for text in [
        BASE.replace(
            "delivery.shipment",
            &format!("delivery.{}", canary.to_lowercase()),
        ),
        BASE.replace("[\"shipped\"]", &format!("[\"{canary}\"]")),
        format!("{BASE}\n{canary} = 1\n"),
    ] {
        let err = parse(&text).unwrap_err();
        assert!(!format!("{err} {err:?}").contains(canary));
        assert!(
            !format!("{err}")
                .to_lowercase()
                .contains(&canary.to_lowercase())
        );
    }
}

#[test]
fn concept_scores_follow_the_zone() {
    let subject = aligned("example.com", "Your order has shipped", "Hello");
    assert_eq!(score(&run(&subject, &[]), "shipped_text"), Some(750));

    let mut heading = aligned("example.com", "Update", "");
    heading.blocks = vec![TextBlock {
        text: "Your order has shipped".into(),
        role: BlockRole::Heading,
        ..TextBlock::default()
    }];
    assert_eq!(score(&run(&heading, &[]), "shipped_text"), Some(675));

    let mut emphasized = aligned("example.com", "Update", "");
    emphasized.blocks = vec![TextBlock {
        text: "Your order has shipped".into(),
        emphasis: true,
        ..TextBlock::default()
    }];
    assert_eq!(score(&run(&emphasized, &[]), "shipped_text"), Some(675));

    let lead = aligned("example.com", "Update", "Your order has shipped.");
    assert_eq!(score(&run(&lead, &[]), "shipped_text"), Some(600));

    let mut body = aligned("example.com", "Update", "");
    body.blocks = vec![
        block(&"Some text. ".repeat(120)),
        block("Your order has shipped."),
    ];
    assert_eq!(score(&run(&body, &[]), "shipped_text"), Some(412));
}

#[test]
fn zones_restrict_where_a_rule_reads() {
    let mut deep = aligned("example.com", "Update", "");
    deep.blocks = vec![
        block(&"Some text. ".repeat(120)),
        block("Reset your password."),
    ];
    assert_eq!(score(&run(&deep, &[]), "reset_text"), None);
    let lead = aligned("example.com", "Update", "Reset your password.");
    assert_eq!(score(&run(&lead, &[]), "reset_text"), Some(640));
}

#[test]
fn quoted_blocks_give_nothing() {
    let mut input = aligned("example.com", "Re: hello", "");
    input.blocks = vec![TextBlock {
        text: "Your order has shipped. Reset your password.".into(),
        role: BlockRole::Quote,
        ..TextBlock::default()
    }];
    assert!(
        run(&input, &[])
            .iter()
            .all(|v| v.class.family() == "service")
    );
}

#[test]
fn footer_blocks_support_only_marketing() {
    let input = aligned(
        "example.com",
        "Hello",
        "Thanks for reading.\nYour order has shipped. Flash sale today. Unsubscribe",
    );
    let mut input = input;
    if let Some(b) = input.blocks.get_mut(1) {
        b.in_footer = true;
    }
    let votes = run(&input, &[]);
    assert_eq!(score(&votes, "shipped_text"), None);
    assert_eq!(score(&votes, "promo_footer"), Some(320));
    assert_eq!(score(&votes, "newsletter_footer"), Some(320));
    for v in &votes {
        assert!(
            matches!(v.class.family(), "marketing" | "service"),
            "{}",
            v.class
        );
    }
}

#[test]
fn forwarded_content_is_capped_and_marked() {
    let mut input = message("Fwd: Your verification code", "Have a look at this");
    input.blocks.push(TextBlock {
        text: "Reset your password. Your verification code is 482913.".into(),
        below_forward: true,
        ..TextBlock::default()
    });
    input.blocks.push(TextBlock {
        text: "Your order has shipped.".into(),
        below_forward: true,
        ..TextBlock::default()
    });
    let votes = run(&input, &[]);
    assert_eq!(score(&votes, "person_forwarded"), Some(700));
    let forwarded: Vec<&ClassVote> = votes
        .iter()
        .filter(|v| v.reasons.iter().any(|r| r == FORWARDED))
        .collect();
    assert!(!forwarded.is_empty());
    for v in &forwarded {
        assert!(v.score <= 500);
        assert_eq!(v.source, VoteSource::Content);
        assert_eq!(v.reasons.len(), 2);
    }
    let mut classes: Vec<&str> = forwarded.iter().map(|v| v.class.as_str()).collect();
    let n = classes.len();
    classes.sort_unstable();
    classes.dedup();
    assert_eq!(classes.len(), n, "one forwarded vote per class");
    assert!(classes.contains(&"account.password_reset"));
    assert!(classes.contains(&"delivery.shipment"));
    for v in votes
        .iter()
        .filter(|v| !v.reasons.iter().any(|r| r == FORWARDED))
    {
        assert_eq!(v.class.as_str(), "person.direct");
    }
}

#[test]
fn forwarded_needs_own_text_or_the_marker() {
    let mut bare = message("Fwd: hello", "");
    bare.blocks = vec![TextBlock {
        text: "Hello there".into(),
        below_forward: true,
        ..TextBlock::default()
    }];
    assert_eq!(score(&run(&bare, &[]), "person_forwarded"), None);
    bare.header.insert(HeaderSignal::ForwardMarker);
    assert_eq!(score(&run(&bare, &[]), "person_forwarded"), Some(700));

    let mut above = message("Fwd: hello", "See below");
    above.blocks.push(TextBlock {
        text: "Hello there".into(),
        below_forward: true,
        ..TextBlock::default()
    });
    assert_eq!(score(&run(&above, &[]), "person_forwarded"), Some(700));
}

#[test]
fn forwarded_person_vote_needs_no_machine_headers() {
    let mut input = aligned("example.com", "Fwd: hello", "See below");
    input.blocks.push(TextBlock {
        text: "Hello there".into(),
        below_forward: true,
        ..TextBlock::default()
    });
    assert_eq!(score(&run(&input, &[]), "person_forwarded"), None);
}

fn text_marked(marker: &str) -> MessageInput {
    let mut input = message(
        "Fwd: your code",
        &format!(
            "Can you read me this code? I'm locked out.\n{marker}\nReset your password. Your verification code is 482913.\nYour order has shipped.\nReset password"
        ),
    );
    input.links.push(Link {
        href: Some("https://accounts.example.com/reset".into()),
        host: Some("accounts.example.com".into()),
        text: "Reset password".into(),
        block: Some(4),
        button_like: true,
        ..Link::default()
    });
    input
}

#[test]
fn text_forward_marker_starts_forwarded_content_when_nothing_is_marked() {
    for marker in [
        "---------- Forwarded message ---------",
        "-----Original Message-----",
        "Begin forwarded message:",
        "-------- Пересланное сообщение --------",
        "*** FORWARDED MESSAGE ***",
        "> -----Original Message-----",
        "-------- Message d’origine --------",
        "-------- Message dʼorigine --------",
    ] {
        let input = text_marked(marker);
        let entities = [
            code(Confidence::Likely, CodePurpose::SignIn, 2),
            link_entity(LinkAction::PasswordReset, 0),
        ];
        let votes = run(&input, &entities);
        assert_eq!(score(&votes, "person_forwarded"), Some(700), "{marker}");
        let mut forwarded = 0;
        for v in votes.iter().filter(|v| v.class.family() != "person") {
            assert!(v.reasons.iter().any(|r| r == FORWARDED), "{marker}");
            assert!(v.score <= 500);
            forwarded += 1;
        }
        assert!(forwarded > 0);
        assert!(
            fired(&input, &entities)
                .iter()
                .any(|f| f.rule == "reset_link" && f.forwarded)
        );
    }
}

#[test]
fn text_forward_marker_must_be_a_whole_line() {
    for text in [
        "See the original message below",
        "Forwarded message from Alex",
        "original message 2",
    ] {
        let input = text_marked(text);
        let votes = run(&input, &[link_entity(LinkAction::PasswordReset, 0)]);
        assert_eq!(score(&votes, "person_forwarded"), None, "{text}");
        assert!(
            votes
                .iter()
                .all(|v| !v.reasons.iter().any(|r| r == FORWARDED))
        );
    }
}

#[test]
fn text_forward_marker_without_own_text_above_is_no_persons_forward() {
    let mut input = text_marked("-----Original Message-----");
    input.blocks.remove(0);
    input.links.clear();
    let votes = run(&input, &[]);
    assert_eq!(score(&votes, "person_forwarded"), None);
    assert!(
        votes
            .iter()
            .all(|v| v.reasons.iter().any(|r| r == FORWARDED))
    );
}

#[test]
fn a_pipeline_forward_flag_wins_over_a_text_marker() {
    let mut input = text_marked("-----Original Message-----");
    input.links.clear();
    if let Some(b) = input.blocks.get_mut(4) {
        b.below_forward = true;
    }
    let lexicon = lexicon();
    let prepared = Prepared::new(&input, lexicon);
    let parsed = Rules::parse(data::SOURCE, Taxonomy::embedded().unwrap()).unwrap();
    let views = view::build(&parsed, &prepared, &[]);
    assert_ne!(views.own.zones_of(&[Concept::Shipped]), 0);
    if let Some(b) = input.blocks.get_mut(4) {
        b.below_forward = false;
    }
    let prepared = Prepared::new(&input, lexicon);
    let views = view::build(&parsed, &prepared, &[]);
    assert_eq!(views.own.zones_of(&[Concept::Shipped]), 0);
    assert!(
        views
            .forward
            .as_ref()
            .is_some_and(|f| f.zones_of(&[Concept::Shipped]) != 0)
    );
}

#[test]
fn header_rules_and_person_rules_never_run_on_forwarded_content() {
    let mut input = message("Fwd: Out of office", "See below");
    input.header.insert(HeaderSignal::AutoReplied);
    input.blocks.push(TextBlock {
        text: "I am currently out of the office.".into(),
        below_forward: true,
        ..TextBlock::default()
    });
    for f in fired(&input, &[]).iter().filter(|f| f.forwarded) {
        assert_ne!(f.source, VoteSource::Headers);
        assert_ne!(f.class.family(), "person");
    }
}

#[test]
fn code_entities_vote_by_confidence_and_purpose() {
    let input = aligned("example.com", "Hello", "482913");
    let likely = run(&input, &[code(Confidence::Likely, CodePurpose::SignIn, 0)]);
    assert_eq!(score(&likely, "otp_code"), Some(850));
    assert_eq!(score(&likely, "otp_code_possible"), None);
    assert_eq!(score(&likely, "transaction_code"), None);

    let possible = run(
        &input,
        &[code(Confidence::Possible, CodePurpose::SignIn, 0)],
    );
    assert_eq!(score(&possible, "otp_code"), None);
    assert_eq!(score(&possible, "otp_code_possible"), Some(450));

    let transaction = run(
        &input,
        &[code(Confidence::Likely, CodePurpose::Transaction, 0)],
    );
    assert_eq!(score(&transaction, "otp_code"), Some(850));
    let t = vote(&transaction, "transaction_code").unwrap();
    assert_eq!(t.class.as_str(), "finance.transaction");
    assert_eq!(t.score, 700);
}

#[test]
fn entities_outside_own_content_are_ignored() {
    let mut input = aligned("example.com", "Hello", "482913\nfooter 482913");
    if let Some(b) = input.blocks.get_mut(1) {
        b.in_footer = true;
    }
    let footer = run(&input, &[code(Confidence::Likely, CodePurpose::SignIn, 1)]);
    assert_eq!(score(&footer, "otp_code"), None);
    let missing = run(&input, &[code(Confidence::Likely, CodePurpose::SignIn, 9)]);
    assert_eq!(score(&missing, "otp_code"), None);

    let mut quoted = aligned("example.com", "Hello", "482913");
    if let Some(b) = quoted.blocks.get_mut(0) {
        b.role = BlockRole::Quote;
    }
    assert_eq!(
        score(
            &run(&quoted, &[code(Confidence::Likely, CodePurpose::SignIn, 0)]),
            "otp_code"
        ),
        None
    );
}

#[test]
fn entities_below_a_forward_marker_vote_only_capped() {
    let mut input = message("Fwd: hello", "See below");
    input.blocks.push(TextBlock {
        text: "482913".into(),
        below_forward: true,
        ..TextBlock::default()
    });
    let votes = run(&input, &[code(Confidence::Likely, CodePurpose::SignIn, 1)]);
    let otp = vote(&votes, "otp_code").unwrap();
    assert_eq!(otp.score, 500);
    assert_eq!(otp.reasons.last().map(String::as_str), Some(FORWARDED));
}

#[test]
fn link_entities_vote_by_action() {
    let input = with_link(aligned("example.com", "Hello", "Open"), plain_link());
    for (action, rule, class) in [
        (
            LinkAction::PasswordReset,
            "reset_link",
            "account.password_reset",
        ),
        (
            LinkAction::VerifyEmail,
            "verify_link",
            "account.verify_email",
        ),
        (LinkAction::MagicSignIn, "magic_link", "account.magic_link"),
        (
            LinkAction::ApproveSignIn,
            "signin_link",
            "account.signin_alert",
        ),
        (LinkAction::DenySignIn, "deny_link", "account.signin_alert"),
        (LinkAction::Track, "track_link", "delivery.shipment"),
        (LinkAction::ViewOrder, "view_order_link", "commerce.order"),
        (LinkAction::Pay, "pay_link", "finance.bill"),
    ] {
        let votes = run(&input, &[link_entity(action, 0)]);
        let v = vote(&votes, rule).unwrap_or_else(|| panic!("{rule} did not fire"));
        assert_eq!(v.class.as_str(), class);
    }
    let mut footer = plain_link();
    footer.in_footer = true;
    let input = with_link(aligned("example.com", "Hello", "Open"), footer);
    assert!(
        vote(
            &run(&input, &[link_entity(LinkAction::PasswordReset, 0)]),
            "reset_link"
        )
        .is_none()
    );
}

#[test]
fn reference_and_amount_entities_vote() {
    let input = aligned("example.com", "Hello", "Order 12345 total 10.00 EUR");
    let order = entity(
        EntityValue::OrderRef {
            number: "12345".into(),
        },
        Confidence::Likely,
        Location::Block {
            block: 0,
            start: 6,
            end: 11,
        },
    );
    let total = entity(
        EntityValue::Amount {
            minor: 1000,
            currency: "EUR".into(),
            role: AmountRole::Total,
        },
        Confidence::Likely,
        Location::Block {
            block: 0,
            start: 18,
            end: 27,
        },
    );
    let votes = run(&input, &[order.clone(), total]);
    assert_eq!(score(&votes, "order_ref_total"), Some(600));
    assert_eq!(score(&votes, "order_ref"), Some(450));
    let alone = run(&input, &[order]);
    assert_eq!(score(&alone, "order_ref_total"), None);

    let pnr = entity(
        EntityValue::BookingRef {
            reference: "K7Q2ZP".into(),
            scheme: BookingScheme::Pnr,
        },
        Confidence::Likely,
        Location::Block {
            block: 0,
            start: 0,
            end: 6,
        },
    );
    let votes = run(&aligned("example.com", "Hello", "K7Q2ZP"), &[pnr]);
    assert_eq!(
        vote(&votes, "pnr").map(|v| v.class.as_str()),
        Some("travel.flight")
    );
}

#[test]
fn structured_items_vote_structured() {
    let mut input = aligned("example.com", "Hello", "Hi");
    input.structured.push(StructuredHint {
        item: StructuredItem::Reservation {
            kind: ReservationKind::Flight,
            reference: None,
            provider: None,
            start: None,
        },
        below_forward: false,
    });
    let votes = run(&input, &[]);
    let v = vote(&votes, "flight_structured").unwrap();
    assert_eq!(v.source, VoteSource::Structured);
    assert_eq!(v.score, 950);

    if let Some(s) = input.structured.get_mut(0) {
        s.below_forward = true;
    }
    let votes = run(&input, &[]);
    let v = vote(&votes, "flight_structured").unwrap();
    assert_eq!(v.source, VoteSource::Content);
    assert_eq!(v.score, 500);
    assert_eq!(v.reasons.last().map(String::as_str), Some(FORWARDED));
}

#[test]
fn machine_codes_vote_by_coverage() {
    let mut input = aligned("example.com", "Hello", "Hi");
    input.machine_codes.push(MachineCode {
        field: MachineField::OneTimeCode,
        code: "482913".into(),
        origin: None,
        covered: true,
    });
    let covered = run(&input, &[]);
    assert_eq!(
        vote(&covered, "otp_machine_covered").map(|v| v.source),
        Some(VoteSource::Structured)
    );
    assert_eq!(score(&covered, "otp_machine"), None);
    if let Some(m) = input.machine_codes.get_mut(0) {
        m.covered = false;
    }
    let uncovered = run(&input, &[]);
    assert_eq!(score(&uncovered, "otp_machine_covered"), None);
    assert_eq!(score(&uncovered, "otp_machine"), Some(700));
}

#[test]
fn header_rules_vote_headers() {
    let mut auto = message("Re: hello", "I am away");
    auto.header.insert(HeaderSignal::AutoReplied);
    assert_eq!(
        vote(&run(&auto, &[]), "auto_replied").map(|v| v.source),
        Some(VoteSource::Headers)
    );

    let mut bulk = aligned("example.com", "Hello", "Hi");
    bulk.header.insert(HeaderSignal::Unsubscribe);
    bulk.header.insert(HeaderSignal::Esp);
    let votes = run(&bulk, &[]);
    assert_eq!(score(&votes, "newsletter_bulk"), Some(400));
    assert_eq!(score(&votes, "automated_notice"), None);

    let notice = aligned("example.com", "Hello", "Hi");
    assert_eq!(score(&run(&notice, &[]), "automated_notice"), Some(350));

    let mut list = message("Hello", "Hi");
    list.header.insert(HeaderSignal::ListId);
    list.header.insert(HeaderSignal::ListPost);
    assert_eq!(score(&run(&list, &[]), "list_discussion"), Some(600));
}

#[test]
fn person_rules_need_conversation_and_no_automation() {
    let prose = "Hi Sam,\nAre you free for lunch on Friday? The new place opened.\nBest, Alex";
    let plain = message("Lunch on Friday?", prose);
    assert_eq!(score(&run(&plain, &[]), "person_prose"), Some(650));

    let mut replied = message("Re: lunch", "Yes");
    replied.header.insert(HeaderSignal::Reply);
    assert_eq!(score(&run(&replied, &[]), "person_reply"), Some(750));

    let noreply = aligned("example.com", "Lunch on Friday?", prose);
    assert_eq!(score(&run(&noreply, &[]), "person_prose"), None);

    let mut bulk = message("Lunch on Friday?", prose);
    bulk.header.insert(HeaderSignal::PrecedenceBulk);
    assert_eq!(score(&run(&bulk, &[]), "person_prose"), None);

    let class_word = message("Your order has shipped", prose);
    assert_eq!(score(&run(&class_word, &[]), "person_prose"), None);

    let buttons = with_link(
        message("Lunch on Friday?", prose),
        Link {
            button_like: true,
            ..plain_link()
        },
    );
    assert_eq!(score(&run(&buttons, &[]), "person_prose"), None);
}

#[test]
fn prose_needs_several_blocks_of_sentences() {
    let one_block = message(
        "Lunch",
        "Are you free for lunch on Friday? The new place opened.",
    );
    assert_eq!(score(&run(&one_block, &[]), "person_prose"), None);
    let no_sentence = message("Lunch", "Hi\nok\nsure\nyes\nfine\nnice\ngood\ngreat");
    assert_eq!(score(&run(&no_sentence, &[]), "person_prose"), None);
    let mut heading = message(
        "Lunch",
        "Hi Sam,\nAre you free for lunch on Friday? The new place opened.",
    );
    if let Some(b) = heading.blocks.get_mut(0) {
        b.role = BlockRole::Heading;
    }
    assert_eq!(score(&run(&heading, &[]), "person_prose"), None);
}

#[test]
fn display_name_is_never_read() {
    let mut a = message("Hello", "Hi");
    let mut b = a.clone();
    a.sender.display_name = Some("Northwind Bank Security: password reset, your statement".into());
    b.sender.display_name = None;
    assert_eq!(run(&a, &[]), run(&b, &[]));
}

#[test]
fn votes_are_bounded_and_verified() {
    let mut input = aligned(
        "example.com",
        "Your verification code: order confirmation, flight, sale",
        "",
    );
    input.blocks = bento_lexicon::Concept::ALL
        .iter()
        .flat_map(|c| lexicon().phrases(*c, bento_lexicon::Lang::En).take(1))
        .map(block)
        .collect();
    input.header.insert(HeaderSignal::Unsubscribe);
    input.header.insert(HeaderSignal::Esp);
    input.header.insert(HeaderSignal::AutoReplied);
    input.header.insert(HeaderSignal::ListId);
    input.header.insert(HeaderSignal::ListPost);
    let votes = run(&input, &[]);
    assert!(votes.len() <= MAX_VOTES);
    assert_eq!(verify_votes(&votes), Ok(()));
}

#[test]
fn explain_matches_votes_and_carries_no_content() {
    let input = aligned(
        "example.com",
        "CANARY7Q3Z Your order has shipped",
        "CANARY7Q3Z 482913",
    );
    let explained = fired(&input, &[code(Confidence::Likely, CodePurpose::SignIn, 0)]);
    let votes = run(&input, &[code(Confidence::Likely, CodePurpose::SignIn, 0)]);
    assert_eq!(explained.len(), votes.len());
    for (f, v) in explained.iter().zip(&votes) {
        assert_eq!(v.reasons.first(), Some(&f.rule));
        assert_eq!(f.score, v.score);
        assert_eq!(f.class, v.class);
    }
    let text = format!("{explained:?}");
    assert!(!text.contains("CANARY7Q3Z"));
    assert!(!text.to_lowercase().contains("canary7q3z"));
    assert!(!text.contains("482913"));
    let shipped = explained.iter().find(|f| f.rule == "shipped_text").unwrap();
    assert_eq!(shipped.zone, Some("subject"));
}

#[test]
fn with_rules_runs_a_custom_file() {
    let c = RulesClassifier::with_rules(BASE, lexicon()).unwrap();
    let input = aligned("example.com", "Your order has shipped", "Hi");
    let votes = c.classify(&Prepared::new(&input, lexicon()), &[]);
    assert_eq!(votes.len(), 1);
    assert_eq!(votes.first().map(|v| v.score), Some(750));
    assert!(matches!(
        RulesClassifier::with_rules("format = 1", lexicon()),
        Err(ClassifyError::Data(_))
    ));
}

#[test]
fn facts_and_any_structured_work_in_custom_rules() {
    let text = with_rule(
        r#"name = "aligned_any"
class = "service.notification"
source = "content"
score = 400
all = [{ fact = "sender_aligned" }, { structured = "any" }]"#,
    );
    let c = RulesClassifier::with_rules(&text, lexicon()).unwrap();
    let mut input = aligned("example.com", "Hello", "Hi");
    let classify = |input: &MessageInput| c.classify(&Prepared::new(input, lexicon()), &[]);
    assert!(score(&classify(&input), "aligned_any").is_none());
    input.structured.push(StructuredHint {
        item: StructuredItem::Pass {
            kind: bento_input::PassKind::Generic,
            organization: None,
        },
        below_forward: false,
    });
    assert_eq!(score(&classify(&input), "aligned_any"), Some(400));
    input.auth.trust = bento_input::Trust::Unverified;
    assert!(score(&classify(&input), "aligned_any").is_none());
}

#[test]
fn the_automated_fallback_yields_to_any_class_evidence() {
    let plain = aligned("example.com", "Hello", "Hi");
    assert_eq!(score(&run(&plain, &[]), "automated_notice"), Some(350));
    let named = aligned("example.com", "Your order has shipped", "Hi");
    assert_eq!(score(&run(&named, &[]), "automated_notice"), None);
    let with_code = run(
        &plain,
        &[code(Confidence::Possible, CodePurpose::Unknown, 0)],
    );
    assert_eq!(score(&with_code, "automated_notice"), None);
    let mut structured = plain.clone();
    structured.structured.push(StructuredHint {
        item: StructuredItem::Order {
            number: None,
            merchant: None,
            total: None,
        },
        below_forward: false,
    });
    assert_eq!(score(&run(&structured, &[]), "automated_notice"), None);
}

#[test]
fn every_class_with_evidence_has_a_rule() {
    let taxonomy = Taxonomy::embedded().unwrap();
    let c = rules();
    let uncovered: Vec<&str> = taxonomy
        .classes()
        .iter()
        .filter(|d| !d.id.is_unknown() && d.deprecated.is_none())
        .filter(|d| !c.rules.rules.iter().any(|r| r.class == d.id))
        .map(|d| d.id.as_str())
        .collect();
    assert_eq!(uncovered, ["travel.itinerary", "system.report"]);
}

#[test]
fn content_concept_rules_are_quiet_in_conversation() {
    let c = rules();
    let conversational = c
        .rules
        .set_names
        .iter()
        .position(|n| n == "conversational")
        .unwrap();
    for rule in &c.rules.rules {
        if rule.concepts.is_empty() || rule.person {
            continue;
        }
        assert!(
            rule.test
                .none
                .contains(&crate::data::Cond::Set(conversational)),
            "rule {} speaks in conversation",
            rule.name
        );
    }
}

#[test]
fn look_alike_digit_runs_are_found() {
    use crate::view::has_lookalike_digits;
    for text in [
        "Введите код ٧٣٨٢٣١, чтобы подтвердить почту.",
        "Your code is 48291З.",
        "Код: 4О2913",
        "Code 𝟒𝟖𝟐𝟗𝟏𝟑",
        "Code 48२913",
    ] {
        assert!(has_lookalike_digits(text), "{}", bento_text::skeleton(text));
    }
    for text in [
        "Your code is 482913.",
        "Order 2027 shipped",
        "Код подтверждения",
        "Room 101",
        "",
    ] {
        assert!(
            !has_lookalike_digits(text),
            "{}",
            bento_text::skeleton(text)
        );
    }
}

#[test]
fn the_legal_footer_and_lookalike_facts_reach_the_rules() {
    let mut notice = aligned(
        "bank.example",
        "Card payment of $56.90",
        "Your card was used at Example Shop.\nIf you don't recognise this payment, contact us.\n© 2027 Northwind Bank. All rights reserved.",
    );
    notice.sender.address = Some("alerts@bank.example".into());
    for block in notice.blocks.iter_mut().skip(2) {
        block.in_footer = true;
    }
    let names: Vec<String> = fired(&notice, &[]).into_iter().map(|f| f.rule).collect();
    assert!(names.iter().any(|n| n == "transaction_text"), "{names:?}");
    assert!(!names.iter().any(|n| n.starts_with("person_")), "{names:?}");

    let lookalike = aligned(
        "bank.example",
        "Подтвердите адрес электронной почты",
        "Уважаемый клиент!\nВведите код ٧٣٨٢٣١, чтобы подтвердить почту.",
    );
    let names: Vec<String> = fired(&lookalike, &[]).into_iter().map(|f| f.rule).collect();
    assert!(names.iter().any(|n| n == "otp_lookalike"), "{names:?}");
    assert!(!names.iter().any(|n| n == "verify_text"), "{names:?}");
}

#[test]
fn prose_counts_lines_inside_one_block() {
    let mut note = message("Photos from Saturday", "x");
    if let Some(block) = note.blocks.first_mut() {
        block.text = "Hi Casey,\n\nHere are the photos from Saturday. The one with the dog is my favourite.\n\nJordan".into();
    }
    note.sender.address = Some("jordan@example.org".into());
    let names: Vec<String> = fired(&note, &[]).into_iter().map(|f| f.rule).collect();
    assert!(names.iter().any(|n| n == "person_prose"), "{names:?}");
}
