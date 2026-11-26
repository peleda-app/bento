use std::collections::BTreeSet;

use bento_brands::Brands;
use bento_classify::{ClassResult, MAX_REASONS, MAX_SCORE, MAX_SECONDARY, is_reason};
use bento_extract::{
    Confidence, Entity, EntityKind, EntityValue, Location, Prepared, Provenance, verify_entities,
};
use bento_input::{MessageInput, is_valid_domain, verify};
use bento_lexicon::{Lang, Lexicon};
use bento_taxonomy::Taxonomy;
use bento_text::fold_chars;

use crate::grade::{Context, assess, line_origin};
use crate::{Analysis, MAX_FAILED, MAX_VERSION_BYTES, Outcome, RunError, name_ok};

/// Checks an [`Analysis`] received from another node (or produced here) against the input it
/// claims to describe, with the embedded lexicon. See [`verify_analysis_with`] for what passing
/// means; `Err(RunError::Lexicon)` when the embedded lexicon is unavailable.
pub fn verify_analysis(
    input: &MessageInput,
    analysis: &Analysis,
    taxonomy: &Taxonomy,
) -> Result<(), RunError> {
    let lexicon = Lexicon::embedded().map_err(|_| RunError::Lexicon)?;
    verify_analysis_with(input, analysis, taxonomy, lexicon)
}

/// Checks an [`Analysis`] against the input it claims to describe, with the empty brands table:
/// [`verify_analysis_with_brands`] with [`Brands::empty`]. An analysis made with a brands table
/// that flagged the message or a link fails here with `grade`; check it with the same table.
pub fn verify_analysis_with(
    input: &MessageInput,
    analysis: &Analysis,
    taxonomy: &Taxonomy,
    lexicon: &Lexicon,
) -> Result<(), RunError> {
    verify_analysis_with_brands(input, analysis, taxonomy, lexicon, &Brands::empty())
}

/// Checks an [`Analysis`] against the input it claims to describe, with the tables it was made
/// with.
///
/// Passing means:
/// - the input passes [`bento_input::verify`], so the outcome is not `Refused`; a
///   `Partial` outcome lists 1 to [`MAX_FAILED`] well-formed names; version strings are
///   printable ASCII of at most [`MAX_VERSION_BYTES`];
/// - the entities pass [`verify_entities`]: at most 32, every value at its location in the input;
/// - at most three secondaries; every class is known to `taxonomy` (through successors) or is
///   `unknown` as the primary; no class twice, the primary never again as a secondary; scores at
///   most 1000; reasons well-formed and at most 16;
/// - no sensitive class above `Possible` and nothing `Certain` unless the sender is aligned; no
///   sensitive class above `Possible` when `brands` finds the sender posing as a brand (a display
///   name claim or a lookalike sender or reply-to domain, `impersonation_sensitive`); no
///   `account.*` class above `Possible` when `brands` finds any impersonation, a brand named in
///   the subject, a heading, a link text or structured data included (`impersonation_account`);
/// - at most one one-time code; a code's provenance agrees with its location (a machine field,
///   an origin-bound line that names its origin right before the code, body text, the subject;
///   never a structured item); a code in the subject or a block is the text at its location as
///   written, letter case kept, with only full-width forms read as ASCII and spaces and hyphens
///   dropped (`code_text`); no non-certain code when the primary class is `marketing.*`
///   (`promo_code`) or `person.*` (`person_code`), and no non-certain order, booking, ticket or
///   invoice reference when it is `person.*` (`person_reference`);
/// - a link's `unwrapped_host` and `text_host`, when set, are domains (`destination`);
/// - the language is the one `lexicon` finds in the input;
/// - only codes and security links carry a grade, and each one equals what [`grade`](crate::grade)
///   recomputes from the input, the entity, the analysis's entities, the classes and `brands`
///   ([`grade_with_brands`](crate::grade_with_brands)), so a grade cannot be raised.
///
/// What it cannot catch: a peer may lie about what only an extractor or classifier can know.
/// It can raise an entity's confidence or score, drop evidence (`lookalike_present`) or add it
/// (`purpose_transaction_near`, which with an amount beside the code exempts a transaction code
/// from `nearby_claim`), add an amount next to a code (an amount's value is not checked against
/// the text), change a code's purpose, clear `opaque_tracker` or `text_host`, invent an
/// `unwrapped_host` under the aligned domain for a link that leads elsewhere, change an
/// unsubscribe entity's `one_click` flag or footer link or an action link's action, keep a value
/// a merge rule drops, or claim classes such as `account.otp` where no gate above applies. Most lies raise a grade only where
/// every condition the input decides already holds (aligned sender, clean or unchecked spam
/// bucket, fresh, own content, an origin and a link host under the aligned domain, an `https`
/// link with a visible label, no warnings, no hidden content next to the code, a full language
/// for text codes, a covered machine field); an invented `unwrapped_host` moves the destination
/// condition itself. These are cheap structural checks for a caller without an analyzer:
/// [`Analyzer::verify`] runs them first and then re-analyzes the input, accepting only an equal
/// analysis.
///
/// [`Analyzer::verify`]: crate::Analyzer::verify
///
/// Pure, linear in the input and analysis size (plus one lexicon scan), never panics.
pub fn verify_analysis_with_brands(
    input: &MessageInput,
    analysis: &Analysis,
    taxonomy: &Taxonomy,
    lexicon: &Lexicon,
    brands: &Brands,
) -> Result<(), RunError> {
    verify(input).map_err(RunError::Input)?;
    outcome_ok(&analysis.outcome)?;
    if !version_text_ok(&analysis.taxonomy) || !version_text_ok(&analysis.analyzer) {
        return Err(RunError::Analysis("version"));
    }
    verify_entities(input, &analysis.entities).map_err(RunError::Entities)?;

    let ctx = Context::for_input(input, brands);
    let (primary, secondary) = resolved_classes(analysis, taxonomy)?;
    classes_gated(input, taxonomy, &primary, &secondary, ctx)?;

    let codes = analysis
        .entities
        .iter()
        .filter(|e| e.kind() == EntityKind::OneTimeCode)
        .count();
    if codes > 1 {
        return Err(RunError::Analysis("code_count"));
    }
    for entity in &analysis.entities {
        security_consistent(input, entity).map_err(RunError::Analysis)?;
        if entity.confidence == Confidence::Certain {
            continue;
        }
        let code = entity.kind() == EntityKind::OneTimeCode;
        match primary.class.family() {
            "marketing" if code => return Err(RunError::Analysis("promo_code")),
            "person" if code => return Err(RunError::Analysis("person_code")),
            "person" if is_reference(entity.kind()) => {
                return Err(RunError::Analysis("person_reference"));
            }
            _ => {}
        }
    }

    let language = Prepared::new(input, lexicon).primary_language();
    if analysis.language.as_deref() != language.map(Lang::code) {
        return Err(RunError::Analysis("language"));
    }
    let full = language.is_some_and(Lang::is_full);
    for entity in &analysis.entities {
        let expected = assess(
            ctx,
            input,
            entity,
            &analysis.entities,
            &primary,
            &secondary,
            full,
        )
        .map(|a| a.grade);
        if entity.grade != expected {
            return Err(RunError::Analysis(if entity.is_security() {
                "grade"
            } else {
                "grade_on_other"
            }));
        }
    }
    Ok(())
}

fn outcome_ok(outcome: &Outcome) -> Result<(), RunError> {
    match outcome {
        Outcome::Complete => Ok(()),
        Outcome::Partial { failed } => {
            if failed.is_empty()
                || failed.len() > MAX_FAILED
                || !failed.iter().all(|f| name_ok(f, 64))
            {
                Err(RunError::Analysis("outcome"))
            } else {
                Ok(())
            }
        }
        Outcome::Refused { .. } => Err(RunError::Analysis("outcome")),
    }
}

fn version_text_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= MAX_VERSION_BYTES && s.bytes().all(|b| (0x20..=0x7e).contains(&b))
}

fn class_ok(result: &ClassResult) -> bool {
    result.score <= MAX_SCORE
        && result.reasons.len() <= MAX_REASONS
        && result.reasons.iter().all(|r| is_reason(r))
}

fn resolved_classes(
    analysis: &Analysis,
    taxonomy: &Taxonomy,
) -> Result<(ClassResult, Vec<ClassResult>), RunError> {
    if analysis.secondary.len() > MAX_SECONDARY {
        return Err(RunError::Analysis("secondary_count"));
    }
    let mut seen = BTreeSet::new();
    let mut resolve = |result: &ClassResult, primary: bool| {
        if !class_ok(result) {
            return Err(RunError::Analysis("class_result"));
        }
        let def = taxonomy
            .resolve(&result.class)
            .ok_or(RunError::Analysis("unknown_class"))?;
        if def.id.is_unknown() && !primary {
            return Err(RunError::Analysis("secondary_unknown"));
        }
        if !seen.insert(def.code) {
            return Err(RunError::Analysis("duplicate_class"));
        }
        Ok(ClassResult {
            class: def.id.clone(),
            ..result.clone()
        })
    };
    let primary = resolve(&analysis.primary, true)?;
    let secondary = analysis
        .secondary
        .iter()
        .map(|s| resolve(s, false))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((primary, secondary))
}

/// The class gates `analyze` applies, from the input and the brands check: nothing `Certain` and
/// no sensitive class above `Possible` from a sender that is not aligned; no sensitive class above
/// `Possible` when the sender itself poses as a brand (`impersonation_sensitive`); no `account.*`
/// class above `Possible` when any claim channel or a lookalike domain shows impersonation
/// (`impersonation_account`, the `combine` gate).
fn classes_gated(
    input: &MessageInput,
    taxonomy: &Taxonomy,
    primary: &ClassResult,
    secondary: &[ClassResult],
    ctx: Context,
) -> Result<(), RunError> {
    let aligned = input.auth.trust.aligned_domain().is_some();
    for result in std::iter::once(primary).chain(secondary) {
        let above = result.confidence > Confidence::Possible;
        let sensitive = taxonomy.is_sensitive(&result.class);
        if !aligned && result.confidence == Confidence::Certain {
            return Err(RunError::Analysis("certain_unaligned"));
        }
        if !aligned && above && sensitive {
            return Err(RunError::Analysis("unaligned_sensitive"));
        }
        if ctx.sender_impersonation && above && sensitive {
            return Err(RunError::Analysis("impersonation_sensitive"));
        }
        if ctx.impersonation && above && result.class.family() == "account" {
            return Err(RunError::Analysis("impersonation_account"));
        }
    }
    Ok(())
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

/// A one-time code's provenance agrees with its location and its value is the text there; a
/// link's extra destination hosts are domains; other entities pass.
///
/// `MachineHeader` sits at a machine field and names that field's origin or none; `OriginBound`
/// sits in a block right after `#`, preceded on its line by `@origin`, and names that origin;
/// `Text` sits in a block, `Subject` in the subject. Nothing else is a code's provenance: no
/// structured item carries a one-time code, so a code at a structured item would be an order or
/// booking number shown as a code (`provenance`). A code in a block or the subject is the text at
/// its location as written ([`shown_as_written`], `code_text`). A link's `unwrapped_host` and
/// `text_host` are valid domains when set (`destination`).
pub(crate) fn security_consistent(
    input: &MessageInput,
    entity: &Entity,
) -> Result<(), &'static str> {
    if let EntityValue::Link { destination, .. } = &entity.value {
        let domain = |h: &Option<String>| h.as_deref().is_none_or(is_valid_domain);
        return if domain(&destination.unwrapped_host) && domain(&destination.text_host) {
            Ok(())
        } else {
            Err("destination")
        };
    }
    let EntityValue::OneTimeCode { code, origin, .. } = &entity.value else {
        return Ok(());
    };
    let ok = match (entity.provenance, entity.location) {
        (Provenance::MachineHeader, Location::MachineCode { index }) => input
            .machine_codes
            .get(index as usize)
            .is_some_and(|m| origin.is_none() || *origin == m.origin),
        (Provenance::OriginBound, Location::Block { block, start, .. }) => {
            origin.as_deref().is_some_and(|o| {
                input
                    .blocks
                    .get(block as usize)
                    .is_some_and(|b| origin_bound_line(&b.text, start, o))
            })
        }
        (Provenance::Text, Location::Block { .. })
        | (Provenance::Subject, Location::Subject { .. }) => true,
        _ => false,
    };
    if !ok {
        return Err("provenance");
    }
    let written = match entity.location {
        Location::Subject { start, end } => Some(shown_as_written(&input.subject, start, end)),
        Location::Block { block, start, end } => input
            .blocks
            .get(block as usize)
            .map(|b| shown_as_written(&b.text, start, end)),
        _ => None,
    };
    match written {
        Some(text) if text != *code => Err("code_text"),
        _ => Ok(()),
    }
}

/// The characters `[start, end)` of `text` as a code is shown: ASCII letters and digits as they
/// are, full-width letters and digits as their ASCII forms, characters that fold to a space or a
/// hyphen dropped, and anything else kept as it is (so it can never equal an ASCII code). Letter
/// case is kept, and digits of other scripts, mathematical, superscript or circled forms and
/// compatibility characters are never read as ASCII.
pub(crate) fn shown_as_written(text: &str, start: u32, end: u32) -> String {
    let mut out = String::new();
    let mut buf = [0u8; 4];
    for c in text
        .chars()
        .skip(start as usize)
        .take(end.saturating_sub(start) as usize)
    {
        let wide = u32::from(c)
            .checked_sub(0xFEE0)
            .and_then(char::from_u32)
            .filter(|a| ('\u{FF01}'..='\u{FF5E}').contains(&c) && a.is_ascii_alphanumeric());
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if let Some(a) = wide {
            out.push(a);
        } else if !fold_chars(c.encode_utf8(&mut buf))
            .iter()
            .all(|f| matches!(f, ' ' | '-' | '\u{2010}' | '\u{2011}'))
        {
            out.push(c);
        }
    }
    out
}

fn origin_bound_line(text: &str, start: u32, origin: &str) -> bool {
    line_origin(text, start).is_some_and(|host| host.eq_ignore_ascii_case(origin))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_bound_line_needs_the_host_and_the_hash() {
        assert!(origin_bound_line(
            "@bank.example #482913",
            15,
            "bank.example"
        ));
        assert!(origin_bound_line(
            "@Bank.Example  #482913",
            16,
            "bank.example"
        ));
        assert!(origin_bound_line(
            "Sign in\n@bank.example #482913",
            23,
            "bank.example"
        ));
        assert!(!origin_bound_line(
            "@bank.example #482913",
            15,
            "evil.example"
        ));
        assert!(!origin_bound_line(
            "@bank.example 482913",
            14,
            "bank.example"
        ));
        assert!(!origin_bound_line(
            "bank.example #482913",
            13,
            "bank.example"
        ));
        assert!(!origin_bound_line(
            "@bank.example#482913",
            14,
            "bank.example"
        ));
        assert!(!origin_bound_line("#482913", 1, "bank.example"));
        assert!(!origin_bound_line("", 0, "bank.example"));
    }

    #[test]
    fn codes_are_shown_as_written() {
        assert_eq!(shown_as_written("code AbX7cD.", 5, 11), "AbX7cD");
        assert_eq!(shown_as_written("４８２ ９１３", 0, 7), "482913");
        assert_eq!(shown_as_written("482\u{a0}913", 0, 7), "482913");
        assert_eq!(shown_as_written("482-913", 0, 7), "482913");
        assert_eq!(shown_as_written("ＡＢｃ１", 0, 4), "ABc1");
        assert_ne!(shown_as_written("𝟒𝟖𝟐𝟗𝟏𝟑", 0, 6), "482913");
        assert_ne!(shown_as_written("⁴⁸²⁹¹³", 0, 6), "482913");
        assert_ne!(shown_as_written("48291З", 0, 6), "482913");
        assert_ne!(shown_as_written("٤٨٢٩١٣", 0, 6), "482913");
        assert_eq!(shown_as_written("ab", 5, 9), "");
    }
}
