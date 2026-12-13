// Copyright (c) Modding Forge

//! Single instance: a second start asks the running instance to open its
//! settings and exits.

use super::wide;
use anyhow::{Context as _, bail};
use std::{
    cell::RefCell,
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, WPARAM,
        },
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowExW, HWND_MESSAGE,
            PostMessageW, RegisterClassW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WNDCLASSW,
        },
    },
    core::{PCWSTR, w},
};

const CLASS: PCWSTR = w!("WaveKeys.Instance");
const WM_ACTIVATE_INSTANCE: u32 = WM_APP + 1;

thread_local! {
    static ON_ACTIVATE: RefCell<Option<Box<dyn Fn()>>> = RefCell::new(None);
}

/// Outcome of [`acquire`].
pub enum Startup {
    /// This is the only instance; keep the guard alive while running.
    First(InstanceGuard),
    /// Another instance runs and was asked to open its settings.
    AlreadyRunning,
}

/// Holds the instance mutex and the message window.
#[derive(Debug)]
pub struct InstanceGuard {
    mutex: HANDLE,
    window: HWND,
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        // SAFETY: both handles were created by `acquire` and are released once.
        unsafe {
            let _ = DestroyWindow(self.window);
            let _ = CloseHandle(self.mutex);
        }
    }
}

/// Claims the single instance. `on_activate` runs on this thread when a later
/// start asks for the settings. With a `wait`, a running instance gets that
/// long to exit first (after an update). Must be called on the UI thread.
pub fn acquire(on_activate: impl Fn() + 'static, wait: Duration) -> anyhow::Result<Startup> {
    let deadline = Instant::now() + wait;
    let mutex = loop {
        // SAFETY: plain named-mutex creation; `GetLastError` is read right after.
        let mutex = unsafe { CreateMutexW(None, false, w!("Local\\WaveKeys")) }
            .context("create the instance mutex")?;
        // SAFETY: no preconditions.
        if unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
            if !wait.is_zero() {
                tracing::info!(
                    waited_ms = (Instant::now() + wait - deadline).as_millis(),
                    "the previous instance has exited"
                );
            }
            break mutex;
        }
        // SAFETY: `mutex` is a valid handle we no longer need.
        let _ = unsafe { CloseHandle(mutex) };
        if Instant::now() >= deadline {
            activate_running();
            return Ok(Startup::AlreadyRunning);
        }
        thread::sleep(Duration::from_millis(100));
    };
    ON_ACTIVATE.with(|slot| *slot.borrow_mut() = Some(Box::new(on_activate)));
    let window = create_message_window().inspect_err(|_| {
        // SAFETY: `mutex` is valid and not stored anywhere else.
        let _ = unsafe { CloseHandle(mutex) };
    })?;
    Ok(Startup::First(InstanceGuard { mutex, window }))
}

fn activate_running() {
    // SAFETY: searching message-only windows by class name.
    if let Ok(window) = unsafe { FindWindowExW(Some(HWND_MESSAGE), None, CLASS, PCWSTR::null()) } {
        // SAFETY: posting a private message to the other instance's window.
        let _ = unsafe { PostMessageW(Some(window), WM_ACTIVATE_INSTANCE, WPARAM(0), LPARAM(0)) };
    }
}

fn create_message_window() -> anyhow::Result<HWND> {
    // SAFETY: handle of this executable.
    let instance = unsafe { GetModuleHandleW(None) }.context("get module handle")?;
    let class = WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: instance.into(),
        lpszClassName: CLASS,
        ..Default::default()
    };
    // SAFETY: `class` is fully initialized and its strings are static.
    if unsafe { RegisterClassW(&raw const class) } == 0 {
        bail!("register the instance window class");
    }
    let title = wide("WaveKeys");
    // SAFETY: creates a message-only window of the class registered above.
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            CLASS,
            PCWSTR(title.as_ptr()),
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(instance.into()),
            None,
        )
    }
    .context("create the instance window")
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_ACTIVATE_INSTANCE {
        ON_ACTIVATE.with(|slot| {
            if let Some(callback) = slot.borrow().as_ref() {
                callback();
            }
        });
        return LRESULT(0);
    }
    // SAFETY: default handling of all other messages.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
