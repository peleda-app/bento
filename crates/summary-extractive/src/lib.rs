//! A summarizer without a model: the first sentences of the redacted body that carry content,
//! with greetings and sentences holding a placeholder skipped, run through `verify_summary`. Deterministic
//! and local; the baseline every model must beat.

use async_trait::async_trait;
use bento_summary::{
    Locality, RedactedInput, Summarizer, SummarizerDescriptor, Summary, SummaryError,
    SummaryRequest, SummaryStyle, check_request, verify_summary,
};

/// The id.
pub const ID: &str = "extractive";
/// The version of the rules.
pub const VERSION: &str = "1";

const GREETINGS: &[&str] = &[
    "hi",
    "hello",
    "hey",
    "dear",
    "good morning",
    "good afternoon",
    "good evening",
    "greetings",
    "здравствуйте",
    "привет",
    "добрый день",
    "добрый вечер",
    "доброе утро",
    "уважаемый",
    "уважаемая",
    "hallo",
    "guten tag",
    "bonjour",
    "hola",
    "ciao",
];
const MIN_WORDS: usize = 3;

/// The extractive summarizer, reach [`Locality::Device`] (it runs wherever the host runs it
/// and sends nothing anywhere).
#[derive(Debug, Clone, Copy, Default)]
pub struct ExtractiveSummarizer;

fn strip_placeholders(text: &str) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    for c in text.chars() {
        match c {
            '[' => depth += 1,
            ']' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for c in text.chars() {
        current.push(c);
        if matches!(c, '.' | '!' | '?' | '。' | '！' | '？') {
            out.push(std::mem::take(&mut current));
        }
    }
    out.push(current);
    out.into_iter()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect()
}

fn is_greeting(sentence: &str) -> bool {
    let lower = sentence.to_lowercase();
    let short = sentence.split_whitespace().count() <= 4;
    short && GREETINGS.iter().any(|g| lower.starts_with(g))
}

/// The raw extract for `input`: sentences of the body with content, in order, until the style's
/// length is reached; the subject when the body has none.
pub fn extract(input: &RedactedInput, style: SummaryStyle) -> String {
    let max = style.max_chars();
    let mut out = String::new();
    for paragraph in input.body() {
        for sentence in sentences(paragraph) {
            if sentence.contains('[')
                || sentence.split_whitespace().count() < MIN_WORDS
                || is_greeting(&sentence)
            {
                continue;
            }
            if !out.is_empty() && out.chars().count() + 1 + sentence.chars().count() > max {
                return out;
            }
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&sentence);
            if style == SummaryStyle::OneLine {
                return out;
            }
        }
    }
    if out.is_empty() {
        out = strip_placeholders(input.subject());
    }
    out
}

#[async_trait]
impl Summarizer for ExtractiveSummarizer {
    fn descriptor(&self) -> SummarizerDescriptor {
        SummarizerDescriptor {
            id: ID.to_owned(),
            version: VERSION.to_owned(),
            locality: Locality::Device,
        }
    }

    async fn summarize(&self, request: SummaryRequest) -> Result<Summary, SummaryError> {
        check_request(&request, &self.descriptor().locality)?;
        verify_summary(
            &request.input,
            &extract(&request.input, request.style),
            request.style,
        )
    }
}

#[cfg(test)]
mod tests {
    use bento_insight::testing::MessageBuilder;
    use bento_summary::testing::{naive_codes, request_for};
    use bento_summary::{Summarizer, SummaryStyle};

    use super::ExtractiveSummarizer;

    #[test]
    fn skips_greetings_and_placeholders() {
        let m = MessageBuilder::new()
            .subject("Shipment")
            .paragraph("Hi Anna,")
            .paragraph("Your parcel left the warehouse today. It should arrive on Friday.")
            .paragraph("Your code is 482913.")
            .build();
        let s = ExtractiveSummarizer;
        let one = futures::executor::block_on(s.summarize(request_for(
            &s,
            &m,
            &naive_codes(&m),
            SummaryStyle::OneLine,
        )))
        .unwrap();
        assert_eq!(one.text, "Your parcel left the warehouse today.");
        let short = futures::executor::block_on(s.summarize(request_for(
            &s,
            &m,
            &naive_codes(&m),
            SummaryStyle::Short,
        )))
        .unwrap();
        assert_eq!(
            short.text,
            "Your parcel left the warehouse today. It should arrive on Friday."
        );
        assert!(!short.text.contains("482913"));
    }

    #[test]
    fn falls_back_to_the_subject() {
        let m = MessageBuilder::new()
            .subject("Lunch tomorrow")
            .paragraph("ok")
            .build();
        let s = ExtractiveSummarizer;
        let out = futures::executor::block_on(s.summarize(request_for(
            &s,
            &m,
            &[],
            SummaryStyle::OneLine,
        )))
        .unwrap();
        assert_eq!(out.text, "Lunch tomorrow");
    }
}
