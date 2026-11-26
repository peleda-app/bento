use std::fmt;

use serde::{Deserialize, Serialize};

/// Most bytes in a class id.
pub const MAX_CLASS_ID_BYTES: usize = 48;

const UNKNOWN: &str = "unknown";

/// The stable string id of a class: `unknown`, or `family.subtype` where both parts are lowercase
/// ASCII words joined by single underscores (`account.password_reset`), at most
/// [`MAX_CLASS_ID_BYTES`] bytes.
///
/// A `ClassId` only guarantees the shape. Whether this build knows the class is a question for
/// [`crate::Taxonomy::get`]: ids written by a newer build keep their value. Serialized as a plain
/// string; deserializing a string of the wrong shape fails.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ClassId(String);

impl ClassId {
    /// The id, when `s` has the shape of one. Never panics; linear in `s`.
    pub fn new(s: &str) -> Option<Self> {
        is_valid(s).then(|| Self(s.to_string()))
    }

    /// The `unknown` class.
    pub fn unknown() -> Self {
        Self(UNKNOWN.to_string())
    }

    /// The id as written.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The family: the part before the dot, or `unknown` for the `unknown` class.
    pub fn family(&self) -> &str {
        self.0
            .split_once('.')
            .map_or(self.0.as_str(), |(family, _)| family)
    }

    /// The id is the `unknown` class.
    pub fn is_unknown(&self) -> bool {
        self.0 == UNKNOWN
    }
}

impl fmt::Display for ClassId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for ClassId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ClassId {
    type Error = InvalidClassId;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        if is_valid(&s) {
            Ok(Self(s))
        } else {
            Err(InvalidClassId)
        }
    }
}

impl From<ClassId> for String {
    fn from(id: ClassId) -> Self {
        id.0
    }
}

/// A string that does not have the shape of a [`ClassId`]. Carries nothing of the string.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not a class id")]
pub struct InvalidClassId;

fn is_valid(s: &str) -> bool {
    if s == UNKNOWN {
        return true;
    }
    if s.len() > MAX_CLASS_ID_BYTES {
        return false;
    }
    match s.split_once('.') {
        Some((family, subtype)) => is_word(family) && is_word(subtype),
        None => false,
    }
}

fn is_word(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('_')
        && !s.ends_with('_')
        && !s.contains("__")
        && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
}
