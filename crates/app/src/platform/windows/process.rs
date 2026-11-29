//! Arke's own processes: their priority and memory while they wait in the background (the
//! resident Arke, the context menu host), and how the helper processes Arke starts are started.

use std::os::windows::process::CommandExt as _;
use std::process::Command;

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::Memory::{
    GetProcessWorkingSetSizeEx, QUOTA_LIMITS_HARDWS_MAX_DISABLE, QUOTA_LIMITS_HARDWS_MAX_ENABLE,
    QUOTA_LIMITS_HARDWS_MIN_DISABLE, SetProcessWorkingSetSizeEx,
};
use windows::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, EnumWindows, GetWindowThreadProcessId, IsWindowVisible,
};
use windows::core::BOOL;

/// No console window for a console process.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// `command` starts its process without a console window (a debug build of Arke is a console
/// program).
pub(crate) fn without_console(command: &mut Command) -> &mut Command {
    command.creation_flags(CREATE_NO_WINDOW)
}

/// Lets the process `pid` bring its windows to the front while Arke owns the foreground.
pub(crate) fn allow_foreground(pid: u32) {
    // SAFETY: plain Win32 call taking the process's PID.
    let _ = unsafe { AllowSetForegroundWindow(pid) };
}

/// Moves this process's pages out of its working set; they stay in memory as standby pages until
/// Windows needs the memory. False when that failed.
pub(crate) fn trim_working_set() -> bool {
    // SAFETY: GetCurrentProcess returns a pseudo handle that needs no closing.
    unsafe { K32EmptyWorkingSet(GetCurrentProcess()) }.as_bool()
}

/// Puts a hard limit of `cap` bytes on this process's working set; the limits it had before.
pub(crate) fn cap_working_set(cap: usize) -> Option<(usize, usize)> {
    let (mut min, mut max, mut flags) = (0usize, 0usize, 0u32);
    // SAFETY: GetCurrentProcess returns a pseudo handle that needs no closing; valid out pointers.
    unsafe {
        let process = GetCurrentProcess();
        GetProcessWorkingSetSizeEx(process, &raw mut min, &raw mut max, &raw mut flags)
            .ok()
            .ok()?;
        SetProcessWorkingSetSizeEx(
            process,
            min.min(cap / 2),
            cap,
            QUOTA_LIMITS_HARDWS_MAX_ENABLE | QUOTA_LIMITS_HARDWS_MIN_DISABLE,
        )
        .ok()?;
    }
    Some((min, max))
}

/// Takes off the limit [`cap_working_set`] put on, back to the limits it gave (`min`, `max`).
pub(crate) fn lift_working_set_cap(min: usize, max: usize) -> Result<(), impl std::fmt::Display> {
    // SAFETY: GetCurrentProcess is a pseudo handle that needs no closing.
    unsafe {
        SetProcessWorkingSetSizeEx(
            GetCurrentProcess(),
            min,
            max,
            QUOTA_LIMITS_HARDWS_MAX_DISABLE | QUOTA_LIMITS_HARDWS_MIN_DISABLE,
        )
    }
}

/// Whether this process still has a visible window (extension dialogs, progress windows).
pub(crate) fn has_visible_window() -> bool {
    unsafe extern "system" fn check(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let mut pid = 0u32;
        // SAFETY: hwnd comes from EnumWindows; pid is a valid out pointer.
        unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
        // SAFETY: hwnd comes from EnumWindows.
        if pid == std::process::id() && unsafe { IsWindowVisible(hwnd) }.as_bool() {
            // SAFETY: lparam is the &mut bool passed below, valid until EnumWindows returns.
            unsafe { *(lparam.0 as *mut bool) = true };
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut found = false;
    // SAFETY: the callback only uses the address of `found` while EnumWindows runs.
    unsafe {
        let _ = EnumWindows(Some(check), LPARAM((&raw mut found) as isize));
    }
    found
}

/// Memory priority low (or normal) and EcoQoS on (or left to Windows) for the whole process.
pub(crate) fn set_background_priority(background: bool) {
    use windows::Win32::System::Threading::{
        GetCurrentProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
        ProcessPowerThrottling, SetProcessInformation,
    };
    set_memory_priority_low(background);
    // Control 0 with state 0 hands the decision back to Windows (its default).
    let throttle = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: if background {
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED
        } else {
            0
        },
        StateMask: if background {
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED
        } else {
            0
        },
    };
    // SAFETY: GetCurrentProcess is a pseudo handle that needs no closing; the structure is the
    // one its information class takes, passed with its size.
    unsafe {
        if let Err(err) = SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            (&raw const throttle).cast(),
            u32::try_from(size_of::<PROCESS_POWER_THROTTLING_STATE>()).unwrap_or(12),
        ) {
            log::debug!("could not set power throttling: {err}");
        }
    }
}

/// Memory priority low (or normal) for the whole process: under memory pressure Windows takes
/// low-priority pages first. Costs nothing while memory is plentiful.
pub(crate) fn set_memory_priority_low(low: bool) {
    use windows::Win32::System::Threading::{
        GetCurrentProcess, MEMORY_PRIORITY_INFORMATION, MEMORY_PRIORITY_LOW,
        MEMORY_PRIORITY_NORMAL, ProcessMemoryPriority, SetProcessInformation,
    };
    let memory = MEMORY_PRIORITY_INFORMATION {
        MemoryPriority: if low {
            MEMORY_PRIORITY_LOW
        } else {
            MEMORY_PRIORITY_NORMAL
        },
    };
    // SAFETY: GetCurrentProcess is a pseudo handle that needs no closing; the structure is the
    // one its information class takes, passed with its size.
    if let Err(err) = unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessMemoryPriority,
            (&raw const memory).cast(),
            u32::try_from(size_of::<MEMORY_PRIORITY_INFORMATION>()).unwrap_or(4),
        )
    } {
        log::debug!("could not set memory priority: {err}");
    }
}
