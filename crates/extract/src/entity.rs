use bento_input::{LinkWarnings, UnsubscribeTarget};
use serde::{Deserialize, Serialize};

/// One thing extracted from a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entity {
    /// What was found.
    pub value: EntityValue,
    /// How sure the extractor is.
    pub confidence: Confidence,
    /// The extractor's score, 0 to 1000.
    pub score: u16,
    /// For codes and security links only: whether the value is safe to offer. Set by the runner,
    /// never by an extractor.
    pub grade: Option<SecurityGrade>,
    /// Where the value came from.
    pub provenance: Provenance,
    /// Where the value is in the input.
    pub location: Location,
    /// Names of the rules that fired, from the extractor's fixed set.
    pub evidence: Vec<String>,
    /// The id of the extractor that found it.
    pub extractor: String,
}

impl Entity {
    /// The kind of the value.
    pub fn kind(&self) -> EntityKind {
        self.value.kind()
    }

    /// The value is a security entity: a one-time code or a security link.
    pub fn is_security(&self) -> bool {
        match &self.value {
            EntityValue::OneTimeCode { .. } => true,
            EntityValue::Link { action, .. } => action.is_security(),
            _ => false,
        }
    }
}

/// The kinds of entities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    /// A one-time code.
    OneTimeCode,
    /// An action link.
    Link,
    /// Unsubscribe options.
    Unsubscribe,
    /// A parcel tracking number.
    Tracking,
    /// An order number.
    OrderRef,
    /// A booking reference.
    BookingRef,
    /// A ticket number.
    TicketNumber,
    /// An invoice number.
    InvoiceRef,
    /// An amount of money.
    Amount,
    /// A date or time.
    DateTime,
}

/// What was found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum EntityValue {
    /// A one-time code.
    OneTimeCode {
        /// The code as the person types it: ASCII letters and digits, separators removed.
        code: String,
        /// What the code is for.
        purpose: CodePurpose,
        /// The origin the code is bound to, when the message binds it.
        origin: Option<String>,
        /// How long the code is valid, when the message says so.
        expires_in_secs: Option<u32>,
    },
    /// An action link.
    Link {
        /// What the link does.
        action: LinkAction,
        /// The index of the link in the input.
        link: u32,
        /// What is known about where it leads.
        destination: Destination,
    },
    /// Unsubscribe options.
    Unsubscribe {
        /// Targets in order of preference.
        targets: Vec<UnsubscribeTarget>,
        /// RFC 8058 one-click is offered and covered by an aligned signature.
        one_click: bool,
        /// The index of a footer link used as a fallback target.
        footer_link: Option<u32>,
    },
    /// A parcel tracking number.
    Tracking {
        /// The carrier id from the carrier table.
        carrier: String,
        /// The number in compact uppercase form.
        number: String,
        /// A tracking URL built from the carrier table, never from mail.
        track_url: Option<String>,
    },
    /// An order number.
    OrderRef {
        /// The number as written, separators kept.
        number: String,
    },
    /// A booking reference.
    BookingRef {
        /// The reference, uppercase.
        reference: String,
        /// Which kind of booking.
        scheme: BookingScheme,
    },
    /// A ticket number.
    TicketNumber {
        /// The number.
        number: String,
    },
    /// An invoice number.
    InvoiceRef {
        /// The number as written.
        number: String,
    },
    /// An amount of money.
    Amount {
        /// The amount in the currency's minor units.
        minor: i64,
        /// The ISO 4217 code.
        currency: String,
        /// What the amount is.
        role: AmountRole,
    },
    /// A date, with a time when one is written.
    DateTime {
        /// The local date and time as written.
        value: LocalDateTime,
        /// A time zone as written (`UTC+3`, `CET`), when present.
        zone: Option<String>,
        /// What the date is.
        role: DateRole,
    },
}

impl EntityValue {
    /// The kind of the value.
    pub fn kind(&self) -> EntityKind {
        match self {
            Self::OneTimeCode { .. } => EntityKind::OneTimeCode,
            Self::Link { .. } => EntityKind::Link,
            Self::Unsubscribe { .. } => EntityKind::Unsubscribe,
            Self::Tracking { .. } => EntityKind::Tracking,
            Self::OrderRef { .. } => EntityKind::OrderRef,
            Self::BookingRef { .. } => EntityKind::BookingRef,
            Self::TicketNumber { .. } => EntityKind::TicketNumber,
            Self::InvoiceRef { .. } => EntityKind::InvoiceRef,
            Self::Amount { .. } => EntityKind::Amount,
            Self::DateTime { .. } => EntityKind::DateTime,
        }
    }

    /// The identifier that must appear verbatim (after folding, without spaces and hyphens) at
    /// the entity's location, for values that carry one.
    pub fn identifier(&self) -> Option<&str> {
        match self {
            Self::OneTimeCode { code, .. } => Some(code),
            Self::Tracking { number, .. }
            | Self::OrderRef { number }
            | Self::TicketNumber { number }
            | Self::InvoiceRef { number } => Some(number),
            Self::BookingRef { reference, .. } => Some(reference),
            _ => None,
        }
    }
}

/// What a code is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodePurpose {
    /// Signing in.
    SignIn,
    /// Verifying an address or account.
    Verify,
    /// Confirming a payment or transfer: never on a lock screen.
    Transaction,
    /// Resetting a password.
    Reset,
    /// Not said.
    Unknown,
}

/// What a link does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkAction {
    /// Verify an email address.
    VerifyEmail,
    /// Confirm an account, a subscription or a request.
    Confirm,
    /// Activate an account.
    Activate,
    /// Sign in with a link.
    MagicSignIn,
    /// Reset a password.
    PasswordReset,
    /// Approve a sign-in ("yes, it was me").
    ApproveSignIn,
    /// Deny a sign-in and secure the account.
    DenySignIn,
    /// Open the sign-in page.
    SignIn,
    /// Pay.
    Pay,
    /// View an order.
    ViewOrder,
    /// Track a parcel.
    Track,
    /// Check in.
    CheckIn,
    /// Manage a booking.
    ManageBooking,
    /// Save to a wallet.
    WalletSave,
}

impl LinkAction {
    /// The action grants access, changes credentials or moves money: it gets a security grade.
    pub fn is_security(self) -> bool {
        matches!(
            self,
            Self::VerifyEmail
                | Self::Confirm
                | Self::Activate
                | Self::MagicSignIn
                | Self::PasswordReset
                | Self::ApproveSignIn
                | Self::DenySignIn
                | Self::SignIn
                | Self::Pay
        )
    }

    /// The stable name.
    pub fn name(self) -> &'static str {
        match self {
            Self::VerifyEmail => "verify_email",
            Self::Confirm => "confirm",
            Self::Activate => "activate",
            Self::MagicSignIn => "magic_sign_in",
            Self::PasswordReset => "password_reset",
            Self::ApproveSignIn => "approve_sign_in",
            Self::DenySignIn => "deny_sign_in",
            Self::SignIn => "sign_in",
            Self::Pay => "pay",
            Self::ViewOrder => "view_order",
            Self::Track => "track",
            Self::CheckIn => "check_in",
            Self::ManageBooking => "manage_booking",
            Self::WalletSave => "wallet_save",
        }
    }
}

/// What is known about where a link leads, without following it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Destination {
    /// The host of the link as written.
    pub host: Option<String>,
    /// The host of the real target when the link is a known wrapper that carries it in the URL.
    pub unwrapped_host: Option<String>,
    /// The host is a mail service provider's click tracker: the real target is unknowable
    /// offline.
    pub opaque_tracker: bool,
    /// The visible text reads as a host, and this is it.
    pub text_host: Option<String>,
    /// The content pipeline's warnings.
    pub warnings: LinkWarnings,
}

impl Destination {
    /// The host the link effectively leads to: the unwrapped host when known, else the host.
    pub fn effective_host(&self) -> Option<&str> {
        self.unwrapped_host.as_deref().or(self.host.as_deref())
    }
}

/// The kind of a booking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BookingScheme {
    /// An airline record locator.
    Pnr,
    /// A hotel confirmation.
    Hotel,
    /// A rail booking.
    Rail,
    /// A car rental.
    Car,
    /// An event booking.
    Event,
    /// Anything else.
    Generic,
}

/// What an amount is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AmountRole {
    /// A total.
    Total,
    /// An amount due.
    Due,
    /// An amount paid.
    Paid,
    /// A refund.
    Refund,
    /// A charge.
    Charge,
    /// A balance.
    Balance,
    /// Not said.
    Unknown,
}

/// What a date is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateRole {
    /// Departure.
    Departure,
    /// Arrival.
    Arrival,
    /// Check-in.
    CheckIn,
    /// Check-out.
    CheckOut,
    /// Delivery or delivery window.
    Delivery,
    /// Payment due.
    Due,
    /// Expiry.
    Expiry,
    /// An event start.
    Event,
    /// Not said.
    Unknown,
}

/// A local date and optional time as written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LocalDateTime {
    /// Year, four digits.
    pub year: u16,
    /// Month, 1 to 12.
    pub month: u8,
    /// Day, 1 to 31.
    pub day: u8,
    /// Hour and minute, when written.
    pub time: Option<(u8, u8)>,
}

/// How sure an extractor is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    /// Shown only where a wrong value costs nothing.
    Possible,
    /// Right in nearly every case of the corpus.
    Likely,
    /// Machine-readable or structurally certain.
    Certain,
}

/// Whether a code or security link is safe to offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecurityGrade {
    /// Signs of impersonation or deception: never offer it.
    Suspicious,
    /// Not shown to be safe: offer only inside the message with the sender and host visible.
    Plausible,
    /// Every condition holds: may be offered as one tap or, with the person's opt-in, on a lock
    /// screen.
    Verified,
}

/// Where a value came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provenance {
    /// A machine-readable header field.
    MachineHeader,
    /// An origin-bound line (`@host #code`).
    OriginBound,
    /// Typed structured data.
    Structured,
    /// List header facts.
    Header,
    /// Body text by heuristic.
    Text,
    /// The subject by heuristic.
    Subject,
    /// A link by its label, URL or placement.
    Link,
}

/// Where a value is in the input. Offsets count characters of the original text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "at")]
pub enum Location {
    /// In the subject.
    Subject {
        /// First character.
        start: u32,
        /// One past the last character.
        end: u32,
    },
    /// In a body block.
    Block {
        /// The block index.
        block: u32,
        /// First character in the block.
        start: u32,
        /// One past the last character in the block.
        end: u32,
    },
    /// A link.
    Link {
        /// The link index.
        link: u32,
    },
    /// A machine-readable header field.
    MachineCode {
        /// The index in `machine_codes`.
        index: u32,
    },
    /// List header facts.
    ListHeader,
    /// A structured item.
    Structured {
        /// The index in `structured`.
        index: u32,
    },
}
