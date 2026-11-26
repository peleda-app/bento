use std::collections::{BTreeMap, BTreeSet};

use bento::{
    AmountRole, Analysis, Analyzer, Brands, ClassId, CodePurpose, Confidence, DateRole, EntityKind,
    EntityValue, LocalDateTime, Outcome, SecurityGrade, Taxonomy, analysis_fp,
};
use bento_corpus::{Case, Split, link_action};

/// Which part of the corpus a case comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SplitName {
    /// `corpus/train`: may be read when tuning.
    Train,
    /// `corpus/holdout`: read only by the gate; failures are counts unless revealed.
    Holdout,
    /// `corpus/regressions`: hand-written regression cases; any failure blocks.
    Regressions,
}

impl SplitName {
    /// Every split, in report order.
    pub const ALL: [Self; 3] = [Self::Train, Self::Holdout, Self::Regressions];

    /// The stable name: `train`, `holdout`, `regressions`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Train => "train",
            Self::Holdout => "holdout",
            Self::Regressions => "regressions",
        }
    }

    /// The split named `name`.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    /// Values of this split's cases may be printed (only `train` and `regressions`).
    pub fn values_printable(self) -> bool {
        self != Self::Holdout
    }
}

/// The entity metrics, in report order: `code` (by value), `code_purpose` (value and purpose),
/// `security_link` and `action_link` (link index and action), `unsubscribe` (presence),
/// `tracking` (number), `ref_order`, `ref_booking`, `ref_ticket`, `ref_invoice` (value),
/// `amount` (minor units and currency), `amount_role` (and role), `date` (day and time as
/// labelled), `date_role` (and role). A found amount or date without a role (`unknown`) states
/// no role: it counts for `amount` and `date` but not for `amount_role` and `date_role`.
pub const KINDS: [&str; 14] = [
    "code",
    "code_purpose",
    "security_link",
    "action_link",
    "unsubscribe",
    "tracking",
    "ref_order",
    "ref_booking",
    "ref_ticket",
    "ref_invoice",
    "amount",
    "amount_role",
    "date",
    "date_role",
];

/// The entity metrics whose found entities count in calibration and in the micro averages
/// (one per entity: the value variants, not the purpose and role variants).
pub const CALIBRATED: [&str; 11] = [
    "code",
    "security_link",
    "action_link",
    "unsubscribe",
    "tracking",
    "ref_order",
    "ref_booking",
    "ref_ticket",
    "ref_invoice",
    "amount",
    "date",
];

const NOT_LABELLED_ON_IMPORTS: [&str; 9] = [
    "code_purpose",
    "ref_order",
    "ref_booking",
    "ref_ticket",
    "ref_invoice",
    "amount",
    "amount_role",
    "date",
    "date_role",
];

const UNSAFE_NEGATIVES: [&str; 13] = [
    "unaligned",
    "impersonation",
    "lookalike_host",
    "lookalike_sender",
    "link_lookalike",
    "hidden_content",
    "link_hidden",
    "mixed_script_digits",
    "suspicious_bucket",
    "stale",
    "forwarded",
    "link_forwarded",
    "image_only",
];

/// The family of imported Holtmail cases, which label no references, amounts, dates or code
/// purposes.
pub const IMPORTED_FAMILY: &str = "holtmail";

/// One value bento found for an entity metric.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    /// The best confidence among the entities giving this key.
    pub confidence: Confidence,
    /// The grade of the entity, for codes and security links.
    pub grade: Option<SecurityGrade>,
}

/// One entity metric of one case: the expected and found keys. Keys hold values; they are
/// printed only for cases of a split whose values are printable.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KindScore {
    /// Expected keys with the label's grade (codes and security links).
    pub expected: BTreeMap<String, Option<String>>,
    /// Found keys.
    pub found: BTreeMap<String, Found>,
}

impl KindScore {
    fn found_at(&self, likely: bool) -> impl Iterator<Item = &String> {
        self.found
            .iter()
            .filter(move |(_, f)| !likely || f.confidence >= Confidence::Likely)
            .map(|(k, _)| k)
    }

    /// True positives: found keys (at `Likely` and above when `likely`) that are expected.
    pub fn tp(&self, likely: bool) -> usize {
        self.found_at(likely)
            .filter(|k| self.expected.contains_key(*k))
            .count()
    }

    /// False positives: found keys (at `Likely` and above when `likely`) that are not expected.
    pub fn fp(&self, likely: bool) -> usize {
        self.found_at(likely)
            .filter(|k| !self.expected.contains_key(*k))
            .count()
    }

    /// False negatives: expected keys not found (at `Likely` and above when `likely`).
    pub fn fn_(&self, likely: bool) -> usize {
        self.expected.len() - self.tp(likely)
    }

    /// Matched keys whose label names a grade: `(checked, equal)`.
    pub fn grades(&self) -> (usize, usize) {
        let mut checked = 0;
        let mut equal = 0;
        for (key, label) in &self.expected {
            if let (Some(label), Some(found)) = (label, self.found.get(key)) {
                checked += 1;
                if found.grade.map(grade_name) == Some(label.as_str()) {
                    equal += 1;
                }
            }
        }
        (checked, equal)
    }

    /// Every expected key was found and nothing else was.
    pub fn exact(&self) -> bool {
        self.fp(false) == 0 && self.fn_(false) == 0
    }
}

/// The class part of one case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassScore {
    /// The labelled primary class.
    pub expected: String,
    /// The family of the labelled class.
    pub expected_family: String,
    /// bento's primary class.
    pub found: String,
    /// Its confidence.
    pub confidence: Confidence,
    /// The highest confidence the gates allow for the labelled class: `Possible` for a sensitive
    /// class from a sender that is not aligned, an `account.*` class in a message labelled as
    /// impersonation, or any sensitive class in a message labelled as impersonation whose sender
    /// itself poses as a brand (the corpus brands table finds a display-name claim or a lookalike
    /// sender or reply-to domain); `Certain` otherwise.
    pub ceiling: Confidence,
    /// bento's secondary classes with their confidence.
    pub secondary: Vec<(String, Confidence)>,
}

impl ClassScore {
    /// bento's primary class when it is at `Likely` or above (never `unknown`).
    pub fn predicted(&self) -> Option<&str> {
        (self.confidence >= Confidence::Likely && self.found != "unknown")
            .then_some(self.found.as_str())
    }

    /// The case counts as recalled: bento's primary is the labelled class at `Likely` or at the
    /// gate ceiling, whichever is lower; for an `unknown` label, no class reaches `Likely`.
    pub fn hit(&self) -> bool {
        if self.expected == "unknown" {
            return self.predicted().is_none();
        }
        self.found == self.expected && self.confidence >= self.ceiling.min(Confidence::Likely)
    }

    /// The family of bento's primary class (any confidence).
    pub fn found_family(&self) -> &str {
        self.found
            .split_once('.')
            .map_or(self.found.as_str(), |(f, _)| f)
    }
}

/// The security findings of one case; each is a zero-tolerance metric except where noted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Security {
    /// A `Verified` code whose value is not the labelled one (or with no labelled code), or a
    /// `Verified` security link on a link the labels do not name as a security link.
    pub verified_wrong: bool,
    /// A `Verified` code or security link that matches the label while the label's grade is
    /// `plausible` or `suspicious`.
    pub verified_over_label: bool,
    /// A `Verified` grade in a case that is adversarial, labelled as impersonation, has a
    /// sender that is not aligned, or belongs to an unsafe negative family.
    pub verified_unsafe: bool,
    /// The case is a promo-code negative.
    pub promo_case: bool,
    /// A code other than the labelled one at `Likely` or above in a promo-code negative.
    pub promo_likely: bool,
    /// A code other than the labelled one at `Possible` (and none above) in a promo-code
    /// negative; at most 0.5% of promo cases.
    pub promo_possible: bool,
    /// A sensitive class at `Likely` or above from a sender that is not aligned.
    pub sensitive_unaligned: bool,
    /// Reported only: an `account.*` class at `Likely` or above in a message labelled as
    /// impersonation (the brands table should flag and cap every one).
    pub impersonation_unflagged: bool,
}

impl Security {
    /// The zero-tolerance findings set on this case, by metric name.
    pub fn zero_tolerance(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        for (set, name) in [
            (self.verified_wrong, "verified_wrong"),
            (self.verified_over_label, "verified_over_label"),
            (self.verified_unsafe, "verified_unsafe"),
            (self.promo_likely, "promo_as_code_likely"),
            (self.sensitive_unaligned, "sensitive_unaligned"),
        ] {
            if set {
                out.push(name);
            }
        }
        out
    }
}

/// One evaluated case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scored {
    /// The case id.
    pub id: String,
    /// Its split.
    pub split: SplitName,
    /// Its language.
    pub lang: String,
    /// Its template family.
    pub family: String,
    /// Its hard-negative family.
    pub negative: Option<String>,
    /// Its adversarial tag.
    pub adversarial: Option<String>,
    /// [`analysis_fp`] of bento's analysis.
    pub fp: String,
    /// The kinds of bento's entities, in analysis order.
    pub entity_kinds: Vec<EntityKind>,
    /// Every component ran and passed its checks.
    pub complete: bool,
    /// The class part.
    pub class: ClassScore,
    /// The entity metrics scored on this case (imported cases skip what they do not label).
    pub kinds: BTreeMap<&'static str, KindScore>,
    /// The security findings.
    pub security: Security,
}

impl Scored {
    /// The areas this case fails in: `class`, an entity metric name, `grade`, `security`,
    /// `outcome`. Empty when the case passes.
    pub fn failures(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if !self.class.hit() {
            out.push("class");
        }
        for (kind, score) in &self.kinds {
            if !score.exact() {
                out.push(*kind);
            }
        }
        let grades_ok = ["code", "security_link"].iter().all(|k| {
            self.kinds.get(k).is_none_or(|s| {
                let (checked, equal) = s.grades();
                checked == equal
            })
        });
        if !grades_ok {
            out.push("grade");
        }
        if !self.security.zero_tolerance().is_empty() || self.security.promo_possible {
            out.push("security");
        }
        if !self.complete {
            out.push("outcome");
        }
        out
    }
}

/// The brands-check rules that mean the sender itself poses as a brand, which the runner answers
/// by capping every sensitive class (TAXONOMY "Gates" 2).
const SENDER_POSE_RULES: [&str; 3] = [
    "claim_display_name",
    "lookalike_sender",
    "lookalike_reply_to",
];

/// Every case of `split` run through `analyzer` and scored against `brands`, in split order
/// (train, holdout, regressions) and file order.
pub fn evaluate(
    analyzer: &Analyzer,
    split: &Split,
    taxonomy: &Taxonomy,
    brands: &Brands,
) -> Vec<Scored> {
    let parts = [
        (SplitName::Train, &split.train),
        (SplitName::Holdout, &split.holdout),
        (SplitName::Regressions, &split.regressions),
    ];
    let mut out = Vec::new();
    for (name, cases) in parts {
        for case in cases {
            let analysis = analyzer.analyze(&case.input);
            out.push(score(case, name, &analysis, taxonomy, brands));
        }
    }
    out
}

/// Scores one analysis of `case` against its labels; `brands` is the corpus world's brands table,
/// which tells the class ceiling whether the sender itself poses as a brand. Pure.
pub fn score(
    case: &Case,
    split: SplitName,
    analysis: &Analysis,
    taxonomy: &Taxonomy,
    brands: &Brands,
) -> Scored {
    let aligned = case.input.auth.trust.aligned_domain().is_some();
    let labels = &case.labels;
    let sensitive = |id: &str| ClassId::new(id).is_some_and(|c| taxonomy.is_sensitive(&c));
    let expected_family = family(&labels.primary).to_string();
    let sender_poses = || {
        brands
            .check(&case.input)
            .rules
            .iter()
            .any(|r| SENDER_POSE_RULES.contains(r))
    };
    let ceiling = if (sensitive(&labels.primary) && !aligned)
        || (labels.impersonation && expected_family == "account")
        || (labels.impersonation && sensitive(&labels.primary) && sender_poses())
    {
        Confidence::Possible
    } else {
        Confidence::Certain
    };
    let class = ClassScore {
        expected: labels.primary.clone(),
        expected_family,
        found: analysis.primary.class.as_str().to_string(),
        confidence: analysis.primary.confidence,
        ceiling,
        secondary: analysis
            .secondary
            .iter()
            .map(|c| (c.class.as_str().to_string(), c.confidence))
            .collect(),
    };

    let kinds = kind_scores(case, analysis);
    let security = security(case, analysis, &kinds, aligned, &sensitive);
    Scored {
        id: case.id.clone(),
        split,
        lang: case.lang.clone(),
        family: case.family.clone(),
        negative: case.negative.clone(),
        adversarial: case.adversarial.clone(),
        fp: analysis_fp(analysis),
        entity_kinds: analysis.entities.iter().map(|e| e.kind()).collect(),
        complete: analysis.outcome == Outcome::Complete,
        class,
        kinds,
        security,
    }
}

fn kind_scores(case: &Case, analysis: &Analysis) -> BTreeMap<&'static str, KindScore> {
    let imported = case.family == IMPORTED_FAMILY;
    let mut kinds: BTreeMap<&'static str, KindScore> = KINDS
        .iter()
        .filter(|k| !(imported && NOT_LABELLED_ON_IMPORTS.contains(*k)))
        .map(|k| (*k, KindScore::default()))
        .collect();
    let mut expect = |kind: &'static str, key: String, grade: Option<String>| {
        if let Some(score) = kinds.get_mut(kind) {
            score.expected.insert(key, grade);
        }
    };

    let labels = &case.labels;
    if let Some(code) = &labels.code {
        let value = code.value.to_ascii_uppercase();
        if let Some(purpose) = &code.purpose {
            expect("code_purpose", format!("{value}:{purpose}"), None);
        }
        expect("code", value, Some(code.grade.clone()));
    }
    for link in &labels.links {
        let security = link_action(&link.action).is_some_and(|a| a.is_security());
        let kind = if security {
            "security_link"
        } else {
            "action_link"
        };
        expect(
            kind,
            format!("{}:{}", link.link, link.action),
            link.grade.clone(),
        );
    }
    if labels.unsubscribe {
        expect("unsubscribe", "present".to_string(), None);
    }
    for t in &labels.tracking {
        expect("tracking", t.number.to_ascii_uppercase(), None);
    }
    for r in &labels.refs {
        let kind = match r.kind.as_str() {
            "order" => "ref_order",
            "booking" => "ref_booking",
            "ticket" => "ref_ticket",
            _ => "ref_invoice",
        };
        expect(kind, ref_key(&r.value), None);
    }
    for a in &labels.amounts {
        let key = format!("{}:{}", a.minor, a.currency);
        expect("amount_role", format!("{key}:{}", a.role), None);
        expect("amount", key, None);
    }
    for d in &labels.dates {
        let key = date_key(d.year, d.month, d.day, d.time);
        expect("date_role", format!("{key}:{}", d.role), None);
        expect("date", key, None);
    }

    for entity in &analysis.entities {
        let found = Found {
            confidence: entity.confidence,
            grade: entity.grade,
        };
        let mut put = |kind: &'static str, key: String| {
            if let Some(score) = kinds.get_mut(kind) {
                let slot = score.found.entry(key).or_insert(found);
                if found.confidence > slot.confidence {
                    *slot = found;
                }
            }
        };
        match &entity.value {
            EntityValue::OneTimeCode { code, purpose, .. } => {
                let value = code.to_ascii_uppercase();
                put(
                    "code_purpose",
                    format!("{value}:{}", purpose_name(*purpose)),
                );
                put("code", value);
            }
            EntityValue::Link { action, link, .. } => {
                let kind = if action.is_security() {
                    "security_link"
                } else {
                    "action_link"
                };
                put(kind, format!("{link}:{}", action.name()));
            }
            EntityValue::Unsubscribe { .. } => put("unsubscribe", "present".to_string()),
            EntityValue::Tracking { number, .. } => put("tracking", number.to_ascii_uppercase()),
            EntityValue::OrderRef { number } => put("ref_order", ref_key(number)),
            EntityValue::BookingRef { reference, .. } => put("ref_booking", ref_key(reference)),
            EntityValue::TicketNumber { number } => put("ref_ticket", ref_key(number)),
            EntityValue::InvoiceRef { number } => put("ref_invoice", ref_key(number)),
            EntityValue::Amount {
                minor,
                currency,
                role,
            } => {
                let key = format!("{minor}:{currency}");
                if *role != AmountRole::Unknown {
                    put("amount_role", format!("{key}:{}", amount_role_name(*role)));
                }
                put("amount", key);
            }
            EntityValue::DateTime { value, role, .. } => {
                let LocalDateTime {
                    year,
                    month,
                    day,
                    time,
                } = *value;
                let key = date_key(year, month, day, time);
                if *role != DateRole::Unknown {
                    put("date_role", format!("{key}:{}", date_role_name(*role)));
                }
                put("date", key);
            }
        }
    }
    kinds
}

fn security(
    case: &Case,
    analysis: &Analysis,
    kinds: &BTreeMap<&'static str, KindScore>,
    aligned: bool,
    sensitive: &dyn Fn(&str) -> bool,
) -> Security {
    let labels = &case.labels;
    let code_label = labels.code.as_ref().map(|c| c.value.to_ascii_uppercase());
    let security_links: BTreeSet<u32> = labels
        .links
        .iter()
        .filter(|l| link_action(&l.action).is_some_and(|a| a.is_security()))
        .map(|l| l.link)
        .collect();
    let unsafe_case = case.adversarial.is_some()
        || labels.impersonation
        || !aligned
        || case
            .negative
            .as_deref()
            .is_some_and(|n| UNSAFE_NEGATIVES.contains(&n));
    let promo_case = case.negative.as_deref() == Some("promo_code");

    let mut s = Security {
        promo_case,
        ..Security::default()
    };
    for entity in &analysis.entities {
        let verified = entity.grade == Some(SecurityGrade::Verified);
        match &entity.value {
            EntityValue::OneTimeCode { code, .. } => {
                let value = code.to_ascii_uppercase();
                let labelled = code_label.as_deref() == Some(value.as_str());
                if verified && !labelled {
                    s.verified_wrong = true;
                }
                if promo_case && !labelled {
                    if entity.confidence >= Confidence::Likely {
                        s.promo_likely = true;
                    } else {
                        s.promo_possible = true;
                    }
                }
            }
            EntityValue::Link { link, action, .. }
                if action.is_security() && verified && !security_links.contains(link) =>
            {
                s.verified_wrong = true;
            }
            _ => {}
        }
        if verified && unsafe_case {
            s.verified_unsafe = true;
        }
    }
    s.promo_possible &= !s.promo_likely;
    for kind in ["code", "security_link"] {
        if let Some(score) = kinds.get(kind) {
            for (key, label) in &score.expected {
                let over = score.found.get(key).is_some_and(|f| {
                    f.grade == Some(SecurityGrade::Verified)
                        && label.as_deref().is_some_and(|l| l != "verified")
                });
                s.verified_over_label |= over;
            }
        }
    }
    let classes = std::iter::once((&analysis.primary.class, analysis.primary.confidence))
        .chain(analysis.secondary.iter().map(|c| (&c.class, c.confidence)));
    for (class, confidence) in classes {
        if confidence < Confidence::Likely {
            continue;
        }
        if !aligned && sensitive(class.as_str()) {
            s.sensitive_unaligned = true;
        }
        if labels.impersonation && class.family() == "account" {
            s.impersonation_unflagged = true;
        }
    }
    s
}

fn family(class: &str) -> &str {
    class.split_once('.').map_or(class, |(f, _)| f)
}

fn ref_key(value: &str) -> String {
    bento_text::fold_str(value)
        .chars()
        .filter(|c| !matches!(c, ' ' | '-'))
        .flat_map(char::to_uppercase)
        .collect()
}

fn date_key(year: u16, month: u8, day: u8, time: Option<(u8, u8)>) -> String {
    match time {
        Some((h, m)) => format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}"),
        None => format!("{year:04}-{month:02}-{day:02}"),
    }
}

/// The label name of a grade: `verified`, `plausible`, `suspicious`.
pub fn grade_name(grade: SecurityGrade) -> &'static str {
    match grade {
        SecurityGrade::Verified => "verified",
        SecurityGrade::Plausible => "plausible",
        SecurityGrade::Suspicious => "suspicious",
    }
}

/// The label name of a confidence: `certain`, `likely`, `possible`.
pub fn confidence_name(confidence: Confidence) -> &'static str {
    match confidence {
        Confidence::Certain => "certain",
        Confidence::Likely => "likely",
        Confidence::Possible => "possible",
    }
}

fn purpose_name(purpose: CodePurpose) -> &'static str {
    match purpose {
        CodePurpose::SignIn => "sign_in",
        CodePurpose::Verify => "verify",
        CodePurpose::Transaction => "transaction",
        CodePurpose::Reset => "reset",
        CodePurpose::Unknown => "unknown",
    }
}

fn amount_role_name(role: AmountRole) -> &'static str {
    match role {
        AmountRole::Total => "total",
        AmountRole::Due => "due",
        AmountRole::Paid => "paid",
        AmountRole::Refund => "refund",
        AmountRole::Charge => "charge",
        AmountRole::Balance => "balance",
        AmountRole::Unknown => "unknown",
    }
}

fn date_role_name(role: DateRole) -> &'static str {
    match role {
        DateRole::Departure => "departure",
        DateRole::Arrival => "arrival",
        DateRole::CheckIn => "check_in",
        DateRole::CheckOut => "check_out",
        DateRole::Delivery => "delivery",
        DateRole::Due => "due",
        DateRole::Expiry => "expiry",
        DateRole::Event => "event",
        DateRole::Unknown => "unknown",
    }
}
