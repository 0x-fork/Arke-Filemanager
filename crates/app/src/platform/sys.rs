//! System queries the rest of Arke makes, one implementation per operating system with the same
//! signatures (no trait object: tests don't replace these). Grouped as in the port plan.

// Locale
#[cfg(windows)]
pub(crate) use super::windows::{system_display_locale, text_locale, ui_locale, user_locale_name};

// System UI preferences
#[cfg(windows)]
pub(crate) use super::windows::{
    double_click_time, mouse_hover_time, pointer_is_touch_or_pen, refresh_ui_settings,
    set_dark_frame, supports_mica, sync_ui_settings, system_accent,
};

// Arke's own windows
#[cfg(windows)]
pub(crate) use super::windows::{bring_to_front, move_window, restore_window};

// Process and system
#[cfg(windows)]
pub(crate) use super::windows::{
    background_work_ok, clock, lower_io_priority, open_in_explorer, run_elevated, windows_version,
};

// Drives
#[cfg(windows)]
pub(crate) use super::windows::{dos_device, fixed_drive_roots, network_drive_roots};

// Tests: a temp folder whose path is longer than `MAX_PATH`, and the profile folder's label.
#[cfg(all(windows, test))]
pub(crate) use super::windows::{long_tempdir, profile_label};
