// Copyright (c) Modding Forge

//! Thin, safe wrappers around the Windows APIs WaveKeys needs.

pub mod autostart;
pub mod backdrop;
pub mod focus;
pub mod fonts;
pub mod hook;
pub mod instance;
pub mod shell;
pub mod theme;

use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

/// Initializes COM for the calling (UI) thread, needed by WIC, DirectWrite
/// and the Windows Runtime. Already initialized apartments are fine.
pub fn init_com() {
    // SAFETY: called once per thread before any COM use; a mismatching earlier
    // initialization only returns an error code, which is irrelevant here.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
}

/// Converts a string to a NUL-terminated UTF-16 buffer.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Attaches to the console of the parent process, if any, so that a
/// GUI-subsystem executable can print when started from a terminal.
pub fn attach_console() {
    use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // SAFETY: no preconditions; fails harmlessly without a parent console.
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}
