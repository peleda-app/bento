//! People: contact cards and correspondents grouped into persons. Cards join by normalized
//! email address or E.164 phone number (union-find); an address without a card becomes a
//! person after two messages or one the person sent, an automated local part never does; the
//! id is a UUIDv8 from BLAKE3 over the scope and the smallest key, so the same group keeps its
//! id across rebuilds. Manual joins and splits are the only stored state. Grouping never merges
//! by name. VIP and per-person preferences are host-stored and keyed by [`Person::anchor`].

use std::collections::BTreeMap;
use std::fmt;

use bento_insight_view::{local_part, normalize_address};
use serde::{Deserialize, Serialize};

/// The version of the grouping rules; part of `derive_fp`.
pub const GROUPING_VERSION: &str = "1";
/// Messages that make an address without a card a person, unless the person wrote to it.
pub const MIN_MESSAGES: u64 = 2;
/// Cards read, at most.
pub const MAX_CARDS: usize = 50_000;
/// Keys read per card, at most.
pub const MAX_KEYS_PER_CARD: usize = 32;
/// Correspondents read, at most.
pub const MAX_CORRESPONDENTS: usize = 200_000;
/// Overrides read, at most.
pub const MAX_OVERRIDES: usize = 10_000;

const AUTOMATED: [&str; 9] = [
    "noreply",
    "no-reply",
    "no_reply",
    "donotreply",
    "do-not-reply",
    "do_not_reply",
    "mailer-daemon",
    "postmaster",
    "bounce",
];

/// Whether a local part starts like an automatic sender's (`noreply`, `no-reply`, `no_reply`,
/// `donotreply`, `do-not-reply`, `do_not_reply`, `mailer-daemon`, `postmaster`, `bounce`),
/// ignoring ASCII case.
pub fn is_automated_local(local: &str) -> bool {
    AUTOMATED.iter().any(|a| {
        local
            .get(..a.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(a))
    })
}

/// A stable person id: a UUIDv8.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PersonId(pub [u8; 16]);

impl fmt::Display for PersonId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, b) in self.0.iter().enumerate() {
            if matches!(i, 4 | 6 | 8 | 10) {
                f.write_str("-")?;
            }
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

/// The id of the person whose smallest key is `key` in `scope` (an account or archive id).
pub fn person_id(scope: &str, key: &str) -> PersonId {
    let mut hasher = blake3::Hasher::new();
    hasher.update(scope.as_bytes());
    hasher.update(b"\n");
    hasher.update(key.as_bytes());
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&hasher.finalize().as_bytes()[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x80;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    PersonId(bytes)
}

/// The key of an email address: `email:` and the normalized address.
pub fn email_key(address: &str) -> Option<String> {
    normalize_address(address).map(|a| format!("email:{a}"))
}

/// The key of an E.164 phone number (`+` and 8 to 15 digits): `tel:` and the number.
pub fn phone_key(e164: &str) -> Option<String> {
    let digits = e164.strip_prefix('+')?;
    ((8..=15).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| format!("tel:{e164}"))
}

/// A contact card from the host's address books.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Card {
    /// The host's id of the card.
    pub id: String,
    /// The card's display name.
    pub name: Option<String>,
    /// Email addresses as written on the card.
    pub emails: Vec<String>,
    /// Phone numbers in E.164.
    pub phones: Vec<String>,
    /// Removed from its source; ignored.
    pub removed: bool,
}

/// Mail counts for one address, from the host.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Correspondent {
    /// The address.
    pub address: String,
    /// Messages from or to it.
    pub messages: u64,
    /// Messages the person sent to it.
    pub from_me: u64,
}

/// A manual change the person made, the only stored state.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PeopleOverride {
    /// Put the persons holding these two keys together.
    Join {
        /// One key.
        a: String,
        /// The other key.
        b: String,
    },
    /// Take this key out of whatever card links join it to, into a person of its own.
    Split {
        /// The key.
        key: String,
    },
}

/// One person.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Person {
    /// The stable id.
    pub id: PersonId,
    /// The smallest key: what host preferences (VIP, per-person mode) are keyed by.
    pub anchor: String,
    /// Every key, sorted.
    pub keys: Vec<String>,
    /// The most common card name, alphabetically first on ties; never from mail.
    pub name: Option<String>,
    /// The cards, sorted by id.
    pub cards: Vec<String>,
    /// Messages over all addresses.
    pub messages: u64,
    /// Messages the person sent over all addresses.
    pub from_me: u64,
}

/// The grouping: persons sorted by anchor, and an index from address to person.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct People {
    persons: Vec<Person>,
    index: BTreeMap<String, usize>,
}

impl People {
    /// The persons, sorted by anchor.
    pub fn persons(&self) -> &[Person] {
        &self.persons
    }

    /// The person an address belongs to.
    pub fn lookup(&self, address: &str) -> Option<&Person> {
        let key = email_key(address)?;
        self.index.get(&key).and_then(|i| self.persons.get(*i))
    }
}

struct Sets {
    parent: Vec<usize>,
}

impl Sets {
    fn find(&mut self, mut i: usize) -> usize {
        while self.parent[i] != i {
            self.parent[i] = self.parent[self.parent[i]];
            i = self.parent[i];
        }
        i
    }

    fn union(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            let (lo, hi) = if ra < rb { (ra, rb) } else { (rb, ra) };
            self.parent[hi] = lo;
        }
    }
}

/// Groups `cards` and `correspondents` in `scope`, applying `overrides`. Deterministic:
/// input order does not change the result. Inputs beyond the caps are ignored.
pub fn group(
    scope: &str,
    cards: &[Card],
    correspondents: &[Correspondent],
    overrides: &[PeopleOverride],
) -> People {
    let overrides = &overrides[..overrides.len().min(MAX_OVERRIDES)];
    let split: std::collections::BTreeSet<&str> = overrides
        .iter()
        .filter_map(|o| match o {
            PeopleOverride::Split { key } => Some(key.as_str()),
            PeopleOverride::Join { .. } => None,
        })
        .collect();
    let mut cards: Vec<&Card> = cards
        .iter()
        .filter(|c| !c.removed)
        .take(MAX_CARDS)
        .collect();
    cards.sort_by(|a, b| a.id.cmp(&b.id));
    let mut keys: BTreeMap<String, (Vec<&str>, u64, u64)> = BTreeMap::new();
    let mut card_keys: Vec<Vec<String>> = Vec::new();
    for card in &cards {
        let mut ks: Vec<String> = card
            .emails
            .iter()
            .filter_map(|e| email_key(e))
            .chain(card.phones.iter().filter_map(|p| phone_key(p)))
            .take(MAX_KEYS_PER_CARD)
            .collect();
        ks.sort();
        ks.dedup();
        for k in &ks {
            keys.entry(k.clone()).or_default().0.push(card.id.as_str());
        }
        card_keys.push(ks);
    }
    let mut corr: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    for c in correspondents.iter().take(MAX_CORRESPONDENTS) {
        if let Some(k) = email_key(&c.address) {
            let e = corr.entry(k).or_default();
            e.0 = e.0.saturating_add(c.messages);
            e.1 = e.1.saturating_add(c.from_me);
        }
    }
    for (k, (messages, from_me)) in &corr {
        let carded = keys.contains_key(k);
        let local = local_part(k.trim_start_matches("email:"));
        if carded || *from_me > 0 || (*messages >= MIN_MESSAGES && !is_automated_local(local)) {
            let e = keys.entry(k.clone()).or_default();
            e.1 = *messages;
            e.2 = *from_me;
        }
    }
    let names: Vec<&String> = keys.keys().collect();
    let position: BTreeMap<&str, usize> = names
        .iter()
        .enumerate()
        .map(|(i, k)| (k.as_str(), i))
        .collect();
    let mut sets = Sets {
        parent: (0..names.len()).collect(),
    };
    for ks in &card_keys {
        let joinable: Vec<usize> = ks
            .iter()
            .filter(|k| !split.contains(k.as_str()))
            .filter_map(|k| position.get(k.as_str()).copied())
            .collect();
        for pair in joinable.windows(2) {
            sets.union(pair[0], pair[1]);
        }
    }
    for o in overrides {
        if let PeopleOverride::Join { a, b } = o
            && let (Some(&x), Some(&y)) = (position.get(a.as_str()), position.get(b.as_str()))
        {
            sets.union(x, y);
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..names.len() {
        let root = sets.find(i);
        groups.entry(root).or_default().push(i);
    }
    let card_names: BTreeMap<&str, Option<&String>> = cards
        .iter()
        .map(|c| (c.id.as_str(), c.name.as_ref()))
        .collect();
    let mut persons: Vec<Person> = groups
        .into_values()
        .map(|members| {
            let mut person_keys: Vec<String> = members.iter().map(|i| names[*i].clone()).collect();
            person_keys.sort();
            let mut person_cards: Vec<String> = Vec::new();
            let (mut messages, mut from_me) = (0u64, 0u64);
            for k in &person_keys {
                let (cs, m, f) = &keys[k];
                person_cards.extend(cs.iter().map(|c| (*c).to_owned()));
                messages = messages.saturating_add(*m);
                from_me = from_me.saturating_add(*f);
            }
            person_cards.sort();
            person_cards.dedup();
            let mut counts: BTreeMap<&String, usize> = BTreeMap::new();
            for c in &person_cards {
                if let Some(Some(n)) = card_names.get(c.as_str()) {
                    *counts.entry(n).or_default() += 1;
                }
            }
            let most = counts.values().copied().max();
            let name = most.and_then(|m| {
                counts
                    .iter()
                    .find(|(_, c)| **c == m)
                    .map(|(n, _)| (*n).clone())
            });
            let anchor = person_keys[0].clone();
            Person {
                id: person_id(scope, &anchor),
                anchor,
                keys: person_keys,
                name,
                cards: person_cards,
                messages,
                from_me,
            }
        })
        .collect();
    persons.sort_by(|a, b| a.anchor.cmp(&b.anchor));
    let mut index = BTreeMap::new();
    for (i, p) in persons.iter().enumerate() {
        for k in p.keys.iter().filter(|k| k.starts_with("email:")) {
            index.insert(k.clone(), i);
        }
    }
    People { persons, index }
}

#[cfg(test)]
mod tests;
