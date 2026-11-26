//! The reference extractor of bento (id `refs`).
//!
//! [`RefsExtractor`] finds order numbers, booking references (airline record locators and other
//! booking numbers), 13-digit e-ticket numbers and invoice numbers written after their prefixes
//! (lexicon concepts `order_ref`, `booking_ref`, `ticket_ref`, `invoice_ref`) in a message's own
//! text and subject. A value must follow its prefix within a few tokens, have its kind's shape,
//! and not be a phone number, date, amount, tracking number, promo code or one-time code. Values
//! from text are `Likely` at best, never `Certain`. Weights, limits and the record locator stop
//! words live in `data/refs.toml`, whose hash is part of the version.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

mod data;
mod extract;
mod scan;

use std::sync::Arc;

use bento_extract::{Entity, Explanation, ExtractError, Extractor, Prepared};
use bento_lexicon::Lexicon;

/// The extractor's stable id.
pub const ID: &str = "refs";

/// The algorithm number, the first part of [`Extractor::version`]; raised whenever a rule changes
/// the output for some input. Algorithm 2: a forward marker line of the text ends own text when
/// the content pipeline flagged no block as forwarded.
pub const ALGORITHM: u32 = 2;

/// Most entities of one kind one message gives (the table may set fewer).
pub const MAX_PER_KIND: usize = data::MAX_PER_KIND;

/// Most prefixes examined per message, subject and body together; later ones are not read.
pub const MAX_ANCHORS: usize = extract::MAX_ANCHORS;

/// Finds order numbers, booking references, e-ticket numbers and invoice numbers in text.
///
/// Guarantees, on top of the [`Extractor`] contract:
///
/// - **Only `OrderRef`, `BookingRef`, `TicketNumber` and `InvoiceRef`**, in that order of kinds,
///   highest score first within a kind, then subject before body, then text order; at most
///   [`MAX_PER_KIND`] distinct values per kind, each from its own prefix. Provenance
///   [`Text`](bento_extract::Provenance::Text) with a block location, or
///   [`Subject`](bento_extract::Provenance::Subject) with a subject location, covering the
///   value as written; every entity passes
///   [`verify_entities`](bento_extract::verify_entities).
/// - **Prefix first.** A value counts only after a phrase of `order_ref`, `booking_ref`,
///   `ticket_ref` or `invoice_ref` (never the umbrella `reference`), as one of the first
///   `window_tokens` (3) tokens after it, gaps (`:`, `#`, `№`, `.`, spaces, brackets, quotes, a
///   lone dash) not counting; punctuation such as `,`, `/`, `?`, `+` or a currency sign ends the
///   search. A prefix that ends its block may take the first value of the next block (a two-cell
///   table row) at a lower score.
/// - **Only the message's own text.** Prefixes and values in blocks below a forward marker, in
///   the footer or quoted, and inside a URL written in the text, are not read. When the content
///   pipeline flagged no block as forwarded, nothing at or after the first forward marker line of
///   the text (`Lexicon::forward_marker_line`, such as `-----Original Message-----`) is read
///   either, one-time code keywords included.
/// - **Shapes.** Order and invoice numbers and other booking numbers: 4 to 24 characters of ASCII
///   capitals, digits and inner hyphens with at least one digit. Booking references of the
///   airline record locator shape (6 characters of `A-Z` and `2-9`, at least one letter) get the
///   scheme `Pnr` unless they are a stop word of the table; other booking values get `Generic`.
///   E-ticket numbers: 13 digits, whole or as `ddd-dddddddddd` or `ddd dddddddddd`, airline
///   prefix other than `000`, reported as the 13 digits. Look-alike characters (mathematical
///   digits, letters of other scripts) are refused, never repaired; full-width forms are read as
///   ASCII.
/// - **Hard negatives**, each a named rule: a `phone`, `tracking`, `otp_keyword`, `promo`,
///   `card_tail`, money or amount, month or weekday, `parcel_negative` or other prefix phrase
///   between the prefix and the value; a `+` before the value; digits joined across `.`, `,`,
///   `/`, `:` or `-` (prices, dates, times); a currency next to it; a date shape (`2027-03-14`) or
///   a short number next to a month name; a further digit group after one space; a booking value
///   equal to the value after a one-time code keyword of the message.
/// - **Never `Certain`.** The score is the table's `same_block` or `subject` weight (750,
///   `Likely`) or `next_block` (450, `Possible`), lowered for a prefix found only in a draft
///   language (`draft_language`) and for a record locator without a digit (`letters_only`);
///   `Likely` from the table's `likely` (600) up.
/// - **Bounded.** At most [`MAX_ANCHORS`] prefixes are examined; reading after each is bounded by
///   the token window; work is linear in the input size.
/// - `version()` is `<ALGORITHM>+<first 12 hex characters of BLAKE3(refs.toml)>+<lexicon
///   version>`.
/// - `explain` carries rule names, positions, scores, skeletons (`AAdAdA`) and lexicon phrases,
///   never a value or text of the message.
#[derive(Debug, Clone)]
pub struct RefsExtractor {
    data: Arc<data::Data>,
    version: String,
}

impl RefsExtractor {
    /// The extractor with the embedded table, for `lexicon`. Run it on [`Prepared`] inputs built
    /// with the same lexicon. Fails only if the embedded table broke a rule, naming the rule.
    pub fn new(lexicon: &Lexicon) -> Result<Self, ExtractError> {
        Ok(Self::build(data::embedded()?, lexicon))
    }

    /// The extractor for [`Lexicon::embedded`]. Fails with [`ExtractError::Unavailable`] when the
    /// embedded lexicon does not compile, and as [`RefsExtractor::new`] otherwise.
    pub fn embedded() -> Result<Self, ExtractError> {
        let lexicon = Lexicon::embedded().map_err(|_| ExtractError::Unavailable)?;
        Self::new(lexicon)
    }

    /// The extractor with another table in the `refs.toml` format, for tests. Its version carries
    /// that table's hash. Fails with [`ExtractError::Data`] naming the broken rule, never table
    /// or message content.
    pub fn with_table(toml: &str, lexicon: &Lexicon) -> Result<Self, ExtractError> {
        Ok(Self::build(Arc::new(data::Data::parse(toml)?), lexicon))
    }

    fn build(data: Arc<data::Data>, lexicon: &Lexicon) -> Self {
        let version = format!("{ALGORITHM}+{}+{}", data.hash, lexicon.version());
        Self { data, version }
    }
}

impl Extractor for RefsExtractor {
    fn id(&self) -> &'static str {
        ID
    }

    /// `<ALGORITHM>+<first 12 hex characters of BLAKE3(refs.toml)>+<lexicon version>`.
    fn version(&self) -> String {
        self.version.clone()
    }

    fn extract(&self, input: &Prepared<'_>) -> Vec<Entity> {
        extract::run(&self.data, input, &mut extract::Log::off())
    }

    /// Per prefix: `anchor` with its phrase, or why it is not read (`forwarded`, `footer`,
    /// `quoted`, `in_url`) or found no value (`window`, `punctuation`, `end`); per value the rule
    /// that refused it with its skeleton (`in_url`, `phone`, `boundary`, `nearer_reference`,
    /// `tracking`, `otp_keyword`, `promo`, `card_tail`, `amount`, `date`, `negative`, `grouped`,
    /// `shape`, `length`, `stop_word`, `otp_echo`, `ticket_shape`, `confusable`, `unlocatable`,
    /// `unverifiable`); `duplicate`, `kind_capped` and each `chosen` entity with its score;
    /// `anchors_capped` when the cap is hit.
    fn explain(&self, input: &Prepared<'_>) -> Vec<Explanation> {
        let mut log = extract::Log::on();
        extract::run(&self.data, input, &mut log);
        log.into_steps()
    }
}

#[cfg(test)]
mod tests;
