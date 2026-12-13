// Copyright (c) Modding Forge

//! Low-level keyboard hook that takes over the media volume keys.

use anyhow::{Context as _, anyhow};
use std::{
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc as std_mpsc,
    },
    thread,
};
use tokio::sync::mpsc;
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    UI::{
        Input::KeyboardAndMouse::{VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP},
        WindowsAndMessaging::{
            CallNextHookEx, DispatchMessageW, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, MSG,
            SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN,
        },
    },
};

/// A media key press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// Volume up.
    VolumeUp,
    /// Volume down.
    VolumeDown,
    /// Mute.
    Mute,
}

struct Context {
    keys: mpsc::Sender<Key>,
    enabled: Arc<AtomicBool>,
}

static CONTEXT: OnceLock<Context> = OnceLock::new();

/// Installs the hook on its own message-loop thread.
///
/// While `enabled` is `true`, media key presses are sent to `keys` and hidden
/// from Windows; otherwise Windows handles them as usual.
pub fn install(keys: mpsc::Sender<Key>, enabled: Arc<AtomicBool>) -> anyhow::Result<()> {
    CONTEXT
        .set(Context { keys, enabled })
        .map_err(|_| anyhow!("the keyboard hook is already installed"))?;
    let (ready_tx, ready) = std_mpsc::channel();
    thread::Builder::new()
        .name("keyboard-hook".to_owned())
        .spawn(move || {
            // SAFETY: `callback` is a valid hook procedure and this thread runs
            // the message loop that low-level hooks require.
            let hook = match unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(callback), None, 0) } {
                Ok(hook) => hook,
                Err(error) => {
                    let _ = ready_tx.send(Err(error));
                    return;
                }
            };
            let _ = ready_tx.send(Ok(()));
            let mut message = MSG::default();
            // SAFETY: standard message loop for this thread.
            while unsafe { GetMessageW(&raw mut message, None, 0, 0) }.as_bool() {
                // SAFETY: `message` was filled by `GetMessageW`.
                unsafe { DispatchMessageW(&raw const message) };
            }
            // SAFETY: `hook` was installed above on this thread.
            let _ = unsafe { UnhookWindowsHookEx(hook) };
        })
        .context("start the keyboard hook thread")?;
    ready
        .recv()
        .context("keyboard hook thread ended")?
        .context("install the keyboard hook")
}

fn key_of(virtual_key: u32) -> Option<Key> {
    match u16::try_from(virtual_key).ok()? {
        key if key == VK_VOLUME_UP.0 => Some(Key::VolumeUp),
        key if key == VK_VOLUME_DOWN.0 => Some(Key::VolumeDown),
        key if key == VK_VOLUME_MUTE.0 => Some(Key::Mute),
        _ => None,
    }
}

unsafe extern "system" fn callback(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for `WH_KEYBOARD_LL` with `HC_ACTION`, `lparam` points to a
        // valid `KBDLLHOOKSTRUCT` for the duration of the call.
        let event = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if let Some(key) = key_of(event.vkCode)
            && let Some(context) = CONTEXT.get()
            && context.enabled.load(Ordering::Relaxed)
        {
            if matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
                // A full queue means the backend is busy; dropping keeps the hook fast.
                let _ = context.keys.try_send(key);
            }
            // Swallow key-down and key-up so Windows does not change its own volume.
            return LRESULT(1);
        }
    }
    // SAFETY: forwards the unmodified hook arguments.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_volume_keys_are_handled() {
        assert_eq!(key_of(u32::from(VK_VOLUME_UP.0)), Some(Key::VolumeUp));
        assert_eq!(key_of(u32::from(VK_VOLUME_DOWN.0)), Some(Key::VolumeDown));
        assert_eq!(key_of(u32::from(VK_VOLUME_MUTE.0)), Some(Key::Mute));
        assert_eq!(key_of(0x41), None);
    }
}
