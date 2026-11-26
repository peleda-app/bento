use std::fmt;

use serde::Serialize;

/// The longest [`Skeleton`], in characters.
pub const MAX_SKELETON_CHARS: usize = 32;

/// The shape of a value without the value: ASCII digits become `D`, letters `A`, white space a
/// space, ASCII punctuation stays, anything else becomes `?`; at most [`MAX_SKELETON_CHARS`]
/// characters, with a trailing `+` when cut.
///
/// The only way to put message-derived text into logs and `explain` output: a skeleton never
/// holds a letter or digit of the input.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct Skeleton(String);

impl Skeleton {
    /// The skeleton of `value`.
    pub fn of(value: &str) -> Self {
        let mut out = String::new();
        for (i, c) in value.chars().enumerate() {
            if i == MAX_SKELETON_CHARS {
                out.push('+');
                break;
            }
            out.push(if c.is_ascii_digit() || c.is_numeric() {
                'D'
            } else if c.is_alphabetic() {
                'A'
            } else if c.is_whitespace() {
                ' '
            } else if c.is_ascii_punctuation() {
                c
            } else {
                '?'
            });
        }
        Self(out)
    }

    /// The skeleton as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Skeleton {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes() {
        assert_eq!(Skeleton::of("123-456").as_str(), "DDD-DDD");
        assert_eq!(Skeleton::of("Код 42").as_str(), "AAA DD");
        assert_eq!(Skeleton::of("https://x").as_str(), "AAAAA://A");
        assert_eq!(Skeleton::of(&"9".repeat(40)).as_str().len(), 33);
        assert_eq!(Skeleton::of("€").as_str(), "?");
    }
}
