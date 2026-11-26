use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use bento_brands::Brands;
use bento_classify::{
    ClassResult, ClassVote, Classifier, Gates, MAX_REASONS, REASON_DOMAIN_ONLY,
    REASON_IMPERSONATION, REASON_UNALIGNED_SENSITIVE, combine, verify_votes,
};
use bento_extract::{
    Confidence, Entity, EntityKind, EntityValue, Explanation, Extractor, LinkAction,
    MAX_EXTRACTOR_ENTITIES, Prepared, verify_entities,
};
use bento_input::{MessageInput, verify};
use bento_lexicon::{Lang, Lexicon};
use bento_taxonomy::{ClassId, Taxonomy};
use bento_text::skeleton;

use crate::check::security_consistent;
use crate::grade::{Context, assess};
use crate::merge::{after_grading, merge};
use crate::{
    Analysis, CODE_CONFLICT, MAX_CLASSIFIERS, MAX_EXTRACTORS, Outcome, RUN_ALGORITHM, RUN_ID,
    RunError, id_ok, verify_analysis_with_brands, verify_rule, version_ok,
};

/// The class whose plain sign-in links are magic sign-in links (QUESTIONS 33).
const MAGIC_LINK_CLASS: &str = "account.magic_link";

struct Member<T: ?Sized> {
    inner: Arc<T>,
    id: &'static str,
}

/// Runs a fixed list of extractors and classifiers over messages.
///
/// Guarantees:
/// - **Deterministic.** Equal input gives an equal [`Analysis`]; no clock, randomness, locale,
///   thread count or hash-map order reaches it.
/// - **Isolated.** Every extractor and classifier call runs under `catch_unwind`. A component
///   that panics, or whose output breaks a check, loses all of that call's output and is named
///   in [`Outcome::Partial`]; the panic never reaches the caller. The runner does not install a
///   panic hook (no global state): the host installs one that prints no payload. On targets
///   built with `panic = "abort"` (such as `wasm32-unknown-unknown` by default) a panic still
///   aborts, so isolation there rests on each component's own no-panic guarantee.
/// - **Bounded.** At most [`MAX_EXTRACTORS`] extractors and [`MAX_CLASSIFIERS`] classifiers;
///   every result is within the caps of [`Analysis`]; work is bounded by the input caps.
/// - **Checked.** Its own output always passes [`verify_analysis_with_brands`] with its
///   lexicon, taxonomy and brands table, and [`Analyzer::verify`].
pub struct Analyzer {
    extractors: Vec<Member<dyn Extractor>>,
    classifiers: Vec<Member<dyn Classifier>>,
    lexicon: &'static Lexicon,
    taxonomy: &'static Taxonomy,
    brands: Arc<Brands>,
    version: String,
}

impl Analyzer {
    /// An analyzer running `extractors`, then `classifiers`, in the given order.
    ///
    /// Each component's id and version are read once, here. Refused: more than
    /// [`MAX_EXTRACTORS`] extractors or [`MAX_CLASSIFIERS`] classifiers; an id that is not a
    /// lowercase name of at most 32 bytes or is `run`; two components (of either kind) with the
    /// same id; a version that is empty, longer than 128 bytes, not printable ASCII, holds `;`
    /// or `=`, or whose call panics; a taxonomy without the `account` and `marketing` families
    /// and the `finance.transaction` class the grade and promo rules name.
    pub fn new(
        extractors: Vec<Arc<dyn Extractor>>,
        classifiers: Vec<Arc<dyn Classifier>>,
        lexicon: &'static Lexicon,
        taxonomy: &'static Taxonomy,
    ) -> Result<Self, RunError> {
        if extractors.len() > MAX_EXTRACTORS {
            return Err(RunError::TooManyExtractors);
        }
        if classifiers.len() > MAX_CLASSIFIERS {
            return Err(RunError::TooManyClassifiers);
        }
        for family in ["account", "marketing"] {
            if !taxonomy.has_family(family) {
                return Err(RunError::Taxonomy(family));
            }
        }
        let transaction = ClassId::new("finance.transaction")
            .and_then(|id| taxonomy.get(&id))
            .is_some();
        if !transaction {
            return Err(RunError::Taxonomy("finance.transaction"));
        }

        let mut ids = BTreeSet::new();
        let mut version = format!(
            "run={RUN_ALGORITHM};lexicon={};taxonomy={}+{}",
            lexicon.version(),
            taxonomy.version(),
            taxonomy.fingerprint()
        );
        let mut admit = |id: &'static str, kind: &str, read: &dyn Fn() -> String| {
            if !id_ok(id) {
                return Err(RunError::BadId);
            }
            if !ids.insert(id) {
                return Err(RunError::DuplicateId);
            }
            let v = catch_unwind(AssertUnwindSafe(read)).map_err(|_| RunError::BadVersion)?;
            if !version_ok(&v) {
                return Err(RunError::BadVersion);
            }
            version.push_str(&format!(";{kind}:{id}={v}"));
            Ok(())
        };
        let mut members = Vec::with_capacity(extractors.len());
        for inner in extractors {
            let id = catch_unwind(AssertUnwindSafe(|| inner.id())).map_err(|_| RunError::BadId)?;
            admit(id, "extract", &|| inner.version())?;
            members.push(Member { inner, id });
        }
        let mut voters = Vec::with_capacity(classifiers.len());
        for inner in classifiers {
            let id = catch_unwind(AssertUnwindSafe(|| inner.id())).map_err(|_| RunError::BadId)?;
            admit(id, "classify", &|| inner.version())?;
            voters.push(Member { inner, id });
        }
        Ok(Self {
            extractors: members,
            classifiers: voters,
            lexicon,
            taxonomy,
            brands: Arc::new(Brands::empty()),
            version,
        })
    }

    /// This analyzer with `brands` as its brands table: impersonation ([`Brands::check`]) caps
    /// `account.*` classes at `Possible` (every sensitive class when the sender itself poses as a
    /// brand) and makes every code and security link `Suspicious`, a security link to a
    /// [`Brands::lookalike`] host is `Suspicious`, and so is a code of an aligned sender with a
    /// brand it does not own named beside it (unless a transaction code whose transaction phrase
    /// stands next to it, evidence `purpose_transaction_near`, with an amount beside it). A
    /// non-empty table adds `;brands=<version>` to [`Analyzer::version`]; the empty table (the
    /// default) changes nothing.
    pub fn with_brands(mut self, brands: Arc<Brands>) -> Self {
        if !self.brands.is_empty()
            && let Some(at) = self.version.rfind(";brands=")
        {
            self.version.truncate(at);
        }
        if !brands.is_empty() {
            self.version
                .push_str(&format!(";brands={}", brands.version()));
        }
        self.brands = brands;
        self
    }

    /// A stable string naming the run algorithm ([`RUN_ALGORITHM`]), the lexicon version, the
    /// taxonomy version and fingerprint, and every extractor and classifier id with its version,
    /// in the given order, then the brands table's version when it is not empty:
    /// `run=6;lexicon=…;taxonomy=1.0+…;extract:code=…;classify:rules=…;brands=…`. Equal for the
    /// life of the analyzer; differs whenever an output could differ. Hosts key stored results by
    /// it, and [`Analyzer::verify`] checks only an analysis carrying it.
    pub fn version(&self) -> String {
        self.version.clone()
    }

    /// The analysis of `input`.
    ///
    /// Steps: `verify` the input (on failure a `Refused` analysis with the `unknown` class and
    /// nothing else); prepare it once; run each extractor in order, dropping all entities of one
    /// that panicked (`id:panic`), returned more than 16 (`id:too_many`), set a grade
    /// (`id:graded`), named another extractor (`id:wrong_id`), failed `verify_entities`
    /// (`id:verify`), gave a code whose provenance disagrees with its location
    /// (`id:provenance`) or that is not the text at its location as written (`id:code_text`), or
    /// a link whose extra destination hosts are not domains (`id:destination`); merge (exact
    /// duplicates once, at most one code, `run:code_conflict` when two different codes tie,
    /// order, cap of 32); run each classifier with the merged, ungraded entities, dropping the
    /// votes of one that panicked (`id:panic`) or failed `verify_votes` (`id:votes`); combine the
    /// votes under the input's gates (`account.*` capped at `Possible` on any impersonation the
    /// brands table finds), then cap every sensitive class at `Possible` when the sender itself
    /// poses as a brand (display name or lookalike domain); in `account.magic_link` mail turn a
    /// `SignIn` link into `MagicSignIn` (QUESTIONS 33); grade every code and security link with
    /// [`grade_with_brands`](crate::grade_with_brands) and the analyzer's table; keep one security
    /// link per input link (the lowest grade, then the most cautious destination facts), one
    /// action link per action and input link (the most cautious destination facts), and drop a
    /// text amount, reference or tracking number equal to a structured one; when the primary
    /// class is `marketing.*`, drop a code that is not `Certain` (promo codes); when it is
    /// `person.*`, drop a code and an order, booking, ticket or invoice reference that is not
    /// `Certain` (the person rule, QUESTIONS 31). Never panics because of a component.
    pub fn analyze(&self, input: &MessageInput) -> Analysis {
        self.run(input, None)
    }

    /// The steps of the analysis of `input`, each with the id of the component that took it:
    /// every extractor's own `explain` steps in extractor order (a panic in one gives a single
    /// `panic` step under its id), then the runner's steps under `run`: `refused:<field>:<rule>`,
    /// `impersonation` when the brands table finds it, `failed:<id>:<rule>`, `primary:<class>` and
    /// `secondary:<class>` with their scores, `magic_sign_in` per relabelled link, per graded
    /// entity `grade:<grade>` with its location, score and skeleton followed by
    /// `not_verified:<condition>` and `suspicious:<trigger>`, then per dropped entity
    /// `same_link_dropped`, `text_duplicate_dropped`, `promo_code_dropped` or
    /// `person_value_dropped` with its location. Carries rule names, class ids, positions, scores
    /// and skeletons only, never message content.
    pub fn explain(&self, input: &MessageInput) -> Vec<(String, Explanation)> {
        let mut steps = Vec::new();
        if verify(input).is_ok() {
            let prepared = Prepared::new(input, self.lexicon);
            for m in &self.extractors {
                match catch_unwind(AssertUnwindSafe(|| m.inner.explain(&prepared))) {
                    Ok(found) => steps.extend(found.into_iter().map(|e| (m.id.to_string(), e))),
                    Err(_) => steps.push((m.id.to_string(), Explanation::rule("panic"))),
                }
            }
        }
        self.run(input, Some(&mut steps));
        steps
    }

    /// Checks an `analysis` received from another node against `input`: the pure checks of
    /// [`verify_analysis_with_brands`] with this analyzer's lexicon, taxonomy and brands table
    /// first, then a full re-analysis.
    ///
    /// - `RunError::Analysis("version")` when `analysis.analyzer` is not this analyzer's
    ///   [`version`](Analyzer::version): another composition or table set made it, so it cannot
    ///   be checked here (which does not mean it was forged) and the host analyzes the input
    ///   itself. Because the pure checks run first, such an analysis can also fail one of them
    ///   (`grade` when another brands table flagged the message); on any error the host does not
    ///   use the analysis.
    /// - Otherwise the analysis must equal [`analyze`](Analyzer::analyze) of `input` exactly, every
    ///   field, so nothing a peer forges passes: a code, link or tracking URL no extractor gives,
    ///   a raised confidence, dropped or added evidence, an unsubscribe entity's `one_click` flag
    ///   or footer link, an action link's action, a value the person or promo rule drops, the
    ///   classes and their confidences. A difference is `entities_differ`, `classes_differ`, or
    ///   `analysis_differs` for the other fields. A serde round trip changes nothing.
    ///
    /// Pure, never panics because of a component; costs the pure checks and one analysis.
    pub fn verify(&self, input: &MessageInput, analysis: &Analysis) -> Result<(), RunError> {
        verify_analysis_with_brands(input, analysis, self.taxonomy, self.lexicon, &self.brands)?;
        if analysis.analyzer != self.version {
            return Err(RunError::Analysis("version"));
        }
        let own = self.analyze(input);
        if analysis.entities != own.entities {
            Err(RunError::Analysis("entities_differ"))
        } else if analysis.primary != own.primary || analysis.secondary != own.secondary {
            Err(RunError::Analysis("classes_differ"))
        } else if *analysis != own {
            Err(RunError::Analysis("analysis_differs"))
        } else {
            Ok(())
        }
    }

    fn run(
        &self,
        input: &MessageInput,
        mut log: Option<&mut Vec<(String, Explanation)>>,
    ) -> Analysis {
        let mut note = |e: Explanation| {
            if let Some(steps) = log.as_deref_mut() {
                steps.push((RUN_ID.to_string(), e));
            }
        };
        if let Err(e) = verify(input) {
            let rule = verify_rule(e);
            note(Explanation::rule(format!("refused:{rule}")));
            return self.refused(rule);
        }
        let ctx = Context::for_input(input, &self.brands);
        if ctx.impersonation {
            note(Explanation::rule("impersonation"));
        }
        let prepared = Prepared::new(input, self.lexicon);
        let mut failed: Vec<String> = Vec::new();

        let mut found = Vec::new();
        for m in &self.extractors {
            match catch_unwind(AssertUnwindSafe(|| m.inner.extract(&prepared))) {
                Err(_) => failed.push(format!("{}:panic", m.id)),
                Ok(entities) => match check_entities(input, m.id, &entities) {
                    Ok(()) => found.extend(entities),
                    Err(rule) => failed.push(format!("{}:{rule}", m.id)),
                },
            }
        }
        let merged = merge(found);
        if merged.code_conflict {
            failed.push(CODE_CONFLICT.to_string());
        }
        let mut entities = merged.entities;

        let mut votes: Vec<ClassVote> = Vec::new();
        for m in &self.classifiers {
            match catch_unwind(AssertUnwindSafe(|| m.inner.classify(&prepared, &entities))) {
                Err(_) => failed.push(format!("{}:panic", m.id)),
                Ok(v) if verify_votes(&v).is_err() => failed.push(format!("{}:votes", m.id)),
                Ok(v) => votes.extend(v),
            }
        }
        let mut combined = combine(
            self.taxonomy,
            &votes,
            Gates::for_input(input, ctx.impersonation),
        );
        if ctx.sender_impersonation {
            cap_impersonated(self.taxonomy, &mut combined.primary);
            for s in &mut combined.secondary {
                cap_impersonated(self.taxonomy, s);
            }
        }
        for f in &failed {
            note(Explanation::rule(format!("failed:{f}")));
        }
        note(class_step("primary", &combined.primary));
        for s in &combined.secondary {
            note(class_step("secondary", s));
        }

        if combined.primary.class.as_str() == MAGIC_LINK_CLASS {
            for entity in &mut entities {
                if let EntityValue::Link { action, .. } = &mut entity.value
                    && *action == LinkAction::SignIn
                {
                    *action = LinkAction::MagicSignIn;
                    note(at("magic_sign_in".to_string(), entity));
                }
            }
        }

        let language = prepared.primary_language();
        let full = language.is_some_and(Lang::is_full);
        let assessments: Vec<Option<_>> = entities
            .iter()
            .map(|entity| {
                assess(
                    ctx,
                    input,
                    entity,
                    &entities,
                    &combined.primary,
                    &combined.secondary,
                    full,
                )
            })
            .collect();
        for (entity, assessment) in entities.iter_mut().zip(assessments) {
            let Some(a) = assessment else {
                continue;
            };
            entity.grade = Some(a.grade);
            note(Explanation {
                rule: format!("grade:{}", grade_name(a.grade)),
                at: Some(entity.location),
                score: Some(i32::from(entity.score)),
                skeleton: entity.value.identifier().map(skeleton),
                keyword: None,
            });
            for m in a.missing {
                note(at(format!("not_verified:{m}"), entity));
            }
            for s in a.suspicious {
                note(at(format!("suspicious:{s}"), entity));
            }
        }

        let drops = after_grading(&entities);
        let mut index = 0;
        entities.retain(|e| {
            let drop = drops.get(index).copied().flatten();
            index += 1;
            if let Some(rule) = drop {
                note(at(rule.to_string(), e));
            }
            drop.is_none()
        });

        let family = combined.primary.class.family();
        if family == "marketing" || family == "person" {
            let rule = if family == "marketing" {
                "promo_code_dropped"
            } else {
                "person_value_dropped"
            };
            entities.retain(|e| {
                let drop = e.confidence != Confidence::Certain
                    && (e.kind() == EntityKind::OneTimeCode
                        || (family == "person" && is_reference(e.kind())));
                if drop {
                    note(at(rule.to_string(), e));
                }
                !drop
            });
        }

        Analysis {
            taxonomy: self.taxonomy.version().to_string(),
            analyzer: self.version.clone(),
            primary: combined.primary,
            secondary: combined.secondary,
            entities,
            language: language.map(|l| l.code().to_string()),
            outcome: if failed.is_empty() {
                Outcome::Complete
            } else {
                Outcome::Partial { failed }
            },
        }
    }

    fn refused(&self, rule: String) -> Analysis {
        Analysis {
            taxonomy: self.taxonomy.version().to_string(),
            analyzer: self.version.clone(),
            primary: ClassResult::unknown(),
            secondary: Vec::new(),
            entities: Vec::new(),
            language: None,
            outcome: Outcome::Refused { rule },
        }
    }
}

fn check_entities(input: &MessageInput, id: &str, entities: &[Entity]) -> Result<(), &'static str> {
    if entities.len() > MAX_EXTRACTOR_ENTITIES {
        return Err("too_many");
    }
    if entities.iter().any(|e| e.grade.is_some()) {
        return Err("graded");
    }
    if entities.iter().any(|e| e.extractor != id) {
        return Err("wrong_id");
    }
    if verify_entities(input, entities).is_err() {
        return Err("verify");
    }
    entities
        .iter()
        .try_for_each(|e| security_consistent(input, e))
}

/// A sender posing as a brand (display name or lookalike domain) gets every sensitive class capped
/// at `Possible` with the `impersonation` reason, not only the `account.*` classes `combine` caps
/// for any impersonation: a forged bank message is not filed as the bank's statement or alert
/// (SECURITY "Assets"). A brand named only in the subject or the body (the merchant of a card
/// alert) does not cap finance classes. The score and the ranking stay; the reason replaces the
/// last vote reason when the list is full, so gate reasons are always kept.
fn cap_impersonated(taxonomy: &Taxonomy, result: &mut ClassResult) {
    if !taxonomy.is_sensitive(&result.class) {
        return;
    }
    result.confidence = result.confidence.min(Confidence::Possible);
    if result.reasons.iter().any(|r| r == REASON_IMPERSONATION) {
        return;
    }
    if result.reasons.len() >= MAX_REASONS {
        let gate = [REASON_UNALIGNED_SENSITIVE, REASON_DOMAIN_ONLY];
        match result
            .reasons
            .iter()
            .rposition(|r| !gate.contains(&r.as_str()))
        {
            Some(i) => {
                result.reasons.remove(i);
            }
            None => return,
        }
    }
    result.reasons.push(REASON_IMPERSONATION.to_string());
}

fn is_reference(kind: EntityKind) -> bool {
    matches!(
        kind,
        EntityKind::OrderRef
            | EntityKind::BookingRef
            | EntityKind::TicketNumber
            | EntityKind::InvoiceRef
    )
}

fn class_step(role: &str, result: &ClassResult) -> Explanation {
    Explanation {
        rule: format!("{role}:{}", result.class.as_str()),
        score: Some(i32::from(result.score)),
        ..Explanation::default()
    }
}

fn at(rule: String, entity: &Entity) -> Explanation {
    Explanation {
        rule,
        at: Some(entity.location),
        ..Explanation::default()
    }
}

fn grade_name(grade: bento_extract::SecurityGrade) -> &'static str {
    match grade {
        bento_extract::SecurityGrade::Verified => "verified",
        bento_extract::SecurityGrade::Plausible => "plausible",
        bento_extract::SecurityGrade::Suspicious => "suspicious",
    }
}
