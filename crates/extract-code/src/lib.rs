//! The one-time code extractor of bento.
//!
//! [`CodeExtractor`] finds at most one one-time code per message. Its sources, in order, the
//! first that answers winning: a machine-readable header field (`One-Time-Code`, `OTP-Token`), an
//! origin-bound last line (`@example.com #482913`), and a heuristic that scores every code-shaped
//! value by keyword distance, emphasis and layout, with named hard negatives for dates, times,
//! versions, card tails, prices, percentages, quantities, phone numbers, postcodes, references,
//! promo codes, URLs, footers, quotes and forwarded content. Word lists come from the lexicon;
//! weights and units live in `data/code.toml`, whose hash is part of the version.

mod data;
mod detail;
mod extract;
mod machine;
mod origin;
mod rules;
mod scan;

use bento_extract::{Entity, Explanation, ExtractError, Extractor, Prepared};
use bento_lexicon::Lexicon;

/// The [`Extractor::id`] of [`CodeExtractor`].
pub const ID: &str = "code";

/// The algorithm number, the first part of [`Extractor::version`]. Bumped whenever the code
/// changes behaviour.
pub const ALGORITHM: &str = "5";

/// Finds one-time codes.
///
/// Besides the [`Extractor`] guarantees:
///
/// - **At most one entity**, an [`EntityValue::OneTimeCode`](bento_extract::EntityValue)
///   whose code is ASCII letters and digits only (full-width digits are stored as ASCII,
///   separators removed).
/// - **Machine-readable codes first.** A field covered by an aligned signature gives `Certain`,
///   score 1000, provenance `MachineHeader`, location `MachineCode`, with the field's origin; an
///   uncovered field gives `Likely` with the table's `machine_uncovered` score (650), and only
///   when the text sources give no code or the same code: any relay could have added it, so an
///   uncovered field that contradicts the visible code gives no code at all. Covered fields win
///   over uncovered ones; fields that disagree give nothing.
/// - **Origin-bound codes are certain.** The last non-empty line `@host #code` of the last block
///   that is not forwarded, in the footer or quoted, and that ends above any forward marker line
///   of the text, gives `Certain`, score 1000, provenance `OriginBound`, origin `host` in
///   lowercase.
/// - **Heuristic codes need a keyword** (`otp_keyword`) in the subject or in the first 4,096
///   folded characters of the message's own body text, no `List-Id` without `Auto-Submitted`, no
///   backup-code phrase there, and, when a bulk header is set (`Precedence: bulk`, `Feedback-ID`,
///   an ESP header with `List-Unsubscribe`), a keyword in the subject; bulk mail is then read for
///   digit codes only.
/// - **Unambiguous or nothing.** A heuristic code is returned only when it beats every other value
///   by the table's margin (150); ties and lists of three or more same-shape values give nothing,
///   and so does a subject with a promo or sale phrase.
///   It is `Likely` at score 600 or more, `Possible` below, never `Certain`, and its score never
///   reaches 1000. A message that also holds a look-alike digit run caps it at `Possible`.
/// - **Refused, never repaired.** A run touching a letter or digit of a spaced script, a run
///   touching an invisible or combining character, a Hangul jamo, a digit of another script or a
///   listed digit look-alike (`48\u{200D}2913`, `48291๐`, `48291丨`), a run with characters
///   folded from look-alikes (mathematical digits, superscripts) and a run whose letters all read
///   as digits (`4829l3`) are no candidates.
/// - **Only the message's own content.** Nothing below a forward marker (the content pipeline's,
///   or a forward marker line of the text when the pipeline marked none), in the footer, in a
///   quote, or inside a URL or address written in the text, with or without a scheme.
/// - **Purpose** from the nearest purpose phrase within 120 characters of the code or in the
///   other part; a transaction phrase always wins. **Expiry** from a validity phrase with a number
///   and a unit near the code.
#[derive(Debug, Clone, Copy, Default)]
pub struct CodeExtractor;

impl CodeExtractor {
    /// The extractor with the embedded table.
    pub fn new() -> Self {
        Self
    }

    /// The extractor, after checking that the embedded table parses. Fails with
    /// [`ExtractError::Data`] naming the table rule otherwise; a test keeps that from shipping.
    pub fn try_new() -> Result<Self, ExtractError> {
        data::embedded().map(|_| Self).map_err(ExtractError::Data)
    }
}

impl Extractor for CodeExtractor {
    fn id(&self) -> &'static str {
        ID
    }

    /// `<ALGORITHM>+<first 12 hex characters of BLAKE3(data/code.toml)>+<embedded lexicon
    /// version>`; the table part is `unreadable` if the embedded table failed to parse, the lexicon
    /// part `unavailable` if the embedded lexicon failed to build.
    fn version(&self) -> String {
        let table = data::embedded().map_or("unreadable", |d| d.hash.as_str());
        let lexicon = Lexicon::embedded().map_or("unavailable", Lexicon::version);
        format!("{ALGORITHM}+{table}+{lexicon}")
    }

    fn extract(&self, input: &Prepared<'_>) -> Vec<Entity> {
        data::embedded()
            .ok()
            .and_then(|data| extract::run(data, input, &mut extract::Log::off()))
            .into_iter()
            .collect()
    }

    /// The source that answered, or the gates, every candidate with its position, score,
    /// skeleton and nearest keyword (named after the hard negative that zeroed it, or
    /// `candidate`), the refused runs, the ranked values, the outcome, and the purpose and expiry
    /// phrases. Never a value, host or text of the message.
    fn explain(&self, input: &Prepared<'_>) -> Vec<Explanation> {
        let Ok(data) = data::embedded() else {
            return vec![Explanation::rule("data_unreadable")];
        };
        let mut log = extract::Log::on();
        extract::run(data, input, &mut log);
        log.into_steps()
    }
}
