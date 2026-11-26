//! The amount extractor of bento (id `money`).
//!
//! [`MoneyExtractor`] finds amounts of money written with a currency in a message's own text: a
//! symbol or an ISO 4217 code next to the digits, or a currency word of the lexicon after them.
//! Separators are read the way the amount's shape, the currency's minor units, the message's
//! other amounts or its language guess settle them, and an amount they do not settle gives
//! nothing. The role (total, due, paid, charge, refund) comes from the nearest lexicon phrase.
//! Amounts are display aids only: never graded, never summed, never used to escalate.
//! Currencies, symbols and minor units live in `data/currencies.toml`, context rules in
//! `data/context.toml`; both hashes are part of the version.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

mod data;
mod extract;
mod number;
mod part;

use std::sync::Arc;

use bento_extract::{Entity, Explanation, ExtractError, Extractor, Prepared};
use bento_lexicon::Lexicon;

/// The extractor's stable id.
pub const ID: &str = "money";

/// The algorithm number, the first part of [`Extractor::version`]; raised whenever a rule changes
/// the output for some input.
pub const ALGORITHM: u32 = 2;

/// Most entities one message gives.
pub const MAX_ENTITIES: usize = extract::MAX_ENTITIES;

/// Most number runs examined per message, subject first; the rest of the text is not looked at.
pub const MAX_CANDIDATES: usize = extract::MAX_CANDIDATES;

/// Score of an amount with a role ([`Confidence::Likely`](bento_extract::Confidence)).
pub const SCORE_ROLE: u16 = extract::SCORE_ROLE;

/// Score of an amount without a role ([`Confidence::Possible`](bento_extract::Confidence)).
pub const SCORE_PLAIN: u16 = extract::SCORE_PLAIN;

/// Finds amounts of money.
///
/// Guarantees, on top of the [`Extractor`] contract:
///
/// - **Only [`EntityValue::Amount`](bento_extract::EntityValue::Amount), at most
///   [`MAX_ENTITIES`]**, highest score first, then subject before body and in text order; at
///   most one per amount and currency. `minor` is in the currency's minor units (negative only
///   for a minus sign written right before the amount after a space, an opening bracket, a colon
///   or the start), `currency` an upper-case ISO 4217 code from the table. Provenance `Subject` or `Text`, location the range covering the sign, the
///   currency marker and the digits as written; every entity passes
///   [`verify_entities`](bento_extract::verify_entities).
/// - **A currency is required.** A symbol or abbreviation of the table, or an ISO code of the
///   table written in capitals, right before or after the digits with at most one space between
///   (CJK symbols such as `円` only right after the digits), or a lexicon currency word the table
///   maps, after the digits. Markers that name different currencies give nothing; a symbol the
///   table says names no currency in the message's language (`$` in Spanish) gives nothing.
///   Numbers without a currency (prices, order numbers, phone numbers, versions, years) give
///   nothing.
/// - **Separators are settled or refused.** Two kinds of separators, a repeated one, a space or
///   an apostrophe settle by shape; a single `.` or `,` before as many digits as the currency's
///   minor units is a fraction; a single `.` or `,` before three digits is a digit group only for
///   a currency without minor units, or when the message's other amounts (all showing the same
///   decimal separator) or else its language guess say so, and gives nothing otherwise
///   (`1,234 €` with no hint). Digit groups are 3 digits after a first group of 1 to 3 (Indian
///   groups of 2 for INR).
/// - **Only the message's own text.** Nothing below a forward marker (flagged, or a forward marker
///   line of the text), in the footer (flagged, or after the first footer phrase when nothing is
///   flagged), quoted, or inside a URL written in the text.
/// - **Boundaries.** Nothing touching a letter or digit of a spaced script, digits across `.`,
///   `,`, `:`, `/`, `'` or a dash (ranges, times, dates, versions, IP addresses), a dash glued to
///   more text after it, a `%`, or a leading `+`, `#`, `№`, `@`, `_`, `=`, `&`, `/`, `\`; nothing
///   right after a reference or phone phrase. A run with a digit folded from a look-alike (mathematical digits) is refused;
///   full-width digits are read.
/// - **Role.** The nearest `amount_refund`, `amount_due` or `amount_total` phrase ending at most
///   32 characters before the amount (with no other amount between; in the block before only
///   across nothing but punctuation) or starting at most 24 characters after it in the same block
///   gives `Refund`, `Due`, `Paid` or `Charge` (the `amount_total` phrases the context table
///   lists) or `Total`, confidence `Likely` and [`SCORE_ROLE`]; otherwise `Unknown`, `Possible`
///   and [`SCORE_PLAIN`].
/// - `explain` carries rule names, positions, scores, skeletons (`dxddd`) and table phrases
///   (symbols, ISO codes, lexicon words), never an amount or text of the message.
#[derive(Debug, Clone)]
pub struct MoneyExtractor {
    data: Arc<data::Data>,
    version: String,
}

impl MoneyExtractor {
    /// The extractor with the embedded tables, for `lexicon`. Run it on [`Prepared`] inputs built
    /// with the same lexicon. Fails only if an embedded table broke a rule, naming the rule.
    pub fn new(lexicon: &Lexicon) -> Result<Self, ExtractError> {
        Ok(Self::build(data::embedded()?, lexicon))
    }

    /// The extractor for [`Lexicon::embedded`]. Fails with [`ExtractError::Unavailable`] when the
    /// embedded lexicon does not compile, and as [`MoneyExtractor::new`] otherwise.
    pub fn embedded() -> Result<Self, ExtractError> {
        let lexicon = Lexicon::embedded().map_err(|_| ExtractError::Unavailable)?;
        Self::new(lexicon)
    }

    /// The extractor with other tables in the `currencies.toml` and `context.toml` formats, for
    /// tests. Its version carries their hash. Fails with [`ExtractError::Data`] naming the broken
    /// rule, never table or message content.
    pub fn with_tables(
        currencies: &str,
        context: &str,
        lexicon: &Lexicon,
    ) -> Result<Self, ExtractError> {
        Ok(Self::build(
            Arc::new(data::Data::parse(currencies, context)?),
            lexicon,
        ))
    }

    fn build(data: Arc<data::Data>, lexicon: &Lexicon) -> Self {
        let version = format!("{ALGORITHM}+{}+{}", data.hash, lexicon.version());
        Self { data, version }
    }
}

impl Extractor for MoneyExtractor {
    fn id(&self) -> &'static str {
        ID
    }

    /// `<ALGORITHM>+<first 12 hex characters of BLAKE3 over both tables>+<lexicon version>`.
    fn version(&self) -> String {
        self.version.clone()
    }

    fn extract(&self, input: &Prepared<'_>) -> Vec<Entity> {
        extract::run(&self.data, input, &mut extract::Log::off())
    }

    /// Per number run: why it is no amount (`no_currency`, `symbol_language`,
    /// `currency_conflict`, `boundary`, `confusable`, `forwarded`, `footer`, `quoted`, `in_url`,
    /// `negative`, `too_long`, or a separator rule such as `ambiguous_separator`), or `amount`
    /// with its first currency marker; the `role` phrase with its distance; each `chosen` entity
    /// with its score, `duplicate` and `entities_capped`; `candidates_capped` when the run cap is
    /// hit.
    fn explain(&self, input: &Prepared<'_>) -> Vec<Explanation> {
        let mut log = extract::Log::on();
        extract::run(&self.data, input, &mut log);
        log.into_steps()
    }
}

#[cfg(test)]
mod tests;
