//! Where the functions begin that `hook_tiny.rs` counts.
//!
//! The full lists are made from one's own copy of the game and are not part of
//! this source: here is one of each, which is enough to build it.

/// Every function that the game's scripts can call.
pub static SCRIPTS: [u32; 1] = [0x3CD_69A0];

/// Functions of the game itself that do what those of the scripts do, and that
/// the game also uses without a script.
pub static OUTSIDE: [u32; 1] = [0x388_D450];
