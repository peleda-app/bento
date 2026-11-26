# bento-summary-llm

Implementation of `bento-summary` over any `TextModel` (id `llm:<model id>`, version `1+<model version>`, the model's locality).

- `LlmSummarizer::new(model, nonce, timeout_ms)`: `NonceSource` is a host port for per-call randomness (the library has none).
- Prompt: fixed instructions first, then the redacted data with every whitespace run replaced by a per-call marker (spotlighting, Hines et al. 2024), cut to the model's context minus instruction and output tokens (3 characters per token). Only the first chunk is summarized for now.
- Refuses external models without consent and inputs redacted for a nearer reach (`check_request`), contexts too small (`InputTooLarge`); maps model errors without content; every output goes through `verify_summary`.
- The suite runs with the obedient, echo and babbling doubles.
