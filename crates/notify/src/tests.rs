use bento_category::{MessageKind, Topic, TopicSet};
use bento_insight::{Confidence, KindTag, KindTags};
use bento_insight_view::{AccountRef, FolderRole, ScoreBucket, SpamAction};
use bento_trust::TrustLevel;
use proptest::prelude::*;

use super::*;

const NOW: i64 = 1_790_000_000_000;

fn notice() -> MessageNotice {
    MessageNotice {
        message: MessageRef("m1".into()),
        account: AccountRef("acc".into()),
        thread: None,
        folder: FolderRole::Inbox,
        folder_id: None,
        fresh: true,
        received_at_ms: NOW,
        own: false,
        own_unverified: false,
        spam_action: SpamAction::Accept,
        score: ScoreBucket::Ham,
        kind: MessageKind::Personal,
        topics: TopicSet::EMPTY,
        trust: TrustLevel::Aligned,
        items: KindTags::EMPTY,
        code: None,
        sender_person: Some("email:alice@example.com".into()),
        sender_domain: Some("example.com".into()),
        summary_eligible: false,
    }
}

fn clock(minute: u16) -> LocalClock {
    LocalClock {
        now_ms: NOW,
        weekday: 0,
        minute,
    }
}

struct Case {
    m: MessageNotice,
    s: NotifySettings,
    p: PersonPrefs,
    presence: PresenceSnapshot,
    rate: RateState,
    clock: LocalClock,
    target: Target,
}

impl Case {
    fn new() -> Self {
        Self {
            m: notice(),
            s: NotifySettings::default(),
            p: PersonPrefs::default(),
            presence: PresenceSnapshot::default(),
            rate: RateState::default(),
            clock: clock(600),
            target: Target::Phone,
        }
    }

    fn run(&self) -> Outcome {
        decide(
            &NotifyInput {
                message: &self.m,
                settings: &self.s,
                person: &self.p,
                presence: &self.presence,
                clock: self.clock,
                target: self.target,
            },
            &self.rate,
        )
    }

    fn decision(&self) -> Decision {
        self.run().decision
    }
}

fn has(d: &Decision, r: Reason) -> bool {
    d.reasons.contains(r)
}

#[test]
fn personal_mail_alerts_by_default() {
    let d = Case::new().decision();
    assert_eq!(
        (d.action, d.urgency),
        (NotifyAction::Alert, Urgency::Active)
    );
    assert!(has(&d, Reason::ModeKind));
    assert_eq!(d.policy_version, POLICY_VERSION);
}

#[test]
fn backfill_never_notifies_and_keeps_rate_state() {
    let mut c = Case::new();
    c.m.fresh = false;
    c.p.vip = true;
    c.m.code = Some(Confidence::Certain);
    let out = c.run();
    assert_eq!(out.decision.action, NotifyAction::None);
    assert!(has(&out.decision, Reason::NotFresh));
    assert_eq!(out.rate, RateState::default());
}

#[test]
fn freshness_comes_from_arrival_not_date() {
    let mut c = Case::new();
    c.m.received_at_ms = 0;
    assert_eq!(
        c.decision().action,
        NotifyAction::Alert,
        "an old Date or arrival time changes nothing"
    );
    c.m.received_at_ms = i64::MAX;
    assert_eq!(c.decision().action, NotifyAction::Alert);
}

#[test]
fn folders_never_alert() {
    for f in [
        FolderRole::Spam,
        FolderRole::Sent,
        FolderRole::Drafts,
        FolderRole::Archive,
        FolderRole::Trash,
    ] {
        let mut c = Case::new();
        c.m.folder = f;
        assert!(has(&c.decision(), Reason::Folder));
        assert_eq!(c.decision().action, NotifyAction::None);
    }
    let mut c = Case::new();
    c.m.folder = FolderRole::Other;
    c.m.folder_id = Some("lists".into());
    c.s.accounts.push(AccountSettings {
        account: AccountRef("acc".into()),
        mode: AccountMode::All,
        excluded_folders: vec!["lists".into()],
    });
    assert_eq!(c.decision().action, NotifyAction::None);
}

#[test]
fn own_mail_is_silent_but_unaligned_own_address_is_not_own() {
    let mut c = Case::new();
    c.m.own = true;
    assert_eq!(c.decision().action, NotifyAction::None);
    let mut c = Case::new();
    c.m.own_unverified = true;
    c.m.trust = TrustLevel::Unverified;
    let d = c.decision();
    assert_eq!(d.action, NotifyAction::Alert);
    assert!(has(&d, Reason::OwnUnverified));
}

#[test]
fn spam_and_suspicious() {
    for a in [SpamAction::Tag, SpamAction::Reject, SpamAction::Greylist] {
        let mut c = Case::new();
        c.m.spam_action = a;
        assert_eq!(c.decision().action, NotifyAction::None);
    }
    let mut c = Case::new();
    c.m.score = ScoreBucket::Suspicious;
    c.p.vip = true;
    c.m.code = Some(Confidence::Certain);
    let d = c.decision();
    assert_eq!(d.action, NotifyAction::Silent);
    assert!(has(&d, Reason::Suspicious));
}

#[test]
fn account_modes() {
    let mut c = Case::new();
    c.s.default_mode = AccountMode::Off;
    assert!(has(&c.decision(), Reason::AccountOff));
    c.s.default_mode = AccountMode::Important;
    c.m.kind = MessageKind::Bulk;
    let d = c.decision();
    assert_eq!(d.action, NotifyAction::Silent);
    assert!(has(&d, Reason::ListOrBulk));
    c.s.default_mode = AccountMode::All;
    assert_eq!(c.decision().action, NotifyAction::Alert);
    c.s.default_mode = AccountMode::VipOnly;
    c.m.kind = MessageKind::Personal;
    assert_eq!(c.decision().action, NotifyAction::None);
    c.p.vip = true;
    assert_eq!(c.decision().action, NotifyAction::Alert);
}

#[test]
fn person_never_applies_at_any_trust() {
    for trust in [
        TrustLevel::Unverified,
        TrustLevel::Unknown,
        TrustLevel::Aligned,
    ] {
        let mut c = Case::new();
        c.m.trust = trust;
        c.p.mode = PersonMode::Never;
        c.m.code = Some(Confidence::Certain);
        assert_eq!(c.decision().action, NotifyAction::None);
    }
}

#[test]
fn attack_forged_vip_gets_no_escalation() {
    let mut c = Case::new();
    c.p.vip = true;
    c.s.vip_time_sensitive = true;
    c.s.quiet_hours = vec![QuietWindow {
        days: 0x7f,
        start_minute: 0,
        end_minute: 1440,
    }];
    c.m.trust = TrustLevel::Unverified;
    let d = c.decision();
    assert_ne!(d.urgency, Urgency::TimeSensitive);
    assert_eq!(
        d.action,
        NotifyAction::Silent,
        "quiet hours hold for a forged VIP"
    );
    assert!(has(&d, Reason::VipUnverified) && !has(&d, Reason::Vip));
    c.m.trust = TrustLevel::Aligned;
    let d = c.decision();
    assert_eq!(
        (d.action, d.urgency),
        (NotifyAction::Alert, Urgency::TimeSensitive)
    );
    assert!(has(&d, Reason::QuietBreakthrough));
}

#[test]
fn attack_forged_vip_in_vip_only_mode_is_dropped() {
    let mut c = Case::new();
    c.s.default_mode = AccountMode::VipOnly;
    c.p.vip = true;
    c.m.trust = TrustLevel::Relayed;
    assert_eq!(c.decision().action, NotifyAction::None);
}

#[test]
fn person_always_needs_alignment() {
    let mut c = Case::new();
    c.m.kind = MessageKind::Bulk;
    c.p.mode = PersonMode::Always;
    assert_eq!(c.decision().action, NotifyAction::Alert);
    c.m.trust = TrustLevel::Unknown;
    let d = c.decision();
    assert_eq!(d.action, NotifyAction::Silent);
    assert!(has(&d, Reason::PersonUnverified));
}

#[test]
fn attack_forged_bank_does_not_fire_a_time_sensitive_rule() {
    let mut c = Case::new();
    c.m.sender_domain = Some("examplebank.com".into());
    c.m.trust = TrustLevel::Unverified;
    c.s.rules.push(Rule {
        when: Match::All(vec![Condition::SenderDomain(
            "alerts.examplebank.com".into(),
        )]),
        then: RuleOutcome::Alert(Urgency::TimeSensitive),
    });
    let d = c.decision();
    assert!(has(&d, Reason::RuleUnverified) && !has(&d, Reason::Rule));
    assert_eq!(d.urgency, Urgency::Active);
    c.m.trust = TrustLevel::Aligned;
    let d = c.decision();
    assert!(has(&d, Reason::Rule));
    assert_eq!(d.urgency, Urgency::TimeSensitive);
}

#[test]
fn rules_first_match_wins_and_lower_freely() {
    let mut c = Case::new();
    c.m.trust = TrustLevel::Unverified;
    c.s.rules = vec![
        Rule {
            when: Match::Any(vec![Condition::Kind(MessageKind::Personal)]),
            then: RuleOutcome::Silent,
        },
        Rule {
            when: Match::All(vec![]),
            then: RuleOutcome::Alert(Urgency::Active),
        },
    ];
    assert_eq!(c.decision().action, NotifyAction::Silent);
    c.s.rules[0].then = RuleOutcome::Never;
    assert_eq!(c.decision().action, NotifyAction::None);
    c.s.rules[0].when = Match::Any(vec![]);
    assert_eq!(
        c.decision().action,
        NotifyAction::Alert,
        "an empty Any never matches"
    );
}

#[test]
fn rule_conditions() {
    let mut m = notice();
    m.topics = TopicSet::from(Topic::Travel);
    m.items = KindTags::from(KindTag::Reservation);
    let all = [
        Condition::SenderPerson("email:alice@example.com".into()),
        Condition::SenderDomain("mail.example.com".into()),
        Condition::Kind(MessageKind::Personal),
        Condition::Topic(Topic::Travel),
        Condition::HasItem(KindTag::Reservation),
        Condition::Account(AccountRef("acc".into())),
        Condition::TrustAtLeast(TrustLevel::Relayed),
    ];
    for c in &all {
        assert!(condition(c, &m), "{c:?}");
    }
    assert!(!condition(&Condition::SenderDomain("co.uk".into()), &m));
    assert!(!condition(
        &Condition::TrustAtLeast(TrustLevel::Aligned),
        &MessageNotice {
            trust: TrustLevel::Unknown,
            ..m.clone()
        }
    ));
}

#[test]
fn rules_beyond_the_cap_are_ignored() {
    let mut c = Case::new();
    c.s.rules = vec![
        Rule {
            when: Match::Any(vec![Condition::Kind(MessageKind::Bulk)]),
            then: RuleOutcome::Never,
        };
        MAX_RULES
    ];
    c.s.rules.push(Rule {
        when: Match::All(vec![]),
        then: RuleOutcome::Never,
    });
    assert_eq!(c.decision().action, NotifyAction::Alert);
}

#[test]
fn codes_alert_and_escalate_only_when_aligned_and_opted_in() {
    let mut c = Case::new();
    c.m.kind = MessageKind::Bulk;
    c.m.code = Some(Confidence::Likely);
    c.s.codes_time_sensitive = true;
    c.m.trust = TrustLevel::Unverified;
    let d = c.decision();
    assert_eq!(
        (d.action, d.urgency),
        (NotifyAction::Alert, Urgency::Active)
    );
    assert!(has(&d, Reason::Code));
    c.m.trust = TrustLevel::Aligned;
    assert_eq!(c.decision().urgency, Urgency::TimeSensitive);
    c.m.code = Some(Confidence::Possible);
    assert_eq!(c.decision().action, NotifyAction::Silent);
}

#[test]
fn quiet_hours_with_wraparound_and_exceptions() {
    let night = QuietWindow {
        days: 1,
        start_minute: 22 * 60,
        end_minute: 7 * 60,
    };
    assert!(in_quiet_hours(
        &[night],
        LocalClock {
            now_ms: 0,
            weekday: 0,
            minute: 23 * 60
        }
    ));
    assert!(in_quiet_hours(
        &[night],
        LocalClock {
            now_ms: 0,
            weekday: 1,
            minute: 60
        }
    ));
    assert!(!in_quiet_hours(
        &[night],
        LocalClock {
            now_ms: 0,
            weekday: 1,
            minute: 23 * 60
        }
    ));
    assert!(!in_quiet_hours(
        &[night],
        LocalClock {
            now_ms: 0,
            weekday: 0,
            minute: 12 * 60
        }
    ));
    let mut c = Case::new();
    c.s.quiet_hours = vec![night];
    c.clock = clock(23 * 60);
    let d = c.decision();
    assert_eq!(d.action, NotifyAction::Silent);
    assert!(has(&d, Reason::QuietHours));
    c.s.digest = true;
    assert_eq!(c.decision().action, NotifyAction::Digest);
    c.m.code = Some(Confidence::Certain);
    c.s.codes_break_quiet = true;
    assert_eq!(c.decision().action, NotifyAction::Alert);
    c.m.trust = TrustLevel::Unverified;
    assert_eq!(
        c.decision().action,
        NotifyAction::Digest,
        "breakthrough needs alignment"
    );
}

fn active_desktop(seen_at_ms: i64, input: Option<u32>) -> PresenceSnapshot {
    PresenceSnapshot {
        devices: vec![DevicePresence {
            class: Target::Desktop,
            foreground: true,
            input_age_ms: input,
            seen_at_ms,
            shown: vec![],
        }],
    }
}

#[test]
fn presence_defers_phones_and_never_drops_on_stale_data() {
    let mut c = Case::new();
    c.presence = active_desktop(NOW - 10_000, Some(5_000));
    let d = c.decision();
    assert_eq!(d.defer_ms, 90_000);
    assert!(has(&d, Reason::PresenceDefer));
    c.presence = active_desktop(NOW - 61_000, Some(5_000));
    assert_eq!(c.decision().defer_ms, 0, "stale presence");
    c.presence = active_desktop(NOW + 3_600_000, Some(5_000));
    assert_eq!(
        c.decision().defer_ms,
        0,
        "presence from the future is stale"
    );
    c.presence = active_desktop(NOW, Some(200_000));
    assert_eq!(c.decision().defer_ms, 0, "idle input");
    c.presence = active_desktop(NOW, None);
    assert_eq!(c.decision().defer_ms, 0);
    c.presence = active_desktop(NOW, Some(0));
    c.target = Target::Desktop;
    assert_eq!(c.decision().defer_ms, 0, "same class never defers");
    c.target = Target::Phone;
    c.s.presence.enabled = false;
    assert_eq!(c.decision().defer_ms, 0);
}

#[test]
fn time_sensitive_defers_at_most_ten_seconds() {
    let mut c = Case::new();
    c.p.vip = true;
    c.s.vip_time_sensitive = true;
    c.presence = active_desktop(NOW, Some(0));
    assert_eq!(c.decision().defer_ms, 10_000);
}

#[test]
fn confirm_drops_only_when_seen_and_lying_device_only_delays() {
    let mut c = Case::new();
    c.presence = active_desktop(NOW, Some(0));
    let d = c.decision();
    let seen = PresenceSnapshot {
        devices: vec![DevicePresence {
            shown: vec![MessageRef("m1".into())],
            ..active_desktop(NOW, Some(0)).devices[0].clone()
        }],
    };
    let r = confirm(&d, &MessageRef("m1".into()), &seen);
    assert!(!r.deliver && r.reasons.contains(Reason::SeenElsewhere));
    let r = confirm(&d, &MessageRef("m1".into()), &c.presence);
    assert!(r.deliver, "active but not shown: deliver after the window");
    let r = confirm(&d, &MessageRef("m1".into()), &PresenceSnapshot::default());
    assert!(r.deliver);
}

#[test]
fn withdrawal_targets() {
    let p = active_desktop(NOW, Some(0));
    assert_eq!(withdraw_targets(Target::Desktop, &p), [Target::Phone]);
    assert_eq!(withdraw_targets(Target::Phone, &p), [Target::Desktop]);
    assert!(withdraw_targets(Target::Phone, &PresenceSnapshot::default()).is_empty());
}

#[test]
fn thread_alerts_coalesce_in_place() {
    let mut c = Case::new();
    c.m.thread = Some(ThreadRef("t1".into()));
    let first = c.run();
    assert!(first.decision.coalesce.is_none());
    c.rate = first.rate;
    c.clock.now_ms += 30_000;
    let second = c.run();
    assert!(has(&second.decision, Reason::ThreadCoalesced));
    assert_eq!(second.decision.urgency, Urgency::Passive);
    assert_eq!(
        second.decision.coalesce.as_ref().map(|k| &k.scope),
        Some(&CoalesceScope::Thread("t1".into()))
    );
    c.rate = second.rate;
    c.clock.now_ms += 10 * 60_000;
    assert!(
        c.run().decision.coalesce.is_none(),
        "an old thread alerts again"
    );
}

fn flood(
    c: &mut Case,
    n: usize,
    step_ms: i64,
    mut each: impl FnMut(&mut MessageNotice, usize),
) -> Vec<Decision> {
    let mut out = Vec::new();
    for i in 0..n {
        each(&mut c.m, i);
        let o = c.run();
        c.rate = o.rate;
        c.clock.now_ms += step_ms;
        out.push(o.decision);
    }
    out
}

fn banners(ds: &[Decision]) -> usize {
    ds.iter()
        .filter(|d| d.action == NotifyAction::Alert && d.coalesce.is_none())
        .count()
}

#[test]
fn account_bucket_limits_rotating_senders() {
    let mut c = Case::new();
    c.m.trust = TrustLevel::Unverified;
    let ds = flood(&mut c, 40, 1_000, |m, i| {
        m.sender_person = None;
        m.sender_domain = Some(format!("s{i}.example.net"));
    });
    assert_eq!(banners(&ds), 6 + 1, "six, plus one refill in 40 s");
    assert!(ds.iter().skip(7).any(|d| has(d, Reason::RateLimited)));
}

#[test]
fn sender_bucket_limits_one_sender() {
    let mut c = Case::new();
    let ds = flood(&mut c, 10, 1_000, |_, _| {});
    assert_eq!(banners(&ds), 3);
}

#[test]
fn burst_switches_account_to_coalesced_only() {
    let mut c = Case::new();
    c.m.trust = TrustLevel::Unverified;
    let ds = flood(&mut c, 60, 500, |m, i| {
        m.sender_domain = Some(format!("s{i}.example.net"));
        m.sender_person = None;
    });
    assert!(has(&ds[59], Reason::Burst));
    c.clock.now_ms += 5 * 60_000;
    c.m.sender_domain = Some("later.example.net".into());
    assert!(
        has(&c.decision(), Reason::Burst),
        "burst holds for ten minutes"
    );
    c.clock.now_ms += 6 * 60_000;
    assert!(!has(&c.decision(), Reason::Burst));
}

#[test]
fn attack_flood_never_starves_vip_or_codes() {
    let mut c = Case::new();
    c.m.trust = TrustLevel::Unverified;
    flood(&mut c, 500, 10, |m, i| {
        m.sender_domain = Some(format!("s{i}.example.net"));
        m.sender_person = None;
    });
    c.m.trust = TrustLevel::Aligned;
    c.p.vip = true;
    c.m.sender_person = Some("email:vip@example.com".into());
    let d = c.decision();
    assert_eq!(d.action, NotifyAction::Alert);
    assert!(
        d.coalesce.is_none(),
        "VIP has its own bucket and ignores burst mode"
    );
    c.p.vip = false;
    c.m.code = Some(Confidence::Certain);
    c.m.sender_domain = Some("accounts.example.com".into());
    c.m.sender_person = None;
    assert!(
        c.decision().coalesce.is_none(),
        "codes have their own bucket"
    );
}

#[test]
fn attack_code_flood_from_one_domain_stays_in_its_bucket() {
    let mut c = Case::new();
    c.m.code = Some(Confidence::Certain);
    c.m.sender_person = None;
    c.m.sender_domain = Some("attacker.example.net".into());
    c.m.trust = TrustLevel::Unverified;
    let ds = flood(&mut c, 30, 100, |_, _| {});
    assert_eq!(banners(&ds), 3);
    c.m.sender_domain = Some("bank.example.com".into());
    assert!(
        c.decision().coalesce.is_none(),
        "another domain's bucket is untouched"
    );
}

#[test]
fn attack_rotating_code_flood_is_bounded() {
    let mut c = Case::new();
    c.m.trust = TrustLevel::Unverified;
    c.m.code = Some(Confidence::Certain);
    let ds = flood(&mut c, 40, 1_000, |m, i| {
        m.sender_person = None;
        m.sender_domain = Some(format!("bank{i}.example.net"));
    });
    assert_eq!(
        banners(&ds),
        6 + 1,
        "unaligned codes share the account bucket"
    );
    assert!(ds.iter().skip(7).any(|d| has(d, Reason::RateLimited)));
}

#[test]
fn attack_rotating_code_flood_over_minutes_is_bounded() {
    let mut c = Case::new();
    c.m.trust = TrustLevel::Unverified;
    c.m.code = Some(Confidence::Certain);
    let ds = flood(&mut c, 1_000, 100, |m, i| {
        m.sender_person = None;
        m.sender_domain = Some(format!("bank{i}.example.net"));
    });
    assert!(banners(&ds) <= 6 + 4, "{} banners", banners(&ds));
    assert!(
        has(&ds[999], Reason::Burst),
        "unaligned codes are coalesced in burst mode"
    );
}

#[test]
fn attack_aligned_rotating_code_flood_is_bounded() {
    let mut c = Case::new();
    c.m.trust = TrustLevel::Aligned;
    c.m.code = Some(Confidence::Certain);
    let ds = flood(&mut c, 40, 1_000, |m, i| {
        m.sender_person = None;
        m.sender_domain = Some(format!("bank{i}.example.net"));
    });
    assert_eq!(
        banners(&ds),
        6 + 1,
        "aligned codes share the account code bucket"
    );
}

#[test]
fn attack_forged_sender_cannot_drain_the_real_senders_bucket() {
    let mut c = Case::new();
    c.m.code = Some(Confidence::Certain);
    c.m.sender_person = None;
    c.m.sender_domain = Some("bank.example.com".into());
    c.m.trust = TrustLevel::Unverified;
    flood(&mut c, 30, 100, |_, _| {});
    c.m.trust = TrustLevel::Aligned;
    assert!(c.decision().coalesce.is_none());
}

#[test]
fn show_policy_follows_trust_topic_and_codes() {
    let mut c = Case::new();
    let d = c.decision();
    assert!(d.show.person_name && !d.show.sender_domain && d.show.subject_locked);
    c.m.trust = TrustLevel::Unverified;
    let d = c.decision();
    assert!(!d.show.person_name && d.show.sender_domain);
    c.m.topics = TopicSet::from(Topic::Finance);
    let d = c.decision();
    assert!(!d.show.subject_locked && d.show.subject_unlocked && has(&d, Reason::Sensitive));
    let mut c = Case::new();
    c.m.code = Some(Confidence::Likely);
    assert_eq!(c.decision().show.code, CodeShow::Unlocked);
    assert!(!c.decision().show.subject_locked);
    c.s.codes_on_lock_screen = true;
    assert_eq!(c.decision().show.code, CodeShow::Always);
    c.m.trust = TrustLevel::Relayed;
    assert_eq!(c.decision().show.code, CodeShow::Unlocked);
    let mut c = Case::new();
    c.m.summary_eligible = true;
    assert!(
        !c.decision().show.summary,
        "summaries in notifications are off by default"
    );
    c.s.summaries_in_notifications = true;
    assert!(c.decision().show.summary);
}

#[test]
fn rate_state_stays_bounded() {
    let mut c = Case::new();
    flood(&mut c, MAX_SENDERS + 500, 1, |m, i| {
        m.sender_person = None;
        m.sender_domain = Some(format!("s{i}.example.net"));
        m.thread = Some(ThreadRef(format!("t{i}")));
        m.account = AccountRef(format!("a{}", i % (MAX_ACCOUNTS + 10)));
    });
    let (a, s, t) = c.rate.sizes();
    assert!(a <= MAX_ACCOUNTS && s <= MAX_SENDERS && t <= MAX_THREADS);
}

#[test]
fn time_going_backwards_never_refills() {
    let mut c = Case::new();
    let ds = flood(&mut c, 3, 0, |_, _| {});
    assert_eq!(banners(&ds), 3);
    c.clock.now_ms -= 3_600_000;
    assert!(c.decision().coalesce.is_some());
}

fn arb_notice() -> impl Strategy<Value = (MessageNotice, PersonPrefs, u8, u16, bool)> {
    (
        any::<bool>(),
        0u8..7,
        0u8..4,
        0u8..4,
        any::<bool>(),
        0u8..3,
        any::<bool>(),
        any::<bool>(),
        0u16..1440,
        any::<bool>(),
    )
        .prop_map(
            |(fresh, folder, kind, trust, vip, code, suspicious, never, minute, quiet)| {
                let mut m = notice();
                m.fresh = fresh;
                m.folder = [
                    FolderRole::Inbox,
                    FolderRole::Archive,
                    FolderRole::Sent,
                    FolderRole::Drafts,
                    FolderRole::Spam,
                    FolderRole::Trash,
                    FolderRole::Other,
                ][folder as usize];
                m.kind = [
                    MessageKind::Personal,
                    MessageKind::List,
                    MessageKind::Bulk,
                    MessageKind::Notification,
                ][kind as usize];
                m.trust = [
                    TrustLevel::Unverified,
                    TrustLevel::Unknown,
                    TrustLevel::Relayed,
                    TrustLevel::Aligned,
                ][trust as usize];
                m.code =
                    [None, Some(Confidence::Possible), Some(Confidence::Certain)][code as usize];
                if suspicious {
                    m.score = ScoreBucket::Suspicious;
                }
                let p = PersonPrefs {
                    vip,
                    mode: if never {
                        PersonMode::Never
                    } else {
                        PersonMode::Default
                    },
                };
                (m, p, 0, minute, quiet)
            },
        )
}

proptest! {
    #[test]
    fn invariants((m, p, _, minute, quiet) in arb_notice()) {
        let mut c = Case::new();
        c.m = m;
        c.p = p;
        c.s.vip_time_sensitive = true;
        c.s.codes_time_sensitive = true;
        c.clock = clock(minute);
        if quiet {
            c.s.quiet_hours = vec![QuietWindow { days: 0x7f, start_minute: 0, end_minute: 1440 }];
        }
        let d = c.decision();
        prop_assert_eq!(&d, &c.decision(), "deterministic");
        if !c.m.fresh {
            prop_assert_eq!(d.action, NotifyAction::None);
        }
        if c.m.trust != TrustLevel::Aligned {
            prop_assert!(d.urgency != Urgency::TimeSensitive, "no escalation without alignment");
            prop_assert!(!d.reasons.contains(Reason::QuietBreakthrough));
            prop_assert!(!d.reasons.contains(Reason::Vip));
        }
        if c.p.mode == PersonMode::Never || c.m.score.is_suspicious() {
            prop_assert!(d.action <= NotifyAction::Silent);
        }
        let base_action = d.action;
        let mut lower = Case::new();
        lower.m = c.m.clone();
        lower.p = c.p;
        lower.clock = c.clock;
        lower.s = c.s.clone();
        lower.s.rules = vec![Rule { when: Match::All(vec![]), then: RuleOutcome::Silent }];
        prop_assert!(lower.decision().action <= base_action.max(NotifyAction::Silent));
        lower.s.rules = vec![Rule { when: Match::All(vec![]), then: RuleOutcome::Never }];
        prop_assert_eq!(lower.decision().action, NotifyAction::None);
        lower.s.rules.clear();
        lower.s.quiet_hours = vec![QuietWindow { days: 0x7f, start_minute: 0, end_minute: 1440 }];
        prop_assert!(lower.decision().action <= base_action || !quiet && base_action == NotifyAction::Alert && lower.decision().action == NotifyAction::Alert);
        lower.s.default_mode = AccountMode::Off;
        prop_assert_eq!(lower.decision().action, NotifyAction::None);
    }
}

#[test]
fn regression_oversized_stored_rate_state_is_trimmed_on_load() {
    let mut c = Case::new();
    c.m.trust = TrustLevel::Unverified;
    c.rate = c.run().rate;
    let json = serde_json::to_value(&c.rate).unwrap();
    let template = json["senders"][0].clone();
    let senders: Vec<serde_json::Value> = (0..MAX_SENDERS * 2)
        .map(|i| {
            let mut e = template.clone();
            e["key"] = format!("u:domain:s{i}.example.net").into();
            e["last_ms"] = i64::try_from(i).unwrap().into();
            e
        })
        .collect();
    let mut oversized = json;
    oversized["senders"] = senders.into();
    let loaded: RateState = serde_json::from_value(oversized).unwrap();
    assert_eq!(loaded.sizes().1, MAX_SENDERS);
    let again: RateState = serde_json::from_value(serde_json::to_value(&loaded).unwrap()).unwrap();
    assert_eq!(again, loaded);
}
