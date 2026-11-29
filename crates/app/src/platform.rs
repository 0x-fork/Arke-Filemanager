//! The platform layer: what the rest of Arke asks of the operating system, under names that don't
//! say which one.
//!
//! Two kinds of seams:
//! - [`crate::shell::Shell`], for everything tests replace with a fake (file operations, the shell
//!   menu, places, icons...). [`SystemShell`] is the real one.
//! - [`sys`], for system queries tests don't need to replace (the UI language, double-click time,
//!   drive roots...): plain functions, built once per operating system with the same signatures.
//!
//! Only Windows is implemented. Modules that exist only there (the uninstaller, the legacy tools)
//! are declared on Windows alone and call `crate::platform::windows` directly.

pub(crate) mod context_menu;
pub(crate) mod http;
pub(crate) mod sys;
pub(crate) mod takeover;
#[cfg(windows)]
pub(crate) mod windows;

/// The operating system's [`crate::shell::Shell`].
#[cfg(windows)]
pub(crate) use windows::WinShell as SystemShell;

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
