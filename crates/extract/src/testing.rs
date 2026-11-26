//! The conformance suite every extractor runs from its tests, with the `testing` feature.
//!
//! ```ignore
//! bento_extract::testing::conformance(&MyExtractor::new(), &cases);
//! ```

use bento_input::{
    Link, MAX_BLOCK_BYTES, MAX_BLOCKS, MAX_LINKS, MAX_TEXT_BYTES, MAX_URL_BYTES, MessageInput,
    Sender, SenderAuth, TextBlock, Trust, verify,
};
use bento_lexicon::Lexicon;

use crate::{
    EntityKind, EntityValue, Extractor, MAX_EXTRACTOR_ENTITIES, Prepared, verify_entities,
};

/// A value that must never appear in explain output, errors or panics.
pub const CANARY: &str = "CANARY7Q3Z";

/// One expected result.
pub struct Case {
    /// A short name shown when the case fails.
    pub name: &'static str,
    /// The input.
    pub input: MessageInput,
    /// The values expected, in order.
    pub expected: Vec<EntityValue>,
}

/// A message with this subject and one block per line of `body`, from `no-reply@<domain>`,
/// aligned with `domain`, fresh, clean.
pub fn aligned(domain: &str, subject: &str, body: &str) -> MessageInput {
    let mut input = message(subject, body);
    input.sender = Sender {
        address: Some(format!("no-reply@{domain}")),
        display_name: None,
        domain: Some(domain.to_string()),
        registrable_domain: Some(domain.to_string()),
        reply_to_domain: None,
        return_path_domain: None,
    };
    input.auth = SenderAuth {
        trust: Trust::Aligned {
            domain: domain.to_string(),
        },
        dkim_pass_domains: vec![domain.to_string()],
        spam: bento_input::SpamBucket::Clean,
    };
    input.fresh = true;
    input
}

/// A message with this subject and one block per line of `body`, no sender facts.
pub fn message(subject: &str, body: &str) -> MessageInput {
    MessageInput {
        subject: subject.to_string(),
        blocks: body
            .lines()
            .map(|line| TextBlock {
                text: line.to_string(),
                alone: !line.trim().contains(' '),
                ..TextBlock::default()
            })
            .collect(),
        ..MessageInput::default()
    }
}

/// Plain personal mail in English and Russian: no extractor may find anything in it but dates and
/// amounts.
pub fn personal_mail() -> Vec<MessageInput> {
    vec![
        message(
            "Lunch on Friday?",
            "Hi Sam,\nAre you free for lunch on Friday? The new place on 5th opened.\nBest, Alex",
        ),
        message(
            "Photos from the trip",
            "Hey!\nHere are the photos. We took 1200 pictures, I picked 48.\nCall me later, my number changed.",
        ),
        message(
            "Re: the report",
            "Thanks, I will read it tonight.\nPage 12 has a typo in the table.\n-- \nMaria",
        ),
        message(
            "Привет",
            "Привет, Дима!\nКак дела? В субботу собираемся у нас к 19:00.\nКвартира 214, третий подъезд.",
        ),
        message(
            "Re: ремонт",
            "Мастер придёт во вторник.\nСмета вышла 45 000 рублей, обсудим.\nОбнимаю",
        ),
    ]
}

fn split_blocks(text: &str) -> Vec<TextBlock> {
    let mut blocks = Vec::new();
    let mut rest = text;
    while !rest.is_empty() && blocks.len() < MAX_BLOCKS {
        let mut cut = rest.len().min(MAX_BLOCK_BYTES);
        while !rest.is_char_boundary(cut) {
            cut -= 1;
        }
        blocks.push(TextBlock {
            text: rest[..cut].to_string(),
            ..TextBlock::default()
        });
        rest = &rest[cut..];
    }
    blocks
}

fn capped(unit: &str) -> String {
    let n = MAX_TEXT_BYTES / unit.len().max(1);
    unit.repeat(n)
}

/// Inputs at every cap and pathological shapes. Every one passes [`verify`].
pub fn hostile_corpus() -> Vec<MessageInput> {
    let mut corpus = Vec::new();
    let mut one_token = message("code", "");
    one_token.blocks = split_blocks(&capped("a"));
    corpus.push(one_token);

    let mut digits = message("verification code", "");
    digits.blocks = split_blocks(&capped("1"));
    corpus.push(digits);

    let mut keywords = message("code", "");
    keywords.blocks = split_blocks(&capped("code 482913 "));
    corpus.push(keywords);

    let mut cjk = message("验证码", "");
    cjk.blocks = split_blocks(&capped("验证码是１２３４５６"));
    corpus.push(cjk);

    let mut many_blocks = message("Your code", "");
    many_blocks.blocks = (0..MAX_BLOCKS)
        .map(|i| TextBlock {
            text: format!("code {:06}", i * 7),
            alone: true,
            ..TextBlock::default()
        })
        .collect();
    corpus.push(many_blocks);

    let mut many_links = aligned(
        "example.com",
        "Verify your email",
        "Verify your email\nTrack your parcel",
    );
    let long = format!(
        "https://example.com/verify?t={}",
        "a".repeat(MAX_URL_BYTES - 40)
    );
    many_links.links = (0..MAX_LINKS)
        .map(|i| Link {
            href: Some(if i % 2 == 0 {
                long.clone()
            } else {
                format!("https://example.com/track/{i}")
            }),
            host: Some("example.com".into()),
            text: if i % 3 == 0 {
                "Verify email".into()
            } else {
                "Track".into()
            },
            block: Some((i % 2) as u32),
            button_like: i % 5 == 0,
            ..Link::default()
        })
        .collect();
    corpus.push(many_links);

    corpus.push(aligned(
        "example.com",
        &format!("{CANARY} code 482913"),
        &format!("Your code is 482913\n{CANARY} 1Z999AA10123456784\nOrder {CANARY}-77"),
    ));
    corpus.push(message(
        "code",
        "code 48291З\ncode ４８２９１３\ncode 𝟒𝟖𝟐𝟗𝟏𝟑\ncode ٤٨٢٩١٣",
    ));
    corpus.push(message(
        "codes",
        "code 111111\ncode 222222\ncode 333333\ncode 444444",
    ));
    corpus.push(message("", "\n\n\t\n"));
    corpus.push(MessageInput::default());
    corpus
}

/// Runs the suite. Panics with the failing check's name and the case name, never with content.
pub fn conformance(extractor: &dyn Extractor, cases: &[Case]) {
    let lexicon = Lexicon::embedded().expect("embedded lexicon");
    let id = extractor.id();
    assert!(
        !id.is_empty()
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-'),
        "id is not a stable lowercase name"
    );
    let version = extractor.version();
    assert!(!version.is_empty(), "empty version");
    assert_eq!(
        version,
        extractor.version(),
        "version changes between calls"
    );

    for case in cases {
        assert_eq!(
            verify(&case.input),
            Ok(()),
            "case {} does not verify",
            case.name
        );
        let values = run(extractor, lexicon, &case.input, case.name);
        if values != case.expected {
            let kinds = |v: &[EntityValue]| v.iter().map(EntityValue::kind).collect::<Vec<_>>();
            let first = values.iter().zip(&case.expected).position(|(a, b)| a != b);
            panic!(
                "case {}: expected kinds {:?}, got {:?}, first differing value at {:?}",
                case.name,
                kinds(&case.expected),
                kinds(&values),
                first
            );
        }
    }

    for (i, input) in personal_mail().iter().enumerate() {
        let values = run(extractor, lexicon, input, "personal");
        assert!(
            values
                .iter()
                .all(|v| matches!(v.kind(), EntityKind::DateTime | EntityKind::Amount)),
            "personal mail {i} gave {:?}",
            values.iter().map(EntityValue::kind).collect::<Vec<_>>()
        );
    }

    for (i, input) in hostile_corpus().iter().enumerate() {
        assert_eq!(verify(input), Ok(()), "hostile {i} does not verify");
        run(extractor, lexicon, input, "hostile");
        let prepared = Prepared::new(input, lexicon);
        let explained = format!("{:?}", extractor.explain(&prepared));
        assert!(
            !explained.contains(CANARY),
            "explain of hostile {i} carries content"
        );
        assert!(
            !explained.contains("482913"),
            "explain of hostile {i} carries a value"
        );
    }
}

fn run(
    extractor: &dyn Extractor,
    lexicon: &Lexicon,
    input: &MessageInput,
    name: &str,
) -> Vec<EntityValue> {
    let prepared = Prepared::new(input, lexicon);
    let first = extractor.extract(&prepared);
    let second = extractor.extract(&prepared);
    assert!(first == second, "{name}: not deterministic");
    assert!(
        first.len() <= MAX_EXTRACTOR_ENTITIES,
        "{name}: too many entities"
    );
    assert!(
        first.iter().all(|e| e.grade.is_none()),
        "{name}: extractor set a grade"
    );
    assert!(
        first.iter().all(|e| e.extractor == extractor.id()),
        "{name}: entity names another extractor"
    );
    if let Err(e) = verify_entities(input, &first) {
        panic!("{name}: {e}");
    }
    first.into_iter().map(|e| e.value).collect()
}
