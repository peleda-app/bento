//! The parcel tracking extractor of bento (id `parcel`).
//!
//! [`ParcelExtractor`] finds the tracking numbers of UPU S10 items, UPS, USPS, FedEx, DHL Express
//! and Russian Post in a message's own body text. A number counts only when it fits a carrier
//! pattern exactly, its check digit is right, and there is evidence for it: a tracking phrase next
//! to it, a carrier word next to it, a link labelled for tracking whose target holds it, or an
//! aligned sender on the carrier's domain. Shared tracking and negative words come from the
//! lexicon; patterns, carrier words, sender domains, scores and tracking URL templates live in
//! `data/carriers.toml`, whose hash is part of the version.
//!
//! Ported from Holtmail `crates/insight-parcel`.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

mod check;
mod data;
mod extract;

use std::sync::Arc;

use bento_extract::{Entity, Explanation, ExtractError, Extractor, Prepared};
use bento_lexicon::Lexicon;

pub use check::check_digit;

/// The extractor's stable id.
pub const ID: &str = "parcel";

/// The algorithm number, the first part of [`Extractor::version`]; raised whenever a rule changes
/// the output for some input. Algorithm 2: a forward marker line of the text ends own text when
/// the content pipeline flagged no block as forwarded.
pub const ALGORITHM: u32 = 2;

/// Most entities one message gives.
pub const MAX_ENTITIES: usize = extract::MAX_ENTITIES;

/// Most shape-matching candidates examined per message; the rest of the text is not looked at.
pub const MAX_CANDIDATES: usize = extract::MAX_CANDIDATES;

/// Finds parcel tracking numbers.
///
/// Guarantees, on top of the [`Extractor`] contract:
///
/// - **Only [`EntityValue::Tracking`](bento_extract::EntityValue::Tracking), at most
///   [`MAX_ENTITIES`]**, highest score first, then in text order; at most one per carrier and
///   number. Provenance [`Text`](bento_extract::Provenance::Text), location the body block
///   range covering the number as written (spaces inside a grouping included), so
///   [`verify_entities`](bento_extract::verify_entities) holds for every entity.
/// - **Only the message's own body text.** Nothing from the subject, from a block below a forward
///   marker, in the footer or quoted, or from inside a URL written in the text. When the content
///   pipeline flagged no block as forwarded, nothing at or after the first forward marker line of
///   the text (`Lexicon::forward_marker_line`, such as `-----Original Message-----`) either: no
///   number, tracking phrase, carrier word or negative there, and no link in the marker's block
///   or a later one. Link targets are evidence only, never the source of a number.
/// - **Exact shapes.** The number fits a carrier pattern exactly in compact uppercase form, single
///   spaces inside a grouping removed (`1Z 999 AA1 01 2345 6784` reads `1Z999AA10123456784`). A
///   number that is part of a longer run is no candidate: another digit group joined by one space,
///   digits across `-`, `/`, `.`, `,`, `+` or a dash, a leading `+`, a bracket right before it, or
///   a letter or digit of a spaced script next to it. Characters folded from look-alikes
///   (mathematical digits, circled digits) are refused; full-width forms are read as ASCII.
/// - **Check digit required.** A number whose check digit is wrong gives nothing.
/// - **Evidence required.** A `tracking` phrase or one of the carrier's own words within the
///   table's keyword window (64 characters), or a link outside the footer and forwarded content
///   whose target holds the number and whose label holds a `link_track` or `tracking` phrase or a
///   carrier word, gives the table's `keyword` score (850); a `From` domain equal to or under one
///   of the carrier's sender domains, when the DMARC-aligned domain covers that `From` domain,
///   gives `host` (900); both give `keyword_and_host` (950). Nothing else gives an entity.
/// - **Negatives win when closer.** A `parcel_negative`, `phone`, `order_ref` or `invoice_ref`
///   phrase ending within the negative window (24 characters) before the number drops it, unless a
///   tracking phrase or carrier word before the number is at most as far away.
/// - **Unambiguous.** When one number at one place fits several carriers, the one with an aligned
///   sender domain is kept, else the one with its own word nearby; a tie gives nothing.
/// - Confidence [`Likely`](bento_extract::Confidence::Likely) at the table's `likely`
///   score (700) or more, else [`Possible`](bento_extract::Confidence::Possible).
/// - **`track_url` only from the table's https template**, so its host never comes from mail;
///   S10 numbers pick the template by their country suffix, and `None` when there is none.
/// - `explain` carries rule names, positions, scores, skeletons (`AAdddddddddAA`) and table
///   phrases, never a number, host, URL or text of the message.
#[derive(Debug, Clone)]
pub struct ParcelExtractor {
    data: Arc<data::Data>,
    version: String,
}

impl ParcelExtractor {
    /// The extractor with the embedded carrier table, for `lexicon`. Its version names the
    /// algorithm, the table hash and the lexicon version. Run it on [`Prepared`] inputs built with
    /// the same lexicon. Fails only if the embedded table broke a rule, naming the rule.
    pub fn new(lexicon: &Lexicon) -> Result<Self, ExtractError> {
        Ok(Self::build(data::embedded()?, lexicon))
    }

    /// The extractor for [`Lexicon::embedded`]. Fails with [`ExtractError::Unavailable`] when the
    /// embedded lexicon does not compile, and as [`ParcelExtractor::new`] otherwise.
    pub fn embedded() -> Result<Self, ExtractError> {
        let lexicon = Lexicon::embedded().map_err(|_| ExtractError::Unavailable)?;
        Self::new(lexicon)
    }

    /// The extractor with another table in the `carriers.toml` format, for tests with invented
    /// sender domains and carriers. Its version carries that table's hash. Fails with
    /// [`ExtractError::Data`] naming the broken rule, never table or message content.
    pub fn with_table(toml: &str, lexicon: &Lexicon) -> Result<Self, ExtractError> {
        Ok(Self::build(Arc::new(data::Data::parse(toml)?), lexicon))
    }

    fn build(data: Arc<data::Data>, lexicon: &Lexicon) -> Self {
        let version = format!("{ALGORITHM}+{}+{}", data.hash, lexicon.version());
        Self { data, version }
    }
}

impl Extractor for ParcelExtractor {
    fn id(&self) -> &'static str {
        ID
    }

    /// `<ALGORITHM>+<first 12 hex characters of BLAKE3(carriers.toml)>+<lexicon version>`.
    fn version(&self) -> String {
        self.version.clone()
    }

    fn extract(&self, input: &Prepared<'_>) -> Vec<Entity> {
        extract::run(&self.data, input, &mut extract::Log::off())
    }

    /// Per candidate: the `pattern` it fits, `boundary` and `confusable` refusals, whether the
    /// `check_digit` holds (score 1 or 0), the `forwarded`, `footer`, `quoted`, `in_url` and
    /// `negative` rules that drop it, the nearest `keyword` (score = distance), `link` and
    /// `host_hint` evidence, `no_evidence`, `ambiguous` numbers and each `chosen` entity with its
    /// score; `candidates_capped` and `entities_capped` when a cap is hit.
    fn explain(&self, input: &Prepared<'_>) -> Vec<Explanation> {
        let mut log = extract::Log::on();
        extract::run(&self.data, input, &mut log);
        log.into_steps()
    }
}
