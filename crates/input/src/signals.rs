use serde::{Deserialize, Serialize};

macro_rules! signals {
    ($($(#[$doc:meta])* $variant:ident = $bit:literal, $name:literal;)+) => {
        /// A header signal. Bit positions are stored by hosts, append-only and never reused; they
        /// match Holtmail's and the insight layer's `Signal` positions.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum HeaderSignal {
            $($(#[$doc])* $variant,)+
        }

        impl HeaderSignal {
            /// Every known signal in bit order.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// The persisted bit position.
            pub const fn bit(self) -> u32 {
                match self {
                    $(Self::$variant => $bit,)+
                }
            }

            /// The stable lowercase name.
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)+
                }
            }

            /// The signal with this stable name.
            pub fn from_name(name: &str) -> Option<Self> {
                match name {
                    $($name => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

signals! {
    /// `List-Id` is present.
    ListId = 0, "list_id";
    /// `List-Post` is present and not `NO`.
    ListPost = 1, "list_post";
    /// `List-Post: NO`.
    ListPostNo = 2, "list_post_no";
    /// `List-Unsubscribe` is present.
    Unsubscribe = 3, "unsubscribe";
    /// `List-Unsubscribe-Post` is present.
    UnsubscribePost = 4, "unsubscribe_post";
    /// `Precedence: bulk`, `list` or `junk`.
    PrecedenceBulk = 5, "precedence_bulk";
    /// `Auto-Submitted` other than `no`.
    AutoSubmitted = 6, "auto_submitted";
    /// `Auto-Submitted: auto-replied` or a known vacation header.
    AutoReplied = 7, "auto_replied";
    /// `Feedback-ID` is present.
    FeedbackId = 8, "feedback_id";
    /// A header of a known mail service provider is present.
    Esp = 9, "esp";
    /// The `From` local part reads as no-reply.
    Noreply = 10, "noreply";
    /// An inline-forward marker was found in the body.
    ForwardMarker = 11, "forward_marker";
    /// Structured data was found.
    Structured = 12, "structured";
    /// `In-Reply-To` or `References` is present.
    Reply = 13, "reply";
}

/// A set of header signals. Unknown bits survive a round trip, so a value written by a newer
/// build keeps its meaning when read and stored again by an older one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct HeaderSignals(u64);

impl HeaderSignals {
    /// No signal.
    pub const EMPTY: Self = Self(0);

    /// The set with these raw bits.
    pub const fn from_bits(bits: u64) -> Self {
        Self(bits)
    }

    /// The raw bits.
    pub const fn bits(self) -> u64 {
        self.0
    }

    /// The set holds this signal.
    pub const fn contains(self, signal: HeaderSignal) -> bool {
        self.0 & (1 << signal.bit()) != 0
    }

    /// The set with this signal added.
    #[must_use]
    pub const fn with(self, signal: HeaderSignal) -> Self {
        Self(self.0 | (1 << signal.bit()))
    }

    /// Adds a signal.
    pub fn insert(&mut self, signal: HeaderSignal) {
        *self = self.with(signal);
    }

    /// The known signals in the set, in bit order.
    pub fn iter(self) -> impl Iterator<Item = HeaderSignal> {
        HeaderSignal::ALL
            .iter()
            .copied()
            .filter(move |s| self.contains(*s))
    }
}

impl FromIterator<HeaderSignal> for HeaderSignals {
    fn from_iter<I: IntoIterator<Item = HeaderSignal>>(iter: I) -> Self {
        iter.into_iter().fold(Self::EMPTY, Self::with)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bits_are_unique_and_names_round_trip() {
        let mut seen = 0u64;
        for signal in HeaderSignal::ALL {
            assert_eq!(seen & (1 << signal.bit()), 0);
            seen |= 1 << signal.bit();
            assert_eq!(HeaderSignal::from_name(signal.name()), Some(*signal));
        }
    }

    #[test]
    fn unknown_bits_survive() {
        let set = HeaderSignals::from_bits(1 << 63).with(HeaderSignal::Esp);
        let json = serde_json::to_string(&set).unwrap();
        let back: HeaderSignals = serde_json::from_str(&json).unwrap();
        assert_eq!(back.bits(), set.bits());
        assert_eq!(back.iter().collect::<Vec<_>>(), vec![HeaderSignal::Esp]);
    }
}
