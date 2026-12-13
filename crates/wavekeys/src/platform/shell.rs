// Copyright (c) Modding Forge

//! Opening URLs and files with their default handler.

use super::wide;
use windows::{
    Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    core::{PCWSTR, w},
};

/// Opens `target` (a URL or path) with its default application.
pub fn open(target: &str) {
    let target = wide(target);
    // SAFETY: both strings are NUL-terminated and outlive the call.
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // Values above 32 mean success.
    if result.0 as usize <= 32 {
        tracing::warn!("could not open {}", String::from_utf16_lossy(&target));
    }
}
