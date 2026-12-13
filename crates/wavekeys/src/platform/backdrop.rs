// Copyright (c) Modding Forge

//! Mica window background.

use std::ffi::c_void;
use windows::Win32::{
    Foundation::HWND,
    Graphics::Dwm::{
        DWM_SYSTEMBACKDROP_TYPE, DWMSBT_MAINWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
        DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWINDOWATTRIBUTE, DwmExtendFrameIntoClientArea,
        DwmSetWindowAttribute,
    },
    UI::Controls::MARGINS,
};

/// Gives `window` the Mica background and a title bar matching the theme.
/// The window content must be transparent for Mica to show through.
pub fn apply_mica(window: HWND, dark: bool) {
    set(window, DWMWA_USE_IMMERSIVE_DARK_MODE, &u32::from(dark));
    set::<DWM_SYSTEMBACKDROP_TYPE>(window, DWMWA_SYSTEMBACKDROP_TYPE, &DWMSBT_MAINWINDOW);
    let margins = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    // SAFETY: extends the backdrop behind the whole client area of our window.
    let _ = unsafe { DwmExtendFrameIntoClientArea(window, &raw const margins) };
}

fn set<T>(window: HWND, attribute: DWMWINDOWATTRIBUTE, value: &T) {
    // SAFETY: `value` points to a `T` of the size passed.
    let result = unsafe {
        DwmSetWindowAttribute(
            window,
            attribute,
            std::ptr::from_ref(value).cast::<c_void>(),
            size_of::<T>() as u32,
        )
    };
    if let Err(error) = result {
        tracing::debug!(%error, ?attribute, "DWM attribute not supported");
    }
}
