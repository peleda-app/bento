//! Contact candidates from mail (id `contacts`).
//!
//! [`candidates`] proposes that several addresses belong to one person, for example
//! `anna@example.com` and `a.petrova@example.org`, each proposal with the reasons that support
//! it. A candidate is only a suggestion: the person accepts it and the host stores the
//! [`Candidate::joins`] as `bento-people` overrides, or dismisses it; nothing is merged here.
//!
//! Merges never cross a trust boundary: every address of a candidate is on one of the person's
//! cards, or the person wrote to it, or every message from it was DMARC-aligned to its own
//! domain ([`Tier`]); an address with any unaligned message never joins anything. A display name
//! alone is never enough, shared and automated mailboxes never join, a name shared by more than
//! [`MAX_NAME_GROUP`] addresses is too common to join on, and two different domains that look
//! alike never join. [`read_signature`] reads a role and an organization from personal mail's
//! signature block; they are shown on the candidate and are never evidence.
//!
//! Library crate: no I/O, no clock, no randomness, no global mutable state, no unsafe code.
//! Equal inputs give equal candidates in equal order, whatever the input order.

mod names;
mod signature;

use std::collections::{BTreeMap, BTreeSet};

use bento_brands::Brands;
use bento_input::{HeaderSignal, MessageInput, SpamBucket, Trust, verify};
use bento_insight_view::{domain_part, local_part, normalize_address, registrable_domain};
use bento_people::{PeopleOverride, email_key, is_automated_local};
use serde::{Deserialize, Serialize};

pub use bento_extract::Confidence;
pub use signature::{
    MAX_HINT_CHARS, MAX_SCAN_LINES, MAX_SIGNATURE_LINES, SignatureHint, read_signature,
};

/// The algorithm number; part of [`version`].
pub const ALGORITHM: u32 = 1;
/// Most observations read; the rest are ignored.
pub const MAX_OBSERVATIONS: usize = 100_000;
/// Most display names read per observation.
pub const MAX_NAMES: usize = 8;
/// Most reply-to links read.
pub const MAX_REPLY_LINKS: usize = 100_000;
/// Most signature hints read.
pub const MAX_SIGNATURES: usize = 100_000;
/// A display name shared by more addresses than this is too common to join on.
pub const MAX_NAME_GROUP: usize = 4;
/// Most addresses in one candidate.
pub const MAX_CANDIDATE_ADDRESSES: usize = 8;
/// Most candidates returned.
pub const MAX_CANDIDATES: usize = 10_000;

/// The version of the candidate rules and the brands table; store it with dismissed candidates
/// so a rule change may offer them again.
pub fn version(brands: &Brands) -> String {
    format!("{ALGORITHM}+{}", brands.version())
}

/// What the host knows about one address, aggregated over the person's mail.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Observation {
    /// The address.
    pub address: String,
    /// Display names seen with it and how often; at most [`MAX_NAMES`] are read.
    pub names: Vec<NameCount>,
    /// Messages from it whose trust was `Aligned` with the address's registrable domain.
    pub aligned: u32,
    /// Messages from it with any other trust state, or aligned with another domain.
    pub unaligned: u32,
    /// Messages the person sent to it.
    pub from_me: u32,
    /// It is on one of the person's own cards.
    pub on_card: bool,
}

/// A display name and how often it was seen.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NameCount {
    /// The name as shown.
    pub name: String,
    /// How many messages carried it.
    pub count: u32,
}

/// An aligned personal message from `from` asked replies to go to `reply_to`; build it with
/// [`reply_link`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ReplyLink {
    /// The normalized `From` address.
    pub from: String,
    /// The normalized `Reply-To` address.
    pub reply_to: String,
}

/// A signature hint read from mail of one address.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SignedHint {
    /// The sender's address.
    pub address: String,
    /// What [`read_signature`] gave.
    pub hint: SignatureHint,
}

/// Which side of the trust boundary an address is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// Any message from it was not aligned, or none was and the person never vouched for it: it
    /// never joins.
    Untrusted,
    /// Every message from it was aligned to its own domain.
    Aligned,
    /// It is on one of the person's cards, or the person wrote to it.
    Own,
}

/// The tier of an observation. `Own` needs a card or a message the person sent and no unaligned
/// message; `Aligned` needs at least one aligned message and no unaligned one.
pub fn tier(o: &Observation) -> Tier {
    if o.unaligned > 0 {
        Tier::Untrusted
    } else if o.on_card || o.from_me > 0 {
        Tier::Own
    } else if o.aligned > 0 {
        Tier::Aligned
    } else {
        Tier::Untrusted
    }
}

/// Why two addresses were linked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// Both carry the same display name of at least two words, in any order or script.
    SameName,
    /// Each local part is written from that name (`anna`, `a.petrova`).
    LocalPartsMatchName,
    /// Both are under the same registrable domain.
    SameDomain,
    /// An aligned personal message from one asked replies to go to the other.
    ReplyTo,
}

impl Reason {
    /// The stable snake-case name.
    pub fn name(self) -> &'static str {
        match self {
            Self::SameName => "same_name",
            Self::LocalPartsMatchName => "local_parts_match_name",
            Self::SameDomain => "same_domain",
            Self::ReplyTo => "reply_to",
        }
    }
}

/// One link between two addresses of a candidate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    /// The smaller address.
    pub a: String,
    /// The larger address.
    pub b: String,
    /// Why, in [`Reason`] order, each once.
    pub reasons: Vec<Reason>,
    /// `Likely` for a reply-to link or the same name with matching local parts under one domain;
    /// `Possible` otherwise. Never `Certain`.
    pub confidence: Confidence,
}

/// A proposal that several addresses are one person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    /// The normalized addresses, sorted; 2 to [`MAX_CANDIDATE_ADDRESSES`].
    pub addresses: Vec<String>,
    /// The display names seen, most frequent first, then alphabetically; at most [`MAX_NAMES`].
    pub names: Vec<String>,
    /// The links that join the addresses, a spanning tree, sorted.
    pub links: Vec<Link>,
    /// The lowest confidence of the links.
    pub confidence: Confidence,
    /// The most frequent role among the addresses' signature hints; display only.
    pub role: Option<String>,
    /// The most frequent organization among the addresses' signature hints; display only.
    pub organization: Option<String>,
    /// What the host stores when the person accepts: one `Join` per link, on `email:` keys.
    pub joins: Vec<PeopleOverride>,
    /// 16 lowercase hex characters from the sorted addresses: the id of a dismissal.
    pub key: String,
}

/// The reply-to link of one message, when it may count: the input passes `verify`, the sender is
/// `Aligned` with its own registrable domain and not `Suspicious`, no bulk, list, mail-service,
/// no-reply or automatic signal is set, `reply_to` (from the host's header facts) is a valid
/// address other than `From` whose registrable domain is [`Sender::reply_to_domain`] of the input,
/// and neither address is automated. `None` otherwise.
///
/// [`Sender::reply_to_domain`]: bento_input::Sender::reply_to_domain
pub fn reply_link(input: &MessageInput, reply_to: &str) -> Option<ReplyLink> {
    verify(input).ok()?;
    let Trust::Aligned { domain } = &input.auth.trust else {
        return None;
    };
    let from = normalize_address(input.sender.address.as_deref()?)?;
    let reply_to = normalize_address(reply_to)?;
    let personal = ![
        HeaderSignal::ListId,
        HeaderSignal::PrecedenceBulk,
        HeaderSignal::Esp,
        HeaderSignal::FeedbackId,
        HeaderSignal::Noreply,
        HeaderSignal::AutoSubmitted,
        HeaderSignal::AutoReplied,
        HeaderSignal::Unsubscribe,
    ]
    .iter()
    .any(|s| input.header.contains(*s));
    let ok = personal
        && input.auth.spam != SpamBucket::Suspicious
        && input.sender.registrable_domain.as_deref() == Some(domain.as_str())
        && registrable_domain(domain_part(&from)).as_deref() == Some(domain.as_str())
        && from != reply_to
        && registrable_domain(domain_part(&reply_to)) == input.sender.reply_to_domain
        && !is_automated_local(local_part(&from))
        && !is_automated_local(local_part(&reply_to))
        && !is_shared_local(local_part(&reply_to));
    ok.then_some(ReplyLink { from, reply_to })
}

const SHARED: [&str; 24] = [
    "info",
    "support",
    "sales",
    "team",
    "hello",
    "office",
    "admin",
    "contact",
    "help",
    "billing",
    "service",
    "jobs",
    "hr",
    "press",
    "marketing",
    "news",
    "newsletter",
    "orders",
    "accounts",
    "security",
    "abuse",
    "webmaster",
    "mail",
    "reception",
];

/// Whether a local part is a shared mailbox (`info`, `support`, `sales`, `team`, `office`, ...),
/// ignoring ASCII case and a trailing `+tag`.
pub fn is_shared_local(local: &str) -> bool {
    let base = local
        .split('+')
        .next()
        .unwrap_or(local)
        .to_ascii_lowercase();
    SHARED.contains(&base.as_str())
}

struct Entry {
    address: String,
    registrable: String,
    names: Vec<(String, u32)>,
    keys: BTreeSet<String>,
    words: BTreeMap<String, Vec<String>>,
}

fn skeleton(domain: &str) -> String {
    bento_text::fold_str(domain)
        .chars()
        .filter(|c| *c != '-' && *c != '.')
        .collect::<String>()
        .replace("rn", "m")
        .replace("vv", "w")
        .replace(['1', 'i'], "l")
        .replace('0', "o")
}

fn lookalike(a: &str, b: &str) -> bool {
    if a == b {
        return false;
    }
    let (x, y) = (skeleton(a), skeleton(b));
    let (short, long) = if x.len() <= y.len() {
        (&x, &y)
    } else {
        (&y, &x)
    };
    x == y || near(a, b) || (short.len() >= 6 && long.contains(short.as_str()))
}

fn near(a: &str, b: &str) -> bool {
    let (x, y): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if x.len().abs_diff(y.len()) > 1 || x.len() < 6 || x.len() > 64 || y.len() > 64 {
        return false;
    }
    let w = y.len() + 1;
    let mut d = vec![0usize; (x.len() + 1) * w];
    for i in 0..=x.len() {
        d[i * w] = i;
    }
    for (j, cell) in d.iter_mut().enumerate().take(w) {
        *cell = j;
    }
    for i in 1..=x.len() {
        for j in 1..=y.len() {
            let cost = usize::from(x[i - 1] != y[j - 1]);
            let mut v = (d[(i - 1) * w + j] + 1)
                .min(d[i * w + j - 1] + 1)
                .min(d[(i - 1) * w + j - 1] + cost);
            if i > 1 && j > 1 && x[i - 1] == y[j - 2] && x[i - 2] == y[j - 1] {
                v = v.min(d[(i - 2) * w + j - 2] + 1);
            }
            d[i * w + j] = v;
        }
    }
    d[x.len() * w + y.len()] <= 1
}

fn link(a: &Entry, b: &Entry, reply: bool, brands: &Brands) -> Option<Link> {
    let same_domain = a.registrable == b.registrable;
    if !same_domain
        && (lookalike(&a.registrable, &b.registrable)
            || brands.lookalike(&a.registrable)
            || brands.lookalike(&b.registrable))
    {
        return None;
    }
    let shared: Vec<&String> = a.keys.intersection(&b.keys).collect();
    let mut reasons = Vec::new();
    let mut local = false;
    if let Some(key) = shared.first() {
        reasons.push(Reason::SameName);
        if let (Some(wa), Some(wb)) = (a.words.get(*key), b.words.get(*key)) {
            local = names::local_matches(local_part(&a.address), wa)
                && names::local_matches(local_part(&b.address), wb);
        }
        if local {
            reasons.push(Reason::LocalPartsMatchName);
        }
    }
    if same_domain {
        reasons.push(Reason::SameDomain);
    }
    if reply {
        reasons.push(Reason::ReplyTo);
    }
    let named = !shared.is_empty();
    let confidence = if (reply && named) || (named && local && same_domain) {
        Confidence::Likely
    } else if named || reply {
        Confidence::Possible
    } else {
        return None;
    };
    let (x, y) = if a.address <= b.address {
        (a, b)
    } else {
        (b, a)
    };
    Some(Link {
        a: x.address.clone(),
        b: y.address.clone(),
        reasons,
        confidence,
    })
}

struct Sets(Vec<usize>);

impl Sets {
    fn find(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }
}

fn most_common<'a>(values: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for v in values {
        *counts.entry(v).or_default() += 1;
    }
    let max = counts.values().copied().max()?;
    counts
        .into_iter()
        .find(|(_, c)| *c == max)
        .map(|(v, _)| v.to_string())
}

/// The candidates over the person's observations.
///
/// An address takes part only when it normalizes, is not automated or shared
/// ([`is_shared_local`]), has a registrable domain and its [`tier`] is not `Untrusted`. Two such
/// addresses are linked when they share a display name of at least two words (compared
/// order-, case- and script-insensitively; a name held by more than [`MAX_NAME_GROUP`] taking
/// part addresses is ignored), or a [`ReplyLink`] joins them; never when their registrable
/// domains differ and look alike (same skeleton, one edit apart, or a lookalike of a brand of
/// `brands`). Links are joined into candidates by union-find in address order; a candidate grows
/// to at most [`MAX_CANDIDATE_ADDRESSES`] addresses and later links into a full candidate are
/// dropped. Addresses already together in one person of `known` (the host's current grouping,
/// as pairs of `email:` keys that are already joined) give no candidate between them.
/// Candidates are sorted by their first address; at most [`MAX_CANDIDATES`]. Never panics;
/// inputs beyond the caps are ignored.
pub fn candidates(
    observations: &[Observation],
    replies: &[ReplyLink],
    signatures: &[SignedHint],
    known: &[(String, String)],
    brands: &Brands,
) -> Vec<Candidate> {
    let mut by_address: BTreeMap<String, Entry> = BTreeMap::new();
    for o in observations.iter().take(MAX_OBSERVATIONS) {
        if tier(o) == Tier::Untrusted {
            continue;
        }
        let Some(address) = normalize_address(&o.address) else {
            continue;
        };
        let local = local_part(&address);
        if is_automated_local(local) || is_shared_local(local) {
            continue;
        }
        let Some(registrable) = registrable_domain(domain_part(&address)) else {
            continue;
        };
        let entry = by_address.entry(address.clone()).or_insert_with(|| Entry {
            address,
            registrable,
            names: Vec::new(),
            keys: BTreeSet::new(),
            words: BTreeMap::new(),
        });
        for n in o.names.iter().take(MAX_NAMES) {
            entry.names.push((n.name.clone(), n.count));
            if let Some(w) = names::name_words(&n.name).filter(|w| w.len() >= 2) {
                let key = names::name_key(&w);
                entry.keys.insert(key.clone());
                entry.words.entry(key).or_insert(w);
            }
        }
    }
    let entries: Vec<Entry> = by_address.into_values().collect();
    let index: BTreeMap<&str, usize> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| (e.address.as_str(), i))
        .collect();
    let mut groups: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, e) in entries.iter().enumerate() {
        for k in &e.keys {
            groups.entry(k.as_str()).or_default().push(i);
        }
    }
    let mut pairs: BTreeSet<(usize, usize)> = BTreeSet::new();
    for members in groups.values() {
        if members.len() < 2 || members.len() > MAX_NAME_GROUP {
            continue;
        }
        for (n, &x) in members.iter().enumerate() {
            for &y in members.iter().skip(n + 1) {
                pairs.insert((x.min(y), x.max(y)));
            }
        }
    }
    let mut reply_pairs: BTreeSet<(usize, usize)> = BTreeSet::new();
    for r in replies.iter().take(MAX_REPLY_LINKS) {
        let (Some(f), Some(t)) = (
            normalize_address(&r.from).and_then(|a| index.get(a.as_str()).copied()),
            normalize_address(&r.reply_to).and_then(|a| index.get(a.as_str()).copied()),
        ) else {
            continue;
        };
        if f != t {
            reply_pairs.insert((f.min(t), f.max(t)));
            pairs.insert((f.min(t), f.max(t)));
        }
    }
    let joined: BTreeSet<(String, String)> = known
        .iter()
        .map(|(a, b)| {
            if a <= b {
                (a.clone(), b.clone())
            } else {
                (b.clone(), a.clone())
            }
        })
        .collect();
    let mut sets = Sets((0..entries.len()).collect());
    let mut size: Vec<usize> = vec![1; entries.len()];
    let mut links: Vec<Link> = Vec::new();
    for (x, y) in pairs {
        let (ex, ey) = (&entries[x], &entries[y]);
        let (Some(kx), Some(ky)) = (email_key(&ex.address), email_key(&ey.address)) else {
            continue;
        };
        let pair = if kx <= ky { (kx, ky) } else { (ky, kx) };
        if joined.contains(&pair) {
            continue;
        }
        let Some(l) = link(ex, ey, reply_pairs.contains(&(x, y)), brands) else {
            continue;
        };
        let (rx, ry) = (sets.find(x), sets.find(y));
        if rx == ry || size[rx] + size[ry] > MAX_CANDIDATE_ADDRESSES {
            continue;
        }
        let (lo, hi) = (rx.min(ry), rx.max(ry));
        sets.0[hi] = lo;
        size[lo] += size[hi];
        links.push(l);
    }
    let mut clusters: BTreeMap<usize, (Vec<usize>, Vec<Link>)> = BTreeMap::new();
    for l in links {
        let Some(&i) = index.get(l.a.as_str()) else {
            continue;
        };
        let root = sets.find(i);
        clusters.entry(root).or_default().1.push(l);
    }
    for i in 0..entries.len() {
        let root = sets.find(i);
        if let Some(c) = clusters.get_mut(&root) {
            c.0.push(i);
        }
    }
    let mut hints: BTreeMap<&str, Vec<&SignatureHint>> = BTreeMap::new();
    for s in signatures.iter().take(MAX_SIGNATURES) {
        if let Some(a) = normalize_address(&s.address)
            && let Some(&i) = index.get(a.as_str())
        {
            hints
                .entry(entries[i].address.as_str())
                .or_default()
                .push(&s.hint);
        }
    }
    let mut out: Vec<Candidate> = clusters
        .into_values()
        .filter(|(m, _)| m.len() >= 2)
        .map(|(members, mut links)| {
            links.sort_by(|a, b| (&a.a, &a.b).cmp(&(&b.a, &b.b)));
            let addresses: Vec<String> = members
                .iter()
                .map(|i| entries[*i].address.clone())
                .collect();
            let mut counts: BTreeMap<&str, u64> = BTreeMap::new();
            for i in &members {
                for (n, c) in &entries[*i].names {
                    *counts.entry(n.as_str()).or_default() += u64::from(*c);
                }
            }
            let mut names: Vec<(&str, u64)> = counts.into_iter().collect();
            names.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
            let names: Vec<String> = names
                .into_iter()
                .take(MAX_NAMES)
                .map(|(n, _)| n.to_string())
                .collect();
            let own: Vec<&SignatureHint> = addresses
                .iter()
                .flat_map(|a| hints.get(a.as_str()).into_iter().flatten().copied())
                .collect();
            let role = most_common(own.iter().filter_map(|h| h.role.as_deref()));
            let organization = most_common(own.iter().filter_map(|h| h.organization.as_deref()));
            let confidence = links
                .iter()
                .map(|l| l.confidence)
                .min()
                .unwrap_or(Confidence::Possible);
            let joins = links
                .iter()
                .filter_map(|l| {
                    Some(PeopleOverride::Join {
                        a: email_key(&l.a)?,
                        b: email_key(&l.b)?,
                    })
                })
                .collect();
            let mut h = blake3::Hasher::new();
            for a in &addresses {
                h.update(a.as_bytes());
                h.update(b"\n");
            }
            let key = h
                .finalize()
                .to_hex()
                .as_str()
                .get(..16)
                .unwrap_or_default()
                .to_string();
            Candidate {
                addresses,
                names,
                links,
                confidence,
                role,
                organization,
                joins,
                key,
            }
        })
        .collect();
    out.sort_by(|a, b| a.addresses.cmp(&b.addresses));
    out.truncate(MAX_CANDIDATES);
    out
}

#[cfg(test)]
mod tests;
