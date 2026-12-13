// Copyright (c) Modding Forge

//! Mica window background and title bar theme.

use std::ffi::c_void;
use windows::Win32::{
    Foundation::HWND,
    Graphics::Dwm::{
        DWM_SYSTEMBACKDROP_TYPE, DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMWA_SYSTEMBACKDROP_TYPE,
        DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWINDOWATTRIBUTE, DwmExtendFrameIntoClientArea,
        DwmSetWindowAttribute,
    },
    UI::Controls::MARGINS,
};

/// Gives `window` a title bar matching the theme and, with `mica`, the Mica
/// background, for which the window content must be transparent. Without
/// `mica` the window draws its own opaque background.
pub fn apply(window: HWND, dark: bool, mica: bool) {
    set(window, DWMWA_USE_IMMERSIVE_DARK_MODE, &u32::from(dark));
    let backdrop = if mica { DWMSBT_MAINWINDOW } else { DWMSBT_NONE };
    if !set::<DWM_SYSTEMBACKDROP_TYPE>(window, DWMWA_SYSTEMBACKDROP_TYPE, &backdrop) && mica {
        tracing::warn!("Windows refused the Mica backdrop");
    }
    let extend = if mica { -1 } else { 0 };
    let margins = MARGINS {
        cxLeftWidth: extend,
        cxRightWidth: extend,
        cyTopHeight: extend,
        cyBottomHeight: extend,
    };
    // SAFETY: extends the backdrop behind the whole client area of our window.
    if let Err(error) = unsafe { DwmExtendFrameIntoClientArea(window, &raw const margins) } {
        tracing::warn!(%error, "could not extend the window frame for Mica");
    }
}

/// Sets a DWM attribute; `false` if Windows does not support it.
fn set<T>(window: HWND, attribute: DWMWINDOWATTRIBUTE, value: &T) -> bool {
    // SAFETY: `value` points to a `T` of the size passed.
    let result = unsafe {
        DwmSetWindowAttribute(
            window,
            attribute,
            std::ptr::from_ref(value).cast::<c_void>(),
            size_of::<T>() as u32,
        )
    };
    if let Err(error) = &result {
        tracing::debug!(%error, ?attribute, "DWM attribute not supported");
    }
    result.is_ok()
}
