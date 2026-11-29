//! The platform layer: what the rest of Arke asks of the operating system, under names that don't
//! say which one.
//!
//! Two kinds of seams:
//! - [`crate::shell::Shell`], for everything tests replace with a fake (file operations, the shell
//!   menu, places, icons...). [`SystemShell`] is the real one.
//! - [`sys`], for system queries tests don't need to replace (the UI language, double-click time,
//!   drive roots...): plain functions, built once per operating system with the same signatures.
//!
//! Only Windows is implemented. Modules that exist only there (the uninstaller, the legacy tools,
//! the folder handler) call `crate::win` directly.

pub(crate) mod sys;
#[cfg(windows)]
pub(crate) mod windows;

/// The operating system's [`crate::shell::Shell`].
#[cfg(windows)]
pub(crate) use crate::win::WinShell as SystemShell;
