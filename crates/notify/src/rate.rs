use std::collections::BTreeMap;

use bento_insight_view::AccountRef;
use serde::{Deserialize, Serialize};

use crate::types::{BucketSpec, RateSettings};

/// Accounts tracked in a [`RateState`], at most.
pub const MAX_ACCOUNTS: usize = 256;
/// Sender buckets tracked, at most; the least recently used is evicted first.
pub const MAX_SENDERS: usize = 4_096;
/// Thread marks tracked, at most; the oldest is evicted first.
pub const MAX_THREADS: usize = 1_024;

/// A token bucket in thousandths of a token. A bucket never seen is full.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Bucket {
    level_milli: u64,
    at_ms: i64,
}

impl Bucket {
    fn full(spec: BucketSpec, now: i64) -> Self {
        Self {
            level_milli: u64::from(spec.capacity) * 1000,
            at_ms: now,
        }
    }

    fn refill(&mut self, spec: BucketSpec, now: i64) {
        if now > self.at_ms {
            let elapsed = u64::try_from(now - self.at_ms).unwrap_or(u64::MAX);
            let add = elapsed.saturating_mul(1000) / u64::from(spec.refill_ms.max(1));
            self.level_milli = self
                .level_milli
                .saturating_add(add)
                .min(u64::from(spec.capacity) * 1000);
            self.at_ms = now;
        }
    }

    fn has(&mut self, spec: BucketSpec, now: i64) -> bool {
        self.refill(spec, now);
        self.level_milli >= 1000
    }

    fn take(&mut self, spec: BucketSpec, now: i64) {
        self.refill(spec, now);
        self.level_milli = self.level_milli.saturating_sub(1000);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
struct AccountRate {
    account: AccountRef,
    general: Bucket,
    vip: Bucket,
    #[serde(default)]
    code: Option<Bucket>,
    burst_start_ms: i64,
    burst_count: u32,
    coalesce_until_ms: i64,
    last_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
struct SenderRate {
    account: AccountRef,
    key: String,
    general: Bucket,
    code: Bucket,
    last_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
struct ThreadMark {
    account: AccountRef,
    thread: String,
    at_ms: i64,
}

/// Token buckets, burst windows and thread marks: a value the host stores and passes back to
/// every [`crate::decide`]. Bounded by [`MAX_ACCOUNTS`], [`MAX_SENDERS`] and [`MAX_THREADS`]:
/// when a table is full, the least recently used quarter is evicted (ties by key), so eviction
/// is deterministic and costs amortized logarithmic time. Deserializing keeps only the most
/// recently used entries up to the same bounds. Time going backwards never refills.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct RateState {
    #[serde(with = "entries")]
    accounts: BTreeMap<AccountRef, AccountRate>,
    #[serde(with = "entries")]
    senders: BTreeMap<(AccountRef, String), SenderRate>,
    #[serde(with = "entries")]
    threads: BTreeMap<(AccountRef, String), ThreadMark>,
}

trait Keyed {
    type Key: Ord + Clone;
    const MAX: usize;
    fn key(&self) -> Self::Key;
    fn last(&self) -> i64;
}

impl Keyed for AccountRate {
    type Key = AccountRef;
    const MAX: usize = MAX_ACCOUNTS;
    fn key(&self) -> AccountRef {
        self.account.clone()
    }
    fn last(&self) -> i64 {
        self.last_ms
    }
}

impl Keyed for SenderRate {
    type Key = (AccountRef, String);
    const MAX: usize = MAX_SENDERS;
    fn key(&self) -> Self::Key {
        (self.account.clone(), self.key.clone())
    }
    fn last(&self) -> i64 {
        self.last_ms
    }
}

impl Keyed for ThreadMark {
    type Key = (AccountRef, String);
    const MAX: usize = MAX_THREADS;
    fn key(&self) -> Self::Key {
        (self.account.clone(), self.thread.clone())
    }
    fn last(&self) -> i64 {
        self.at_ms
    }
}

mod entries {
    use std::collections::BTreeMap;

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::Keyed;

    pub fn serialize<S: Serializer, V: Keyed + Serialize>(
        map: &BTreeMap<V::Key, V>,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        s.collect_seq(map.values())
    }

    pub fn deserialize<'de, D: Deserializer<'de>, V: Keyed + Deserialize<'de>>(
        d: D,
    ) -> Result<BTreeMap<V::Key, V>, D::Error> {
        let mut map: BTreeMap<V::Key, V> = Vec::<V>::deserialize(d)?
            .into_iter()
            .map(|v| (v.key(), v))
            .collect();
        if map.len() > V::MAX {
            let mut order: Vec<(i64, V::Key)> = map.values().map(|v| (v.last(), v.key())).collect();
            order.sort();
            let excess = map.len() - V::MAX;
            for (_, key) in order.into_iter().take(excess) {
                map.remove(&key);
            }
        }
        Ok(map)
    }
}

fn make_room<V: Keyed>(map: &mut BTreeMap<V::Key, V>, max: usize) {
    if map.len() < max {
        return;
    }
    let mut order: Vec<(i64, V::Key)> = map.values().map(|v| (v.last(), v.key())).collect();
    order.sort();
    for (_, key) in order.into_iter().take((max / 4).max(1)) {
        map.remove(&key);
    }
}

/// Which bucket an alert draws from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    Ordinary,
    Vip,
    /// An aligned code: the sender's code bucket and the account's code bucket.
    Code,
    /// An unaligned code: the sender's code bucket and the account's ordinary bucket, so
    /// rotating forged senders cannot multiply alerts.
    CodeUnverified,
}

impl RateState {
    /// The number of tracked accounts, senders and threads.
    pub fn sizes(&self) -> (usize, usize, usize) {
        (self.accounts.len(), self.senders.len(), self.threads.len())
    }

    fn account(&mut self, account: &AccountRef, s: &RateSettings, now: i64) -> &mut AccountRate {
        if !self.accounts.contains_key(account) {
            make_room(&mut self.accounts, MAX_ACCOUNTS);
            self.accounts.insert(
                account.clone(),
                AccountRate {
                    account: account.clone(),
                    general: Bucket::full(s.account, now),
                    vip: Bucket::full(s.vip, now),
                    code: Some(Bucket::full(s.account_code, now)),
                    burst_start_ms: now,
                    burst_count: 0,
                    coalesce_until_ms: i64::MIN,
                    last_ms: now,
                },
            );
        }
        let a = self.accounts.get_mut(account).expect("inserted above");
        a.last_ms = a.last_ms.max(now);
        a
    }

    fn sender(
        &mut self,
        account: &AccountRef,
        key: &str,
        s: &RateSettings,
        now: i64,
    ) -> &mut SenderRate {
        let k = (account.clone(), key.to_owned());
        if !self.senders.contains_key(&k) {
            make_room(&mut self.senders, MAX_SENDERS);
            self.senders.insert(
                k.clone(),
                SenderRate {
                    account: account.clone(),
                    key: key.to_owned(),
                    general: Bucket::full(s.sender, now),
                    code: Bucket::full(s.code, now),
                    last_ms: now,
                },
            );
        }
        let x = self.senders.get_mut(&k).expect("inserted above");
        x.last_ms = x.last_ms.max(now);
        x
    }

    /// Counts a fresh arrival; returns whether the account is in burst mode.
    pub(crate) fn arrival(&mut self, account: &AccountRef, s: &RateSettings, now: i64) -> bool {
        let a = self.account(account, s, now);
        if now < a.burst_start_ms || now - a.burst_start_ms >= i64::from(s.burst_window_ms) {
            a.burst_start_ms = now;
            a.burst_count = 0;
        }
        a.burst_count = a.burst_count.saturating_add(1);
        if a.burst_count > s.burst_threshold {
            a.coalesce_until_ms = now.saturating_add(i64::from(s.burst_hold_ms));
        }
        now < a.coalesce_until_ms
    }

    /// Whether an alert in `thread` alerted within the window; records this alert.
    pub(crate) fn thread_recent(
        &mut self,
        account: &AccountRef,
        thread: &str,
        s: &RateSettings,
        now: i64,
    ) -> bool {
        let k = (account.clone(), thread.to_owned());
        if let Some(t) = self.threads.get_mut(&k) {
            let recent = now >= t.at_ms && now - t.at_ms < i64::from(s.thread_window_ms);
            t.at_ms = t.at_ms.max(now);
            return recent;
        }
        make_room(&mut self.threads, MAX_THREADS);
        self.threads.insert(
            k,
            ThreadMark {
                account: account.clone(),
                thread: thread.to_owned(),
                at_ms: now,
            },
        );
        false
    }

    /// Takes the tokens an alert of `class` needs; `false` (and nothing taken) when a bucket is
    /// empty.
    pub(crate) fn take(
        &mut self,
        account: &AccountRef,
        sender: &str,
        class: Class,
        s: &RateSettings,
        now: i64,
    ) -> bool {
        match class {
            Class::Vip => {
                let a = self.account(account, s, now);
                if a.vip.has(s.vip, now) {
                    a.vip.take(s.vip, now);
                    true
                } else {
                    false
                }
            }
            Class::Code | Class::CodeUnverified => {
                let aligned = class == Class::Code;
                let a = self.account(account, s, now);
                let account_ok = if aligned {
                    a.code
                        .get_or_insert_with(|| Bucket::full(s.account_code, now))
                        .has(s.account_code, now)
                } else {
                    a.general.has(s.account, now)
                };
                let sender_ok = self.sender(account, sender, s, now).code.has(s.code, now);
                if !(account_ok && sender_ok) {
                    return false;
                }
                let a = self.account(account, s, now);
                if aligned {
                    if let Some(b) = a.code.as_mut() {
                        b.take(s.account_code, now);
                    }
                } else {
                    a.general.take(s.account, now);
                }
                self.sender(account, sender, s, now).code.take(s.code, now);
                true
            }
            Class::Ordinary => {
                let account_ok = self.account(account, s, now).general.has(s.account, now);
                let sender_ok = self
                    .sender(account, sender, s, now)
                    .general
                    .has(s.sender, now);
                if account_ok && sender_ok {
                    self.account(account, s, now).general.take(s.account, now);
                    self.sender(account, sender, s, now)
                        .general
                        .take(s.sender, now);
                    true
                } else {
                    false
                }
            }
        }
    }
}
