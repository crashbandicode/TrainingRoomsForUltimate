//! Bounds shared by the replay archive and its consumers.

/// Maximum UTF-8 byte length of the native replay id stored in the header.
pub const MAX_CAPTURE_REPLAY_ID_BYTES: usize = 96;
/// Maximum bytes in a replay picker's saved-capture id.
pub const MAX_CAPTURE_BROWSER_ID_BYTES: usize = "saved:".len() + 2 * MAX_CAPTURE_REPLAY_ID_BYTES;
