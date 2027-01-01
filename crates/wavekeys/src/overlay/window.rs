// Copyright (c) Modding Forge

//! Non-activating top-most popup for the overlay. The card accepts the mouse
//! (drag the slider, click the icon); the transparent margin around it lets
//! clicks through.

use super::layout::{Point, Rect};
use anyhow::{Context as _, bail};
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{
                DWMWA_BORDER_COLOR, DWMWA_USE_HOSTBACKDROPBRUSH, DWMWA_WINDOW_CORNER_PREFERENCE,
                DWMWCP_DONOTROUND, DWMWINDOWATTRIBUTE, DwmSetWindowAttribute,
            },
            Gdi::{
                GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
                ScreenToClient,
            },
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::WM_MOUSELEAVE,
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            Input::KeyboardAndMouse::{
                ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, HTCLIENT,
                HTTRANSPARENT, HWND_TOPMOST, IDC_ARROW, LoadCursorW, MA_NOACTIVATE, RegisterClassW,
                SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowPos, ShowWindow,
                WM_CAPTURECHANGED, WM_ENDSESSION, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE,
                WM_MOUSEMOVE, WM_NCHITTEST, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
                WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
            },
        },
    },
    core::w,
};

/// `DWMWA_COLOR_NONE`: no DWM border; the renderer draws its own.
const NO_BORDER: u32 = 0xFFFF_FFFE;

/// Mouse input on the card, in window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pointer {
    Down(Point),
    Move(Point),
    Up,
    Leave,
}

type PointerHandler = Box<dyn Fn(Pointer)>;

thread_local! {
    static HANDLER: RefCell<Option<PointerHandler>> = RefCell::new(None);
    /// Area that takes the mouse, or `None` to let every click through.
    static HIT_AREA: Cell<Option<Rect>> = const { Cell::new(None) };
    static TRACKING_LEAVE: Cell<bool> = const { Cell::new(false) };
}

/// A monitor's work area (excluding the taskbar) and its DPI.
#[derive(Clone, Copy, Debug)]
pub struct Monitor {
    /// Work area in physical pixels.
    pub work_area: RECT,
    /// Effective DPI; 96 is 100 %.
    pub dpi: u32,
}

impl Monitor {
    /// The monitor under the mouse cursor.
    pub fn at_cursor() -> Option<Self> {
        let mut cursor = POINT::default();
        // SAFETY: `cursor` is a valid out parameter.
        unsafe { GetCursorPos(&raw mut cursor) }.ok()?;
        // SAFETY: no preconditions.
        Self::of(unsafe { MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST) })
    }

    /// Work area and DPI of `monitor`.
    pub fn of(monitor: HMONITOR) -> Option<Self> {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `info.cbSize` is set as required.
        if !unsafe { GetMonitorInfoW(monitor, &raw mut info) }.as_bool() {
            return None;
        }
        let (mut dpi, mut dpi_y) = (96, 96);
        // SAFETY: valid out parameters; on failure 96 DPI is kept.
        let _ =
            unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &raw mut dpi, &raw mut dpi_y) };
        Some(Self {
            work_area: info.rcWork,
            dpi,
        })
    }
}

/// The overlay's native window. Lives on the UI thread.
#[derive(Debug)]
pub struct OverlayWindow {
    handle: HWND,
}

impl OverlayWindow {
    /// Creates the hidden window. `on_pointer` receives mouse input on the
    /// hit area (see [`OverlayWindow::set_hit_area`]).
    pub fn create(on_pointer: impl Fn(Pointer) + 'static) -> anyhow::Result<Self> {
        HANDLER.with(|handler| *handler.borrow_mut() = Some(Box::new(on_pointer)));
        // SAFETY: handle of this executable.
        let instance = unsafe { GetModuleHandleW(None) }.context("get module handle")?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            lpszClassName: w!("WaveKeys.Overlay"),
            // SAFETY: loads a stock system cursor.
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
            ..Default::default()
        };
        // SAFETY: `class` is fully initialized with static strings.
        if unsafe { RegisterClassW(&raw const class) } == 0 {
            bail!("register the overlay window class");
        }
        // SAFETY: creates a popup of the class registered above.
        let handle = unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.lpszClassName,
                w!("WaveKeys volume"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(instance.into()),
                None,
            )
        }
        .context("create the overlay window")?;
        // Square, borderless DWM frame: corners, border and shadow are drawn
        // by the renderer, softer than the DWM window shadow.
        set_attribute(handle, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_DONOTROUND);
        set_attribute(handle, DWMWA_BORDER_COLOR, &NO_BORDER);
        // Lets Composition read what is behind the window (Acrylic).
        set_attribute(handle, DWMWA_USE_HOSTBACKDROPBRUSH, &1_u32);
        Ok(Self { handle })
    }

    /// Native handle.
    pub fn handle(&self) -> HWND {
        self.handle
    }

    /// Sets the area that takes the mouse; `None` lets every click through.
    #[allow(clippy::unused_self, reason = "the area belongs to this window")]
    pub fn set_hit_area(&self, area: Option<Rect>) {
        HIT_AREA.with(|cell| cell.set(area));
    }

    /// Moves, resizes and shows the window without activating it.
    pub fn show_at(&self, x: i32, y: i32, width: i32, height: i32) {
        // SAFETY: `handle` is our live window.
        let result = unsafe {
            SetWindowPos(
                self.handle,
                Some(HWND_TOPMOST),
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        };
        if let Err(error) = result {
            tracing::warn!(%error, "could not place the overlay");
        }
    }

    /// Hides the window.
    pub fn hide(&self) {
        // SAFETY: hiding our own window.
        let _ = unsafe { ShowWindow(self.handle, SW_HIDE) };
    }
}

impl Drop for OverlayWindow {
    fn drop(&mut self) {
        // SAFETY: the window is ours and destroyed once.
        let _ = unsafe { DestroyWindow(self.handle) };
        HANDLER.with(|handler| handler.borrow_mut().take());
    }
}

fn set_attribute<T>(window: HWND, attribute: DWMWINDOWATTRIBUTE, value: &T) {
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

fn dispatch(pointer: Pointer) {
    HANDLER.with(|handler| {
        if let Some(handler) = handler.borrow().as_ref() {
            handler(pointer);
        }
    });
}

/// Signed coordinates packed into `lparam` of mouse messages.
fn unpack(lparam: LPARAM) -> (i32, i32) {
    (
        i32::from(lparam.0 as u16 as i16),
        i32::from((lparam.0 >> 16) as u16 as i16),
    )
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let client = || {
        let (x, y) = unpack(lparam);
        Point::new(x as f32, y as f32)
    };
    match message {
        WM_NCHITTEST => {
            // `lparam` holds screen coordinates here.
            let (x, y) = unpack(lparam);
            let mut point = POINT { x, y };
            // SAFETY: converts within our own window.
            let _ = unsafe { ScreenToClient(window, &raw mut point) };
            let inside = HIT_AREA
                .with(Cell::get)
                .is_some_and(|area| area.contains(Point::new(point.x as f32, point.y as f32)));
            LRESULT(if inside {
                HTCLIENT as isize
            } else {
                HTTRANSPARENT as isize
            })
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN => {
            // SAFETY: keeps receiving the mouse while dragging outside the window.
            unsafe { SetCapture(window) };
            dispatch(Pointer::Down(client()));
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if !TRACKING_LEAVE.with(Cell::get) {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: window,
                    dwHoverTime: 0,
                };
                // SAFETY: `track` is fully initialized for our window.
                if unsafe { TrackMouseEvent(&raw mut track) }.is_ok() {
                    TRACKING_LEAVE.with(|cell| cell.set(true));
                }
            }
            dispatch(Pointer::Move(client()));
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            // SAFETY: releases the capture taken on button down; this sends
            // WM_CAPTURECHANGED, which ends the drag.
            let _ = unsafe { ReleaseCapture() };
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            dispatch(Pointer::Up);
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            TRACKING_LEAVE.with(|cell| cell.set(false));
            dispatch(Pointer::Leave);
            LRESULT(0)
        }
        // Windows shuts down or an installer replaces WaveKeys. It next closes
        // all top-level windows, including the one winit receives
        // `quit_event_loop` through, so a later quit would have no effect. This
        // window always exists; the instance window is message-only and does
        // not get this message.
        WM_ENDSESSION if wparam.0 != 0 => {
            let _ = slint::quit_event_loop();
            LRESULT(0)
        }
        // SAFETY: default handling of all other messages.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}
