// Copyright (c) Modding Forge

//! Reports the executable of the foreground window whenever it changes.

use anyhow::bail;
use std::sync::OnceLock;
use tokio::sync::watch;
use wavekeys_core::target::normalize_app_name;
use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND},
        System::Threading::{
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            WindowsAndMessaging::{
                EVENT_SYSTEM_FOREGROUND, GetForegroundWindow, GetWindowThreadProcessId,
                WINEVENT_OUTOFCONTEXT,
            },
        },
    },
    core::PWSTR,
};

static FOREGROUND: OnceLock<watch::Sender<Option<String>>> = OnceLock::new();

/// Keeps foreground tracking alive; dropping it stops the tracking.
#[derive(Debug)]
pub struct ForegroundWatcher(HWINEVENTHOOK);

impl Drop for ForegroundWatcher {
    fn drop(&mut self) {
        // SAFETY: the hook was installed by `watch` and is removed once.
        let _ = unsafe { UnhookWinEvent(self.0) };
    }
}

/// Publishes the normalized executable name of the foreground window to
/// `sender`, now and on every change. Must be called on a thread with a
/// message loop (the UI thread).
pub fn watch(sender: watch::Sender<Option<String>>) -> anyhow::Result<ForegroundWatcher> {
    // SAFETY: `GetForegroundWindow` has no preconditions.
    sender.send_replace(process_name(unsafe { GetForegroundWindow() }));
    if FOREGROUND.set(sender).is_err() {
        bail!("foreground tracking is already running");
    }
    // SAFETY: `on_foreground` matches `WINEVENTPROC`; out-of-context hooks are
    // delivered through this thread's message loop.
    let hook = unsafe {
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(on_foreground),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        )
    };
    if hook.is_invalid() {
        bail!("SetWinEventHook failed");
    }
    Ok(ForegroundWatcher(hook))
}

unsafe extern "system" fn on_foreground(
    _hook: HWINEVENTHOOK,
    _event: u32,
    window: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    if let Some(sender) = FOREGROUND.get() {
        let name = process_name(window);
        sender.send_if_modified(|current| {
            let changed = *current != name;
            *current = name;
            changed
        });
    }
}

/// Normalized executable name of the process owning `window`.
fn process_name(window: HWND) -> Option<String> {
    let mut process_id = 0;
    // SAFETY: `window` may be stale; the call then reports process ID 0.
    unsafe { GetWindowThreadProcessId(window, Some(&raw mut process_id)) };
    if process_id == 0 {
        return None;
    }
    // SAFETY: limited query access is enough for the image name.
    let process =
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id) }.ok()?;
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    // SAFETY: `buffer` holds `length` UTF-16 units.
    let result = unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &raw mut length,
        )
    };
    // SAFETY: `process` was opened above.
    let _ = unsafe { CloseHandle(process) };
    result.ok()?;
    Some(normalize_app_name(&String::from_utf16_lossy(
        &buffer[..length as usize],
    )))
}
