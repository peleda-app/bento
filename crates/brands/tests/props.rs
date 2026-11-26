//! Property tests: parsing, the check and the lookalike rules never panic and are deterministic
//! on arbitrary text, and a brand's own domains are never lookalikes.

use bento_brands::Brands;
use bento_input::{BlockRole, MessageInput, Sender, SenderAuth, TextBlock, Trust};
use proptest::prelude::*;

const TABLE: &str = r#"
format = "bento-brands/1"
[[brand]]
id = "northwind-bank"
names = ["Northwind Bank", "Нортвинд Банк"]
domains = ["northwind-bank.example", "nw-bank.test"]
[[brand]]
id = "lucerne-notes"
names = ["Lucerne Notes"]
domains = ["lucerne-notes.test"]
"#;

fn domain() -> impl Strategy<Value = String> {
    (
        "[a-z0-9]{1,12}(-[a-z0-9]{1,8})?",
        "(example|test|example\\.com)",
    )
        .prop_map(|(label, tld)| format!("{label}.{tld}"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn parse_never_panics(text in "\\PC{0,400}") {
        let _ = Brands::parse(&text);
    }

    #[test]
    fn lookalike_never_panics_and_is_stable(host in "\\PC{0,80}") {
        let b = Brands::parse(TABLE).unwrap();
        prop_assert_eq!(b.lookalike(&host), b.lookalike(&host));
    }

    #[test]
    fn own_domains_and_hosts_under_them_are_never_lookalikes(sub in "[a-z]{1,10}") {
        let b = Brands::parse(TABLE).unwrap();
        for own in ["northwind-bank.example", "nw-bank.test", "lucerne-notes.test"] {
            let host = format!("{sub}.{own}");
            prop_assert!(!b.lookalike(own));
            prop_assert!(!b.lookalike(&host));
            prop_assert!(b.owned(&host));
        }
    }

    #[test]
    fn check_never_panics_and_is_deterministic(
        display in "\\PC{0,60}",
        subject in "\\PC{0,120}",
        heading in "\\PC{0,120}",
        sender in domain(),
        aligned in any::<bool>(),
    ) {
        let b = Brands::parse(TABLE).unwrap();
        let input = MessageInput {
            subject,
            blocks: vec![TextBlock {
                text: heading,
                role: BlockRole::Heading,
                ..TextBlock::default()
            }],
            sender: Sender {
                display_name: Some(display),
                domain: Some(sender.clone()),
                ..Sender::default()
            },
            auth: SenderAuth {
                trust: if aligned { Trust::Aligned { domain: sender } } else { Trust::Unverified },
                ..SenderAuth::default()
            },
            ..MessageInput::default()
        };
        let first = b.check(&input);
        prop_assert_eq!(&first, &b.check(&input));
        prop_assert_eq!(first.impersonation, !first.rules.is_empty());
        prop_assert!(Brands::empty().check(&input).rules.is_empty());
    }
}
