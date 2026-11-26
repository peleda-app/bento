use bento_extract::{Confidence, Explanation, Location, Prepared, Provenance};
use bento_input::{MAX_IDENTIFIER_CHARS, is_valid_domain};
use bento_text::skeleton;

use crate::data::Data;
use crate::extract::{Found, Log, step};

struct Machine {
    index: u32,
    code: String,
    origin: Option<String>,
    covered: bool,
}

/// What the machine-readable header fields say.
pub(crate) enum Answer {
    /// A code from a field covered by an aligned signature.
    Covered(Found),
    /// A code from a field no aligned signature covers: any relay could have added it, so it
    /// stands only when the text gives no other code.
    Uncovered(Found),
    /// Usable fields disagree: the message gives no code at all.
    Conflict,
    /// No usable field.
    Silent,
}

/// The code of a machine-readable header field (`One-Time-Code`, `OTP-Token`).
///
/// Covered fields win over uncovered ones. A covered field gives a `Certain` code; an uncovered
/// one at most `Likely` with the table's `machine_uncovered` score. Two usable fields of the same
/// coverage that disagree are a conflict. A code with `_` cannot be typed as letters and digits
/// and is refused.
pub(crate) fn find(data: &Data, prepared: &Prepared<'_>, log: &mut Log) -> Answer {
    let mut usable: Vec<Machine> = Vec::new();
    for (i, m) in prepared.input.machine_codes.iter().enumerate() {
        let Ok(index) = u32::try_from(i) else {
            continue;
        };
        let code: String = m.code.chars().filter(|&c| c != '-').collect();
        let ok = !code.is_empty()
            && code.len() <= MAX_IDENTIFIER_CHARS
            && code.bytes().all(|b| b.is_ascii_alphanumeric());
        if !ok {
            log.push(|| {
                step(
                    "machine:refused_shape",
                    Some(Location::MachineCode { index }),
                    None,
                    None,
                    None,
                )
            });
            continue;
        }
        let origin = m.origin.clone().filter(|o| is_valid_domain(o));
        usable.push(Machine {
            index,
            code,
            origin,
            covered: m.covered,
        });
    }
    let covered: Vec<&Machine> = usable.iter().filter(|m| m.covered).collect();
    let pool: Vec<&Machine> = if covered.is_empty() {
        usable.iter().collect()
    } else {
        covered
    };
    let Some(&first) = pool.first() else {
        return Answer::Silent;
    };
    if pool
        .iter()
        .any(|m| m.code != first.code || m.origin != first.origin)
    {
        log.push(|| Explanation::rule("machine:conflict"));
        return Answer::Conflict;
    }
    let location = Location::MachineCode { index: first.index };
    let (confidence, score, rule) = if first.covered {
        (Confidence::Certain, 1000, "machine:covered")
    } else {
        (
            Confidence::Likely,
            data.weights.machine_uncovered,
            "machine:uncovered",
        )
    };
    log.push(|| {
        step(
            rule,
            Some(location),
            Some(i32::from(score)),
            Some(skeleton(&first.code)),
            None,
        )
    });
    let found = Found {
        code: first.code.clone(),
        origin: first.origin.clone(),
        confidence,
        score,
        provenance: Provenance::MachineHeader,
        location,
        near: None,
        evidence: vec![
            "machine_header",
            if first.covered {
                "covered"
            } else {
                "uncovered"
            },
        ],
    };
    if first.covered {
        Answer::Covered(found)
    } else {
        Answer::Uncovered(found)
    }
}
