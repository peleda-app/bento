macro_rules! concepts {
    ($($(#[$doc:meta])* $variant:ident = $name:literal, $group:ident;)+) => {
        /// A concept: a family of phrases with one meaning, in every supported language.
        ///
        /// Names are stable: they key the data files and appear in explain output.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Concept {
            $($(#[$doc])* $variant,)+
        }

        impl Concept {
            /// Every concept in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// The stable name.
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)+
                }
            }

            /// The concept with this stable name.
            pub fn from_name(name: &str) -> Option<Self> {
                match name {
                    $($name => Some(Self::$variant),)+
                    _ => None,
                }
            }

            /// The group the concept competes in: a hit inside a strictly longer hit of another
            /// concept of the same group is dropped ("promo code" hides "code").
            pub const fn group(self) -> Group {
                match self {
                    $(Self::$variant => Group::$group,)+
                }
            }

            /// The index of the concept in [`Concept::ALL`].
            pub const fn index(self) -> usize {
                self as usize
            }
        }
    };
}

/// A group of concepts that compete for the same text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    /// Concepts the code, reference, amount and date extractors read.
    Values,
    /// Link labels.
    Links,
    /// Concepts the classifier reads.
    Classes,
    /// Phrases matched against a whole line or the start of a subject, never scanned: they give
    /// no [`crate::Hit`] and are read through [`crate::Lexicon::is_forward_marker_line`] and
    /// [`crate::Lexicon::reply_or_forward_subject`].
    Markers,
}

concepts! {
    /// Words that announce a one-time code ("verification code", "код подтверждения").
    OtpKeyword = "otp_keyword", Values;
    /// Codes that are never one-time codes: backup and recovery code lists, door, gate, entry,
    /// intercom and alarm codes; a message with them gives no code.
    BackupCode = "backup_code", Values;
    /// Promo, coupon, discount, voucher, gift card and referral words.
    Promo = "promo", Values;
    /// Reference marks and words (order, invoice, №, booking, ticket, account).
    Reference = "reference", Values;
    /// Month names and abbreviations.
    Month = "month", Values;
    /// Weekday names and abbreviations.
    Weekday = "weekday", Values;
    /// Currency symbols, ISO codes and currency words.
    Money = "money", Values;
    /// Address words (street, avenue, улица, Straße).
    Address = "address", Values;
    /// Footer markers in plain text (copyright, unsubscribe phrases).
    Footer = "footer", Values;
    /// Letter-digit words that are never codes (barcode and format names).
    NotCode = "not_code", Values;
    /// Masked card or account tails ("ending in", "оканчивающейся на").
    CardTail = "card_tail", Values;
    /// Phone words ("tel", "phone", "телефон").
    Phone = "phone", Values;
    /// Validity of a code ("valid for", "действителен").
    Validity = "validity", Values;
    /// Purpose of a code: signing in.
    PurposeSignIn = "purpose_sign_in", Values;
    /// Purpose of a code: confirming a payment or transfer.
    PurposeTransaction = "purpose_transaction", Values;
    /// Purpose of a code: resetting a password.
    PurposeReset = "purpose_reset", Values;
    /// Parcel tracking words ("tracking number", "трек-номер").
    Tracking = "tracking", Values;
    /// Words that make a nearby number something other than a parcel (order, invoice, card).
    ParcelNegative = "parcel_negative", Values;
    /// Order number prefixes ("order number", "номер заказа").
    OrderRef = "order_ref", Values;
    /// Booking reference prefixes ("booking reference", "PNR", "код бронирования").
    BookingRef = "booking_ref", Values;
    /// Invoice number prefixes.
    InvoiceRef = "invoice_ref", Values;
    /// Ticket number prefixes.
    TicketRef = "ticket_ref", Values;
    /// Total amount words.
    AmountTotal = "amount_total", Values;
    /// Amount due words.
    AmountDue = "amount_due", Values;
    /// Refund words next to an amount.
    AmountRefund = "amount_refund", Values;

    /// Link label: verify an email address.
    LinkVerify = "link_verify", Links;
    /// Link label: confirm.
    LinkConfirm = "link_confirm", Links;
    /// Link label: activate an account.
    LinkActivate = "link_activate", Links;
    /// Link label: reset a password.
    LinkResetPassword = "link_reset_password", Links;
    /// Link label: sign in.
    LinkSignIn = "link_sign_in", Links;
    /// Link label: a magic sign-in link.
    LinkMagicLink = "link_magic_link", Links;
    /// Link label: yes, it was me.
    LinkApproveSignIn = "link_approve_sign_in", Links;
    /// Link label: no, it was not me; secure the account.
    LinkDenySignIn = "link_deny_sign_in", Links;
    /// Link label: view an order.
    LinkViewOrder = "link_view_order", Links;
    /// Link label: track a parcel.
    LinkTrack = "link_track", Links;
    /// Link label: check in.
    LinkCheckIn = "link_check_in", Links;
    /// Link label: manage a booking.
    LinkManageBooking = "link_manage_booking", Links;
    /// Link label: pay.
    LinkPay = "link_pay", Links;
    /// Link label: save to a wallet.
    LinkWalletSave = "link_wallet_save", Links;
    /// Link label: unsubscribe or manage preferences.
    LinkUnsubscribe = "link_unsubscribe", Links;

    /// A password reset was requested.
    PasswordReset = "password_reset", Classes;
    /// A new sign-in, device or location.
    SigninAlert = "signin_alert", Classes;
    /// A security setting changed.
    SecurityChange = "security_change", Classes;
    /// Confirm an email address or account.
    VerifyEmail = "verify_email", Classes;
    /// A magic sign-in link.
    MagicLink = "magic_link", Classes;
    /// Welcome and onboarding.
    Welcome = "welcome", Classes;
    /// Terms, policy and account notices.
    AccountNotice = "account_notice", Classes;
    /// An order was placed.
    OrderPlaced = "order_placed", Classes;
    /// A receipt or payment confirmation.
    Receipt = "receipt", Classes;
    /// A refund, return or cancellation.
    Refund = "refund", Classes;
    /// A subscription, renewal or trial.
    Subscription = "subscription", Classes;
    /// An abandoned cart or back-in-stock notice.
    Cart = "cart", Classes;
    /// Shipped or in transit.
    Shipped = "shipped", Classes;
    /// Delivered.
    Delivered = "delivered", Classes;
    /// A delivery problem or customs.
    DeliveryIssue = "delivery_issue", Classes;
    /// Ready for pickup.
    Pickup = "pickup", Classes;
    /// Flights.
    Flight = "flight", Classes;
    /// Hotels and stays.
    Lodging = "lodging", Classes;
    /// Trains.
    Rail = "rail", Classes;
    /// Coaches.
    Bus = "bus", Classes;
    /// Car rental.
    CarRental = "car_rental", Classes;
    /// Rides and taxis.
    Ride = "ride", Classes;
    /// Event tickets.
    EventTicket = "event_ticket", Classes;
    /// Restaurant and activity reservations.
    TableReservation = "table_reservation", Classes;
    /// Invitations and RSVPs.
    Invitation = "invitation", Classes;
    /// Statements.
    Statement = "statement", Classes;
    /// Payment and transfer alerts.
    Transaction = "transaction", Classes;
    /// Bills and payments due.
    Bill = "bill", Classes;
    /// Investments.
    Investment = "investment", Classes;
    /// Tax documents.
    Tax = "tax", Classes;
    /// Public authorities.
    Government = "government", Classes;
    /// Health appointments and results.
    Appointment = "appointment", Classes;
    /// Schools and courses.
    Education = "education", Classes;
    /// Job applications and interviews.
    JobApplication = "job_application", Classes;
    /// Job alerts.
    JobAlert = "job_alert", Classes;
    /// Social network activity.
    SocialActivity = "social_activity", Classes;
    /// Periodic digests.
    Digest = "digest", Classes;
    /// Forum and tracker notifications.
    Forum = "forum", Classes;
    /// Sales, offers and discounts.
    Sale = "sale", Classes;
    /// Newsletters.
    Newsletter = "newsletter", Classes;
    /// Surveys and review requests.
    Survey = "survey", Classes;
    /// Support tickets.
    Support = "support", Classes;
    /// Delivery status notifications.
    Bounce = "bounce", Classes;
    /// Out-of-office replies.
    AutoReply = "auto_reply", Classes;

    /// A line that starts forwarded content once its frame is removed ("Forwarded message",
    /// "Пересылаемое сообщение"); matched as a whole line, never scanned.
    ForwardMarker = "forward_marker", Markers;
    /// A reply or forward prefix of a subject, before its colon ("Fwd", "Re", "Пересл"); matched at
    /// the start of a subject, never scanned.
    SubjectPrefix = "subject_prefix", Markers;
}
