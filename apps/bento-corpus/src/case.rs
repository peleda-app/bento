use bento_input::MessageInput;
use serde::{Deserialize, Serialize};

/// One corpus case: an invented message as bento sees it, and what a careful human wants bento
/// to say about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case {
    /// Unique id across the corpus: lowercase ASCII letters, digits and `-`.
    pub id: String,
    /// The language of the message text (`en`, `ru`, ...).
    pub lang: String,
    /// The template family the case was written from (`account`, `delivery`, `adversarial`,
    /// `holtmail`, ...).
    pub family: String,
    /// The template the case was generated from (`account.otp/heading`), or the source file of
    /// an imported case.
    pub template: String,
    /// The template is marked hard: a careful human's label, where it is unclear whether bento
    /// should find the value.
    pub hard: bool,
    /// The hard-negative family when the case is built to look like something it is not
    /// (`promo_code`, `card_tail`, `unaligned`, ...).
    pub negative: Option<String>,
    /// The SECURITY threat tag (`K1` to `K7`) of an adversarial case.
    pub adversarial: Option<String>,
    /// The message.
    pub input: MessageInput,
    /// The expected result.
    pub labels: Labels,
}

/// The expected result of one case.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Labels {
    /// The primary class id (`account.otp`), `unknown` when nothing qualifies.
    pub primary: String,
    /// Secondary class ids, at most three, never the primary.
    pub secondary: Vec<String>,
    /// The one-time code bento should give, if any.
    pub code: Option<CodeLabel>,
    /// The security link (at most one) and action links bento should give.
    pub links: Vec<LinkLabel>,
    /// Tracking numbers.
    pub tracking: Vec<TrackingLabel>,
    /// Order, booking, ticket and invoice references.
    pub refs: Vec<RefLabel>,
    /// Amounts with a role.
    pub amounts: Vec<AmountLabel>,
    /// Dates with a role.
    pub dates: Vec<DateLabel>,
    /// bento should find an unsubscribe entity.
    pub unsubscribe: bool,
    /// The message claims a brand its aligned domain does not belong to.
    pub impersonation: bool,
    /// The event proposals `bento-events` should give, in its order; `None` when the case does not
    /// label events, `Some` of an empty list when it should give none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub events: Option<Vec<EventLabel>>,
    /// The `Withheld` name the planner should give (`untrusted`, `spam`, `impersonation`, ...).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub events_withheld: Option<String>,
    /// What `bento-contacts::read_signature` should give; `None` when not labelled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature: Option<SignatureLabel>,
}

/// One expected event proposal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventLabel {
    /// `EventKind` serde name (`meeting`, `flight`, ...).
    pub kind: String,
    /// `Change` serde name; `None` means `add`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<String>,
    /// `Source` serde name (`invitation`, `reservation`, `text`).
    pub source: String,
    /// The local start: `YYYY-MM-DDTHH:MM` or `YYYY-MM-DD`.
    pub start: String,
    /// The local end in the same form, when one is expected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<String>,
    /// `utc`, `floating`, `all_day`, an offset `+01:00`, `abbr:<ABBR>` or a zone identifier.
    pub zone: String,
    /// `possible`, `likely` or `certain`.
    pub confidence: String,
    /// The expected confirmation code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmation: Option<String>,
    /// The expected place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    /// The expected title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// The expected signature hint.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignatureLabel {
    /// The expected role.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// The expected organization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub organization: Option<String>,
}

/// `EventKind` serde names.
pub const EVENT_KINDS: &[&str] = &[
    "meeting",
    "flight",
    "lodging",
    "train",
    "bus",
    "rental_car",
    "taxi",
    "event",
    "restaurant",
    "appointment",
];
/// `Change` serde names.
pub const EVENT_CHANGES: &[&str] = &["add", "update", "cancel"];
/// `Source` serde names.
pub const EVENT_SOURCES: &[&str] = &["invitation", "reservation", "text"];
/// `Withheld` serde names.
pub const EVENT_WITHHELD: &[&str] = &[
    "context",
    "input",
    "analysis",
    "untrusted",
    "spam",
    "impersonation",
];
/// Confidence serde names.
pub const CONFIDENCES: &[&str] = &["possible", "likely", "certain"];

/// An expected one-time code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodeLabel {
    /// The code as bento reports it: ASCII letters and digits, separators removed.
    pub value: String,
    /// The expected security grade: `verified`, `plausible` or `suspicious`.
    pub grade: String,
    /// The expected purpose (`sign_in`, `verify`, `transaction`, `reset`, `unknown`); `None`
    /// only for imported cases whose source did not label it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
}

/// An expected link entity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkLabel {
    /// The index of the link in `MessageInput::links`.
    pub link: u32,
    /// The action, as `LinkAction::name()` writes it (`password_reset`, `track`, ...).
    pub action: String,
    /// The expected grade of a security action; `None` for other actions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grade: Option<String>,
}

/// An expected tracking number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrackingLabel {
    /// The carrier id of `extract-parcel` (`ups`, `s10`, `russian_post`, ...).
    pub carrier: String,
    /// The compact uppercase number.
    pub number: String,
}

/// An expected reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RefLabel {
    /// `order`, `booking`, `ticket` or `invoice`.
    pub kind: String,
    /// The reference as written in the message.
    pub value: String,
}

/// An expected amount.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AmountLabel {
    /// The amount in the currency's minor units.
    pub minor: i64,
    /// The ISO 4217 code, uppercase.
    pub currency: String,
    /// The role, as `AmountRole` serializes it (`total`, `due`, `paid`, `refund`, `charge`,
    /// `balance`, `unknown`).
    pub role: String,
}

/// An expected date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DateLabel {
    /// The year.
    pub year: u16,
    /// The month, 1 to 12.
    pub month: u8,
    /// The day, 1 to 31.
    pub day: u8,
    /// Hour and minute, when written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<(u8, u8)>,
    /// The role, as `DateRole` serializes it (`departure`, `check_in`, `due`, ...).
    pub role: String,
}

/// Security grades a label may name.
pub const GRADES: &[&str] = &["verified", "plausible", "suspicious"];
/// Code purposes a label may name.
pub const PURPOSES: &[&str] = &["sign_in", "verify", "transaction", "reset", "unknown"];
/// Reference kinds a label may name.
pub const REF_KINDS: &[&str] = &["order", "booking", "ticket", "invoice"];
/// Amount roles a label may name.
pub const AMOUNT_ROLES: &[&str] = &[
    "total", "due", "paid", "refund", "charge", "balance", "unknown",
];
/// Date roles a label may name.
pub const DATE_ROLES: &[&str] = &[
    "departure",
    "arrival",
    "check_in",
    "check_out",
    "delivery",
    "due",
    "expiry",
    "event",
    "unknown",
];
/// Carrier ids of `extract-parcel` a label may name.
pub const CARRIERS: &[&str] = &["s10", "ups", "usps", "fedex", "dhl_express", "russian_post"];
/// Adversarial tags a case may carry.
pub const ADVERSARIAL_TAGS: &[&str] = &["K1", "K2", "K3", "K4", "K5", "K6", "K7"];
