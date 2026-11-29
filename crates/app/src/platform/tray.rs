//! The notification area icon of the resident Arke (Windows: `platform/windows/tray.rs`): what
//! it can ask of Arke ([`TrayCommand`]) and the calls that show it and keep its menu current.

/// What the icon or its menu asks for; queued for the UI thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TrayCommand {
    /// Open a new window
    Open,
    /// Switch "Open folders in Arke" (the setting) on or off
    ToggleTakeover,
    /// Quit Arke
    Quit,
    /// Show the update that was found (its notes and Download)
    Update,
}

// Setting up the command receiver, showing or hiding the icon, the menu's "Open folders in Arke"
// check mark and update entry, and taking the icon away before Arke quits
#[cfg(windows)]
pub(crate) use super::windows::tray::{install, remove, set_takeover, set_update, set_visible};
