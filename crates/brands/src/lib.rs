//! Brand names and domains for bento, and the impersonation check (SECURITY K1 and K5).
//!
//! A [`Brands`] table maps each brand to the names it is written with (per language and script)
//! and the domains it sends from and links to. [`Brands::check`] tells whether a message claims
//! a brand (display name, subject, headings, link texts, structured provider, seller, carrier or
//! organization) from a sender domain that is not one of that brand's, or comes from a lookalike
//! of a brand domain; [`Brands::lookalike`] tells whether a host imitates a brand domain.
//!
//! Library crate: no I/O, no clock, no randomness, no global mutable state, no unsafe code; the
//! table arrives as text the host loaded and verified. Matching is linear: one Aho-Corasick
//! automaton over the names, ordered-map lookups for domains, every scan capped.

mod skeleton;

use std::collections::{BTreeMap, BTreeSet};

use aho_corasick::{AhoCorasick, AhoCorasickBuilder, MatchKind};
use bento_input::{BlockRole, MessageInput, StructuredItem, is_valid_domain};
use serde::Deserialize;

use crate::skeleton::{deletions, label_skeleton, name_pattern, push_claim};

/// The format line every table starts with.
pub const FORMAT: &str = "bento-brands/1";
/// The number of the matching rules. Part of [`Brands::version`]; raised whenever a rule changes.
pub const ALGORITHM: u32 = 2;
/// Most bytes of a table.
pub const MAX_TABLE_BYTES: usize = 8 * 1024 * 1024;
/// Most brands in a table.
pub const MAX_BRANDS: usize = 50_000;
/// Most names of one brand.
pub const MAX_NAMES_PER_BRAND: usize = 32;
/// Most domains of one brand.
pub const MAX_DOMAINS_PER_BRAND: usize = 64;
/// Most bytes of one name.
pub const MAX_NAME_BYTES: usize = 128;
/// Fewest letters a name needs, so short and generic names never flag honest mail.
pub const MIN_NAME_LETTERS: usize = 4;
/// Fewest characters of a domain label's skeleton for a skeleton match.
pub const MIN_SKELETON_LABEL: usize = 4;
/// Fewest characters of a brand label's skeleton for the edit-distance and combined-word
/// matches.
pub const MIN_LOOKALIKE_LABEL: usize = 5;
/// Most characters read from all claim channels of one message together.
pub const MAX_CLAIM_CHARS: usize = 16 * 1024;
/// Most headings read as claims.
pub const MAX_CLAIM_HEADINGS: usize = 32;
/// Most link texts read as claims.
pub const MAX_CLAIM_LINKS: usize = 64;
/// Most labels of one host compared against brand labels.
pub const MAX_HOST_LABELS: usize = 16;
/// Most hyphen-separated words of one label tried as combined words.
pub const MAX_LABEL_WORDS: usize = 8;

/// Why a table was refused. Names the rule only, never table content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BrandsError {
    /// The table is larger than [`MAX_TABLE_BYTES`].
    #[error("brands table too large")]
    TooLarge,
    /// The table broke the named rule.
    #[error("brands table: {0}")]
    Rule(&'static str),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: String,
    #[serde(default)]
    brand: Vec<Row>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    id: String,
    names: Vec<String>,
    domains: Vec<String>,
}

/// What [`Brands::check`] found about one message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Check {
    /// The message claims a brand its sender domain does not belong to, or its sender or
    /// reply-to domain is a lookalike of a brand domain.
    pub impersonation: bool,
    /// One of the claim channels names a brand of the table, whoever the sender is.
    pub claimed: bool,
    /// The rules that fired, in a fixed order, each at most once: `claim_display_name`,
    /// `claim_subject`, `claim_heading`, `claim_link_text`, `claim_structured`,
    /// `lookalike_sender`, `lookalike_reply_to`. Rule names only, never content.
    pub rules: Vec<&'static str>,
    /// A cap kept part of the claim channels unread: more than [`MAX_CLAIM_HEADINGS`] headings,
    /// more than [`MAX_CLAIM_LINKS`] link texts, or more than [`MAX_CLAIM_CHARS`] characters in
    /// all. A claim there was not seen, so the runner refuses `Verified` for such a message.
    pub truncated: bool,
}

/// A checked brands table.
///
/// Guarantees: built only from a table that passed every rule of [`Brands::parse`]; immutable;
/// every query is pure, deterministic, linear in its input (with the caps above) and never
/// panics. An empty table (`Brands::empty`) never flags anything.
#[derive(Debug, Clone)]
pub struct Brands {
    domains: Vec<Vec<String>>,
    owners: BTreeSet<String>,
    names: Option<AhoCorasick>,
    name_brands: Vec<Vec<u32>>,
    labels: BTreeSet<String>,
    near: BTreeSet<String>,
    version: String,
}

impl Default for Brands {
    fn default() -> Self {
        Self::empty()
    }
}

impl Brands {
    /// The table without brands: no claim, no lookalike. Its version is `none`.
    pub fn empty() -> Self {
        Self {
            domains: Vec::new(),
            owners: BTreeSet::new(),
            names: None,
            name_brands: Vec::new(),
            labels: BTreeSet::new(),
            near: BTreeSet::new(),
            version: "none".to_string(),
        }
    }

    /// Parses and checks a table in the `bento-brands/1` format:
    ///
    /// ```toml
    /// format = "bento-brands/1"
    /// [[brand]]
    /// id = "northwind-bank"
    /// names = ["Northwind Bank", "Нортвинд Банк"]
    /// domains = ["northwind-bank.example"]
    /// ```
    ///
    /// Refused: more than [`MAX_TABLE_BYTES`]; a syntax error or an unknown key; another format
    /// line; more than [`MAX_BRANDS`] brands; an id that is not a lowercase name of 1 to 64
    /// bytes (`a-z 0-9 -`) or repeats; no names, more than [`MAX_NAMES_PER_BRAND`], a name over
    /// [`MAX_NAME_BYTES`] or with fewer than [`MIN_NAME_LETTERS`] letters; no domains, more than
    /// [`MAX_DOMAINS_PER_BRAND`], a domain that is not a lowercase A-label domain or repeats
    /// within the brand. Domains are registrable domains or hosts under them; the label left of
    /// the last one is the brand label the lookalike rules compare (no public suffix list yet).
    pub fn parse(text: &str) -> Result<Self, BrandsError> {
        if text.len() > MAX_TABLE_BYTES {
            return Err(BrandsError::TooLarge);
        }
        let file: File = toml::from_str(text).map_err(|_| BrandsError::Rule("syntax"))?;
        if file.format != FORMAT {
            return Err(BrandsError::Rule("format"));
        }
        if file.brand.len() > MAX_BRANDS {
            return Err(BrandsError::Rule("too_many_brands"));
        }
        let mut ids = BTreeSet::new();
        let mut domains = Vec::with_capacity(file.brand.len());
        let mut owners = BTreeSet::new();
        let mut patterns: BTreeMap<String, Vec<u32>> = BTreeMap::new();
        let mut labels = BTreeSet::new();
        let mut near = BTreeSet::new();
        for (index, row) in file.brand.into_iter().enumerate() {
            let brand = u32::try_from(index).map_err(|_| BrandsError::Rule("too_many_brands"))?;
            if !id_ok(&row.id) {
                return Err(BrandsError::Rule("id"));
            }
            if !ids.insert(row.id) {
                return Err(BrandsError::Rule("duplicate_id"));
            }
            if row.names.is_empty() || row.names.len() > MAX_NAMES_PER_BRAND {
                return Err(BrandsError::Rule("names"));
            }
            for name in &row.names {
                if name.len() > MAX_NAME_BYTES {
                    return Err(BrandsError::Rule("name_length"));
                }
                let (pattern, letters) = name_pattern(name);
                if letters < MIN_NAME_LETTERS {
                    return Err(BrandsError::Rule("short_name"));
                }
                let owners_of = patterns.entry(pattern).or_default();
                if !owners_of.contains(&brand) {
                    owners_of.push(brand);
                }
            }
            if row.domains.is_empty() || row.domains.len() > MAX_DOMAINS_PER_BRAND {
                return Err(BrandsError::Rule("domains"));
            }
            let mut own = BTreeSet::new();
            for domain in &row.domains {
                if !is_valid_domain(domain) {
                    return Err(BrandsError::Rule("domain"));
                }
                if !own.insert(domain.as_str()) {
                    return Err(BrandsError::Rule("duplicate_domain"));
                }
                owners.insert(domain.clone());
                let skeleton = label_skeleton(brand_label(domain));
                let len = skeleton.chars().count();
                if len >= MIN_SKELETON_LABEL {
                    labels.insert(skeleton.clone());
                }
                if len >= MIN_LOOKALIKE_LABEL {
                    near.extend(deletions(&skeleton));
                    near.insert(skeleton);
                }
            }
            domains.push(row.domains);
        }
        let (texts, name_brands): (Vec<String>, Vec<Vec<u32>>) = patterns.into_iter().unzip();
        let names = if texts.is_empty() {
            None
        } else {
            Some(
                AhoCorasickBuilder::new()
                    .match_kind(MatchKind::Standard)
                    .build(&texts)
                    .map_err(|_| BrandsError::Rule("names_automaton"))?,
            )
        };
        let hash = blake3::hash(text.as_bytes()).to_hex();
        Ok(Self {
            domains,
            owners,
            names,
            name_brands,
            labels,
            near,
            version: format!(
                "{ALGORITHM}+{}",
                hash.as_str().get(..12).unwrap_or_default()
            ),
        })
    }

    /// `none` for the empty table, else `<ALGORITHM>+<12 hex of the BLAKE3 hash of the table>`.
    /// Equal tables give equal versions; any change to the table or the rules changes it.
    pub fn version(&self) -> &str {
        &self.version
    }

    /// The number of brands.
    pub fn len(&self) -> usize {
        self.domains.len()
    }

    /// The table has no brands.
    pub fn is_empty(&self) -> bool {
        self.domains.is_empty()
    }

    /// `host` is one of a brand's domains or a host under one.
    pub fn owned(&self, host: &str) -> bool {
        suffixes(host).any(|s| self.owners.contains(s))
    }

    /// `host` imitates a brand domain without being one: no brand owns it, and one of its labels
    /// left of the last (at most [`MAX_HOST_LABELS`]) has a brand label's skeleton (`0` as `o`,
    /// `1` and `i` as `l`, `rn` as `m`, `vv` as `w`, hyphens ignored; at least
    /// [`MIN_SKELETON_LABEL`] characters), is one edit (a deletion, insertion, substitution or
    /// swap) from a brand label of at least [`MIN_LOOKALIKE_LABEL`] characters, or holds such a
    /// brand label as some but not all of its hyphen-separated words (`brand-secure`). A brand
    /// label under another suffix (`brand.test` for `brand.example`) is a lookalike too.
    pub fn lookalike(&self, host: &str) -> bool {
        if self.is_empty() || self.owned(host) {
            return false;
        }
        let labels: Vec<&str> = host.split('.').collect();
        let Some((_, left)) = labels.split_last() else {
            return false;
        };
        left.iter()
            .rev()
            .take(MAX_HOST_LABELS)
            .any(|label| self.label_lookalike(label))
    }

    fn label_lookalike(&self, label: &str) -> bool {
        let skeleton = label_skeleton(label);
        let len = skeleton.chars().count();
        if len >= MIN_SKELETON_LABEL && self.labels.contains(&skeleton) {
            return true;
        }
        if len + 1 >= MIN_LOOKALIKE_LABEL
            && (self.near.contains(&skeleton)
                || deletions(&skeleton).iter().any(|d| self.near.contains(d)))
        {
            return true;
        }
        let words: Vec<&str> = label.split('-').take(MAX_LABEL_WORDS).collect();
        for start in 0..words.len() {
            for end in start + 1..=words.len() {
                if end - start == words.len() {
                    continue;
                }
                let part = label_skeleton(&words[start..end].concat());
                if part.chars().count() >= MIN_LOOKALIKE_LABEL && self.labels.contains(&part) {
                    return true;
                }
            }
        }
        false
    }

    /// The impersonation check of one message.
    ///
    /// The sender domain is the aligned domain when the sender is aligned, else the `From`
    /// domain. A brand is claimed when one of its names appears as whole words, after folding,
    /// dropping invisible characters and combining marks, and confusable mapping, in the display
    /// name, the subject, a heading (at most [`MAX_CLAIM_HEADINGS`]) or a link text (at most
    /// [`MAX_CLAIM_LINKS`]) that is not in the footer, quoted or below a forward marker, or in a
    /// structured provider, seller, carrier or organization name (not below a forward marker); at
    /// most [`MAX_CLAIM_CHARS`] characters are read in that order, and [`Check::truncated`] says
    /// when a cap left any of them unread. A claim is impersonation when the sender domain is missing or
    /// belongs to none of the brands that carry that name (a domain belongs to a brand when it is
    /// one of the brand's domains, under one, or the registrable parent of one). The sender
    /// domain, the `From` domain and the reply-to domain are also checked with
    /// [`Brands::lookalike`]. Deterministic; never panics; the empty table finds nothing.
    pub fn check(&self, input: &MessageInput) -> Check {
        let mut check = Check::default();
        if self.is_empty() {
            return check;
        }
        let sender = input
            .auth
            .trust
            .aligned_domain()
            .or(input.sender.domain.as_deref());
        let mut budget = MAX_CLAIM_CHARS;
        let mut truncated = false;
        let mut claim = |rule: &'static str, texts: &mut dyn Iterator<Item = &str>| {
            let mut text = String::from(" ");
            for t in texts {
                truncated |= push_claim(t, &mut text, &mut budget);
            }
            let (named, other) = self.claims(&text, sender);
            check.claimed |= named;
            if other {
                check.rules.push(rule);
            }
        };
        claim(
            "claim_display_name",
            &mut input.sender.display_name.as_deref().into_iter(),
        );
        claim(
            "claim_subject",
            &mut std::iter::once(input.subject.as_str()),
        );
        let mut headings = input
            .blocks
            .iter()
            .filter(|b| b.role == BlockRole::Heading && !b.in_footer && !b.below_forward);
        claim(
            "claim_heading",
            &mut headings
                .by_ref()
                .take(MAX_CLAIM_HEADINGS)
                .map(|b| b.text.as_str()),
        );
        let headings_left = headings.next().is_some();
        let mut links = input
            .links
            .iter()
            .filter(|l| !l.in_footer && !l.below_forward && !quoted(input, l.block));
        claim(
            "claim_link_text",
            &mut links
                .by_ref()
                .take(MAX_CLAIM_LINKS)
                .map(|l| l.text.as_str()),
        );
        let links_left = links.next().is_some();
        claim(
            "claim_structured",
            &mut input
                .structured
                .iter()
                .filter(|h| !h.below_forward)
                .filter_map(|h| structured_name(&h.item)),
        );
        let lookalike_sender = sender.is_some_and(|d| self.lookalike(d))
            || input
                .sender
                .domain
                .as_deref()
                .is_some_and(|d| self.lookalike(d));
        if lookalike_sender {
            check.rules.push("lookalike_sender");
        }
        if input
            .sender
            .reply_to_domain
            .as_deref()
            .is_some_and(|d| self.lookalike(d))
        {
            check.rules.push("lookalike_reply_to");
        }
        check.impersonation = !check.rules.is_empty();
        check.truncated = truncated || headings_left || links_left;
        check
    }

    /// Whether `text` names a brand, and whether it names one the sender does not belong to.
    fn claims(&self, text: &str, sender: Option<&str>) -> (bool, bool) {
        let Some(names) = &self.names else {
            return (false, false);
        };
        let mut named = false;
        for m in names.find_overlapping_iter(text) {
            let Some(brands) = self.name_brands.get(m.pattern().as_usize()) else {
                continue;
            };
            named = true;
            if !brands
                .iter()
                .any(|b| sender.is_some_and(|d| self.belongs(d, *b)))
            {
                return (true, true);
            }
        }
        (named, false)
    }

    fn belongs(&self, domain: &str, brand: u32) -> bool {
        self.domains
            .get(brand as usize)
            .is_some_and(|own| own.iter().any(|o| under(domain, o) || under(o, domain)))
    }
}

fn quoted(input: &MessageInput, block: Option<u32>) -> bool {
    block
        .and_then(|b| input.blocks.get(b as usize))
        .is_some_and(|b| b.role == BlockRole::Quote || b.below_forward)
}

fn structured_name(item: &StructuredItem) -> Option<&str> {
    match item {
        StructuredItem::Order { merchant, .. } => merchant.as_deref(),
        StructuredItem::Invoice { provider, .. } => provider.as_deref(),
        StructuredItem::Parcel { carrier, .. } => carrier.as_deref(),
        StructuredItem::Reservation { provider, .. } => provider.as_deref(),
        StructuredItem::Pass { organization, .. } => organization.as_deref(),
        StructuredItem::Action { .. } => None,
    }
}

fn brand_label(domain: &str) -> &str {
    let mut labels = domain.rsplit('.');
    labels.next();
    labels.next().unwrap_or(domain)
}

fn suffixes(host: &str) -> impl Iterator<Item = &str> {
    std::iter::once(host).chain(host.match_indices('.').map(move |(i, _)| &host[i + 1..]))
}

fn under(host: &str, domain: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|rest| rest.ends_with('.'))
}

fn id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn under_respects_label_boundaries() {
        assert!(under("mail.bank.example", "bank.example"));
        assert!(under("bank.example", "bank.example"));
        assert!(!under("evilbank.example", "bank.example"));
    }

    #[test]
    fn suffixes_walk_to_the_last_label() {
        let all: Vec<&str> = suffixes("a.b.example").collect();
        assert_eq!(all, vec!["a.b.example", "b.example", "example"]);
    }

    #[test]
    fn brand_label_is_left_of_the_last() {
        assert_eq!(brand_label("northwind-bank.example"), "northwind-bank");
        assert_eq!(brand_label("mail.northwind-bank.example"), "northwind-bank");
    }
}
