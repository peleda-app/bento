//! The versioned class registry of bento.
//!
//! [`Taxonomy`] holds every class of `docs/TAXONOMY.md`: its stable [`ClassId`], its append-only
//! numeric code, its family, whether it is sensitive, a one-sentence definition, and the
//! insight mapping ([`KindHint`] and [`Topic`]s). The embedded table is
//! `data/taxonomy.toml`, checked on load. Pure: no I/O, no clock, no global mutable state.

mod id;
mod mapping;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

pub use id::{ClassId, InvalidClassId, MAX_CLASS_ID_BYTES};
pub use mapping::{KindHint, Topic};

/// The version of the embedded taxonomy, `major.minor` (TAXONOMY "Versioning"). Equal to the
/// `version` of `data/taxonomy.toml`; consumers store it with every result.
pub const TAXONOMY_VERSION: &str = "1.0";

/// Codes at or above this are reserved for local experiments and never appear in a table.
pub const RESERVED_CODES: u16 = 1000;

/// Most successor hops from a retired class to its current class.
pub const MAX_SUCCESSOR_DEPTH: usize = 16;

/// Most bytes in a definition.
pub const MAX_DEFINITION_BYTES: usize = 240;

/// Most bytes of taxonomy text [`Taxonomy::parse`] reads.
pub const MAX_TEXT_BYTES: usize = 1 << 20;

/// The fixed family order that breaks ties between classes of equal score, first wins
/// (TAXONOMY "How a class is decided"). Every family of a table is in it.
pub const FAMILY_ORDER: &[&str] = &[
    "account",
    "delivery",
    "travel",
    "commerce",
    "finance",
    "events",
    "government",
    "health",
    "jobs",
    "education",
    "social",
    "community",
    "service",
    "system",
    "person",
    "marketing",
    "unknown",
];

const EMBEDDED: &str = include_str!("../data/taxonomy.toml");

/// One class.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ClassDef {
    /// The stable id.
    pub id: ClassId,
    /// The stable numeric code, below [`RESERVED_CODES`], unique and never reused.
    pub code: u16,
    /// The family, equal to `id.family()` and listed in [`FAMILY_ORDER`].
    pub family: String,
    /// Needs an aligned sender for `Likely` or `Certain` and never appears on a lock screen in
    /// detail. True for every class with a sensitive topic.
    pub sensitive: bool,
    /// One sentence saying which messages the class covers.
    pub definition: String,
    /// The insight kind the class suggests.
    pub kind: KindHint,
    /// The insight topics the class implies, in bit order, without repeats.
    pub topics: Vec<Topic>,
    /// The taxonomy version that retired the class, not later than the table's version.
    pub deprecated: Option<String>,
    /// The class that replaced a retired one; set only on retired classes and always known.
    pub successor: Option<ClassId>,
}

/// Why a taxonomy table was refused. Names the rule and the class position in the file, never
/// text from the file.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TaxonomyError {
    /// The text is not TOML of the expected shape: a missing or unknown field, a wrong type, an
    /// unknown kind or topic.
    #[error("taxonomy: not a table of classes")]
    Syntax,
    /// The `version` is not `major.minor`.
    #[error("taxonomy: version")]
    Version,
    /// A rule about the whole table broke.
    #[error("taxonomy: {0}")]
    Table(&'static str),
    /// The class at this position (0-based, in file order) broke a rule.
    #[error("taxonomy class {index}: {rule}")]
    Class {
        /// The position of the class in the file.
        index: usize,
        /// The rule name.
        rule: &'static str,
    },
}

/// The class registry.
///
/// Guarantees after a successful [`Taxonomy::parse`]: ids and codes are unique; `unknown` exists
/// with code 0; every family is in [`FAMILY_ORDER`]; every successor chain is acyclic, at most
/// [`MAX_SUCCESSOR_DEPTH`] hops long and ends at a known class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taxonomy {
    version: String,
    fingerprint: String,
    classes: Vec<ClassDef>,
    by_id: BTreeMap<ClassId, usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    version: String,
    #[serde(default)]
    class: Vec<RawClass>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawClass {
    id: String,
    code: u16,
    family: String,
    sensitive: bool,
    definition: String,
    kind: KindHint,
    topics: Vec<Topic>,
    #[serde(default)]
    deprecated: Option<String>,
    #[serde(default)]
    successor: Option<String>,
}

impl Taxonomy {
    /// The taxonomy built into this library, parsed once.
    pub fn embedded() -> Result<&'static Taxonomy, TaxonomyError> {
        static CELL: OnceLock<Result<Taxonomy, TaxonomyError>> = OnceLock::new();
        CELL.get_or_init(|| Taxonomy::parse(EMBEDDED))
            .as_ref()
            .map_err(Clone::clone)
    }

    /// Parses and checks a taxonomy table. Deterministic, never panics, linear in the text up to
    /// sorting the classes.
    pub fn parse(text: &str) -> Result<Taxonomy, TaxonomyError> {
        if text.len() > MAX_TEXT_BYTES {
            return Err(TaxonomyError::Table("too_large"));
        }
        let raw: RawFile = toml::from_str(text).map_err(|_| TaxonomyError::Syntax)?;
        let table_version = parse_version(&raw.version).ok_or(TaxonomyError::Version)?;
        if raw.class.is_empty() {
            return Err(TaxonomyError::Table("empty"));
        }

        let mut classes = Vec::with_capacity(raw.class.len());
        let mut ids = BTreeSet::new();
        let mut codes = BTreeSet::new();
        for (index, rc) in raw.class.into_iter().enumerate() {
            let fail = |rule| TaxonomyError::Class { index, rule };
            let id = ClassId::new(&rc.id).ok_or(fail("id"))?;
            if rc.code >= RESERVED_CODES {
                return Err(fail("code_range"));
            }
            if rc.family != id.family() {
                return Err(fail("family"));
            }
            if !FAMILY_ORDER.contains(&rc.family.as_str()) {
                return Err(fail("family_order"));
            }
            if !definition_ok(&rc.definition) {
                return Err(fail("definition"));
            }
            let mut topics = rc.topics;
            let given = topics.len();
            topics.sort_unstable();
            topics.dedup();
            if topics.len() != given {
                return Err(fail("topic_duplicate"));
            }
            if topics.iter().any(|t| t.is_sensitive()) && !rc.sensitive {
                return Err(fail("sensitive_topic"));
            }
            if id.is_unknown() != (rc.code == 0) {
                return Err(fail("unknown_code"));
            }
            if id.is_unknown() && (rc.sensitive || !topics.is_empty() || rc.deprecated.is_some()) {
                return Err(fail("unknown_shape"));
            }
            if let Some(d) = &rc.deprecated {
                match parse_version(d) {
                    Some(v) if v <= table_version => {}
                    _ => return Err(fail("deprecated")),
                }
            }
            let successor = match rc.successor {
                None => None,
                Some(s) => {
                    let next = ClassId::new(&s).ok_or(fail("successor"))?;
                    if rc.deprecated.is_none() || next == id || next.is_unknown() {
                        return Err(fail("successor"));
                    }
                    Some(next)
                }
            };
            if !ids.insert(id.clone()) {
                return Err(fail("duplicate_id"));
            }
            if !codes.insert(rc.code) {
                return Err(fail("duplicate_code"));
            }
            classes.push((
                index,
                ClassDef {
                    id,
                    code: rc.code,
                    family: rc.family,
                    sensitive: rc.sensitive,
                    definition: rc.definition,
                    kind: rc.kind,
                    topics,
                    deprecated: rc.deprecated,
                    successor,
                },
            ));
        }
        if !ids.contains(&ClassId::unknown()) {
            return Err(TaxonomyError::Table("no_unknown"));
        }

        classes.sort_by_key(|(_, def)| def.code);
        let by_id: BTreeMap<ClassId, usize> = classes
            .iter()
            .enumerate()
            .map(|(i, (_, def))| (def.id.clone(), i))
            .collect();
        for (index, def) in &classes {
            let mut hops = 0;
            let mut at = def;
            while let Some(next) = &at.successor {
                hops += 1;
                let Some(&i) = by_id.get(next) else {
                    return Err(TaxonomyError::Class {
                        index: *index,
                        rule: "successor_unknown",
                    });
                };
                if hops > MAX_SUCCESSOR_DEPTH {
                    return Err(TaxonomyError::Class {
                        index: *index,
                        rule: "successor_chain",
                    });
                }
                at = &classes[i].1;
            }
        }

        let fingerprint = blake3::hash(text.as_bytes()).to_hex()[..16].to_string();
        Ok(Taxonomy {
            version: raw.version,
            fingerprint,
            classes: classes.into_iter().map(|(_, def)| def).collect(),
            by_id,
        })
    }

    /// The table's `version`, `major.minor`.
    pub fn version(&self) -> &str {
        &self.version
    }

    /// The first 16 hex digits of the BLAKE3 hash of the table text: changes with any edit,
    /// comments included. Part of `analysis_fp`.
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    /// The class with this id, retired or not; `None` for an id this table does not know.
    pub fn get(&self, id: &ClassId) -> Option<&ClassDef> {
        self.by_id.get(id).and_then(|&i| self.classes.get(i))
    }

    /// The class with this code; `None` for a code this table does not know.
    pub fn by_code(&self, code: u16) -> Option<&ClassDef> {
        self.classes
            .binary_search_by_key(&code, |def| def.code)
            .ok()
            .and_then(|i| self.classes.get(i))
    }

    /// The current class for `id`: the class itself, or the end of its successor chain when it
    /// was retired with a successor. `None` for an id this table does not know. At most
    /// [`MAX_SUCCESSOR_DEPTH`] hops.
    pub fn resolve(&self, id: &ClassId) -> Option<&ClassDef> {
        let mut def = self.get(id)?;
        for _ in 0..=MAX_SUCCESSOR_DEPTH {
            match &def.successor {
                Some(next) => def = self.get(next)?,
                None => return Some(def),
            }
        }
        None
    }

    /// Every class, in code order, `unknown` first.
    pub fn classes(&self) -> &[ClassDef] {
        &self.classes
    }

    /// The class is sensitive: its own row, or any class on its successor chain, is marked
    /// sensitive. False for ids this table does not know, `unknown` included.
    pub fn is_sensitive(&self, id: &ClassId) -> bool {
        let own = self.get(id).is_some_and(|def| def.sensitive);
        own || self.resolve(id).is_some_and(|def| def.sensitive)
    }

    /// The table has a class of this family.
    pub fn has_family(&self, family: &str) -> bool {
        self.classes.iter().any(|def| def.family == family)
    }

    /// The fixed tie-break order of families, first wins: account, delivery, travel, commerce,
    /// finance, events, government, health, jobs, education, social, community, service,
    /// system, person, marketing, unknown. Equal to [`FAMILY_ORDER`].
    pub fn family_order(&self) -> &'static [&'static str] {
        FAMILY_ORDER
    }

    /// The position of `family` in [`FAMILY_ORDER`]; a family not in it ranks after all of them.
    pub fn family_rank(&self, family: &str) -> usize {
        FAMILY_ORDER
            .iter()
            .position(|f| *f == family)
            .unwrap_or(FAMILY_ORDER.len())
    }
}

fn parse_version(s: &str) -> Option<(u32, u32)> {
    let (major, minor) = s.split_once('.')?;
    let num = |p: &str| {
        if p.is_empty() || p.len() > 6 || !p.bytes().all(|b| b.is_ascii_digit()) {
            None
        } else {
            p.parse::<u32>().ok()
        }
    };
    Some((num(major)?, num(minor)?))
}

fn definition_ok(s: &str) -> bool {
    !s.trim().is_empty()
        && s.len() <= MAX_DEFINITION_BYTES
        && s.ends_with('.')
        && !s.chars().any(char::is_control)
}
