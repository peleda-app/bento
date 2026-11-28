//! The input of bento: what one message looks like after `rinse-mail` has parsed it behind
//! the sandbox walls and the insight layer has added the sender's trust.
//!
//! Every string here is display text that was already normalized upstream. [`verify`] checks the
//! caps and character rules again, so a bug in the code that fills a [`MessageInput`] cannot widen
//! what bento reads. Every extractor and classifier receives only verified input.

mod calendar;
mod signals;
mod verify;

pub use calendar::{
    CalendarDate, CalendarMethod, EventStatus, Invitation, LocalDateTime, MAX_INSTANT,
    MAX_RESERVATIONS, MAX_UID_BYTES, MAX_YEAR, MAX_ZONE_BYTES, MIN_INSTANT, MIN_YEAR, Organizer,
    ReservationFact, ReservationStatus, When, days_in_month,
};
pub use signals::{HeaderSignal, HeaderSignals};
pub use verify::{VerifyError, href_host, is_valid_domain, is_zone_identifier, verify};

use serde::{Deserialize, Serialize};

/// Most characters in the subject.
pub const MAX_SUBJECT_CHARS: usize = 1_000;
/// Most body blocks.
pub const MAX_BLOCKS: usize = 2_048;
/// Most bytes of body text over all blocks.
pub const MAX_TEXT_BYTES: usize = 256 * 1024;
/// Most bytes in one block.
pub const MAX_BLOCK_BYTES: usize = 64 * 1024;
/// Most links.
pub const MAX_LINKS: usize = 500;
/// Most bytes in a link target.
pub const MAX_URL_BYTES: usize = 4_096;
/// Most characters in a link text, an `aria-label` or a display name.
pub const MAX_LABEL_CHARS: usize = 800;
/// Most bytes in a domain or host name.
pub const MAX_DOMAIN_BYTES: usize = 253;
/// Most bytes in an email address.
pub const MAX_ADDRESS_BYTES: usize = 320;
/// Most domains with a trusted DKIM pass.
pub const MAX_DKIM_DOMAINS: usize = 8;
/// Most unsubscribe targets.
pub const MAX_UNSUBSCRIBE_TARGETS: usize = 4;
/// Most structured items.
pub const MAX_STRUCTURED: usize = 16;
/// Most machine-readable codes.
pub const MAX_MACHINE_CODES: usize = 2;
/// Most characters in a code, reference, number or other short identifier.
pub const MAX_IDENTIFIER_CHARS: usize = 64;
/// Most characters in a short name (merchant, provider, carrier, organization).
pub const MAX_NAME_CHARS: usize = 200;
/// Most block indices listed as followed by removed hidden content.
pub const MAX_HIDDEN_MARKS: usize = 64;
/// Most bytes in a language tag.
pub const MAX_LANGUAGE_TAG_BYTES: usize = 35;

/// One message as bento sees it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageInput {
    /// The subject: one line.
    pub subject: String,
    /// The visible body text in reading order.
    pub blocks: Vec<TextBlock>,
    /// Every link of the body, in document order.
    pub links: Vec<Link>,
    /// Which header signals are present.
    pub header: HeaderSignals,
    /// List and unsubscribe facts.
    pub list: ListInfo,
    /// Who the message says it is from. Nothing here is evidence of who sent it.
    pub sender: Sender,
    /// What authentication established about the sender.
    pub auth: SenderAuth,
    /// Typed structured data (schema.org subset and passes) found in the message.
    pub structured: Vec<StructuredHint>,
    /// Codes from machine-readable header fields.
    pub machine_codes: Vec<MachineCode>,
    /// What the content pipeline removed or noticed.
    pub findings: ContentFindings,
    /// Attachment counts.
    pub attachments: AttachmentSummary,
    /// A language hint (`Content-Language` or the account's language), lowercase BCP 47.
    pub locale_hint: Option<String>,
    /// The message arrived after the account's watermark: it is new mail, not backfill or resync.
    pub fresh: bool,
    /// The first event of the first calendar part, when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invitation: Option<Invitation>,
    /// Reservations with their times and places, at most [`MAX_RESERVATIONS`], in message order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reservations: Vec<ReservationFact>,
}

/// One block of visible body text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextBlock {
    /// The text. Line breaks and tabs are the only control characters allowed.
    pub text: String,
    /// What kind of block it is.
    pub role: BlockRole,
    /// Shown with emphasis: bold, large, letter-spaced or in a code-styled box.
    pub emphasis: bool,
    /// The only text on its visual line.
    pub alone: bool,
    /// After the first inline-forward marker: it belongs to a forwarded message.
    pub below_forward: bool,
    /// At or after the footer marker (unsubscribe text, copyright line).
    pub in_footer: bool,
}

/// The kind of a text block.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockRole {
    /// Ordinary text.
    #[default]
    Paragraph,
    /// A heading.
    Heading,
    /// An item of a list.
    ListItem,
    /// A table cell.
    TableCell,
    /// Quoted text of an earlier message.
    Quote,
    /// Preformatted text.
    Preformatted,
}

/// One link of the body.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    /// The target: an `http`, `https` or `mailto` URL in printable ASCII. `None` when the content
    /// pipeline removed it as unsafe or malformed.
    pub href: Option<String>,
    /// The host of `href`, a lowercase A-label; `None` for `mailto` and removed links.
    pub host: Option<String>,
    /// The visible text of the link: one line.
    pub text: String,
    /// The link holds only an image and `text` is that image's alternative text.
    pub text_is_alt: bool,
    /// The `aria-label`, when present: one line.
    pub aria_label: Option<String>,
    /// The index of the block the link sits in.
    pub block: Option<u32>,
    /// The link looks like a button.
    pub button_like: bool,
    /// At or after the footer marker.
    pub in_footer: bool,
    /// After the first inline-forward marker.
    pub below_forward: bool,
    /// Found as a bare URL in plain text rather than as an anchor.
    pub from_plain_text: bool,
    /// What the content pipeline noticed about the link.
    pub warnings: LinkWarnings,
}

/// Warnings the content pipeline attached to a link.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LinkWarnings {
    /// The host has a punycode label.
    pub punycode: bool,
    /// A label of the host mixes scripts.
    pub mixed_script: bool,
    /// The visible text names another host than the target.
    pub text_href_mismatch: bool,
    /// The host is an IP literal.
    pub ip_host: bool,
    /// The URL carries user information.
    pub userinfo: bool,
}

impl LinkWarnings {
    /// No warning is set.
    pub const fn is_clear(self) -> bool {
        !(self.punycode
            || self.mixed_script
            || self.text_href_mismatch
            || self.ip_host
            || self.userinfo)
    }
}

/// List and unsubscribe facts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListInfo {
    /// RFC 2369 `List-Unsubscribe` targets the content pipeline accepted, in header order.
    pub unsubscribe: Vec<UnsubscribeTarget>,
    /// `List-Unsubscribe-Post: List-Unsubscribe=One-Click` is present (RFC 8058).
    pub one_click: bool,
    /// Both `List-Unsubscribe` and `List-Unsubscribe-Post` are covered by a DKIM signature of a
    /// domain aligned with `From`, without `l=`, and neither field was prepended above the signed
    /// ones.
    pub one_click_covered: bool,
}

/// One unsubscribe target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnsubscribeTarget {
    /// An `https` URL.
    Https {
        /// The URL.
        url: String,
    },
    /// A `mailto` target with its checked parts.
    Mailto {
        /// The address.
        address: String,
        /// The `subject` field of the URI, when present: one line.
        subject: Option<String>,
    },
}

/// Who the message says it is from.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sender {
    /// The `From` address, lowercase domain; `None` when there are no or several `From`
    /// addresses.
    pub address: Option<String>,
    /// The display name: shown, never evidence.
    pub display_name: Option<String>,
    /// The domain of `address`, a lowercase A-label.
    pub domain: Option<String>,
    /// The registrable domain of `domain` under the Public Suffix List.
    pub registrable_domain: Option<String>,
    /// The registrable domain of the first `Reply-To` address.
    pub reply_to_domain: Option<String>,
    /// The registrable domain of the envelope sender.
    pub return_path_domain: Option<String>,
}

/// What authentication established about the sender.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SenderAuth {
    /// The trust state computed by the host.
    pub trust: Trust,
    /// Registrable domains with a DKIM pass the host trusts, lowercase A-labels.
    pub dkim_pass_domains: Vec<String>,
    /// A coarse spam verdict.
    pub spam: SpamBucket,
}

/// The trust state of the sender.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum Trust {
    /// DMARC passed for this registrable domain, or a trusted DKIM pass aligned with `From`.
    Aligned {
        /// The aligned registrable domain, a lowercase A-label.
        domain: String,
    },
    /// The message came through a known alias or forwarding service.
    Relayed {
        /// The service's registrable domain.
        provider: String,
    },
    /// A check ran and failed or did not align.
    Unverified,
    /// Nothing could be checked.
    #[default]
    Unknown,
}

impl Trust {
    /// The aligned domain, when the sender is aligned.
    pub fn aligned_domain(&self) -> Option<&str> {
        match self {
            Self::Aligned { domain } => Some(domain),
            _ => None,
        }
    }
}

/// A coarse spam verdict.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpamBucket {
    /// Accepted with a low score.
    Clean,
    /// Accepted or tagged with a middling score.
    Uncertain,
    /// Tagged, greylisted or scored high.
    Suspicious,
    /// No spam check ran.
    #[default]
    NotChecked,
}

/// One typed structured item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StructuredHint {
    /// The item.
    pub item: StructuredItem,
    /// The item sits below an inline-forward marker.
    pub below_forward: bool,
}

/// A typed structured item: a closed subset of schema.org and passes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum StructuredItem {
    /// `Order`.
    Order {
        /// `orderNumber`.
        number: Option<String>,
        /// `seller.name`.
        merchant: Option<String>,
        /// The total.
        total: Option<Money>,
    },
    /// `Invoice`.
    Invoice {
        /// `confirmationNumber` or `identifier`.
        number: Option<String>,
        /// `provider.name`.
        provider: Option<String>,
        /// `totalPaymentDue`.
        total: Option<Money>,
        /// `paymentDueDate`, Unix seconds.
        due: Option<i64>,
    },
    /// `ParcelDelivery`.
    Parcel {
        /// `carrier.name` or `provider.name`.
        carrier: Option<String>,
        /// `trackingNumber`.
        tracking_number: Option<String>,
    },
    /// A reservation.
    Reservation {
        /// Which kind.
        kind: ReservationKind,
        /// `reservationNumber`.
        reference: Option<String>,
        /// `provider.name`, `airline.name` or similar.
        provider: Option<String>,
        /// Start (departure, check-in, event start), Unix seconds.
        start: Option<i64>,
    },
    /// A potential action with its target.
    Action {
        /// Which action.
        kind: StructuredAction,
        /// The index of the link in [`MessageInput::links`] the action points at.
        link: u32,
    },
    /// A wallet pass.
    Pass {
        /// The pass style.
        kind: PassKind,
        /// `organizationName`.
        organization: Option<String>,
    },
}

/// A sum of money in minor units.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Money {
    /// The amount in the currency's minor units.
    pub minor: i64,
    /// The ISO 4217 code, uppercase.
    pub currency: String,
}

/// The kind of a reservation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReservationKind {
    /// `FlightReservation`.
    Flight,
    /// `LodgingReservation`.
    Lodging,
    /// `TrainReservation`.
    Train,
    /// `BusReservation`.
    Bus,
    /// `RentalCarReservation`.
    RentalCar,
    /// `EventReservation`.
    Event,
    /// `FoodEstablishmentReservation`.
    Food,
    /// `TaxiReservation`.
    Taxi,
}

/// A structured action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StructuredAction {
    /// `ConfirmAction`.
    Confirm,
    /// `TrackAction`.
    Track,
    /// `ViewAction`.
    View,
    /// `SaveAction`.
    Save,
    /// `RsvpAction`.
    Rsvp,
    /// `CheckInAction`.
    CheckIn,
}

/// The style of a wallet pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PassKind {
    /// A boarding pass.
    Boarding,
    /// An event ticket.
    EventTicket,
    /// A coupon.
    Coupon,
    /// A store card.
    StoreCard,
    /// Anything else.
    Generic,
}

/// A code from a machine-readable header field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineCode {
    /// Which field it came from.
    pub field: MachineField,
    /// The code: 1 to 64 ASCII letters, digits, `-` or `_`.
    pub code: String,
    /// The origin the code is bound to, a lowercase A-label host.
    pub origin: Option<String>,
    /// The field is covered by a DKIM signature of a domain aligned with `From`, without `l=`.
    pub covered: bool,
}

/// A machine-readable code field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MachineField {
    /// `One-Time-Code` (draft-wells-origin-bound-one-time-codes).
    OneTimeCode,
    /// `OTP-Token` (draft-goto-otp-token).
    OtpToken,
}

/// What the content pipeline removed or noticed in the body.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentFindings {
    /// Hidden content was removed somewhere in the body.
    pub hidden_content: bool,
    /// Indices of blocks right after which hidden content was removed, ascending.
    pub hidden_after: Vec<u32>,
}

/// Attachment counts by class.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AttachmentSummary {
    /// All attachments.
    pub total: u16,
    /// Executables and scripts.
    pub executable: u16,
    /// Archives and disk images.
    pub archive: u16,
    /// Documents.
    pub document: u16,
    /// A calendar part is present.
    pub calendar: bool,
    /// A wallet pass is present.
    pub pass: bool,
}
