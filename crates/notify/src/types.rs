use bento_category::{MessageKind, Topic, TopicSet};
use bento_insight::{Confidence, KindTag, KindTags, bit_set};
use bento_insight_view::{AccountRef, FolderRole, ScoreBucket, SpamAction};
use bento_trust::TrustLevel;
use serde::{Deserialize, Serialize};

/// The version of the policy, recorded with each decision for "why was I notified".
pub const POLICY_VERSION: &str = "1";
/// Rules read, at most.
pub const MAX_RULES: usize = 200;
/// Conditions read per rule, at most.
pub const MAX_CONDITIONS: usize = 16;
/// Devices of a presence snapshot read, at most.
pub const MAX_DEVICES: usize = 16;
/// Shown marks read per device, at most.
pub const MAX_SHOWN: usize = 256;

/// A device class a decision is made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Target {
    /// A phone.
    Phone,
    /// A tablet.
    Tablet,
    /// A desktop or laptop.
    Desktop,
    /// A watch.
    Watch,
}

impl Target {
    /// Every class in order.
    pub const ALL: [Self; 4] = [Self::Phone, Self::Tablet, Self::Desktop, Self::Watch];
}

/// How strongly an alert interrupts, weakest first. Maps to APNs `interruption-level` and
/// Android channel importance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Urgency {
    /// No sound, no banner (an in-place update).
    Passive,
    /// An ordinary alert.
    Active,
    /// Breaks through focus modes where the platform allows.
    TimeSensitive,
}

/// What to do, least attention first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum NotifyAction {
    /// Nothing.
    None,
    /// Into the next digest only.
    Digest,
    /// Badge and notification list, no banner or sound.
    Silent,
    /// An alert with [`Decision::urgency`].
    Alert,
}

/// An opaque message id chosen by the host.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct MessageRef(pub String);

/// An opaque thread id chosen by the host.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ThreadRef(pub String);

/// Stored values about one arrival from stages A and B. Never message text.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MessageNotice {
    /// The message.
    pub message: MessageRef,
    /// The account.
    pub account: AccountRef,
    /// The thread, when the host groups messages.
    pub thread: Option<ThreadRef>,
    /// The folder role.
    pub folder: FolderRole,
    /// The host's folder id.
    pub folder_id: Option<String>,
    /// Arrived after the notification watermark (`Arrival::fresh`).
    pub fresh: bool,
    /// When it arrived, Unix milliseconds, from the provider or node.
    pub received_at_ms: i64,
    /// The person sent it (aligned own address or Sent folder).
    pub own: bool,
    /// One of the person's addresses without alignment.
    pub own_unverified: bool,
    /// The spam filter's action.
    pub spam_action: SpamAction,
    /// The spam score bucket.
    pub score: ScoreBucket,
    /// The kind.
    pub kind: MessageKind,
    /// The topics, already gated by trust.
    pub topics: TopicSet,
    /// The sender's trust.
    pub trust: TrustLevel,
    /// Item kinds at `Likely` or higher, not forwarded.
    pub items: KindTags,
    /// The best code confidence, when there is a code.
    pub code: Option<Confidence>,
    /// The sender's person anchor.
    pub sender_person: Option<String>,
    /// The sender's registrable domain.
    pub sender_domain: Option<String>,
    /// The host found the message eligible for a summary (PRIVACY, "Which messages are
    /// eligible") and holds the consent it needs.
    pub summary_eligible: bool,
}

/// What an account notifies about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum AccountMode {
    /// Everything not caught earlier, lists and bulk included.
    All,
    /// Personal mail and notifications alert; lists and bulk only badge.
    #[default]
    Important,
    /// Only aligned VIPs.
    VipOnly,
    /// Nothing.
    Off,
}

/// One account's settings.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AccountSettings {
    /// The account.
    pub account: AccountRef,
    /// The mode.
    pub mode: AccountMode,
    /// Folder ids that never notify.
    pub excluded_folders: Vec<String>,
}

/// A per-person mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PersonMode {
    /// Alert for every message of this person (aligned only).
    Always,
    /// Follow the account.
    #[default]
    Default,
    /// Never notify, at any trust level.
    Never,
}

/// The sender's person's preferences, looked up by the host from the person anchor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct PersonPrefs {
    /// A VIP.
    pub vip: bool,
    /// The mode.
    pub mode: PersonMode,
}

/// A quiet window on some weekdays, local time. `end_minute < start_minute` wraps past
/// midnight; the part after midnight belongs to the start day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct QuietWindow {
    /// Weekdays, bit 0 Monday to bit 6 Sunday.
    pub days: u8,
    /// Start, minutes after local midnight, 0 to 1439.
    pub start_minute: u16,
    /// End (exclusive), minutes after local midnight, 0 to 1440.
    pub end_minute: u16,
}

/// The local time the host computed for "now".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LocalClock {
    /// Now, Unix milliseconds.
    pub now_ms: i64,
    /// Local weekday, 0 Monday to 6 Sunday.
    pub weekday: u8,
    /// Local minutes after midnight, 0 to 1439.
    pub minute: u16,
}

/// Presence suppression settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PresenceSettings {
    /// On by default.
    pub enabled: bool,
    /// Defer for ordinary alerts.
    pub defer_ms: u32,
    /// Defer for time-sensitive alerts.
    pub time_sensitive_defer_ms: u32,
    /// Input at most this old makes a foreground device active.
    pub active_input_ms: u32,
    /// Presence at most this old counts.
    pub fresh_ms: u32,
}

impl Default for PresenceSettings {
    /// On, 90 s, 10 s, 120 s, 60 s.
    fn default() -> Self {
        Self {
            enabled: true,
            defer_ms: 90_000,
            time_sensitive_defer_ms: 10_000,
            active_input_ms: 120_000,
            fresh_ms: 60_000,
        }
    }
}

/// A token bucket shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BucketSpec {
    /// Tokens when full.
    pub capacity: u32,
    /// Milliseconds per refilled token.
    pub refill_ms: u32,
}

/// Rate limits and coalescing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RateSettings {
    /// Per account, ordinary alerts.
    pub account: BucketSpec,
    /// Per sender (person or registrable domain, split by alignment), ordinary alerts.
    pub sender: BucketSpec,
    /// Per account, aligned VIP alerts.
    pub vip: BucketSpec,
    /// Per sender, code alerts.
    pub code: BucketSpec,
    /// Per account, aligned code alerts (unaligned code alerts draw from `account` instead).
    #[serde(default = "default_account_code")]
    pub account_code: BucketSpec,
    /// Fresh arrivals per window above which an account goes coalesced-only.
    pub burst_threshold: u32,
    /// The burst window.
    pub burst_window_ms: u32,
    /// How long an account stays coalesced-only.
    pub burst_hold_ms: u32,
    /// Alerts in one thread within this window update the thread's notice in place.
    pub thread_window_ms: u32,
}

impl Default for RateSettings {
    /// 6 per account refilling 1 per 30 s; 3 per sender, 1 per 5 min; VIP 6, 1 per 30 s;
    /// codes 3 per sender, 1 per minute, and 6 per account, 1 per 30 s; burst above 50 per minute holds 10 minutes; threads
    /// coalesce within 2 minutes.
    fn default() -> Self {
        Self {
            account: BucketSpec {
                capacity: 6,
                refill_ms: 30_000,
            },
            sender: BucketSpec {
                capacity: 3,
                refill_ms: 300_000,
            },
            vip: BucketSpec {
                capacity: 6,
                refill_ms: 30_000,
            },
            code: BucketSpec {
                capacity: 3,
                refill_ms: 60_000,
            },
            account_code: default_account_code(),
            burst_threshold: 50,
            burst_window_ms: 60_000,
            burst_hold_ms: 600_000,
            thread_window_ms: 120_000,
        }
    }
}

fn default_account_code() -> BucketSpec {
    BucketSpec {
        capacity: 6,
        refill_ms: 30_000,
    }
}

/// One condition of a rule.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Condition {
    /// The sender's person anchor.
    SenderPerson(String),
    /// The sender's registrable domain (compared after reducing this value too).
    SenderDomain(String),
    /// The kind.
    Kind(MessageKind),
    /// A topic.
    Topic(Topic),
    /// An item kind.
    HasItem(KindTag),
    /// The account.
    Account(AccountRef),
    /// Trust at least this level.
    TrustAtLeast(TrustLevel),
}

/// How a rule's conditions combine.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Match {
    /// Every condition (an empty list matches).
    All(Vec<Condition>),
    /// Some condition (an empty list does not match).
    Any(Vec<Condition>),
}

/// What a matching rule does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RuleOutcome {
    /// Alert with this urgency; `TimeSensitive` only fires for aligned senders.
    Alert(Urgency),
    /// Badge only.
    Silent,
    /// Nothing.
    Never,
}

/// A rule of the closed condition language.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rule {
    /// The conditions.
    pub when: Match,
    /// The outcome.
    pub then: RuleOutcome,
}

/// The person's notification settings.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NotifySettings {
    /// Per account settings; accounts not listed use `default_mode`.
    pub accounts: Vec<AccountSettings>,
    /// The mode of unlisted accounts.
    pub default_mode: AccountMode,
    /// Aligned VIP alerts are time-sensitive.
    pub vip_time_sensitive: bool,
    /// Aligned code alerts are time-sensitive.
    pub codes_time_sensitive: bool,
    /// Aligned code alerts break quiet hours.
    pub codes_break_quiet: bool,
    /// Codes of aligned senders may show on the lock screen.
    pub codes_on_lock_screen: bool,
    /// Subjects of sensitive topics may show on the lock screen.
    pub sensitive_on_lock_screen: bool,
    /// Quiet hours.
    pub quiet_hours: Vec<QuietWindow>,
    /// Presence suppression.
    pub presence: PresenceSettings,
    /// Rules, first match wins.
    pub rules: Vec<Rule>,
    /// Quiet mail goes into a digest.
    pub digest: bool,
    /// Summaries may appear inside notifications.
    pub summaries_in_notifications: bool,
    /// Rate limits.
    pub rate: RateSettings,
}

impl Default for NotifySettings {
    /// The defaults of NOTIFY.md: `Important`, no VIP escalation to time-sensitive, codes hidden
    /// on the lock screen, no quiet hours, presence on, no rules, no digest, no summaries.
    fn default() -> Self {
        Self {
            accounts: Vec::new(),
            default_mode: AccountMode::Important,
            vip_time_sensitive: false,
            codes_time_sensitive: false,
            codes_break_quiet: false,
            codes_on_lock_screen: false,
            sensitive_on_lock_screen: false,
            quiet_hours: Vec::new(),
            presence: PresenceSettings::default(),
            rules: Vec::new(),
            digest: false,
            summaries_in_notifications: false,
            rate: RateSettings::default(),
        }
    }
}

/// One other device of the person, from Baton signals through `rowboat`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DevicePresence {
    /// Its class.
    pub class: Target,
    /// Peleda is visible or in front.
    pub foreground: bool,
    /// Time since the last user input the OS reports.
    pub input_age_ms: Option<u32>,
    /// When this presence was refreshed, Unix milliseconds.
    pub seen_at_ms: i64,
    /// Messages this device has shown or read since.
    pub shown: Vec<MessageRef>,
}

/// The person's other devices.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct PresenceSnapshot {
    /// At most [`MAX_DEVICES`] are read.
    pub devices: Vec<DevicePresence>,
}

bit_set! {
    /// One reason of a decision. Positions are persisted and append-only.
    Reason;
    /// The reasons of a decision.
    ReasonSet;
    /// Backfill, resync, a move or an import.
    NotFresh = 0, "not_fresh";
    /// A folder that never notifies.
    Folder = 1, "folder";
    /// The person's own message.
    Own = 2, "own";
    /// The spam filter tagged, rejected or greylisted it.
    Spam = 3, "spam";
    /// The spam score is suspicious: at most silent.
    Suspicious = 4, "suspicious";
    /// The account is off.
    AccountOff = 5, "account_off";
    /// The sender's person is set to never.
    PersonNever = 6, "person_never";
    /// A rule matched.
    Rule = 7, "rule";
    /// A time-sensitive rule did not fire for an unaligned sender.
    RuleUnverified = 8, "rule_unverified";
    /// The account mode and the kind decided.
    ModeKind = 9, "mode_kind";
    /// A list or bulk message: badge only.
    ListOrBulk = 10, "list_or_bulk";
    /// Only VIPs notify on this account.
    VipOnly = 11, "vip_only";
    /// An aligned VIP.
    Vip = 12, "vip";
    /// A VIP's address without alignment: treated as anyone.
    VipUnverified = 13, "vip_unverified";
    /// A one-time code.
    Code = 14, "code";
    /// Quiet hours.
    QuietHours = 15, "quiet_hours";
    /// An exception broke through quiet hours.
    QuietBreakthrough = 16, "quiet_breakthrough";
    /// Deferred while another device is in use.
    PresenceDefer = 17, "presence_defer";
    /// A bucket was empty: coalesced.
    RateLimited = 18, "rate_limited";
    /// The account is in burst mode: coalesced.
    Burst = 19, "burst";
    /// Shown or read on another device during the defer window.
    SeenElsewhere = 20, "seen_elsewhere";
    /// The sender's person is set to always.
    PersonAlways = 21, "person_always";
    /// A person set to always without alignment: treated as default.
    PersonUnverified = 22, "person_unverified";
    /// Time-sensitive.
    TimeSensitive = 23, "time_sensitive";
    /// From one of the person's addresses without alignment.
    OwnUnverified = 24, "own_unverified";
    /// A sensitive topic: no detail on the lock screen.
    Sensitive = 25, "sensitive";
    /// Into the digest.
    Digest = 26, "digest";
    /// An alert in a thread that alerted recently: updated in place.
    ThreadCoalesced = 27, "thread_coalesced";
}

/// What a coalesced notice is grouped by.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum CoalesceScope {
    /// One thread.
    Thread(String),
    /// One sender key.
    Sender(String),
    /// The whole account.
    Account,
}

/// The notice the host updates in place instead of a new banner.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CoalesceKey {
    /// The account.
    pub account: AccountRef,
    /// The scope.
    pub scope: CoalesceScope,
}

/// Whether a code may be shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CodeShow {
    /// No code.
    Never,
    /// Only when the device is unlocked.
    Unlocked,
    /// Also on the lock screen.
    Always,
}

/// What the notification may display. The host picks the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ShowPolicy {
    /// The sender's display name.
    pub sender_name: bool,
    /// The sender's address domain next to the name (unaligned senders).
    pub sender_domain: bool,
    /// The person's name from contacts instead of the display name (aligned only).
    pub person_name: bool,
    /// The subject on a locked screen.
    pub subject_locked: bool,
    /// The subject on an unlocked device.
    pub subject_unlocked: bool,
    /// The code.
    pub code: CodeShow,
    /// A verified summary next to sender and subject.
    pub summary: bool,
}

/// A decision for one arrival on one device class.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Decision {
    /// What to do.
    pub action: NotifyAction,
    /// How strongly, for alerts; `Passive` otherwise.
    pub urgency: Urgency,
    /// Hold the push this long, then call [`crate::confirm`].
    pub defer_ms: u32,
    /// Update this notice in place instead of a new banner.
    pub coalesce: Option<CoalesceKey>,
    /// What may be displayed.
    pub show: ShowPolicy,
    /// Why.
    pub reasons: ReasonSet,
    /// [`POLICY_VERSION`].
    pub policy_version: String,
}

/// The host's answer at the end of a defer window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Confirmation {
    /// Deliver the held push.
    pub deliver: bool,
    /// Why.
    pub reasons: ReasonSet,
}
