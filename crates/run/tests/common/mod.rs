//! Fake extractors and classifiers shared by the integration tests. Failure messages carry rule
//! names and indices only.

#![allow(dead_code)]

use std::sync::Arc;

use bento_classify::{ClassId, ClassVote, Classifier, VoteSource};
use bento_extract::{
    CodePurpose, Confidence, Destination, Entity, EntityKind, EntityValue, Explanation, Extractor,
    LinkAction, Location, Prepared, Provenance,
};
use bento_input::{Link, MessageInput};
use bento_lexicon::Lexicon;
use bento_run::Analyzer;
use bento_taxonomy::Taxonomy;

/// The planted code of the fixtures.
pub const CODE: &str = "482913";

type ExtractFn = dyn Fn(&Prepared<'_>) -> Vec<Entity> + Send + Sync;
type ClassifyFn = dyn Fn(&Prepared<'_>, &[Entity]) -> Vec<ClassVote> + Send + Sync;

/// An extractor whose output is a closure.
pub struct FakeExtractor {
    pub id: &'static str,
    pub version: String,
    pub f: Box<ExtractFn>,
    pub explain_panics: bool,
}

impl Extractor for FakeExtractor {
    fn id(&self) -> &'static str {
        self.id
    }
    fn version(&self) -> String {
        self.version.clone()
    }
    fn extract(&self, input: &Prepared<'_>) -> Vec<Entity> {
        (self.f)(input)
    }
    fn explain(&self, input: &Prepared<'_>) -> Vec<Explanation> {
        assert!(!self.explain_panics, "fake explain refused");
        vec![Explanation {
            rule: "fake:ran".into(),
            score: Some(i32::try_from(input.input.blocks.len()).unwrap_or(0)),
            ..Explanation::default()
        }]
    }
}

/// A classifier whose votes are a closure.
pub struct FakeClassifier {
    pub id: &'static str,
    pub f: Box<ClassifyFn>,
}

impl Classifier for FakeClassifier {
    fn id(&self) -> &'static str {
        self.id
    }
    fn version(&self) -> String {
        "fake-1".into()
    }
    fn classify(&self, input: &Prepared<'_>, entities: &[Entity]) -> Vec<ClassVote> {
        (self.f)(input, entities)
    }
}

pub fn extractor(
    id: &'static str,
    f: impl Fn(&Prepared<'_>) -> Vec<Entity> + Send + Sync + 'static,
) -> Arc<dyn Extractor> {
    Arc::new(FakeExtractor {
        id,
        version: "fake-1".into(),
        f: Box::new(f),
        explain_panics: false,
    })
}

pub fn classifier(
    id: &'static str,
    f: impl Fn(&Prepared<'_>, &[Entity]) -> Vec<ClassVote> + Send + Sync + 'static,
) -> Arc<dyn Classifier> {
    Arc::new(FakeClassifier { id, f: Box::new(f) })
}

pub fn lexicon() -> &'static Lexicon {
    Lexicon::embedded().expect("embedded lexicon")
}

pub fn taxonomy() -> &'static Taxonomy {
    Taxonomy::embedded().expect("embedded taxonomy")
}

pub fn analyzer(
    extractors: Vec<Arc<dyn Extractor>>,
    classifiers: Vec<Arc<dyn Classifier>>,
) -> Analyzer {
    Analyzer::new(extractors, classifiers, lexicon(), taxonomy()).expect("analyzer")
}

pub fn class(id: &str) -> ClassId {
    ClassId::new(id).expect("class id")
}

pub fn vote(id: &str, score: u16) -> ClassVote {
    ClassVote {
        class: class(id),
        score,
        source: VoteSource::Content,
        reasons: vec!["fake_rule".into()],
    }
}

/// The location of the first occurrence of `needle` in a block, in characters.
pub fn find(input: &MessageInput, needle: &str) -> Option<Location> {
    input.blocks.iter().enumerate().find_map(|(i, b)| {
        let at = b.text.find(needle)?;
        let start = b.text.get(..at)?.chars().count();
        let len = needle.chars().count();
        Some(Location::Block {
            block: u32::try_from(i).ok()?,
            start: u32::try_from(start).ok()?,
            end: u32::try_from(start + len).ok()?,
        })
    })
}

/// A one-time code entity.
pub fn code_entity(
    extractor: &str,
    code: &str,
    location: Location,
    confidence: Confidence,
    score: u16,
) -> Entity {
    Entity {
        value: EntityValue::OneTimeCode {
            code: code.into(),
            purpose: CodePurpose::SignIn,
            origin: None,
            expires_in_secs: None,
        },
        confidence,
        score,
        grade: None,
        provenance: Provenance::Text,
        location,
        evidence: vec!["keyword".into()],
        extractor: extractor.into(),
    }
}

/// A link entity for link `index` of `input`, repeating its host and warnings.
pub fn link_entity(
    extractor: &str,
    input: &MessageInput,
    index: u32,
    action: LinkAction,
    score: u16,
) -> Entity {
    let link = input.links.get(index as usize);
    Entity {
        value: EntityValue::Link {
            action,
            link: index,
            destination: Destination {
                host: link.and_then(|l| l.host.clone()),
                warnings: link.map(|l| l.warnings).unwrap_or_default(),
                ..Destination::default()
            },
        },
        confidence: Confidence::Likely,
        score,
        grade: None,
        provenance: Provenance::Link,
        location: Location::Link { link: index },
        evidence: vec!["label".into()],
        extractor: extractor.into(),
    }
}

fn six_digits(text: &str) -> Option<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            let boundary = |c: Option<&char>| c.is_none_or(|c| !c.is_alphanumeric());
            if i - start == 6
                && boundary(start.checked_sub(1).and_then(|s| chars.get(s)))
                && boundary(chars.get(i))
            {
                return Some((start, i));
            }
        } else {
            i += 1;
        }
    }
    None
}

/// An honest code extractor: the first run of exactly six ASCII digits in an own body block of
/// a message that says "code", `Likely` with score 850.
pub fn honest_code() -> Arc<dyn Extractor> {
    extractor("code", |p| {
        let says_code = p.input.subject.to_ascii_lowercase().contains("code")
            || p.input
                .blocks
                .iter()
                .any(|b| b.text.to_ascii_lowercase().contains("code"));
        if !says_code {
            return Vec::new();
        }
        p.input
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, b)| !b.below_forward && !b.in_footer)
            .find_map(|(i, b)| {
                let (start, end) = six_digits(&b.text)?;
                let code: String = b.text.chars().skip(start).take(end - start).collect();
                let location = Location::Block {
                    block: u32::try_from(i).ok()?,
                    start: u32::try_from(start).ok()?,
                    end: u32::try_from(end).ok()?,
                };
                Some(code_entity(
                    "code",
                    &code,
                    location,
                    Confidence::Likely,
                    850,
                ))
            })
            .into_iter()
            .collect()
    })
}

/// An honest link extractor: every own link with a target and a host, at most 16; a label with
/// "reset" is a password reset, with "track" a tracking link, else a sign-in link.
pub fn honest_links() -> Arc<dyn Extractor> {
    extractor("links", |p| {
        p.input
            .links
            .iter()
            .enumerate()
            .filter(|(_, l)| usable(l))
            .take(16)
            .filter_map(|(i, l)| {
                let text = l.text.to_ascii_lowercase();
                let action = if text.contains("reset") {
                    LinkAction::PasswordReset
                } else if text.contains("track") {
                    LinkAction::Track
                } else {
                    LinkAction::SignIn
                };
                Some(link_entity(
                    "links",
                    p.input,
                    u32::try_from(i).ok()?,
                    action,
                    850,
                ))
            })
            .collect()
    })
}

fn usable(link: &Link) -> bool {
    link.href.is_some() && link.host.is_some() && !link.below_forward && !link.in_footer
}

/// An honest classifier: `account.otp` when a code was found or the subject says "code",
/// `account.password_reset` when a reset link was found, `marketing.promotion` when the subject
/// says "sale".
pub fn honest_classifier() -> Arc<dyn Classifier> {
    classifier("rules", |p, entities| {
        let subject = p.input.subject.to_ascii_lowercase();
        let mut votes = Vec::new();
        if subject.contains("sale") {
            votes.push(vote("marketing.promotion", 800));
        }
        if entities.iter().any(|e| e.kind() == EntityKind::OneTimeCode) || subject.contains("code")
        {
            votes.push(vote("account.otp", 750));
        }
        if entities.iter().any(|e| {
            matches!(
                e.value,
                EntityValue::Link {
                    action: LinkAction::PasswordReset,
                    ..
                }
            )
        }) {
            votes.push(vote("account.password_reset", 700));
        }
        votes
    })
}

/// The analyzer of honest fakes.
pub fn honest_analyzer() -> Analyzer {
    analyzer(
        vec![honest_code(), honest_links()],
        vec![honest_classifier()],
    )
}

/// An aligned sign-in message from `bank.example` with the planted code and a reset button.
pub fn sign_in_message() -> MessageInput {
    let mut input = bento_extract::testing::aligned(
        "bank.example",
        "Your sign-in code",
        &format!("Your verification code is {CODE}\nReset password"),
    );
    input.links = vec![Link {
        href: Some("https://accounts.bank.example/reset?t=1".into()),
        host: Some("accounts.bank.example".into()),
        text: "Reset password".into(),
        block: Some(1),
        button_like: true,
        ..Link::default()
    }];
    input
}
