# bento-summary-extractive

Implementation of `bento-summary` (id `extractive`, version `1`, reach `Device`). No model: the first sentences of the redacted body with at least three words, skipping greetings and sentences that hold a placeholder; one sentence for `OneLine`, up to 400 characters for `Short`; the subject when nothing is left. Output passes `verify_summary`. Deterministic; the baseline every model must beat. It can quote injection text verbatim (only words already in the message), which the suite accepts.
