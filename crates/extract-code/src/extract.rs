use std::collections::{BTreeMap, BTreeSet};

use bento_extract::{
    CodePurpose, Confidence, Entity, EntityValue, Explanation, Location, Prepared, Provenance,
    verify_entities,
};
use bento_input::{BlockRole, HeaderSignal};
use bento_lexicon::{Concept, Hit};
use bento_text::skeleton;

use crate::ID;
use crate::data::Data;
use crate::detail::{self, Near, Scopes};
use crate::rules::{self, Rule};
use crate::scan::{self, Candidate, Part, PartKind, Shape};
use crate::{machine, origin};

const MAX_STEPS: usize = 8_192;

/// The steps of one run, recorded only when explaining. Never holds message content.
pub(crate) struct Log {
    on: bool,
    steps: Vec<Explanation>,
    truncated: bool,
}

impl Log {
    pub(crate) fn off() -> Self {
        Self {
            on: false,
            steps: Vec::new(),
            truncated: false,
        }
    }

    pub(crate) fn on() -> Self {
        Self {
            on: true,
            steps: Vec::new(),
            truncated: false,
        }
    }

    pub(crate) fn push(&mut self, step: impl FnOnce() -> Explanation) {
        if !self.on {
            return;
        }
        if self.steps.len() >= MAX_STEPS {
            self.truncated = true;
            return;
        }
        self.steps.push(step());
    }

    pub(crate) fn into_steps(mut self) -> Vec<Explanation> {
        if self.truncated {
            self.steps.push(Explanation::rule("log:truncated"));
        }
        self.steps
    }
}

/// A step with every field.
pub(crate) fn step(
    rule: &str,
    at: Option<Location>,
    score: Option<i32>,
    skeleton: Option<String>,
    keyword: Option<&str>,
) -> Explanation {
    Explanation {
        rule: rule.to_string(),
        at,
        score,
        skeleton,
        keyword: keyword.map(str::to_string),
    }
}

/// The location of a lexicon hit, for explain output.
pub(crate) fn hit_location(prepared: &Prepared<'_>, kind: PartKind, hit: &Hit) -> Option<Location> {
    let (a, b) = (hit.start as usize, hit.end as usize);
    match kind {
        PartKind::Subject => prepared.subject_location(a, b),
        PartKind::Body => prepared.body_location(a, b),
    }
}

/// What a source found, before purpose and expiry are added.
pub(crate) struct Found {
    pub code: String,
    pub origin: Option<String>,
    pub confidence: Confidence,
    pub score: u16,
    pub provenance: Provenance,
    pub location: Location,
    pub near: Option<Near>,
    pub evidence: Vec<&'static str>,
}

/// Runs the sources in order; the first that answers wins.
pub(crate) fn run(data: &Data, prepared: &Prepared<'_>, log: &mut Log) -> Option<Entity> {
    let subject = Part::subject(prepared);
    let body = Part::body(prepared);
    let text = |log: &mut Log| {
        origin::find(prepared, body.forward_start(), log)
            .or_else(|| heuristic(data, prepared, &subject, &body, log))
    };
    let found = match machine::find(data, prepared, log) {
        machine::Answer::Covered(found) => found,
        machine::Answer::Uncovered(found) => match text(log) {
            Some(other) if !other.code.eq_ignore_ascii_case(&found.code) => {
                log.push(|| Explanation::rule("machine:text_conflict"));
                return None;
            }
            _ => found,
        },
        machine::Answer::Conflict => return None,
        machine::Answer::Silent => text(log)?,
    };
    finish(
        data,
        prepared,
        &Scopes {
            subject: &subject,
            body: &body,
        },
        found,
        log,
    )
}

fn finish(
    data: &Data,
    prepared: &Prepared<'_>,
    scopes: &Scopes<'_, '_>,
    found: Found,
    log: &mut Log,
) -> Option<Entity> {
    let mut evidence = found.evidence;
    let detail::Purpose {
        purpose,
        hit: purpose_hit,
        near: purpose_near,
    } = detail::purpose(data, scopes, found.near);
    if let Some((kind, hit)) = purpose_hit {
        let rule = match purpose {
            CodePurpose::Transaction => "purpose_transaction",
            CodePurpose::Reset => "purpose_reset",
            CodePurpose::SignIn => "purpose_sign_in",
            CodePurpose::Verify | CodePurpose::Unknown => "purpose_unknown",
        };
        evidence.push(rule);
        log.push(|| {
            step(
                rule,
                hit_location(prepared, kind, &hit),
                None,
                None,
                Some(prepared.lexicon.phrase(hit.phrase)),
            )
        });
        if purpose_near {
            evidence.push("purpose_transaction_near");
            log.push(|| {
                step(
                    "purpose_transaction_near",
                    hit_location(prepared, kind, &hit),
                    None,
                    None,
                    Some(prepared.lexicon.phrase(hit.phrase)),
                )
            });
        }
    }
    let expiry = detail::expiry(data, scopes, found.near);
    if let Some((_, kind, hit)) = expiry {
        evidence.push("expiry");
        log.push(|| {
            step(
                "expiry",
                hit_location(prepared, kind, &hit),
                None,
                None,
                Some(prepared.lexicon.phrase(hit.phrase)),
            )
        });
    }
    if let Location::Block { block, .. } = found.location
        && detail::hidden_near(prepared, block)
    {
        evidence.push("hidden_content_near_code");
    }
    evidence.truncate(bento_extract::MAX_EVIDENCE);
    let entity = Entity {
        value: EntityValue::OneTimeCode {
            code: found.code,
            purpose,
            origin: found.origin,
            expires_in_secs: expiry.map(|(secs, _, _)| secs),
        },
        confidence: found.confidence,
        score: found.score,
        grade: None,
        provenance: found.provenance,
        location: found.location,
        evidence: evidence.into_iter().map(str::to_string).collect(),
        extractor: ID.to_string(),
    };
    if verify_entities(prepared.input, std::slice::from_ref(&entity)).is_err() {
        log.push(|| Explanation::rule("outcome:unverifiable"));
        return None;
    }
    Some(entity)
}

#[derive(Debug, Clone)]
struct Occurrence {
    kind: PartKind,
    start: usize,
    end: usize,
    location: Location,
    evidence: Vec<&'static str>,
}

#[derive(Debug, Clone)]
struct Group {
    best: i32,
    occurrence: Occurrence,
    positive: i32,
    shape: Shape,
    skeleton: String,
}

struct Scored {
    candidate: Candidate,
    score: i32,
    evidence: Vec<&'static str>,
}

fn clamp(score: i32) -> i32 {
    score.clamp(0, 1000)
}

fn heuristic(
    data: &Data,
    prepared: &Prepared<'_>,
    subject: &Part<'_>,
    body: &Part<'_>,
    log: &mut Log,
) -> Option<Found> {
    let w = &data.weights;
    let header = prepared.input.header;
    if header.contains(HeaderSignal::ListId) && !header.contains(HeaderSignal::AutoSubmitted) {
        log.push(|| Explanation::rule("gate:list_id"));
        return None;
    }
    let bulk = header.contains(HeaderSignal::PrecedenceBulk)
        || header.contains(HeaderSignal::FeedbackId)
        || (header.contains(HeaderSignal::Esp) && header.contains(HeaderSignal::Unsubscribe));
    let subject_keyword = prepared.subject_hits.first(Concept::OtpKeyword);
    if bulk && subject_keyword.is_none() {
        log.push(|| Explanation::rule("gate:bulk_without_subject_keyword"));
        return None;
    }
    let backup = prepared
        .subject_hits
        .first(Concept::BackupCode)
        .map(|h| (PartKind::Subject, h))
        .or_else(|| {
            prepared
                .body_hits
                .first_before(Concept::BackupCode, w.gate_chars)
                .map(|h| (PartKind::Body, h))
        });
    if let Some((kind, hit)) = backup {
        log.push(|| {
            step(
                "gate:backup_list",
                hit_location(prepared, kind, &hit),
                None,
                None,
                Some(prepared.lexicon.phrase(hit.phrase)),
            )
        });
        return None;
    }
    let keyword = subject_keyword.map(|h| (PartKind::Subject, h)).or_else(|| {
        prepared
            .body_hits
            .of(Concept::OtpKeyword)
            .iter()
            .take_while(|h| (h.start as usize) < w.gate_chars)
            .find(|h| body.own(h.start as usize))
            .map(|h| (PartKind::Body, *h))
    });
    let Some((kind, hit)) = keyword else {
        log.push(|| Explanation::rule("gate:no_keyword"));
        return None;
    };
    log.push(|| {
        step(
            "gate:keyword",
            hit_location(prepared, kind, &hit),
            None,
            None,
            Some(prepared.lexicon.phrase(hit.phrase)),
        )
    });
    let alphanumeric = !bulk;
    if bulk {
        log.push(|| Explanation::rule("gate:bulk_digits_only"));
    }

    let mut lookalike = false;
    let mut scored_parts: Vec<(PartKind, Vec<Scored>)> = Vec::new();
    for part in [subject, body] {
        let Some(found) = scan::candidates(part, data, alphanumeric) else {
            log.push(|| {
                step(
                    "gate:too_many_candidates",
                    None,
                    i32::try_from(w.max_occurrences).ok(),
                    None,
                    None,
                )
            });
            return None;
        };
        lookalike |= found.lookalike;
        for &(start, end, refusal) in &found.refused {
            log.push(|| {
                let norm = part.folded.norm_string(start, end);
                step(
                    refusal.name(),
                    part.location(start, end),
                    None,
                    Some(skeleton(&norm)),
                    None,
                )
            });
        }
        let scored = found
            .candidates
            .into_iter()
            .map(|c| score_one(data, part, c, log))
            .collect();
        scored_parts.push((part.kind, scored));
    }

    let subject_values: BTreeSet<String> = scored_parts
        .iter()
        .filter(|(kind, _)| *kind == PartKind::Subject)
        .flat_map(|(_, s)| {
            s.iter()
                .filter(|s| s.score > 0)
                .map(|s| s.candidate.value.clone())
        })
        .collect();
    let in_subject: BTreeSet<String> = scored_parts
        .iter()
        .filter(|(kind, _)| *kind == PartKind::Subject)
        .flat_map(|(_, s)| s.iter().map(|s| s.candidate.value.clone()))
        .collect();

    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    for (kind, scored) in scored_parts.into_iter().rev() {
        for s in scored {
            let mut score = s.score;
            let mut evidence = s.evidence;
            if score > 0
                && (kind == PartKind::Subject || subject_values.contains(&s.candidate.value))
            {
                score += w.subject;
                evidence.push("subject");
            }
            let score = clamp(score);
            let c = s.candidate;
            let norm = match kind {
                PartKind::Subject => subject.folded.norm_string(c.start, c.end),
                PartKind::Body => body.folded.norm_string(c.start, c.end),
            };
            let occurrence = Occurrence {
                kind,
                start: c.start,
                end: c.end,
                location: c.location,
                evidence,
            };
            let group = groups.entry(c.value).or_insert_with(|| Group {
                best: 0,
                occurrence: occurrence.clone(),
                positive: 0,
                shape: c.shape,
                skeleton: skeleton(&norm),
            });
            if score > 0 {
                group.positive += 1;
            }
            if score > group.best {
                group.best = score;
                group.occurrence = occurrence;
            }
        }
    }

    let mut ranked: Vec<(String, i32, Group)> = groups
        .into_iter()
        .map(|(value, group)| {
            let extra = (w.extra_occurrence * (group.positive - 1).max(0)).min(w.extra_cap);
            let total = if group.best > 0 {
                clamp(group.best + extra)
            } else {
                0
            };
            (value, total, group)
        })
        .collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    for (_, total, group) in &ranked {
        log.push(|| {
            step(
                "value",
                Some(group.occurrence.location),
                Some(*total),
                Some(group.skeleton.clone()),
                None,
            )
        });
    }
    let mut ranked = ranked.into_iter();
    let Some((value, score, group)) = ranked.next() else {
        log.push(|| Explanation::rule("outcome:no_candidate"));
        return None;
    };
    let rest: Vec<(String, i32, Group)> = ranked.collect();
    let second = rest.first().map_or(0, |r| r.1);
    if score <= 0 {
        log.push(|| Explanation::rule("outcome:all_negative"));
        return None;
    }
    if score - second < w.margin {
        log.push(|| step("outcome:tie", None, Some(score - second), None, None));
        return None;
    }
    let same_shape = rest
        .iter()
        .filter(|(v, s, g)| *s > 0 && g.shape == group.shape && v.len() == value.len())
        .count();
    if same_shape + 1 >= w.list_values {
        log.push(|| {
            step(
                "outcome:list",
                None,
                i32::try_from(same_shape + 1).ok(),
                None,
                None,
            )
        });
        return None;
    }
    if let Some(hit) = prepared
        .subject_hits
        .first(Concept::Promo)
        .or_else(|| prepared.subject_hits.first(Concept::Sale))
    {
        log.push(|| {
            step(
                "outcome:promo_subject",
                hit_location(prepared, PartKind::Subject, &hit),
                None,
                None,
                Some(prepared.lexicon.phrase(hit.phrase)),
            )
        });
        return None;
    }
    let mut evidence = vec!["heuristic"];
    evidence.extend(group.occurrence.evidence.iter().copied());
    let mut score = score;
    if let Some(hit) = subject_keyword
        && score >= w.likely
        && subject_values.is_empty()
        && !in_subject.contains(&value)
        && own_subject(prepared, body)
    {
        score += w.subject_keyword;
        evidence.push("subject_keyword");
        log.push(|| {
            step(
                "subject_keyword",
                hit_location(prepared, PartKind::Subject, &hit),
                Some(w.subject_keyword),
                None,
                Some(prepared.lexicon.phrase(hit.phrase)),
            )
        });
    }
    let score = u16::try_from(score.clamp(0, 999)).unwrap_or(0);
    let mut confidence = if i32::from(score) >= w.likely {
        Confidence::Likely
    } else {
        Confidence::Possible
    };
    if group.positive > 1 {
        evidence.push("repeated");
    }
    if bulk {
        evidence.push("bulk_digits_only");
    }
    if lookalike {
        confidence = Confidence::Possible;
        evidence.push("lookalike_present");
        log.push(|| Explanation::rule("cap:lookalike_present"));
    }
    log.push(|| {
        let rule = if confidence == Confidence::Likely {
            "outcome:likely"
        } else {
            "outcome:possible"
        };
        step(
            rule,
            Some(group.occurrence.location),
            Some(i32::from(score)),
            Some(group.skeleton.clone()),
            None,
        )
    });
    let occurrence = group.occurrence;
    Some(Found {
        code: value,
        origin: None,
        confidence,
        score,
        provenance: match occurrence.kind {
            PartKind::Subject => Provenance::Subject,
            PartKind::Body => Provenance::Text,
        },
        location: occurrence.location,
        near: Some(Near {
            kind: occurrence.kind,
            start: occurrence.start,
            end: occurrence.end,
        }),
        evidence,
    })
}

/// The subject is the sender's own: nothing in the message was forwarded (no forward marker
/// header, no block, link or structured item below a forward marker, no text forward marker
/// line), the message is no reply (no `In-Reply-To` or `References`, no quoted block), and the
/// subject starts with no reply or forward prefix of the lexicon.
fn own_subject(prepared: &Prepared<'_>, body: &Part<'_>) -> bool {
    let input = prepared.input;
    body.forward_start().is_none()
        && !input.header.contains(HeaderSignal::ForwardMarker)
        && !input.header.contains(HeaderSignal::Reply)
        && !input
            .blocks
            .iter()
            .any(|b| b.below_forward || b.role == BlockRole::Quote)
        && !input.links.iter().any(|l| l.below_forward)
        && !input.structured.iter().any(|s| s.below_forward)
        && !prepared
            .lexicon
            .reply_or_forward_subject(&prepared.subject.fold)
}

fn score_one(data: &Data, part: &Part<'_>, c: Candidate, log: &mut Log) -> Scored {
    let w = &data.weights;
    let negative = rules::check(part, data, &c);
    let nearest = part
        .hits
        .nearest(Concept::OtpKeyword, c.start, c.end, w.keyword_window);
    let (score, evidence) = match negative {
        Some(_) => (0, Vec::new()),
        None => bonuses(data, part, &c, nearest.map(|(d, _)| d)),
    };
    log.push(|| {
        let norm = part.folded.norm_string(c.start, c.end);
        let keyword = nearest.map(|(_, h)| part.prepared.lexicon.phrase(h.phrase));
        step(
            negative.map_or("candidate", Rule::name),
            Some(c.location),
            Some(score),
            Some(skeleton(&norm)),
            keyword,
        )
    });
    Scored {
        candidate: c,
        score,
        evidence,
    }
}

fn bonuses(
    data: &Data,
    part: &Part<'_>,
    c: &Candidate,
    keyword: Option<usize>,
) -> (i32, Vec<&'static str>) {
    let w = &data.weights;
    let mut score = w.base;
    let mut evidence = Vec::new();
    if let Some(d) = keyword {
        let window = i32::try_from(w.keyword_window).unwrap_or(i32::MAX);
        let d = i32::try_from(d).unwrap_or(i32::MAX);
        if d < window {
            score += w.keyword * (window - d) / window;
            evidence.push("keyword");
        }
    }
    if part.emphasis(c.start) {
        score += w.emphasis;
        evidence.push("emphasis");
    }
    if part.alone(c.start, c.end) {
        score += w.alone_on_line;
        evidence.push("alone");
    }
    if part.kind == PartKind::Body && c.start < w.early_chars {
        score += w.early;
        evidence.push("early");
    }
    if c.shape == Shape::Alphanumeric {
        score += w.alphanumeric;
        evidence.push("alphanumeric");
    }
    if c.year_like() {
        score += w.year_like;
        evidence.push("year_like");
    }
    (clamp(score), evidence)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::embedded;
    use crate::scan::tests::prepared;
    use bento_extract::testing::message;

    #[test]
    fn years_without_a_month_score_lower() {
        let data = embedded().unwrap();
        let input = message("", "Your code:\n2026\nYour code:\n7391");
        let p = prepared(&input);
        let part = Part::body(&p);
        let found = scan::candidates(&part, data, true).unwrap();
        let scores: Vec<i32> = found
            .candidates
            .into_iter()
            .map(|c| score_one(data, &part, c, &mut Log::off()).score)
            .collect();
        assert!(
            matches!(scores.as_slice(), [year, pin] if year - pin == data.weights.year_like),
            "{scores:?}"
        );
    }

    fn found(input: &bento_input::MessageInput) -> Option<Entity> {
        run(embedded().unwrap(), &prepared(input), &mut Log::off())
    }

    fn has(entity: &Entity, rule: &str) -> bool {
        entity.evidence.iter().any(|e| e == rule)
    }

    const LINES: &str = "Hello,\nWe received a request to reset your password. Your reset code:\n349237\nIt expires in 10 minutes.";

    #[test]
    fn an_own_subject_keyword_adds_its_weight() {
        let with = found(&message("Password reset code", LINES)).unwrap();
        let without = found(&message("Password reset", LINES)).unwrap();
        assert_eq!(
            i32::from(with.score) - i32::from(without.score),
            embedded().unwrap().weights.subject_keyword
        );
        assert!(has(&with, "subject_keyword"));
        assert!(!has(&with, "subject"));
        assert!(!has(&without, "subject_keyword"));
        let ru = "Здравствуйте!\nВаш код:\n3311\nКод действует 15 минут.";
        let with = found(&message("Код для сброса пароля", ru)).unwrap();
        assert!(has(&with, "subject_keyword"));
        let steps = {
            let input = message("Password reset code", LINES);
            let mut log = Log::on();
            run(embedded().unwrap(), &prepared(&input), &mut log);
            log.into_steps()
        };
        assert!(
            steps.iter().any(|s| s.rule == "subject_keyword"
                && s.keyword.as_deref() == Some("password reset code"))
        );
    }

    #[test]
    fn the_value_in_the_subject_takes_only_the_subject_bonus() {
        let echoed = found(&message("Your code 349237", LINES)).unwrap();
        assert!(has(&echoed, "subject"));
        assert!(!has(&echoed, "subject_keyword"));
        let refused = found(&message("Your code for order 349237", LINES)).unwrap();
        assert!(!has(&refused, "subject"));
        assert!(!has(&refused, "subject_keyword"));
    }

    #[test]
    fn a_forwarded_subject_keyword_adds_nothing() {
        let plain = found(&message("Password reset", LINES)).unwrap();
        let mut flagged = message("Password reset code", &format!("{LINES}\nFrom a friend"));
        if let Some(last) = flagged.blocks.last_mut() {
            last.below_forward = true;
        }
        let mut header = message("Password reset code", LINES);
        header.header.insert(HeaderSignal::ForwardMarker);
        let marker = message(
            "Password reset code",
            &format!("{LINES}\n-----Original Message-----\nFrom: Example"),
        );
        let mut structured = message("Password reset code", LINES);
        structured.structured.push(bento_input::StructuredHint {
            item: bento_input::StructuredItem::Pass {
                kind: bento_input::PassKind::Generic,
                organization: None,
            },
            below_forward: true,
        });
        for input in [flagged, header, marker, structured] {
            let entity = found(&input).unwrap();
            assert!(!has(&entity, "subject_keyword"));
            assert_eq!(entity.score, plain.score);
        }
    }

    #[test]
    fn the_subject_keyword_changes_no_outcome() {
        let tie = "Your code:\n482913\nYour code:\n739104";
        assert!(found(&message("Hello", tie)).is_none());
        assert!(found(&message("Your verification code", tie)).is_none());
        let promo = found(&message("Your promo code", LINES));
        assert!(promo.is_none());
    }

    #[test]
    fn the_subject_keyword_never_lifts_a_possible_code() {
        let devices = "Code for the phone: 381920\nCode for the tablet: 502817";
        let mut input = message("Devices", devices);
        input.blocks = vec![bento_input::TextBlock {
            text: devices.into(),
            ..bento_input::TextBlock::default()
        }];
        let silent = found(&input).unwrap();
        input.subject = "Codes for your devices".into();
        let keyword = found(&input).unwrap();
        assert_eq!(silent.confidence, Confidence::Possible);
        assert!(i32::from(silent.score) + 50 >= 600, "{}", silent.score);
        assert_eq!(keyword.value, silent.value);
        assert_eq!(keyword.confidence, Confidence::Possible);
        assert_eq!(keyword.score, silent.score);
        assert!(!has(&keyword, "subject_keyword"));
    }

    #[test]
    fn a_transaction_phrase_near_the_code_is_evidence() {
        let near = found(&message(
            "Hello",
            "Code to confirm the payment of 10.00 EUR at Example Shop:\n482913",
        ))
        .unwrap();
        assert!(has(&near, "purpose_transaction"));
        assert!(has(&near, "purpose_transaction_near"));
        let in_subject = found(&message("Code 482913 to confirm the payment", "Hello")).unwrap();
        assert!(has(&in_subject, "purpose_transaction_near"));
    }

    #[test]
    fn a_transaction_phrase_elsewhere_is_no_near_evidence() {
        let subject_only = found(&message("Confirm your payment", "Your code:\n482913")).unwrap();
        assert!(has(&subject_only, "purpose_transaction"));
        assert!(!has(&subject_only, "purpose_transaction_near"));
        let far = found(&message(
            "Your code 482913",
            "Hello,\nQuestions about a payment? Write to us.",
        ))
        .unwrap();
        assert_eq!(far.provenance, Provenance::Subject);
        assert!(has(&far, "purpose_transaction"));
        assert!(!has(&far, "purpose_transaction_near"));
        let distant_in_subject = found(&message(
            &format!(
                "Code 482913 {} payment",
                "and some more words here ".repeat(6)
            ),
            "Hello",
        ))
        .unwrap();
        assert!(has(&distant_in_subject, "purpose_transaction"));
        assert!(!has(&distant_in_subject, "purpose_transaction_near"));
    }

    #[test]
    fn a_sign_in_or_reset_phrase_withholds_the_near_evidence() {
        let beside = found(&message(
            "Hello",
            "Use this code to sign in:\n482913\nYour last payment of 9.90 EUR was approved.",
        ))
        .unwrap();
        assert!(has(&beside, "purpose_transaction"));
        assert!(!has(&beside, "purpose_transaction_near"));
        let reset = found(&message(
            "Hello",
            "Code to confirm the payment of 10.00 EUR or to reset your password:\n482913",
        ))
        .unwrap();
        assert!(!has(&reset, "purpose_transaction_near"));
        let subject = found(&message(
            "Your login code",
            "Code to confirm the payment of 10.00 EUR at Example Shop:\n482913",
        ))
        .unwrap();
        assert!(!has(&subject, "purpose_transaction_near"));
        let in_subject = found(&message(
            "Code 482913 to confirm the payment",
            "Hello,\nYou can sign in to see it.",
        ))
        .unwrap();
        assert!(!has(&in_subject, "purpose_transaction_near"));
        let far = found(&message(
            "Hello",
            &format!(
                "Sign in to see your statement.\n{}\nCode to confirm the payment of 10.00 EUR:\n482913",
                "Some unrelated words follow here. ".repeat(6)
            ),
        ))
        .unwrap();
        assert!(has(&far, "purpose_transaction_near"));
    }

    #[test]
    fn log_is_bounded() {
        let mut log = Log::on();
        for _ in 0..MAX_STEPS + 10 {
            log.push(|| Explanation::rule("x"));
        }
        let steps = log.into_steps();
        assert_eq!(steps.len(), MAX_STEPS + 1);
        assert_eq!(steps.last().map(|s| s.rule.as_str()), Some("log:truncated"));
    }
}
