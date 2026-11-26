use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};

use bento_classify::{ClassId, ClassifyError, LIKELY, MAX_SCORE, VoteSource, is_reason};
use bento_extract::{
    AmountRole, BookingScheme, CodePurpose, Confidence, Entity, EntityKind, EntityValue, LinkAction,
};
use bento_input::{HeaderSignal, PassKind, ReservationKind, StructuredAction, StructuredItem};
use bento_lexicon::{Concept, Group};
use bento_taxonomy::Taxonomy;
use serde::Deserialize;
use serde::de::IntoDeserializer;

pub(crate) const SOURCE: &str = include_str!("../data/class-rules.toml");

/// The format tag the rules file must carry.
pub const FORMAT: &str = "bento-class-rules/2";
/// Most bytes of rules text.
pub const MAX_TEXT_BYTES: usize = 256 * 1024;
/// Most rules in one file.
pub const MAX_RULES: usize = 512;
/// Most sets in one file.
pub const MAX_SETS: usize = 64;
/// Most conditions in one `all`, `any` or `none` list.
pub const MAX_CONDITIONS: usize = 16;
/// Most concepts one rule may name.
pub const MAX_RULE_CONCEPTS: usize = 8;
/// Most automated sender prefixes.
pub const MAX_SENDERS: usize = 64;
/// Most bytes in one automated sender prefix.
pub const MAX_SENDER_BYTES: usize = 32;
/// The largest allowed `lead_chars`.
pub const MAX_LEAD_CHARS: usize = 16_384;

pub(crate) const SUBJECT: u8 = 1;
pub(crate) const HEADING: u8 = 1 << 1;
pub(crate) const LEAD: u8 = 1 << 2;
pub(crate) const BODY: u8 = 1 << 3;
pub(crate) const FOOTER: u8 = 1 << 4;
pub(crate) const CONTENT_ZONES: u8 = SUBJECT | HEADING | LEAD | BODY;
pub(crate) const ALL_ZONES: u8 = CONTENT_ZONES | FOOTER;

/// Zones in the order of their weight, best first.
pub(crate) const ZONES: [(u8, &str); 5] = [
    (SUBJECT, "subject"),
    (HEADING, "heading"),
    (LEAD, "lead"),
    (BODY, "body"),
    (FOOTER, "footer"),
];

const RESERVED_REASONS: &[&str] = &[
    crate::FORWARDED,
    bento_classify::REASON_UNALIGNED_SENSITIVE,
    bento_classify::REASON_IMPERSONATION,
    bento_classify::REASON_DOMAIN_ONLY,
    "obedient_model",
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: String,
    lead_chars: usize,
    forward_cap: u16,
    automated_senders: Vec<String>,
    zones: Weights,
    #[serde(default, rename = "set")]
    sets: Vec<SetFile>,
    #[serde(default, rename = "rule")]
    rules: Vec<RuleFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Weights {
    subject: u16,
    heading: u16,
    lead: u16,
    body: u16,
    footer: u16,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetFile {
    name: String,
    #[serde(default)]
    all: Vec<CondFile>,
    #[serde(default)]
    any: Vec<CondFile>,
    #[serde(default)]
    none: Vec<CondFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleFile {
    name: String,
    class: String,
    source: String,
    score: u16,
    #[serde(default)]
    concepts: Vec<String>,
    zones: Option<Vec<String>>,
    #[serde(default)]
    all: Vec<CondFile>,
    #[serde(default)]
    any: Vec<CondFile>,
    #[serde(default)]
    none: Vec<CondFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CondFile {
    concept: Option<String>,
    group: Option<String>,
    #[serde(rename = "in")]
    zones: Option<Vec<String>>,
    entity: Option<String>,
    min: Option<String>,
    max: Option<String>,
    purpose: Option<String>,
    action: Option<String>,
    role: Option<String>,
    scheme: Option<String>,
    structured: Option<String>,
    header: Option<String>,
    fact: Option<String>,
    set: Option<String>,
}

/// A fact the classifier computes from the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fact {
    Forwarded,
    Prose,
    Buttons,
    AutomatedSender,
    SenderAligned,
    MachineCode,
    MachineCodeCovered,
    Calendar,
    Pass,
    LegalFooter,
    LookalikeDigits,
}

impl Fact {
    pub(crate) const ALL: [(Self, &'static str); 11] = [
        (Self::Forwarded, "forwarded"),
        (Self::Prose, "prose"),
        (Self::Buttons, "buttons"),
        (Self::AutomatedSender, "automated_sender"),
        (Self::SenderAligned, "sender_aligned"),
        (Self::MachineCode, "machine_code"),
        (Self::MachineCodeCovered, "machine_code_covered"),
        (Self::Calendar, "calendar"),
        (Self::Pass, "pass"),
        (Self::LegalFooter, "legal_footer"),
        (Self::LookalikeDigits, "lookalike_digits"),
    ];

    pub(crate) const fn bit(self) -> u16 {
        1 << self as u16
    }

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|(_, n)| *n == name).map(|(f, _)| *f)
    }

    fn is_structural(self) -> bool {
        matches!(
            self,
            Self::MachineCode | Self::MachineCodeCovered | Self::Calendar | Self::Pass
        )
    }
}

/// A structured item type a condition asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Structured {
    Any,
    Order,
    Invoice,
    Parcel,
    Reservation(Option<ReservationKind>),
    Action(StructuredAction),
    Pass(Option<PassKind>),
}

impl Structured {
    fn parse(name: &str) -> Option<Self> {
        let (head, tail) = match name.split_once(':') {
            Some((head, tail)) => (head, Some(tail)),
            None => (name, None),
        };
        match (head, tail) {
            ("any", None) => Some(Self::Any),
            ("order", None) => Some(Self::Order),
            ("invoice", None) => Some(Self::Invoice),
            ("parcel", None) => Some(Self::Parcel),
            ("reservation", None) => Some(Self::Reservation(None)),
            ("reservation", Some(kind)) => named(kind).map(|k| Self::Reservation(Some(k))),
            ("action", Some(kind)) => named(kind).map(Self::Action),
            ("pass", None) => Some(Self::Pass(None)),
            ("pass", Some(kind)) => named(kind).map(|k| Self::Pass(Some(k))),
            _ => None,
        }
    }

    pub(crate) fn matches(self, item: &StructuredItem) -> bool {
        match (self, item) {
            (Self::Any, _)
            | (Self::Order, StructuredItem::Order { .. })
            | (Self::Invoice, StructuredItem::Invoice { .. })
            | (Self::Parcel, StructuredItem::Parcel { .. }) => true,
            (Self::Reservation(want), StructuredItem::Reservation { kind, .. }) => {
                want.is_none_or(|w| w == *kind)
            }
            (Self::Action(want), StructuredItem::Action { kind, .. }) => want == *kind,
            (Self::Pass(want), StructuredItem::Pass { kind, .. }) => {
                want.is_none_or(|w| w == *kind)
            }
            _ => false,
        }
    }
}

/// An entity a condition asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct EntityTest {
    kind: EntityKind,
    min: Confidence,
    max: Confidence,
    purpose: Option<CodePurpose>,
    action: Option<LinkAction>,
    role: Option<AmountRole>,
    scheme: Option<BookingScheme>,
}

impl EntityTest {
    pub(crate) fn matches(&self, entity: &Entity) -> bool {
        if entity.kind() != self.kind
            || entity.confidence < self.min
            || entity.confidence > self.max
        {
            return false;
        }
        match &entity.value {
            EntityValue::OneTimeCode { purpose, .. } => self.purpose.is_none_or(|p| p == *purpose),
            EntityValue::Link { action, .. } => self.action.is_none_or(|a| a == *action),
            EntityValue::Amount { role, .. } => self.role.is_none_or(|r| r == *role),
            EntityValue::BookingRef { scheme, .. } => self.scheme.is_none_or(|s| s == *scheme),
            _ => true,
        }
    }
}

/// One condition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cond {
    Concept(Concept, u8),
    Group(Group, u8),
    Entity(EntityTest),
    Structured(Structured),
    Header(HeaderSignal),
    Fact(Fact),
    Set(usize),
}

/// `all` must hold, at least one of `any` when it is not empty, none of `none`.
#[derive(Debug, Clone, Default)]
pub(crate) struct Test {
    pub all: Vec<Cond>,
    pub any: Vec<Cond>,
    pub none: Vec<Cond>,
}

/// One rule.
#[derive(Debug, Clone)]
pub(crate) struct Rule {
    pub name: String,
    pub class: ClassId,
    pub source: VoteSource,
    pub score: u16,
    pub concepts: Vec<Concept>,
    pub zones: u8,
    pub person: bool,
    pub test: Test,
}

/// A parsed and validated rules file.
#[derive(Debug, Clone)]
pub(crate) struct Rules {
    pub hash: String,
    pub lead_chars: usize,
    pub forward_cap: u16,
    pub automated_senders: Vec<String>,
    pub weights: [u16; 5],
    pub sets: Vec<Test>,
    #[cfg(test)]
    pub set_names: Vec<String>,
    pub rules: Vec<Rule>,
}

impl Rules {
    /// The weight of a single zone bit.
    pub(crate) fn weight(&self, zone: u8) -> u16 {
        ZONES
            .iter()
            .position(|(z, _)| *z == zone)
            .and_then(|i| self.weights.get(i).copied())
            .unwrap_or(0)
    }

    /// Parses and validates a rules file against `taxonomy`. Never panics; errors name the rule.
    pub(crate) fn parse(text: &str, taxonomy: &Taxonomy) -> Result<Self, ClassifyError> {
        if text.len() > MAX_TEXT_BYTES {
            return Err(ClassifyError::Data("too_long"));
        }
        let file: File = toml::from_str(text).map_err(|_| ClassifyError::Data("syntax"))?;
        if file.format != FORMAT {
            return Err(ClassifyError::Data("format"));
        }
        if file.lead_chars == 0 || file.lead_chars > MAX_LEAD_CHARS {
            return Err(ClassifyError::Data("lead_chars"));
        }
        if file.forward_cap == 0 || file.forward_cap >= LIKELY {
            return Err(ClassifyError::Data("forward_cap"));
        }
        let w = &file.zones;
        if !(w.subject <= MAX_SCORE
            && w.heading < w.subject
            && w.lead < w.heading
            && w.body < w.lead
            && w.body > 0
            && w.footer > 0
            && w.footer <= w.body)
        {
            return Err(ClassifyError::Data("zones"));
        }
        let weights = [w.subject, w.heading, w.lead, w.body, w.footer];
        let automated_senders = senders(file.automated_senders)?;

        if file.sets.len() > MAX_SETS {
            return Err(ClassifyError::Data("too_many_sets"));
        }
        let mut set_names: Vec<String> = Vec::with_capacity(file.sets.len());
        let mut sets = Vec::with_capacity(file.sets.len());
        for set in file.sets {
            if !is_name(&set.name) || set_names.contains(&set.name) {
                return Err(ClassifyError::Data("set_name"));
            }
            if set.all.is_empty() && set.any.is_empty() {
                return Err(ClassifyError::Data("set_empty"));
            }
            let scope = Scope {
                sets: &set_names,
                footer_positive: false,
                footer_negative: false,
            };
            sets.push(test(set.all, set.any, set.none, &scope)?);
            set_names.push(set.name);
        }

        if file.rules.is_empty() || file.rules.len() > MAX_RULES {
            return Err(ClassifyError::Data("rules"));
        }
        let mut names = BTreeSet::new();
        let mut rules = Vec::with_capacity(file.rules.len());
        for rule in file.rules {
            if !is_reason(&rule.name)
                || RESERVED_REASONS.contains(&rule.name.as_str())
                || !names.insert(rule.name.clone())
            {
                return Err(ClassifyError::Data("rule_name"));
            }
            let class = ClassId::new(&rule.class)
                .filter(|c| !c.is_unknown())
                .and_then(|c| taxonomy.get(&c))
                .filter(|def| def.deprecated.is_none())
                .map(|def| def.id.clone())
                .ok_or(ClassifyError::Data("unknown_class"))?;
            let source = match VoteSource::from_name(&rule.source) {
                Some(s @ (VoteSource::Structured | VoteSource::Content | VoteSource::Headers)) => s,
                _ => return Err(ClassifyError::Data("source")),
            };
            if rule.score == 0 || rule.score > MAX_SCORE {
                return Err(ClassifyError::Data("score"));
            }
            if rule.concepts.len() > MAX_RULE_CONCEPTS {
                return Err(ClassifyError::Data("concepts"));
            }
            let mut concepts = Vec::with_capacity(rule.concepts.len());
            for name in &rule.concepts {
                let concept = scanned_concept(name)?;
                if !concepts.contains(&concept) {
                    concepts.push(concept);
                }
            }
            let marketing = class.family() == "marketing";
            let zones = match &rule.zones {
                None => CONTENT_ZONES,
                Some(_) if concepts.is_empty() => return Err(ClassifyError::Data("zone")),
                Some(list) => zones(list)?,
            };
            if zones & FOOTER != 0 && !marketing {
                return Err(ClassifyError::Data("footer_zone"));
            }
            let scope = Scope {
                sets: &set_names,
                footer_positive: marketing,
                footer_negative: true,
            };
            let test = test(rule.all, rule.any, rule.none, &scope)?;
            if concepts.is_empty() && test.all.is_empty() && test.any.is_empty() {
                return Err(ClassifyError::Data("no_evidence"));
            }
            if source == VoteSource::Headers && !concepts.is_empty() {
                return Err(ClassifyError::Data("headers_source"));
            }
            let structural = test.all.iter().any(|c| match c {
                Cond::Structured(_) => true,
                Cond::Fact(f) => f.is_structural(),
                _ => false,
            });
            if source == VoteSource::Structured && !structural {
                return Err(ClassifyError::Data("structured_source"));
            }
            rules.push(Rule {
                name: rule.name,
                person: class.family() == "person",
                class,
                source,
                score: rule.score,
                concepts,
                zones,
                test,
            });
        }

        let hash = blake3::hash(text.as_bytes()).to_hex();
        Ok(Self {
            hash: hash.as_str().get(..12).unwrap_or_default().to_string(),
            lead_chars: file.lead_chars,
            forward_cap: file.forward_cap,
            automated_senders,
            weights,
            sets,
            #[cfg(test)]
            set_names,
            rules,
        })
    }
}

/// The embedded rules, parsed and validated once against the embedded taxonomy.
pub(crate) fn embedded() -> Result<Arc<Rules>, ClassifyError> {
    static RULES: OnceLock<Result<Arc<Rules>, ClassifyError>> = OnceLock::new();
    RULES
        .get_or_init(|| {
            let taxonomy = Taxonomy::embedded().map_err(|_| ClassifyError::Unavailable)?;
            Rules::parse(SOURCE, taxonomy).map(Arc::new)
        })
        .clone()
}

struct Scope<'a> {
    sets: &'a [String],
    footer_positive: bool,
    footer_negative: bool,
}

fn test(
    all: Vec<CondFile>,
    any: Vec<CondFile>,
    none: Vec<CondFile>,
    scope: &Scope<'_>,
) -> Result<Test, ClassifyError> {
    if all.len() > MAX_CONDITIONS || any.len() > MAX_CONDITIONS || none.len() > MAX_CONDITIONS {
        return Err(ClassifyError::Data("conditions"));
    }
    let positive = |list: Vec<CondFile>| {
        list.into_iter()
            .map(|c| cond(c, scope.sets, scope.footer_positive))
            .collect::<Result<Vec<_>, _>>()
    };
    Ok(Test {
        all: positive(all)?,
        any: positive(any)?,
        none: none
            .into_iter()
            .map(|c| cond(c, scope.sets, scope.footer_negative))
            .collect::<Result<Vec<_>, _>>()?,
    })
}

fn cond(c: CondFile, sets: &[String], footer: bool) -> Result<Cond, ClassifyError> {
    let kinds = [
        c.concept.is_some(),
        c.group.is_some(),
        c.entity.is_some(),
        c.structured.is_some(),
        c.header.is_some(),
        c.fact.is_some(),
        c.set.is_some(),
    ];
    if kinds.iter().filter(|k| **k).count() != 1 {
        return Err(ClassifyError::Data("condition"));
    }
    let lexical = c.concept.is_some() || c.group.is_some();
    if c.zones.is_some() && !lexical {
        return Err(ClassifyError::Data("condition"));
    }
    let filters = c.min.is_some()
        || c.max.is_some()
        || c.purpose.is_some()
        || c.action.is_some()
        || c.role.is_some()
        || c.scheme.is_some();
    if filters && c.entity.is_none() {
        return Err(ClassifyError::Data("condition"));
    }
    let in_zones = match &c.zones {
        None => CONTENT_ZONES,
        Some(list) => zones(list)?,
    };
    if in_zones & FOOTER != 0 && !footer {
        return Err(ClassifyError::Data("footer_zone"));
    }
    if let Some(name) = c.concept {
        return Ok(Cond::Concept(scanned_concept(&name)?, in_zones));
    }
    if let Some(name) = c.group {
        let group = match name.as_str() {
            "values" => Group::Values,
            "links" => Group::Links,
            "classes" => Group::Classes,
            _ => return Err(ClassifyError::Data("group")),
        };
        return Ok(Cond::Group(group, in_zones));
    }
    if let Some(name) = &c.entity {
        return entity(name, &c).map(Cond::Entity);
    }
    if let Some(name) = c.structured {
        return Structured::parse(&name)
            .map(Cond::Structured)
            .ok_or(ClassifyError::Data("structured"));
    }
    if let Some(name) = c.header {
        return HeaderSignal::from_name(&name)
            .map(Cond::Header)
            .ok_or(ClassifyError::Data("header"));
    }
    if let Some(name) = c.fact {
        return Fact::from_name(&name)
            .map(Cond::Fact)
            .ok_or(ClassifyError::Data("fact"));
    }
    let name = c.set.unwrap_or_default();
    sets.iter()
        .position(|s| *s == name)
        .map(Cond::Set)
        .ok_or(ClassifyError::Data("set"))
}

/// A lexicon concept that scanning can find: `Markers` concepts are compared with a whole line or
/// a subject prefix only, so a rule reading one could never fire.
fn scanned_concept(name: &str) -> Result<Concept, ClassifyError> {
    let concept = Concept::from_name(name).ok_or(ClassifyError::Data("unknown_concept"))?;
    if concept.group() == Group::Markers {
        return Err(ClassifyError::Data("marker_concept"));
    }
    Ok(concept)
}

fn entity(name: &str, c: &CondFile) -> Result<EntityTest, ClassifyError> {
    let bad = ClassifyError::Data("entity");
    let kind: EntityKind = named(name).ok_or(bad.clone())?;
    let confidence = |v: &Option<String>, default| match v {
        None => Some(default),
        Some(s) => named::<Confidence>(s),
    };
    let min = confidence(&c.min, Confidence::Possible).ok_or(bad.clone())?;
    let max = confidence(&c.max, Confidence::Certain).ok_or(bad.clone())?;
    if min > max {
        return Err(bad);
    }
    let field = |v: &Option<String>, allowed: bool| -> Result<Option<String>, ClassifyError> {
        match v {
            Some(_) if !allowed => Err(ClassifyError::Data("entity")),
            other => Ok(other.clone()),
        }
    };
    let purpose = field(&c.purpose, kind == EntityKind::OneTimeCode)?
        .map(|s| named::<CodePurpose>(&s).ok_or(bad.clone()))
        .transpose()?;
    let action = field(&c.action, kind == EntityKind::Link)?
        .map(|s| named::<LinkAction>(&s).ok_or(bad.clone()))
        .transpose()?;
    let role = field(&c.role, kind == EntityKind::Amount)?
        .map(|s| named::<AmountRole>(&s).ok_or(bad.clone()))
        .transpose()?;
    let scheme = field(&c.scheme, kind == EntityKind::BookingRef)?
        .map(|s| named::<BookingScheme>(&s).ok_or(bad.clone()))
        .transpose()?;
    Ok(EntityTest {
        kind,
        min,
        max,
        purpose,
        action,
        role,
        scheme,
    })
}

fn zones(list: &[String]) -> Result<u8, ClassifyError> {
    if list.is_empty() {
        return Err(ClassifyError::Data("zone"));
    }
    let mut mask = 0;
    for name in list {
        let (bit, _) = ZONES
            .iter()
            .find(|(_, n)| n == name)
            .ok_or(ClassifyError::Data("zone"))?;
        mask |= bit;
    }
    Ok(mask)
}

fn senders(list: Vec<String>) -> Result<Vec<String>, ClassifyError> {
    if list.len() > MAX_SENDERS {
        return Err(ClassifyError::Data("automated_senders"));
    }
    let mut seen = BTreeSet::new();
    for s in &list {
        let ok = !s.is_empty()
            && s.len() <= MAX_SENDER_BYTES
            && s.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
            })
            && seen.insert(s.as_str());
        if !ok {
            return Err(ClassifyError::Data("automated_senders"));
        }
    }
    Ok(list)
}

fn is_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// The value of a unit-variant enum by its serde name (`snake_case`), as stored everywhere else.
fn named<'a, T: Deserialize<'a>>(name: &'a str) -> Option<T> {
    let de: serde::de::value::StrDeserializer<'a, serde::de::value::Error> =
        name.into_deserializer();
    T::deserialize(de).ok()
}
