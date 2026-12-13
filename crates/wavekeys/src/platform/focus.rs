// Copyright (c) Modding Forge

//! Reports the application of the foreground window whenever it changes.

use anyhow::bail;
use std::{ffi::c_void, sync::OnceLock};
use tokio::sync::watch;
use wavekeys_core::ForegroundApp;
use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND},
        Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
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
    core::{HSTRING, PWSTR},
};

static FOREGROUND: OnceLock<watch::Sender<Option<ForegroundApp>>> = OnceLock::new();

/// Keeps foreground tracking alive; dropping it stops the tracking.
#[derive(Debug)]
pub struct ForegroundWatcher(HWINEVENTHOOK);

impl Drop for ForegroundWatcher {
    fn drop(&mut self) {
        // SAFETY: the hook was installed by `watch` and is removed once.
        let _ = unsafe { UnhookWinEvent(self.0) };
    }
}

/// Publishes the application of the foreground window to `sender`, now and
/// on every change. Must be called on a thread with a message loop (the UI
/// thread).
pub fn watch(sender: watch::Sender<Option<ForegroundApp>>) -> anyhow::Result<ForegroundWatcher> {
    // SAFETY: `GetForegroundWindow` has no preconditions.
    sender.send_replace(foreground_app(unsafe { GetForegroundWindow() }));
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
        let app = foreground_app(window);
        sender.send_if_modified(|current| {
            let changed = *current != app;
            *current = app;
            changed
        });
    }
}

/// The application owning `window`: its executable, file description and
/// product name.
fn foreground_app(window: HWND) -> Option<ForegroundApp> {
    let path = process_path(window)?;
    let info = VersionInfo::read(&path);
    let text = |key| info.as_ref().and_then(|info| info.text(key));
    let (description, product) = (text("FileDescription"), text("ProductName"));
    let names = [
        Some(path.as_str()),
        description.as_deref(),
        product.as_deref(),
    ];
    Some(ForegroundApp::new(names.into_iter().flatten()))
}

/// Full executable path of the process owning `window`.
fn process_path(window: HWND) -> Option<String> {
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
    Some(String::from_utf16_lossy(&buffer[..length as usize]))
}

/// The version resource of an executable.
struct VersionInfo {
    data: Vec<u8>,
    /// Language and code page of the string table, e.g. `040904b0`.
    table: String,
}

impl VersionInfo {
    fn read(path: &str) -> Option<Self> {
        let path = HSTRING::from(path);
        // SAFETY: `path` is a valid, terminated string.
        let size = unsafe { GetFileVersionInfoSizeW(&path, None) };
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        // SAFETY: `data` holds `size` bytes.
        unsafe { GetFileVersionInfoW(&path, None, size, data.as_mut_ptr().cast()) }.ok()?;
        let table = query(&data, "\\VarFileInfo\\Translation")
            .filter(|bytes| bytes.len() >= 4)
            .map_or_else(
                || "040904b0".to_owned(),
                |bytes| {
                    let language = u16::from_le_bytes([bytes[0], bytes[1]]);
                    let code_page = u16::from_le_bytes([bytes[2], bytes[3]]);
                    format!("{language:04x}{code_page:04x}")
                },
            );
        Some(Self { data, table })
    }

    /// A string value such as `FileDescription`, if present and not empty.
    fn text(&self, key: &str) -> Option<String> {
        let bytes = query(
            &self.data,
            &format!("\\StringFileInfo\\{}\\{key}", self.table),
        )?;
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| u16::from_le_bytes(pair))
            .take_while(|&unit| unit != 0)
            .collect();
        let text = String::from_utf16(&units).ok()?;
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_owned())
    }
}

/// The value at `path` in a version resource.
fn query<'a>(data: &'a [u8], path: &str) -> Option<&'a [u8]> {
    let mut value: *mut c_void = std::ptr::null_mut();
    let mut length = 0u32;
    // SAFETY: `data` is a version resource read by `GetFileVersionInfoW`.
    let found = unsafe {
        VerQueryValueW(
            data.as_ptr().cast(),
            &HSTRING::from(path),
            &raw mut value,
            &raw mut length,
        )
    };
    if !found.as_bool() || value.is_null() {
        return None;
    }
    // Strings report their length in UTF-16 units, binary values in bytes;
    // `text` stops at the terminator, so reading up to the end of the
    // resource is safe for both.
    let start = value.cast::<u8>().cast_const();
    let offset = (start as usize).checked_sub(data.as_ptr() as usize)?;
    data.get(offset..)
}
