//! The date extractor of bento (id `dates`).
//!
//! [`DateExtractor`] finds absolute dates, with the time and time zone when they are written next
//! to them, in a message's own text: year-first numeric dates (`2027-03-05`), year-last numeric
//! dates whose order the separator, the numbers, a weekday, the message's other dates or its
//! language settle (`05.03.2027`, `03/05/2027`), dates with a month name of the lexicon
//! (`5 March 2027`, `March 5, 2027`, `5 марта 2027`) and CJK dates (`2027年3月5日`). A weekday
//! written next to a date must agree with it. Nothing relative ("tomorrow") and nothing without a
//! year is read, since there is no clock. The role (expiry, due) comes from the nearest lexicon
//! phrase. Month and weekday numbers, zones and grammar words live in `data/dates.toml`, whose
//! hash is part of the version.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

mod calendar;
mod data;
mod extract;
mod grammar;
mod part;

use std::sync::Arc;

use bento_extract::{Entity, Explanation, ExtractError, Extractor, Prepared};
use bento_lexicon::Lexicon;

/// The extractor's stable id.
pub const ID: &str = "dates";

/// The algorithm number, the first part of [`Extractor::version`]; raised whenever a rule changes
/// the output for some input.
pub const ALGORITHM: u32 = 2;

/// Most entities one message gives.
pub const MAX_ENTITIES: usize = extract::MAX_ENTITIES;

/// Most dates examined per message, subject first; the rest are not looked at.
pub const MAX_CANDIDATES: usize = extract::MAX_CANDIDATES;

/// Score of a date with a role ([`Confidence::Likely`](bento_extract::Confidence)).
pub const SCORE_ROLE: u16 = extract::SCORE_ROLE;

/// Score of a date without a role ([`Confidence::Possible`](bento_extract::Confidence)).
pub const SCORE_PLAIN: u16 = extract::SCORE_PLAIN;

/// The earliest year read.
pub const MIN_YEAR: u16 = calendar::MIN_YEAR;

/// The latest year read.
pub const MAX_YEAR: u16 = calendar::MAX_YEAR;

/// Finds dates and times.
///
/// Guarantees, on top of the [`Extractor`] contract:
///
/// - **Only [`EntityValue::DateTime`](bento_extract::EntityValue::DateTime), at most
///   [`MAX_ENTITIES`]**, highest score first, then subject before body and in text order; at most
///   one per date, time and zone. The date exists in the proleptic Gregorian calendar and its
///   year is between [`MIN_YEAR`] and [`MAX_YEAR`]; `time` is set only when a time is written
///   next to the date, `zone` only when a zone is written right after that time. Provenance
///   `Subject` or `Text`, location the range covering the date and its time and zone as written;
///   every entity passes [`verify_entities`](bento_extract::verify_entities).
/// - **A year is required, and nothing relative.** `5 March`, `05.03`, `March 2027`, weekdays
///   alone and words such as "tomorrow" give nothing; two-digit years give nothing.
/// - **Numeric order is settled or refused.** Year first is year, month, day. Year last with `.`
///   is day, month, year. Year last with `/` or `-` is read in the only order that gives a valid
///   date, or the order that agrees with a weekday next to it, or the order the message's other
///   such dates show, or day first when the language guess writes dates day first only (Russian,
///   German, French, Spanish, Italian, Portuguese, Polish, Turkish, Dutch, Ukrainian); otherwise
///   (`03/04/2027` in English with no hint) it gives nothing.
/// - **Weekday consistency.** A weekday of the lexicon right before or after a date must be the
///   date's weekday, else the date gives nothing.
/// - **Times and zones only as written.** A time (`14:30`, `9:05:10`, `2:30 pm`, `2 pm`) right
///   after the date, past spaces, punctuation, a weekday and the table's connector words ("at",
///   "в", "um") within 24 characters on the same line, or right before it; a zone of the table in
///   capitals (`UTC`, `UTC+3`, `CET`, `MSK`), an alias (`мск`), `Z`, or a bare offset (`+0300`)
///   right after that time.
/// - **Only the message's own text.** Nothing below a forward marker (flagged, or a forward marker
///   line of the text), in the footer (flagged, or after the first footer phrase when nothing is
///   flagged), quoted, in a reply attribution line ("…wrote:"), or inside a URL written in the
///   text; nothing right after a reference or phone phrase.
/// - **Boundaries.** A numeric date touching a letter or digit of a spaced script, a path,
///   reference or query mark, or digits across `.`, `,`, `:` or a dash (versions, IP addresses,
///   phone numbers, identifiers) gives nothing, except a dash between two dates. A date with a
///   digit folded from a look-alike is refused; full-width digits are read.
/// - **Role.** The nearest `validity` phrase ("valid until", "действителен до") or `amount_due`
///   phrase ("оплатить до", "zahlbar bis") ending at most 24 characters before the date with no
///   digit between gives `Expiry` or `Due`, confidence `Likely` and [`SCORE_ROLE`]; otherwise
///   `Unknown`, `Possible` and [`SCORE_PLAIN`]. The lexicon has no departure, arrival, check-in,
///   check-out, delivery or event phrases yet, so those roles are never given.
/// - `explain` carries rule names, positions, scores, skeletons (`ddxddxdddd`) and table phrases,
///   never a date or text of the message.
#[derive(Debug, Clone)]
pub struct DateExtractor {
    data: Arc<data::Data>,
    version: String,
}

impl DateExtractor {
    /// The extractor with the embedded table, for `lexicon`. Run it on [`Prepared`] inputs built
    /// with the same lexicon. Fails only if the embedded table broke a rule, naming the rule.
    pub fn new(lexicon: &Lexicon) -> Result<Self, ExtractError> {
        Ok(Self::build(data::embedded()?, lexicon))
    }

    /// The extractor for [`Lexicon::embedded`]. Fails with [`ExtractError::Unavailable`] when the
    /// embedded lexicon does not compile, and as [`DateExtractor::new`] otherwise.
    pub fn embedded() -> Result<Self, ExtractError> {
        let lexicon = Lexicon::embedded().map_err(|_| ExtractError::Unavailable)?;
        Self::new(lexicon)
    }

    /// The extractor with another table in the `dates.toml` format, for tests. Its version
    /// carries that table's hash. Fails with [`ExtractError::Data`] naming the broken rule, never
    /// table or message content.
    pub fn with_table(toml: &str, lexicon: &Lexicon) -> Result<Self, ExtractError> {
        Ok(Self::build(Arc::new(data::Data::parse(toml)?), lexicon))
    }

    fn build(data: Arc<data::Data>, lexicon: &Lexicon) -> Self {
        let version = format!("{ALGORITHM}+{}+{}", data.hash, lexicon.version());
        Self { data, version }
    }
}

impl Extractor for DateExtractor {
    fn id(&self) -> &'static str {
        ID
    }

    /// `<ALGORITHM>+<first 12 hex characters of BLAKE3(dates.toml)>+<lexicon version>`.
    fn version(&self) -> String {
        self.version.clone()
    }

    fn extract(&self, input: &Prepared<'_>) -> Vec<Entity> {
        extract::run(&self.data, input, &mut extract::Log::off())
    }

    /// Per date: its form (`year_first`, `numeric`, `month_name`, `cjk`), why it gives nothing
    /// (`year_range`, `boundary`, `invalid_date`, `ambiguous_form`, `confusable`, `forwarded`,
    /// `footer`, `quoted`, `attribution`, `in_url`, `negative`, `weekday_mismatch`,
    /// `ambiguous_order`), `weekday_match`, `time`, `zone`, the `role` phrase with its distance,
    /// each `chosen` entity with its score, `duplicate` and `entities_capped`;
    /// `candidates_capped` when the cap is hit.
    fn explain(&self, input: &Prepared<'_>) -> Vec<Explanation> {
        let mut log = extract::Log::on();
        extract::run(&self.data, input, &mut log);
        log.into_steps()
    }
}

#[cfg(test)]
mod tests;
