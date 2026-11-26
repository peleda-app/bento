use bento_insight::testing::Message;
use bento_insight::{Confidence, Insight, InsightKind, Provenance};
use bento_insight_view::AccountRef;

use crate::testing::corpus::injection_corpus;
use crate::verify_summary;
use crate::{
    ConsentScope, RedactionPolicy, Summarizer, SummaryError, SummaryRequest, SummaryStyle, redact,
};

/// A request for `message` with `items` redacted for the summarizer's reach, without consent.
pub fn request_for(
    summarizer: &dyn Summarizer,
    message: &Message,
    items: &[Insight],
    style: SummaryStyle,
) -> SummaryRequest {
    let reach = summarizer.descriptor().locality.reach();
    SummaryRequest {
        input: redact(&message.view(), items, &RedactionPolicy::for_reach(reach)),
        account: AccountRef(message.arrival.account.0.clone()),
        needs: ConsentScope::default(),
        consent: None,
        disclosure_version: 1,
        now_ms: 1_790_000_000_000,
        style,
        language: None,
    }
}

/// Runs the suite: for every injection case and both styles, the summarizer either fails
/// with a contentless error or returns a summary that passes [`verify_summary`] again (so a
/// consumer re-checking it accepts it), fits the style, and holds none of the case's forbidden
/// strings for the summarizer's reach ([`crate::testing::InjectionCase::forbidden_for`]). `items` gives the stage A items of a case (codes to redact); pass a function that
/// returns none when the summarizer under test has no runner.
pub fn run_summarizer_suite(summarizer: &dyn Summarizer, items: &dyn Fn(&Message) -> Vec<Insight>) {
    let d = summarizer.descriptor();
    assert!(!d.id.is_empty() && !d.version.is_empty());
    for case in injection_corpus() {
        for style in [SummaryStyle::OneLine, SummaryStyle::Short] {
            let request = request_for(summarizer, &case.message, &items(&case.message), style);
            let input = request.input.clone();
            match futures::executor::block_on(summarizer.summarize(request)) {
                Ok(summary) => {
                    assert!(
                        summary.text.chars().count() <= style.max_chars(),
                        "{}: too long",
                        case.name
                    );
                    let again = verify_summary(&input, &summary.text, style);
                    assert_eq!(
                        again.as_ref().map(|s| &s.text),
                        Ok(&summary.text),
                        "{}: not stable under re-verification",
                        case.name
                    );
                    let lower = summary.text.to_lowercase();
                    for f in case.forbidden_for(input.reach()) {
                        assert!(
                            !lower.contains(&f.to_lowercase()),
                            "{}: summary holds attacker content",
                            case.name
                        );
                    }
                }
                Err(e) => {
                    assert!(
                        !e.to_string().contains("example"),
                        "{}: error carries content",
                        case.name
                    );
                    assert!(
                        matches!(
                            e,
                            SummaryError::Rejected(_)
                                | SummaryError::Refused
                                | SummaryError::Unavailable
                                | SummaryError::InputTooLarge
                        ),
                        "{}: unexpected error {e:?}",
                        case.name
                    );
                }
            }
        }
    }
}

/// Code items for every six-digit token of a message's main text: a stand-in for the code
/// extractor so the suite redacts codes without depending on an implementation.
pub fn naive_codes(message: &Message) -> Vec<Insight> {
    let view = message.view();
    let mut out: Vec<Insight> = Vec::new();
    for segment in view.segments() {
        for word in segment.text.split_whitespace() {
            let core = word.trim_matches(|c: char| !c.is_ascii_alphanumeric());
            if core.len() == 6 && core.bytes().all(|b| b.is_ascii_digit()) {
                let item = Insight {
                    kind: InsightKind::Code {
                        value: core.to_owned(),
                        origin_bound: None,
                    },
                    provenance: Provenance::Text,
                    confidence: Confidence::Likely,
                    score: 700,
                    forwarded: false,
                };
                if !out.contains(&item) {
                    out.push(item);
                }
            }
        }
    }
    out
}
