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
pub(crate) mod error;
pub(crate) mod http;
pub(crate) mod menu_handler;
pub(crate) mod paths;
pub(crate) mod sys;
pub(crate) mod takeover;
pub(crate) mod tray;
pub(crate) mod types;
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

/// Starts a named thread for `f`; a thread that can't be started is logged, and `f` dropped.
pub(crate) fn spawn_thread(name: &str, f: impl FnOnce() + Send + 'static) {
    if let Err(err) = std::thread::Builder::new().name(name.into()).spawn(f) {
        log::error!("failed to spawn thread {name}: {err}");
    }
}

/// A drive or a device came or went ([`sys::watch_drives`]); sent to the UI thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DriveEvent {
    /// The drive is being removed or dismounted: tabs showing it should move away.
    Leaving(std::path::PathBuf),
    /// A drive letter came or went (a USB drive plugged in or pulled out): the sidebar's drive
    /// list is read again (#330).
    Changed,
    /// A phone or other portable device came or went: the phone list is read again (#292).
    Phones,
}
