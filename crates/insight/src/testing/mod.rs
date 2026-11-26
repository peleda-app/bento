//! The conformance suite every [`Extractor`](crate::Extractor) runs, and the invented corpus
//! (ordinary, personal, hostile and oversized messages) it runs over. Behind the `testing`
//! feature.

mod conformance;
mod corpus;

pub use bento_insight_view::testing::{Message, MessageBuilder};
pub use conformance::{run_conformance, run_conformance_on};
pub use corpus::{CANARIES, Case, CaseClass, corpus, hostile, ordinary, oversized, personal};
