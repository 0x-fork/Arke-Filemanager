//! The platform layer: what the rest of Arke asks of the operating system, under names that don't
//! say which one.
//!
//! Three kinds of seams:
//! - [`crate::shell::Shell`], for everything tests replace with a fake (file operations, the shell
//!   menu, places, icons...). [`SystemShell`] is the real one.
//! - [`sys`], for system queries tests don't need to replace (the UI language, double-click time,
//!   drive roots...): plain functions, built once per operating system with the same signatures.
//! - Facades for the larger pieces shared code drives, with their neutral types and the
//!   functions re-exported per operating system the same way: [`takeover`] ("Open folders in
//!   Arke"), [`tray`] (the notification area icon), [`http`] (update checks and downloads) and
//!   [`context_menu`] (the system's menu, read in the menu host process).
//!
//! Only Windows is implemented. Modules that exist only there (the uninstaller, the legacy tools)
//! are declared on Windows alone and call `crate::platform::windows` directly.

pub(crate) mod context_menu;
pub(crate) mod http;
pub(crate) mod sys;
pub(crate) mod takeover;
pub(crate) mod tray;
// The neutral parts live in the arke-platform crate.
pub(crate) use arke_platform::{error, menu_handler, paths, types};
#[cfg(windows)]
pub(crate) mod windows;

/// The operating system's [`crate::shell::Shell`].
#[cfg(windows)]
pub(crate) use windows::WinShell as SystemShell;

/// Files a drop or the clipboard stands for that aren't on disk yet (an Outlook attachment, a
/// browser image, files in a zip folder, #206), read from their source while the drop is handled
/// and written out on a background thread (`platform/windows/virtual_drop.rs`).
#[cfg(windows)]
pub(crate) use windows::virtual_drop::VirtualDrop;

/// The system's handle to dropped or copied data, which a [`VirtualDrop`] is taken from
/// (Windows: an `IDataObject`). Only the fake shell of the tests holds one.
#[cfg(all(windows, test))]
pub(crate) use ::windows::Win32::System::Com::IDataObject as DropData;

pub(crate) use arke_platform::{DriveEvent, spawn_thread};
