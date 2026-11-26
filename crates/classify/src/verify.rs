use crate::{ClassVote, ClassifyError};

/// The highest score.
pub const MAX_SCORE: u16 = 1000;
/// Most votes one classifier may return for one message.
pub const MAX_VOTES: usize = 64;
/// Most reasons on one vote or one result.
pub const MAX_REASONS: usize = 16;
/// Most bytes in one reason.
pub const MAX_REASON_BYTES: usize = 48;

/// The string is a well-formed reason: 1 to [`MAX_REASON_BYTES`] bytes of `a-z`, `0-9`, `_`,
/// `:` and `.`.
pub fn is_reason(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_REASON_BYTES
        && s.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b':' | b'.')
        })
}

/// Checks one classifier's votes.
///
/// Passing means: at most [`MAX_VOTES`] votes; no vote for `unknown`; every score at most
/// [`MAX_SCORE`]; at most [`MAX_REASONS`] reasons per vote, each matching [`is_reason`]. Whether
/// the taxonomy knows each class is not checked here ([`crate::combine`] ignores unknown ones).
/// Pure, linear, never panics.
pub fn verify_votes(votes: &[ClassVote]) -> Result<(), ClassifyError> {
    if votes.len() > MAX_VOTES {
        return Err(ClassifyError::Vote("too_many"));
    }
    for vote in votes {
        if vote.class.is_unknown() {
            return Err(ClassifyError::Vote("unknown_class"));
        }
        if vote.score > MAX_SCORE {
            return Err(ClassifyError::Vote("score"));
        }
        if vote.reasons.len() > MAX_REASONS {
            return Err(ClassifyError::Vote("reasons"));
        }
        if !vote.reasons.iter().all(|r| is_reason(r)) {
            return Err(ClassifyError::Vote("reason"));
        }
    }
    Ok(())
}
