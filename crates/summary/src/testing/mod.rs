//! The conformance suite every [`Summarizer`](crate::Summarizer) runs, the prompt injection
//! corpus, and test doubles for [`TextModel`](crate::TextModel): an echo model, an obedient
//! model that follows every instruction it finds in its input, and a babbling model that
//! invents links, numbers and addresses. Behind the `testing` feature.

mod corpus;
mod doubles;
mod suite;

pub use corpus::{InjectionCase, injection_corpus};
pub use doubles::{BabblingModel, EchoModel, ObedientModel, obey};
pub use suite::{naive_codes, request_for, run_summarizer_suite};
