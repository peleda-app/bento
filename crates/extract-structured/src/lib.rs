//! The structured facts extractor of bento (id `structured`).
//!
//! [`StructuredExtractor`] maps the closed typed schema.org subset that `rinse-mail` read
//! inside its sandbox ([`bento_input::StructuredHint`]) to entities: orders to order
//! numbers and totals, invoices to invoice numbers, amounts due and due dates, parcel deliveries
//! to tracking numbers, reservations to booking references and start dates, and potential actions
//! to links. It parses nothing. Anyone can write JSON-LD, so an entity is `Certain` only when the
//! sender is DMARC-aligned; otherwise it is `Likely` and carries the evidence
//! `unaligned_structured`. Scores and parcel carrier names live in `data/structured.toml`, whose
//! hash is part of the version.
//!
//! Ported from Holtmail `crates/insight-schemaorg` and the insight layer's `insight-structured`.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

mod data;
mod extract;

use std::sync::Arc;

use bento_extract::{Entity, Explanation, ExtractError, Extractor, Prepared};

/// The extractor's stable id.
pub const ID: &str = "structured";

/// The algorithm number, the first part of [`Extractor::version`]; raised whenever a rule changes
/// the output for some input.
pub const ALGORITHM: u32 = 2;

/// The carrier id of a structured parcel without a usable carrier name.
pub const UNKNOWN_CARRIER: &str = data::UNKNOWN;

/// The time zone every structured date is reported in.
pub const ZONE: &str = extract::ZONE;

/// Maps typed structured facts to entities.
///
/// Guarantees, on top of the [`Extractor`] contract:
///
/// - **Only structured facts.** Entities come from `input.structured` and, for actions, the link
///   the action points at; no text is read. Provenance is
///   [`Structured`](bento_extract::Provenance::Structured); the location is
///   `Location::Structured { index }` of the hint, or `Location::Link { link }` for a link.
/// - **Nothing from forwarded data.** A hint below a forward marker gives nothing, and so does an
///   action whose link is below a forward marker.
/// - **Trust decides confidence.** An entity is
///   [`Certain`](bento_extract::Confidence::Certain) with the table's `certain` score (1000)
///   only when `SenderAuth::trust` is `Aligned`; otherwise it is
///   [`Likely`](bento_extract::Confidence::Likely) with the table's `likely` score (700) and
///   the evidence `unaligned_structured`. A link is also `Likely` when it sits in the footer
///   (`footer_link`), carries a content warning (`link_warning`), leads outside the aligned
///   domain (`foreign_destination`), or is a `Confirm` link without `https`
///   (`insecure_scheme`). Every entity carries the evidence `structured` and either
///   `aligned` or `unaligned_structured`.
/// - **Mapping.**
///   - `Order`: `OrderRef` from `number`; `Amount` with role `Total` from `total`.
///   - `Invoice`: `InvoiceRef` from `number`; `Amount` with role `Due` from `total`; `DateTime`
///     with role `Due` from `due`.
///   - `Parcel`: `Tracking` with the number in compact uppercase form (4 to 64 ASCII letters and
///     digits after removing spaces and hyphens), the carrier id from the table's names, else made
///     from the name's ASCII letters and digits, else [`UNKNOWN_CARRIER`]; `track_url` is always
///     `None`.
///   - `Reservation`: `BookingRef` from `reference` (uppercased where that keeps its folded form)
///     with the scheme of the kind (flight `Pnr`, lodging `Hotel`, train `Rail`, rental car `Car`,
///     event `Event`, others `Generic`); `DateTime` from `start` with the kind's role (departure,
///     check-in, event, or unknown for a rental car).
///   - `Action`: a `Link` entity on the action's link when that link has a target and a host:
///     `Confirm` → `Confirm` (a security action, graded by the runner), `Track` → `Track`,
///     `CheckIn` → `CheckIn`, `Save` → `WalletSave`, `View` → `ViewOrder`, `ManageBooking` or
///     `Track` when the message's own items imply exactly one of them, else nothing; `Rsvp` gives
///     nothing. A `Confirm` action on an image-only link or on a link whose visible text holds no
///     letter or digit gives nothing (image-only and unlabelled anchors are never security
///     entities). The destination repeats the link's host and warnings.
///   - `Pass`: nothing (passes are read by the classifier).
/// - **Exact values.** Identifiers are taken as written (trimmed), 1 to 64 characters, and
///   refused, never repaired, when they hold a digit of another script or a compatibility
///   character other than full-width forms and no-break spaces. Amounts are the given minor units
///   (negative amounts are refused). Dates are the Unix seconds read in UTC by integer
///   civil-from-days arithmetic, zone [`ZONE`], with the time left out when it is exactly
///   midnight (a bare date); years outside 1000 to 9999 are refused.
/// - **Bounded and unique.** At most 16 entities, in hint order (within a hint: identifier,
///   amount, date); an entity equal to an earlier one is dropped. Every entity passes
///   [`verify_entities`](bento_extract::verify_entities).
/// - `explain` carries rule names, hint and link positions, scores and skeletons of identifiers,
///   never a value, name, host or URL.
#[derive(Debug, Clone)]
pub struct StructuredExtractor {
    data: Arc<data::Data>,
    version: String,
}

impl StructuredExtractor {
    /// The extractor with the embedded table. Fails only if the embedded table broke a rule,
    /// naming the rule (a test keeps that from shipping).
    pub fn embedded() -> Result<Self, ExtractError> {
        Ok(Self::build(data::embedded()?))
    }

    /// The extractor with another table in the `structured.toml` format. Its version carries that
    /// table's hash. Fails with [`ExtractError::Data`] naming the broken rule, never table text.
    pub fn with_table(toml: &str) -> Result<Self, ExtractError> {
        Ok(Self::build(Arc::new(data::Data::parse(toml)?)))
    }

    fn build(data: Arc<data::Data>) -> Self {
        let version = format!("{ALGORITHM}+{}", data.hash);
        Self { data, version }
    }
}

impl Extractor for StructuredExtractor {
    fn id(&self) -> &'static str {
        ID
    }

    /// `<ALGORITHM>+<first 12 hex characters of BLAKE3(structured.toml)>`. The lexicon is not
    /// read, so its version is not part of it.
    fn version(&self) -> String {
        self.version.clone()
    }

    fn extract(&self, input: &Prepared<'_>) -> Vec<Entity> {
        extract::run(&self.data, input, &mut extract::Log::off())
    }

    /// Per hint: its kind (`order`, `invoice`, `parcel`, `reservation`, `action`) or
    /// `forwarded`, `pass_ignored`; refusals (`identifier_refused` with a skeleton,
    /// `amount_negative`, `date_range`, `link_unusable`, `link_forwarded`, `link_image_only`,
    /// `link_unlabelled`, `view_unmapped`, `rsvp_unmapped`, `duplicate`, `unverifiable`); each `chosen` entity with its location,
    /// score and identifier skeleton; `entities_capped` when the cap is hit.
    fn explain(&self, input: &Prepared<'_>) -> Vec<Explanation> {
        let mut log = extract::Log::on();
        extract::run(&self.data, input, &mut log);
        log.into_steps()
    }
}
