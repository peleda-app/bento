use rinse_doc_model::SafeUrl;
use rinse_mail::LinkWarnings;
use rinse_mail::facts::{
    OrderStatus, PassStyle, PaymentStatus, Price, ReservationKind, ReservationStatus, When,
};
use serde::{Deserialize, Serialize};

use crate::KindTag;
use crate::limits::{MAX_DISPLAY_CHARS, MAX_IDENTIFIER_CHARS};

/// One extracted item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Insight {
    /// What was found.
    pub kind: InsightKind,
    /// Where the evidence came from.
    pub provenance: Provenance,
    /// How sure the extractor is.
    pub confidence: Confidence,
    /// Rank among items of the same kind, `0..=1000`; `1000` for [`Confidence::Certain`].
    pub score: u16,
    /// Found below an inline-forward marker or in quoted text. Such items never set the
    /// message's kinds or topics.
    pub forwarded: bool,
}

/// What an item is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum InsightKind {
    /// A one-time code to copy.
    Code {
        /// The code as typed, ASCII letters, digits and `-`.
        value: String,
        /// The domain of a WICG origin-bound code line (`@example.com #123456`).
        origin_bound: Option<String>,
    },
    /// A link the reader can act on.
    Action {
        /// What the link does.
        action: LinkAction,
        /// The destination, `https` or `http`.
        url: SafeUrl,
        /// The index in `Rendered::links` when the link is in the body.
        link: Option<u32>,
        /// The host for display.
        host: Option<String>,
        /// The label, display text.
        label: Option<String>,
        /// Reasons to warn before opening, from `rinse-mail`.
        warnings: LinkWarnings,
    },
    /// The RFC 2369 unsubscribe options of a list message.
    Unsubscribe {
        /// The first `https` target.
        https: Option<SafeUrl>,
        /// The first `mailto` target.
        mailto: Option<MailtoUnsubscribe>,
        /// RFC 8058 one-click is declared, exactly one `List-Unsubscribe` field exists and an
        /// `https` target is present.
        one_click: bool,
        /// At least one `DKIM-Signature` has a `d=` within the registrable domain of the single
        /// `From` address, every such signature has no `l=` and covers every
        /// `List-Unsubscribe` and `List-Unsubscribe-Post` field, and every `DKIM-Signature`
        /// field was readable. The host proposes one-click only when `signed_by` also equals the
        /// aligned domain of the message's trust.
        one_click_signed: bool,
        /// The registrable domain whose signatures cover the list fields, set exactly when
        /// `one_click_signed` holds.
        #[serde(default)]
        signed_by: Option<String>,
        /// The `List-Id`.
        list_id: Option<String>,
    },
    /// A reservation.
    Reservation(ReservationItem),
    /// An order.
    Order {
        /// The order number, an identifier.
        number: Option<String>,
        /// The seller, display text.
        merchant: Option<String>,
        /// The status.
        status: Option<OrderStatus>,
        /// The total, from structured data only.
        total: Option<Price>,
        /// The order date.
        date: Option<When>,
        /// The order's page.
        url: Option<SafeUrl>,
    },
    /// An invoice or bill.
    Invoice {
        /// The invoice number, an identifier.
        number: Option<String>,
        /// Who is to be paid, display text.
        payee: Option<String>,
        /// The amount due, from structured data only.
        total: Option<Price>,
        /// The due date.
        due: Option<When>,
        /// The payment status.
        status: Option<PaymentStatus>,
        /// The invoice's page.
        url: Option<SafeUrl>,
    },
    /// A parcel on its way.
    Parcel {
        /// The carrier when known.
        carrier: Option<Carrier>,
        /// The carrier as the sender names it, display text.
        carrier_name: Option<String>,
        /// The tracking number, an identifier.
        number: String,
        /// The carrier's check digit was verified.
        check_digit: bool,
        /// The tracking page: for heuristic items built from the carrier's template, never from
        /// the message.
        track_url: Option<SafeUrl>,
        /// The order it belongs to, an identifier.
        order_number: Option<String>,
    },
    /// A wallet pass.
    Pass {
        /// The style.
        style: PassStyle,
        /// The issuer, display text.
        organization: String,
        /// What the pass is, display text.
        description: Option<String>,
        /// When it is relevant.
        relevant: Option<When>,
    },
}

impl InsightKind {
    /// The persisted tag of this kind.
    pub fn tag(&self) -> KindTag {
        match self {
            Self::Code { .. } => KindTag::Code,
            Self::Action { .. } => KindTag::Link,
            Self::Unsubscribe { .. } => KindTag::Unsubscribe,
            Self::Reservation(_) => KindTag::Reservation,
            Self::Order { .. } => KindTag::Order,
            Self::Invoice { .. } => KindTag::Invoice,
            Self::Parcel { .. } => KindTag::Parcel,
            Self::Pass { .. } => KindTag::Pass,
        }
    }

    /// Whether a host may propose RFC 8058 one-click for this item, given the aligned domain
    /// of the message's trust (`TrustState::aligned_domain`): an unsubscribe item with
    /// `one_click_signed` whose `signed_by` equals that domain. Still needs the person's
    /// confirmation.
    pub fn one_click_unlocked(&self, aligned_domain: Option<&str>) -> bool {
        match self {
            Self::Unsubscribe {
                one_click,
                one_click_signed,
                signed_by,
                ..
            } => {
                *one_click
                    && *one_click_signed
                    && signed_by.is_some()
                    && signed_by.as_deref() == aligned_domain
            }
            _ => false,
        }
    }

    /// The identifiers the item carries (code, order, invoice, reservation, tracking numbers).
    pub fn identifiers(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        match self {
            Self::Code { value, .. } => out.push(value),
            Self::Reservation(r) => out.extend(r.number.as_deref()),
            Self::Order { number, .. } | Self::Invoice { number, .. } => {
                out.extend(number.as_deref())
            }
            Self::Parcel {
                number,
                order_number,
                ..
            } => {
                out.push(number);
                out.extend(order_number.as_deref());
            }
            Self::Action { .. } | Self::Unsubscribe { .. } | Self::Pass { .. } => {}
        }
        out
    }
}

/// A reservation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReservationItem {
    /// The kind.
    pub kind: ReservationKind,
    /// The reservation number, an identifier.
    pub number: Option<String>,
    /// The status.
    pub status: Option<ReservationStatus>,
    /// What is reserved, display text.
    pub name: Option<String>,
    /// The company, display text.
    pub provider: Option<String>,
    /// Departure, check-in, pickup or start.
    pub start: Option<When>,
    /// Arrival, check-out, drop-off or end.
    pub end: Option<When>,
    /// Where it starts, display text.
    pub from: Option<String>,
    /// Where it ends, display text.
    pub to: Option<String>,
    /// The page to manage it.
    pub url: Option<SafeUrl>,
}

/// A checked `mailto` unsubscribe target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailtoUnsubscribe {
    /// One address without characters that separate addresses or start header fields.
    pub address: String,
    /// The subject to send, display text.
    pub subject: Option<String>,
    /// The body to send, display text.
    pub body: Option<String>,
}

/// A parcel carrier with a known number format and check digit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Carrier {
    /// A UPU S10 item number (registered mail, EMS), any postal operator.
    UpuS10,
    /// UPS.
    Ups,
    /// USPS.
    Usps,
    /// FedEx.
    Fedex,
    /// DHL Express.
    DhlExpress,
    /// Russian Post domestic.
    RussianPost,
}

/// What a link does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum LinkAction {
    /// Verify an address or a device.
    Verify,
    /// Confirm a request or a subscription.
    Confirm,
    /// Activate an account.
    Activate,
    /// Reset a password.
    ResetPassword,
    /// Sign in.
    SignIn,
    /// Sign in through a one-time link.
    MagicLink,
    /// View an order.
    ViewOrder,
    /// Track a parcel.
    Track,
    /// Check in for a trip.
    CheckIn,
    /// Save a pass to a wallet.
    WalletSave,
    /// View something the sender points to (schema.org `ViewAction`).
    View,
    /// Save something (schema.org `SaveAction`).
    Save,
    /// Answer an invitation (schema.org `RsvpAction`).
    Rsvp,
}

impl LinkAction {
    /// Whether the action touches the person's account security: verify, confirm, activate,
    /// reset, sign in, magic link. Such messages are never sent to external summarizers.
    pub const fn is_sensitive(self) -> bool {
        matches!(
            self,
            Self::Verify
                | Self::Confirm
                | Self::Activate
                | Self::ResetPassword
                | Self::SignIn
                | Self::MagicLink
        )
    }
}

/// Where an item's evidence came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Provenance {
    /// Typed structured facts (schema.org, a pass).
    Structured,
    /// A header field.
    Header,
    /// Body text.
    Text,
    /// A link of the body.
    Link,
}

/// How sure an extractor is, weakest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Confidence {
    /// Shown only on request.
    Possible,
    /// Shown and counted for kinds.
    Likely,
    /// Structurally certain: a header, structured data or an origin-bound code.
    Certain,
}

/// Whether `value` can be an identifier: 1 to [`MAX_IDENTIFIER_CHARS`] characters, no white
/// space, control, bidi or invisible characters. Identifiers are rejected, never cut.
pub fn fits_identifier(value: &str) -> bool {
    let n = value.chars().count();
    (1..=MAX_IDENTIFIER_CHARS).contains(&n)
        && !value.chars().any(|c| {
            c.is_whitespace()
                || c.is_control()
                || rinse_text::is_bidi_control(c)
                || rinse_text::is_invisible(c)
        })
}

/// `value` as one line of display text of at most [`MAX_DISPLAY_CHARS`] characters, a cut
/// marked with `…`; `None` when nothing is left.
pub fn truncate_display(value: &str) -> Option<String> {
    let text = rinse_text::normalize_line(value, MAX_DISPLAY_CHARS).text;
    let text = if text.chars().count() > MAX_DISPLAY_CHARS {
        let mut cut: String = text.chars().take(MAX_DISPLAY_CHARS - 1).collect();
        cut.push('\u{2026}');
        cut
    } else {
        text
    };
    (!text.is_empty()).then_some(text)
}

/// The display host and warnings of an action destination, derived from `url` itself with
/// [`rinse_mail::link_destination`], never from a host or warnings the worker reported.
/// `reported` warnings (from a link the worker listed) are kept when set, so the worker can add
/// a warning but never clear one; `text`, the link text, adds `text_href_mismatch`. `None` when
/// `url` has no web destination.
pub fn web_destination(
    url: &SafeUrl,
    text: Option<&str>,
    reported: LinkWarnings,
) -> Option<(Option<String>, LinkWarnings)> {
    let d = rinse_mail::link_destination(url.as_str())?;
    let mismatch = d
        .host
        .as_deref()
        .zip(text)
        .is_some_and(|(host, text)| rinse_mail::text_names_other_host(host, text));
    let own = d.warnings;
    let warnings = LinkWarnings {
        punycode: reported.punycode || own.punycode,
        mixed_script: reported.mixed_script || own.mixed_script,
        ip_host: reported.ip_host || own.ip_host,
        userinfo: reported.userinfo || own.userinfo,
        text_href_mismatch: reported.text_href_mismatch || mismatch,
        ..reported
    };
    let host = d.display_host.as_deref().and_then(truncate_display);
    Some((host, warnings))
}
