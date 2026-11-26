//! Regressions of the second adversarial review (2026-11-25): claims hidden by characters a reader
//! does not see or by capitals that look like another Latin letter than their lowercase form,
//! and claim channels a cap left unread.

use bento_brands::{Brands, MAX_CLAIM_CHARS, MAX_CLAIM_HEADINGS, MAX_CLAIM_LINKS};
use bento_input::{
    BlockRole, Link, MessageInput, Sender, SenderAuth, SpamBucket, TextBlock, Trust, verify,
};

const TABLE: &str = r#"
format = "bento-brands/1"

[[brand]]
id = "northwind-bank"
names = ["Northwind Bank", "Нортвинд Банк"]
domains = ["northwind-bank.example"]
"#;

fn brands() -> Brands {
    Brands::parse(TABLE).expect("the test table parses")
}

fn message(display: &str, subject: &str) -> MessageInput {
    let input = MessageInput {
        subject: subject.to_string(),
        blocks: vec![TextBlock {
            text: "Use this code to sign in: 482913".to_string(),
            ..TextBlock::default()
        }],
        sender: Sender {
            address: Some("alerts@attacker.example".to_string()),
            display_name: Some(display.to_string()),
            domain: Some("attacker.example".to_string()),
            registrable_domain: Some("attacker.example".to_string()),
            ..Sender::default()
        },
        auth: SenderAuth {
            trust: Trust::Aligned {
                domain: "attacker.example".to_string(),
            },
            spam: SpamBucket::Clean,
            ..SenderAuth::default()
        },
        fresh: true,
        ..MessageInput::default()
    };
    assert_eq!(verify(&input), Ok(()), "fixture verifies");
    input
}

#[test]
fn vuln_invisible_character_inside_a_brand_name() {
    let b = brands();
    for (case, mark) in [
        '\u{200D}',
        '\u{200C}',
        '\u{034F}',
        '\u{206A}',
        '\u{115F}',
        '\u{3164}',
        '\u{FFA0}',
        '\u{FE0F}',
        '\u{180B}',
        '\u{E0100}',
        '\u{0332}',
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("North{mark}wind Bank");
        let check = b.check(&message(&name, "Hello"));
        assert!(check.impersonation, "case {case}: display name");
        assert_eq!(check.rules, vec!["claim_display_name"], "case {case}");
        let check = b.check(&message("Team", &format!("Your {name} code")));
        assert_eq!(check.rules, vec!["claim_subject"], "case {case}: subject");
    }
}

#[test]
fn vuln_confusable_capitals_and_letters_in_a_brand_name() {
    let b = brands();
    for (case, name) in [
        "NORT\u{0397}WIND BANK",
        "\u{039D}ORTHWIND BANK",
        "NORTHWI\u{039D}D BANK",
        "Nort\u{04BB}wind Bank",
        "\u{0274}\u{1D0F}\u{0280}\u{1D1B}\u{029C}\u{1D21}\u{026A}\u{0274}\u{1D05} \u{0299}\u{1D00}\u{0274}\u{1D0B}",
    ]
    .into_iter()
    .enumerate()
    {
        let check = b.check(&message(name, "Hello"));
        assert_eq!(check.rules, vec!["claim_display_name"], "case {case}");
    }
}

#[test]
fn honest_text_is_still_not_a_claim() {
    let b = brands();
    for (case, name) in ["Northwind", "Bank of the Northwind", "N\u{0332}orthwind"]
        .into_iter()
        .enumerate()
    {
        let check = b.check(&message(name, "Hello"));
        assert!(!check.impersonation, "case {case}");
        assert!(!check.truncated, "case {case}");
    }
}

fn heading(text: &str) -> TextBlock {
    TextBlock {
        text: text.to_string(),
        role: BlockRole::Heading,
        ..TextBlock::default()
    }
}

#[test]
fn vuln_claims_past_the_caps_are_reported() {
    let b = brands();
    let input = message("Team", "Hello");
    assert!(
        !b.check(&input).truncated,
        "a short message is read in full"
    );

    let mut headings = input.clone();
    for i in 0..MAX_CLAIM_HEADINGS {
        headings.blocks.push(heading(&format!("Section {i}")));
    }
    assert!(
        !b.check(&headings).truncated,
        "exactly the cap is read in full"
    );
    headings.blocks.push(heading("Northwind Bank"));
    let check = b.check(&headings);
    assert!(!check.claimed, "headings past the cap are not read");
    assert!(check.truncated, "case headings");

    let mut links = input.clone();
    for i in 0..=MAX_CLAIM_LINKS {
        links.links.push(Link {
            href: Some(format!("https://attacker.example/help/{i}")),
            host: Some("attacker.example".to_string()),
            text: "Help".to_string(),
            block: Some(0),
            ..Link::default()
        });
    }
    assert_eq!(verify(&links), Ok(()));
    assert!(b.check(&links).truncated, "case links");

    let mut long = input.clone();
    long.blocks.push(heading(&"x".repeat(MAX_CLAIM_CHARS)));
    assert!(b.check(&long).truncated, "case characters");

    assert!(
        !Brands::empty().check(&long).truncated,
        "the empty table reads nothing"
    );
}
