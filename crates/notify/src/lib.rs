//! The notification policy of `docs/NOTIFY.md` as a pure function. [`decide`] turns one
//! arrival, the person's settings, the sender's person preferences, the presence of the
//! person's other devices, the stored rate state and the local time into a [`Decision`] and the
//! new [`RateState`]. Nothing here reads a clock, the network or storage; equal input gives
//! equal output.
//!
//! Order of evaluation (each step adds its reason): not fresh, folder, own, spam, account off,
//! person never, rules, mode and kind, person always, VIP, codes, suspicious ceiling, quiet
//! hours, thread coalescing and rate limits, presence. Anything that grants more attention
//! (VIP, person always, time-sensitive, quiet-hours breakthrough, codes on the lock screen)
//! needs `TrustLevel::Aligned`.

use bento_category::MessageKind;
use bento_insight::Confidence;
use bento_insight_view::{FolderRole, SpamAction, registrable_domain};
use bento_trust::TrustLevel;

mod rate;
mod types;

pub use rate::{Bucket, MAX_ACCOUNTS, MAX_SENDERS, MAX_THREADS, RateState};
pub use types::*;

use rate::Class;

/// Everything one decision reads.
#[derive(Debug, Clone, Copy)]
pub struct NotifyInput<'a> {
    /// The arrival.
    pub message: &'a MessageNotice,
    /// The settings.
    pub settings: &'a NotifySettings,
    /// The sender's person's preferences (default when unknown).
    pub person: &'a PersonPrefs,
    /// The person's other devices.
    pub presence: &'a PresenceSnapshot,
    /// The local time.
    pub clock: LocalClock,
    /// The device class the decision is for.
    pub target: Target,
}

/// A decision and the rate state to store for the next one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// The decision.
    pub decision: Decision,
    /// The new rate state.
    pub rate: RateState,
}

fn mode_of(settings: &NotifySettings, message: &MessageNotice) -> (AccountMode, bool) {
    let account = settings
        .accounts
        .iter()
        .find(|a| a.account == message.account);
    let mode = account.map_or(settings.default_mode, |a| a.mode);
    let excluded = account.is_some_and(|a| {
        message
            .folder_id
            .as_ref()
            .is_some_and(|f| a.excluded_folders.iter().any(|x| x == f))
    });
    (mode, excluded)
}

fn condition(c: &Condition, m: &MessageNotice) -> bool {
    match c {
        Condition::SenderPerson(p) => m.sender_person.as_deref() == Some(p.as_str()),
        Condition::SenderDomain(d) => {
            let want = registrable_domain(d);
            want.is_some() && want.as_deref() == m.sender_domain.as_deref()
        }
        Condition::Kind(k) => m.kind == *k,
        Condition::Topic(t) => m.topics.contains(*t),
        Condition::HasItem(k) => m.items.contains(*k),
        Condition::Account(a) => m.account == *a,
        Condition::TrustAtLeast(l) => m.trust >= *l,
    }
}

fn matches(rule: &Rule, m: &MessageNotice) -> bool {
    match &rule.when {
        Match::All(cs) => cs.iter().take(MAX_CONDITIONS).all(|c| condition(c, m)),
        Match::Any(cs) => cs.iter().take(MAX_CONDITIONS).any(|c| condition(c, m)),
    }
}

/// Whether `clock` is inside any quiet window.
pub fn in_quiet_hours(windows: &[QuietWindow], clock: LocalClock) -> bool {
    let day = clock.weekday % 7;
    let yesterday = (day + 6) % 7;
    let minute = clock.minute.min(1439);
    windows.iter().any(|w| {
        let start = w.start_minute.min(1439);
        let end = w.end_minute.min(1440);
        let on = |d: u8| w.days & (1 << d) != 0;
        if start < end {
            on(day) && minute >= start && minute < end
        } else if start > end {
            (on(day) && minute >= start) || (on(yesterday) && minute < end)
        } else {
            false
        }
    })
}

fn none(reasons: ReasonSet) -> Decision {
    Decision {
        action: NotifyAction::None,
        urgency: Urgency::Passive,
        defer_ms: 0,
        coalesce: None,
        show: ShowPolicy {
            sender_name: false,
            sender_domain: false,
            person_name: false,
            subject_locked: false,
            subject_unlocked: false,
            code: CodeShow::Never,
            summary: false,
        },
        reasons,
        policy_version: POLICY_VERSION.to_owned(),
    }
}

fn sender_key(m: &MessageNotice) -> String {
    let who = m
        .sender_person
        .as_deref()
        .map(|p| format!("person:{p}"))
        .or_else(|| m.sender_domain.as_deref().map(|d| format!("domain:{d}")))
        .unwrap_or_else(|| "unknown".to_owned());
    let prefix = if m.trust == TrustLevel::Aligned {
        "a"
    } else {
        "u"
    };
    format!("{prefix}:{who}")
}

/// Whether a device makes the target defer: another class, in front, recent input, fresh
/// presence (a timestamp in the future is stale).
fn active_elsewhere(
    presence: &PresenceSnapshot,
    settings: &PresenceSettings,
    target: Target,
    now: i64,
) -> bool {
    presence.devices.iter().take(MAX_DEVICES).any(|d| {
        let age = now.saturating_sub(d.seen_at_ms);
        d.class != target
            && d.foreground
            && d.input_age_ms
                .is_some_and(|a| a <= settings.active_input_ms)
            && (0..=i64::from(settings.fresh_ms)).contains(&age)
    })
}

/// Decides one arrival from the stored `rate` and returns the decision with the new rate
/// state. Pure and deterministic; never panics.
pub fn decide(input: &NotifyInput<'_>, rate: &RateState) -> Outcome {
    let mut rate = rate.clone();
    let decision = decide_in_place(input, &mut rate);
    Outcome { decision, rate }
}

/// [`decide`] updating `rate` in place, for hosts that keep the state in memory between
/// arrivals (one state per account keeps it small). Same result as [`decide`].
pub fn decide_in_place(input: &NotifyInput<'_>, rate: &mut RateState) -> Decision {
    let m = input.message;
    let s = input.settings;
    let now = input.clock.now_ms;
    let mut reasons = ReasonSet::EMPTY;

    if !m.fresh {
        return none(Reason::NotFresh.into());
    }
    let burst = rate.arrival(&m.account, &s.rate, now);
    let (mode, excluded) = mode_of(s, m);
    if excluded
        || matches!(
            m.folder,
            FolderRole::Spam
                | FolderRole::Sent
                | FolderRole::Drafts
                | FolderRole::Archive
                | FolderRole::Trash
        )
    {
        return none(Reason::Folder.into());
    }
    if m.own {
        return none(Reason::Own.into());
    }
    if m.own_unverified {
        reasons.insert(Reason::OwnUnverified);
    }
    if matches!(
        m.spam_action,
        SpamAction::Tag | SpamAction::Reject | SpamAction::Greylist
    ) {
        return none(reasons.with(Reason::Spam));
    }
    let suspicious = m.score.is_suspicious();
    if suspicious {
        reasons.insert(Reason::Suspicious);
    }
    if mode == AccountMode::Off {
        return none(reasons.with(Reason::AccountOff));
    }
    if input.person.mode == PersonMode::Never {
        return none(reasons.with(Reason::PersonNever));
    }
    let aligned = m.trust == TrustLevel::Aligned;

    let mut action;
    let mut urgency = Urgency::Active;
    let mut breaks_quiet = false;
    let mut class = Class::Ordinary;

    let rule = s.rules.iter().take(MAX_RULES).find(|r| {
        if !matches(r, m) {
            return false;
        }
        if r.then == RuleOutcome::Alert(Urgency::TimeSensitive) && !aligned {
            reasons.insert(Reason::RuleUnverified);
            return false;
        }
        true
    });
    if let Some(rule) = rule {
        reasons.insert(Reason::Rule);
        match rule.then {
            RuleOutcome::Never => return none(reasons),
            RuleOutcome::Silent => action = NotifyAction::Silent,
            RuleOutcome::Alert(u) => {
                action = NotifyAction::Alert;
                urgency = u;
                breaks_quiet = u == Urgency::TimeSensitive;
            }
        }
    } else {
        let vip = input.person.vip && aligned;
        if input.person.vip && !aligned {
            reasons.insert(Reason::VipUnverified);
        }
        let always = input.person.mode == PersonMode::Always && aligned;
        if input.person.mode == PersonMode::Always && !aligned {
            reasons.insert(Reason::PersonUnverified);
        }
        if mode == AccountMode::VipOnly {
            if !vip {
                return none(reasons.with(Reason::VipOnly));
            }
            action = NotifyAction::Alert;
        } else {
            reasons.insert(Reason::ModeKind);
            action = match (mode, m.kind) {
                (_, MessageKind::Personal | MessageKind::Notification) | (AccountMode::All, _) => {
                    NotifyAction::Alert
                }
                _ => {
                    reasons.insert(Reason::ListOrBulk);
                    NotifyAction::Silent
                }
            };
            if always {
                reasons.insert(Reason::PersonAlways);
                action = NotifyAction::Alert;
            }
        }
        if vip {
            reasons.insert(Reason::Vip);
            action = NotifyAction::Alert;
            class = Class::Vip;
            breaks_quiet = true;
            if s.vip_time_sensitive {
                urgency = Urgency::TimeSensitive;
            }
        }
        let code = m.code.is_some_and(|c| c >= Confidence::Likely);
        if code && mode != AccountMode::VipOnly && !vip {
            reasons.insert(Reason::Code);
            action = NotifyAction::Alert;
            class = if aligned {
                Class::Code
            } else {
                Class::CodeUnverified
            };
            if aligned && s.codes_time_sensitive {
                urgency = Urgency::TimeSensitive;
            }
            breaks_quiet = aligned && s.codes_break_quiet;
        }
    }
    if suspicious && action == NotifyAction::Alert {
        action = NotifyAction::Silent;
    }
    if action == NotifyAction::Alert && in_quiet_hours(&s.quiet_hours, input.clock) {
        if breaks_quiet {
            reasons.insert(Reason::QuietBreakthrough);
        } else {
            reasons.insert(Reason::QuietHours);
            action = if s.digest {
                reasons.insert(Reason::Digest);
                NotifyAction::Digest
            } else {
                NotifyAction::Silent
            };
        }
    }
    let mut coalesce = None;
    if action == NotifyAction::Alert {
        let sender = sender_key(m);
        let thread_recent = m
            .thread
            .as_ref()
            .is_some_and(|t| rate.thread_recent(&m.account, &t.0, &s.rate, now));
        if thread_recent {
            reasons.insert(Reason::ThreadCoalesced);
            coalesce = Some(CoalesceKey {
                account: m.account.clone(),
                scope: CoalesceScope::Thread(
                    m.thread.as_ref().map(|t| t.0.clone()).unwrap_or_default(),
                ),
            });
        } else if burst && matches!(class, Class::Ordinary | Class::CodeUnverified) {
            reasons.insert(Reason::Burst);
            coalesce = Some(CoalesceKey {
                account: m.account.clone(),
                scope: CoalesceScope::Account,
            });
        } else if !rate.take(&m.account, &sender, class, &s.rate, now) {
            reasons.insert(Reason::RateLimited);
            coalesce = Some(CoalesceKey {
                account: m.account.clone(),
                scope: CoalesceScope::Sender(sender),
            });
        }
        if coalesce.is_some() {
            urgency = Urgency::Passive;
        }
    }
    if action != NotifyAction::Alert {
        urgency = Urgency::Passive;
    }
    let mut defer_ms = 0;
    if action == NotifyAction::Alert
        && s.presence.enabled
        && input.target != Target::Desktop
        && active_elsewhere(input.presence, &s.presence, input.target, now)
    {
        reasons.insert(Reason::PresenceDefer);
        defer_ms = if urgency == Urgency::TimeSensitive {
            s.presence.time_sensitive_defer_ms
        } else {
            s.presence.defer_ms
        };
    }
    if urgency == Urgency::TimeSensitive {
        reasons.insert(Reason::TimeSensitive);
    }
    let sensitive = m.topics.has_sensitive();
    if sensitive {
        reasons.insert(Reason::Sensitive);
    }
    let has_code = m.code.is_some();
    let show = ShowPolicy {
        sender_name: true,
        sender_domain: !aligned,
        person_name: aligned && m.sender_person.is_some(),
        subject_locked: (!sensitive || s.sensitive_on_lock_screen)
            && (!has_code || (s.codes_on_lock_screen && aligned)),
        subject_unlocked: true,
        code: match (has_code, s.codes_on_lock_screen && aligned) {
            (false, _) => CodeShow::Never,
            (true, true) => CodeShow::Always,
            (true, false) => CodeShow::Unlocked,
        },
        summary: s.summaries_in_notifications && m.summary_eligible && !suspicious,
    };
    Decision {
        action,
        urgency,
        defer_ms,
        coalesce,
        show,
        reasons,
        policy_version: POLICY_VERSION.to_owned(),
    }
}

/// At the end of a defer window: drop the held push when any device of the person's group has
/// shown or read `message` meanwhile, else deliver. Stale or missing presence never drops
/// anything.
pub fn confirm(
    decision: &Decision,
    message: &MessageRef,
    presence: &PresenceSnapshot,
) -> Confirmation {
    let seen = presence
        .devices
        .iter()
        .take(MAX_DEVICES)
        .any(|d| d.shown.iter().take(MAX_SHOWN).any(|s| s == message));
    let mut reasons = decision.reasons;
    if seen {
        reasons.insert(Reason::SeenElsewhere);
    }
    Confirmation {
        deliver: decision.action == NotifyAction::Alert && !seen,
        reasons,
    }
}

/// The device classes to send a withdrawal to after the message was read on `read_on`: every
/// class present in the snapshot plus phones (which hold pushed notifications), except the
/// reader's own class, in [`Target::ALL`] order.
pub fn withdraw_targets(read_on: Target, presence: &PresenceSnapshot) -> Vec<Target> {
    Target::ALL
        .into_iter()
        .filter(|t| *t != read_on)
        .filter(|t| {
            *t == Target::Phone
                || presence
                    .devices
                    .iter()
                    .take(MAX_DEVICES)
                    .any(|d| d.class == *t)
        })
        .collect()
}

#[cfg(test)]
mod tests;
