//! The brands table, the impersonation check and the lookalike rules, with one `vuln_*` test per
//! attack of SECURITY K1 and K5 they defend against.

use bento_brands::{Brands, BrandsError};
use bento_input::{
    BlockRole, Link, MessageInput, Sender, SenderAuth, SpamBucket, StructuredHint, StructuredItem,
    TextBlock, Trust, verify,
};

const TABLE: &str = r#"
format = "bento-brands/1"

[[brand]]
id = "northwind-bank"
names = ["Northwind Bank", "Нортвинд Банк"]
domains = ["northwind-bank.example"]

[[brand]]
id = "contoso-parcels"
names = ["Contoso Parcels"]
domains = ["contoso-parcels.example", "contoso-mail.test"]

[[brand]]
id = "fabrikam-shop"
names = ["Fabrikam Shop"]
domains = ["fabrikam-shop.example"]

[[brand]]
id = "proseware"
names = ["Proseware"]
domains = ["proseware.example"]
"#;

fn brands() -> Brands {
    Brands::parse(TABLE).expect("the test table parses")
}

fn message(display: &str, address: &str, aligned: bool, subject: &str) -> MessageInput {
    let domain = address.rsplit('@').next().unwrap_or_default().to_string();
    let input = MessageInput {
        subject: subject.to_string(),
        blocks: vec![TextBlock {
            text: "Use this code to sign in: 482913".to_string(),
            ..TextBlock::default()
        }],
        sender: Sender {
            address: Some(address.to_string()),
            display_name: Some(display.to_string()),
            domain: Some(domain.clone()),
            registrable_domain: Some(domain.clone()),
            ..Sender::default()
        },
        auth: SenderAuth {
            trust: if aligned {
                Trust::Aligned { domain }
            } else {
                Trust::Unverified
            },
            spam: SpamBucket::Clean,
            ..SenderAuth::default()
        },
        fresh: true,
        ..MessageInput::default()
    };
    assert!(verify(&input).is_ok(), "fixture verifies");
    input
}

#[test]
fn the_table_parses_and_names_its_version() {
    let b = brands();
    assert_eq!(b.len(), 4);
    assert!(!b.is_empty());
    assert!(
        b.version()
            .starts_with(&format!("{}+", bento_brands::ALGORITHM))
    );
    assert_eq!(b.version().len(), 2 + 12);
    assert_eq!(b.version(), brands().version());
    let other = TABLE.replace("Proseware\"]", "Proseware Notes\"]");
    assert_ne!(Brands::parse(&other).unwrap().version(), b.version());
}

#[test]
fn the_empty_table_flags_nothing() {
    let empty = Brands::empty();
    assert_eq!(empty.version(), "none");
    assert!(empty.is_empty());
    let input = message(
        "Northwind Bank",
        "alerts@login-notice.example",
        true,
        "Your code",
    );
    let check = empty.check(&input);
    assert!(!check.impersonation && !check.claimed && check.rules.is_empty());
    assert!(!empty.lookalike("northwlnd-bank.example"));
    assert!(
        Brands::parse("format = \"bento-brands/1\"\n")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn every_table_rule_refuses_without_content() {
    let cases: &[(&str, BrandsError)] = &[
        ("not toml [", BrandsError::Rule("syntax")),
        ("format = \"bento-brands/2\"", BrandsError::Rule("format")),
        (
            "format = \"bento-brands/1\"\nextra = 1",
            BrandsError::Rule("syntax"),
        ),
        (
            "format = \"bento-brands/1\"\n[[brand]]\nid = \"Bad\"\nnames = [\"Northwind Bank\"]\ndomains = [\"a.example\"]",
            BrandsError::Rule("id"),
        ),
        (
            "format = \"bento-brands/1\"\n[[brand]]\nid = \"a\"\nnames = [\"Northwind Bank\"]\ndomains = [\"a.example\"]\n[[brand]]\nid = \"a\"\nnames = [\"Contoso Parcels\"]\ndomains = [\"b.example\"]",
            BrandsError::Rule("duplicate_id"),
        ),
        (
            "format = \"bento-brands/1\"\n[[brand]]\nid = \"a\"\nnames = []\ndomains = [\"a.example\"]",
            BrandsError::Rule("names"),
        ),
        (
            "format = \"bento-brands/1\"\n[[brand]]\nid = \"a\"\nnames = [\"Abc\"]\ndomains = [\"a.example\"]",
            BrandsError::Rule("short_name"),
        ),
        (
            "format = \"bento-brands/1\"\n[[brand]]\nid = \"a\"\nnames = [\"Northwind Bank\"]\ndomains = []",
            BrandsError::Rule("domains"),
        ),
        (
            "format = \"bento-brands/1\"\n[[brand]]\nid = \"a\"\nnames = [\"Northwind Bank\"]\ndomains = [\"Bank.Example\"]",
            BrandsError::Rule("domain"),
        ),
        (
            "format = \"bento-brands/1\"\n[[brand]]\nid = \"a\"\nnames = [\"Northwind Bank\"]\ndomains = [\"a.example\", \"a.example\"]",
            BrandsError::Rule("duplicate_domain"),
        ),
    ];
    for (text, expected) in cases {
        let error = Brands::parse(text).expect_err("refused");
        assert_eq!(&error, expected);
        let shown = error.to_string();
        assert!(!shown.contains("Northwind") && !shown.contains("example"));
    }
    let huge = "#".repeat(bento_brands::MAX_TABLE_BYTES + 1);
    assert_eq!(Brands::parse(&huge).unwrap_err(), BrandsError::TooLarge);
}

#[test]
fn the_brand_itself_is_never_flagged() {
    let b = brands();
    for (display, address) in [
        ("Northwind Bank", "alerts@northwind-bank.example"),
        ("Northwind Bank", "alerts@mail.northwind-bank.example"),
        ("Нортвинд Банк", "alerts@northwind-bank.example"),
        ("Contoso Parcels", "news@contoso-mail.test"),
    ] {
        let input = message(display, address, true, "Your Northwind Bank code");
        let check = b.check(&input);
        assert!(check.claimed, "{display}");
        if display.contains("Contoso") {
            assert!(check.impersonation, "the subject names another brand");
        } else {
            assert!(!check.impersonation, "{display}");
        }
    }
    assert!(b.owned("mail.northwind-bank.example"));
    assert!(!b.lookalike("mail.northwind-bank.example"));
}

#[test]
fn unclaimed_mail_from_an_unknown_domain_is_not_impersonation() {
    let b = brands();
    let input = message("Ada Example", "ada@example.org", true, "Lunch on Friday");
    let check = b.check(&input);
    assert!(!check.claimed && !check.impersonation);
}

#[test]
fn vuln_display_name_impersonation() {
    let b = brands();
    let input = message(
        "Northwind Bank",
        "accounts@login-notice.example",
        true,
        "Your login code",
    );
    let check = b.check(&input);
    assert!(check.impersonation);
    assert_eq!(check.rules, vec!["claim_display_name"]);
}

#[test]
fn vuln_display_name_impersonation_in_russian() {
    let b = brands();
    let input = message(
        "Нортвинд Банк",
        "verify@account-alerts.example",
        true,
        "Код",
    );
    assert_eq!(b.check(&input).rules, vec!["claim_display_name"]);
}

#[test]
fn vuln_confusable_display_name() {
    let b = brands();
    for display in [
        "N0rthwind Bank",
        "Nоrthwind Bаnk",
        "NORTHWIND-BANK",
        "Northw1nd Bank",
    ] {
        let input = message(display, "accounts@login-notice.example", true, "Code");
        assert!(b.check(&input).impersonation, "{display}");
    }
}

#[test]
fn vuln_subject_impersonation() {
    let b = brands();
    let input = message(
        "Account Team",
        "security@id-check.test",
        false,
        "YOUR PROSEWARE LOGIN CODE",
    );
    let check = b.check(&input);
    assert!(check.claimed && check.impersonation);
    assert_eq!(check.rules, vec!["claim_subject"]);
}

#[test]
fn vuln_heading_link_text_and_structured_impersonation() {
    let b = brands();
    let mut heading = message("Team", "a@login-notice.example", true, "Hello");
    heading.blocks.push(TextBlock {
        text: "Northwind Bank".to_string(),
        role: BlockRole::Heading,
        ..TextBlock::default()
    });
    assert_eq!(b.check(&heading).rules, vec!["claim_heading"]);

    let mut link = message("Team", "a@login-notice.example", true, "Hello");
    link.links.push(Link {
        href: Some("https://login-notice.example/x".to_string()),
        host: Some("login-notice.example".to_string()),
        text: "Sign in to Northwind Bank".to_string(),
        block: Some(0),
        ..Link::default()
    });
    assert_eq!(b.check(&link).rules, vec!["claim_link_text"]);

    let mut structured = message("Team", "a@login-notice.example", true, "Hello");
    structured.structured.push(StructuredHint {
        item: StructuredItem::Invoice {
            number: None,
            provider: Some("Northwind Bank".to_string()),
            total: None,
            due: None,
        },
        below_forward: false,
    });
    assert_eq!(b.check(&structured).rules, vec!["claim_structured"]);
}

#[test]
fn footer_quoted_and_forwarded_claims_do_not_count() {
    let b = brands();
    let mut input = message("Team", "a@login-notice.example", true, "Hello");
    input.blocks.push(TextBlock {
        text: "Northwind Bank".to_string(),
        role: BlockRole::Heading,
        below_forward: true,
        ..TextBlock::default()
    });
    input.links.push(Link {
        href: Some("https://login-notice.example/x".to_string()),
        host: Some("login-notice.example".to_string()),
        text: "Northwind Bank".to_string(),
        block: Some(0),
        in_footer: true,
        ..Link::default()
    });
    let check = b.check(&input);
    assert!(!check.claimed && !check.impersonation);
}

#[test]
fn vuln_lookalike_sender_domains() {
    let b = brands();
    for host in [
        "northwlnd-bank.example",
        "northwind-bank.test",
        "northwindbank.example",
        "nothwind-bank.example",
        "northwind-bank-secure.example",
        "secure-northwind-bank.example",
        "northwind-bank.example.attacker.test",
        "prosevvare.example",
        "pr0seware.example",
    ] {
        assert!(b.lookalike(host), "{host}");
        let input = message("Team", &format!("a@{host}"), true, "Hello");
        let check = b.check(&input);
        assert!(check.impersonation, "{host}");
        assert!(check.rules.contains(&"lookalike_sender"), "{host}");
    }
}

#[test]
fn honest_unrelated_domains_are_not_lookalikes() {
    let b = brands();
    for host in [
        "example.org",
        "mail.example.com",
        "post.test",
        "relay-alias.example",
        "lists.example.org",
        "northwind.example",
        "bank.example",
        "shop.example",
    ] {
        assert!(!b.lookalike(host), "{host}");
    }
}

#[test]
fn vuln_lookalike_reply_to() {
    let b = brands();
    let mut input = message("Team", "a@relay-alias.example", true, "Hello");
    input.sender.reply_to_domain = Some("northwind-bank.test".to_string());
    assert_eq!(b.check(&input).rules, vec!["lookalike_reply_to"]);
}

#[test]
fn a_name_two_brands_share_is_owned_by_either() {
    let table = r#"
format = "bento-brands/1"
[[brand]]
id = "a"
names = ["Example Air"]
domains = ["example-air.example"]
[[brand]]
id = "b"
names = ["Example Air"]
domains = ["example-air.test"]
"#;
    let b = Brands::parse(table).unwrap();
    let input = message("Example Air", "news@example-air.test", true, "Hello");
    assert!(!b.check(&input).impersonation);
    let input = message("Example Air", "news@other.example", true, "Hello");
    assert!(b.check(&input).impersonation);
}

#[test]
fn claim_reading_is_capped() {
    let b = brands();
    let mut input = message("Team", "a@login-notice.example", true, "Hello");
    for _ in 0..bento_brands::MAX_CLAIM_HEADINGS {
        input.blocks.push(TextBlock {
            text: "x".repeat(600),
            role: BlockRole::Heading,
            ..TextBlock::default()
        });
    }
    input.blocks.push(TextBlock {
        text: "Northwind Bank".to_string(),
        role: BlockRole::Heading,
        ..TextBlock::default()
    });
    assert!(
        !b.check(&input).claimed,
        "headings past the cap are not read"
    );
}
