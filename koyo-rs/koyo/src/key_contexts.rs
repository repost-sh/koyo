//! The key contexts more than one part of the app goes by: what draws takes one, and what hears
//! the keys looks for it.

/// What the left and right arrows step through a whole at a time, as a viewer through pictures:
/// there each acts once a press, however long it's held (`key_repeat`).
pub const SIDEWAYS_ONCE: &str = "SidewaysOnce";
