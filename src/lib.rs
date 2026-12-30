//! Core of the Dawn of War IV mod manager.
//!
//! Everything the manager writes lives inside the game folder (`<game>/DawnOfWar4/_dow4mm`),
//! plus an optional `dow4mm.json` next to the executable when the game path was set by hand.
//! Nothing goes to the registry or to per-user application data.

pub mod cli;
pub mod i18n;
pub mod installer;
pub mod loader;
pub mod mods;
pub mod net;
pub mod paths;
pub mod state;
pub mod ui;

/// Errors are shown to the player as-is, so they are plain strings with context.
pub type Res<T> = Result<T, String>;

pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
