//! Load: 50 accounts with 10,000 fresh arrivals each within one minute, rotating senders and
//! domains, every eleventh carrying a code (1,000 per account in debug builds). Asserts the banners stay within what the
//! buckets allow and the rate state stays bounded; prints throughput.

use std::time::Instant;

use bento_category::{MessageKind, TopicSet};
use bento_insight::{Confidence, KindTags};
use bento_insight_view::{AccountRef, FolderRole, ScoreBucket, SpamAction};
use bento_notify::{
    LocalClock, MAX_SENDERS, MessageNotice, MessageRef, NotifyAction, NotifyInput, NotifySettings,
    PersonPrefs, PresenceSnapshot, RateState, Target, decide, decide_in_place,
};
use bento_trust::TrustLevel;

#[test]
fn bursts_of_arrivals_across_accounts() {
    let accounts = 50usize;
    let per_account = if cfg!(debug_assertions) {
        1_000
    } else {
        10_000
    };
    let settings = NotifySettings::default();
    let person = PersonPrefs::default();
    let presence = PresenceSnapshot::default();
    let mut rate = RateState::default();
    let start = 1_790_000_000_000i64;
    let total = accounts * per_account;
    let step = 60_000 / i64::try_from(total).unwrap();
    let mut banners = vec![0usize; accounts];
    let mut backfill_alerts = 0usize;
    let started = Instant::now();
    for i in 0..total {
        let account = i % accounts;
        let now = start + i64::try_from(i).unwrap() * step.max(0);
        let fresh = i % 100 != 0;
        let message = MessageNotice {
            message: MessageRef(format!("m{i}")),
            account: AccountRef(format!("acc{account}")),
            thread: None,
            folder: FolderRole::Inbox,
            folder_id: None,
            fresh,
            received_at_ms: now,
            own: false,
            own_unverified: false,
            spam_action: SpamAction::Accept,
            score: ScoreBucket::Ham,
            kind: MessageKind::Personal,
            topics: TopicSet::EMPTY,
            trust: if i % 3 == 0 {
                TrustLevel::Aligned
            } else {
                TrustLevel::Unverified
            },
            items: KindTags::EMPTY,
            code: (i % 11 == 0).then_some(Confidence::Certain),
            sender_person: None,
            sender_domain: Some(format!("s{}.example.net", i % 7_919)),
            summary_eligible: false,
        };
        let input = NotifyInput {
            message: &message,
            settings: &settings,
            person: &person,
            presence: &presence,
            clock: LocalClock {
                now_ms: now,
                weekday: 2,
                minute: 600,
            },
            target: Target::Phone,
        };
        let decision = if i % 1_000 == 0 {
            let out = decide(&input, &rate);
            let again = decide_in_place(&input, &mut rate.clone());
            assert_eq!(out.decision, again);
            rate = out.rate;
            out.decision
        } else {
            decide_in_place(&input, &mut rate)
        };
        let banner = decision.action == NotifyAction::Alert && decision.coalesce.is_none();
        if banner {
            banners[account] += 1;
        }
        if !fresh && decision.action != NotifyAction::None {
            backfill_alerts += 1;
        }
    }
    let elapsed = started.elapsed();
    assert_eq!(backfill_alerts, 0);
    for (a, b) in banners.iter().enumerate() {
        assert!(
            *b <= (6 + 2) * 2,
            "account {a}: {b} banners in one minute (ordinary plus aligned codes)"
        );
    }
    let (_, senders, _) = rate.sizes();
    assert!(senders <= MAX_SENDERS);
    println!(
        "{total} decisions in {elapsed:?} ({:.2} µs each), banners per account: {:?}",
        elapsed.as_secs_f64() * 1e6 / total as f64,
        &banners[..5]
    );
}
