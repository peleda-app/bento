//! Property tests: on arbitrary inputs the analyzer never panics, is deterministic, keeps its
//! caps, refuses exactly what `verify` refuses, and its output passes `verify_analysis` and
//! `Analyzer::verify` with grades `grade` recomputes.

mod common;

use bento_extract::{EntityKind, Prepared};
use bento_input::{
    BlockRole, Link, LinkWarnings, MachineCode, MachineField, MessageInput, SpamBucket, TextBlock,
    Trust, verify,
};
use bento_lexicon::Lang;
use bento_run::{Outcome, analysis_fp, grade, verify_analysis};
use common::*;
use proptest::prelude::*;

fn block() -> impl Strategy<Value = TextBlock> {
    (
        prop_oneof![
            "[a-z ]{0,20}[0-9]{6}[a-z .]{0,10}",
            "(code|verification code|Your code is|код) [0-9]{4,8}",
            "\\PC{0,40}",
            "@bank\\.example #[0-9]{6}",
        ],
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        0u8..6,
    )
        .prop_map(
            |(text, emphasis, below_forward, in_footer, role)| TextBlock {
                text,
                role: match role {
                    0 => BlockRole::Heading,
                    1 => BlockRole::Quote,
                    2 => BlockRole::ListItem,
                    _ => BlockRole::Paragraph,
                },
                emphasis,
                alone: false,
                below_forward,
                in_footer,
            },
        )
}

fn link() -> impl Strategy<Value = Link> {
    (
        prop_oneof![
            Just("accounts.bank.example"),
            Just("bank.example"),
            Just("evil.example"),
            Just("click.esp.example"),
        ],
        prop_oneof![Just("Reset password"), Just("Sign in"), Just("Track")],
        any::<[bool; 5]>(),
        any::<bool>(),
        0u32..3,
    )
        .prop_map(|(host, text, w, below_forward, block)| Link {
            href: Some(format!("https://{host}/p")),
            host: Some(host.to_string()),
            text: text.to_string(),
            block: Some(block),
            below_forward,
            warnings: LinkWarnings {
                punycode: w[0],
                mixed_script: w[1],
                text_href_mismatch: w[2],
                ip_host: w[3],
                userinfo: w[4],
            },
            ..Link::default()
        })
}

fn input() -> impl Strategy<Value = MessageInput> {
    (
        prop_oneof![
            Just("Your sign-in code".to_string()),
            Just("Big sale".to_string()),
            "\\PC{0,30}",
        ],
        prop::collection::vec(block(), 0..4),
        prop::collection::vec(link(), 0..4),
        0u8..4,
        0u8..4,
        any::<bool>(),
        prop::option::of(any::<bool>()),
        prop::collection::btree_set(0u32..4, 0..3),
    )
        .prop_map(
            |(subject, blocks, links, trust, spam, fresh, machine, hidden)| {
                let mut input = bento_extract::testing::aligned("bank.example", &subject, "");
                let n = blocks.len();
                input.blocks = blocks;
                input.links = links
                    .into_iter()
                    .map(|mut l| {
                        l.block = l.block.filter(|&b| (b as usize) < n);
                        l
                    })
                    .collect();
                input.auth.trust = match trust {
                    0 => Trust::Unverified,
                    1 => Trust::Unknown,
                    _ => Trust::Aligned {
                        domain: "bank.example".into(),
                    },
                };
                input.auth.spam = match spam {
                    0 => SpamBucket::Suspicious,
                    1 => SpamBucket::Uncertain,
                    2 => SpamBucket::NotChecked,
                    _ => SpamBucket::Clean,
                };
                input.fresh = fresh;
                if let Some(covered) = machine {
                    input.machine_codes = vec![MachineCode {
                        field: MachineField::OtpToken,
                        code: CODE.into(),
                        origin: Some("bank.example".into()),
                        covered,
                    }];
                }
                input.findings.hidden_after =
                    hidden.into_iter().filter(|&b| (b as usize) < n).collect();
                input
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn analyze_never_panics_and_keeps_its_guarantees(input in input()) {
        let a = honest_analyzer();
        let analysis = a.analyze(&input);
        prop_assert_eq!(&analysis, &a.analyze(&input));
        prop_assert_eq!(analysis_fp(&analysis), analysis_fp(&a.analyze(&input.clone())));
        prop_assert!(analysis.entities.len() <= 32);
        prop_assert!(analysis.secondary.len() <= 3);
        prop_assert!(
            analysis.entities.iter().filter(|e| e.kind() == EntityKind::OneTimeCode).count() <= 1
        );
        match verify(&input) {
            Err(_) => {
                prop_assert!(matches!(analysis.outcome, Outcome::Refused { .. }), "refused");
                prop_assert!(analysis.entities.is_empty());
            }
            Ok(()) => {
                prop_assert!(!matches!(analysis.outcome, Outcome::Refused { .. }), "not refused");
                prop_assert_eq!(verify_analysis(&input, &analysis, taxonomy()), Ok(()));
                prop_assert_eq!(a.verify(&input, &analysis), Ok(()));
                let full = Prepared::new(&input, lexicon()).primary_language().is_some_and(Lang::is_full);
                for e in &analysis.entities {
                    prop_assert_eq!(
                        e.grade,
                        grade(&input, e, &analysis.entities, &analysis.primary, &analysis.secondary, full)
                    );
                    prop_assert_eq!(e.grade.is_some(), e.is_security());
                }
            }
        }
    }

    #[test]
    fn verify_analysis_never_panics_on_a_foreign_input(a in input(), b in input()) {
        let analyzer = honest_analyzer();
        let analysis = analyzer.analyze(&a);
        let _ = verify_analysis(&b, &analysis, taxonomy());
        let _ = analyzer.verify(&b, &analysis);
    }
}
