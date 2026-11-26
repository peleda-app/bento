//! The caps every party of the contract agrees on.

/// Items one extractor returns for one message, at most.
pub const MAX_ITEMS_PER_EXTRACTOR: usize = 16;
/// Items the runner keeps for one message, at most.
pub const MAX_ITEMS_PER_MESSAGE: usize = 32;
/// Bytes of the postcard encoding of one message's items, at most.
pub const MAX_ITEMS_BYTES: usize = 16 * 1024;
/// Characters in an identifier: a code, an order, invoice, reservation or tracking number.
pub const MAX_IDENTIFIER_CHARS: usize = 64;
/// Characters in display text, the `…` of a cut included.
pub const MAX_DISPLAY_CHARS: usize = 512;
/// Bytes in a URL of an item.
pub const MAX_URL_BYTES: usize = 2 * 1024;
/// Characters of a one-time code.
pub const CODE_CHARS: std::ops::RangeInclusive<usize> = 4..=12;
