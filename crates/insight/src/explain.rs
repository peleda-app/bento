use bento_insight_view::Skeleton;
use serde::Serialize;

/// One step of an extractor's reasoning, for "why" output and debugging.
///
/// Guarantees: holds only a fixed rule name, a position, a score, a count and a
/// [`Skeleton`]; never a value, host, URL, address or free text from the message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Explanation {
    /// The extractor's id.
    pub extractor: &'static str,
    /// A fixed rule name.
    pub rule: &'static str,
    /// A block index, link index or byte offset, as the rule defines.
    pub position: Option<u32>,
    /// A score or weight.
    pub score: Option<i32>,
    /// A count.
    pub count: Option<u32>,
    /// The shape of the value the rule looked at.
    pub skeleton: Option<Skeleton>,
}

impl Explanation {
    /// A step with only a rule name.
    pub fn rule(extractor: &'static str, rule: &'static str) -> Self {
        Self {
            extractor,
            rule,
            position: None,
            score: None,
            count: None,
            skeleton: None,
        }
    }

    /// The step with a position.
    #[must_use]
    pub fn at(mut self, position: usize) -> Self {
        self.position = Some(u32::try_from(position).unwrap_or(u32::MAX));
        self
    }

    /// The step with a score.
    #[must_use]
    pub fn scored(mut self, score: i32) -> Self {
        self.score = Some(score);
        self
    }

    /// The step with a count.
    #[must_use]
    pub fn counted(mut self, count: usize) -> Self {
        self.count = Some(u32::try_from(count).unwrap_or(u32::MAX));
        self
    }

    /// The step with the skeleton of `value`.
    #[must_use]
    pub fn shaped(mut self, value: &str) -> Self {
        self.skeleton = Some(Skeleton::of(value));
        self
    }
}
