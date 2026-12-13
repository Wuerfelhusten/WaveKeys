// Copyright (c) Modding Forge

//! Notification area icon and its menu.

use anyhow::Context as _;
use tokio::sync::mpsc;
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

/// RGBA pixels of the tray icon, rendered by `build.rs`.
const ICON: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/tray-icon.rgba"));
const ICON_SIZE: u32 = 64;

const SETTINGS: &str = "settings";
const PAUSE: &str = "pause";
const QUIT: &str = "quit";

/// What the user chose in the tray.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    OpenSettings,
    TogglePause,
    Quit,
}

/// The tray icon. Lives on the UI thread.
pub struct Tray {
    icon: TrayIcon,
    pause: CheckMenuItem,
}

impl Tray {
    /// Adds the icon. Clicks and menu choices are sent to `commands`.
    pub fn create(commands: mpsc::UnboundedSender<Command>) -> anyhow::Result<Self> {
        let menu = Menu::new();
        let pause = CheckMenuItem::with_id(PAUSE, "Pause media keys", true, false, None);
        menu.append_items(&[
            &MenuItem::with_id(SETTINGS, "Settings", true, None),
            &pause,
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id(QUIT, "Quit WaveKeys", true, None),
        ])?;
        let icon = TrayIconBuilder::new()
            .with_tooltip("WaveKeys")
            .with_icon(Icon::from_rgba(ICON.to_vec(), ICON_SIZE, ICON_SIZE)?)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .context("create the tray icon")?;

        let clicks = commands.clone();
        TrayIconEvent::set_event_handler(Some(move |event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = clicks.send(Command::OpenSettings);
            }
        }));
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
            let command = match event.id.as_ref() {
                SETTINGS => Command::OpenSettings,
                PAUSE => Command::TogglePause,
                QUIT => Command::Quit,
                _ => return,
            };
            let _ = commands.send(command);
        })));
        Ok(Self { icon, pause })
    }

    /// Whether "Pause media keys" is checked.
    pub fn is_paused(&self) -> bool {
        self.pause.is_checked()
    }

    /// Shows the connection state in the tooltip.
    pub fn set_connected(&self, connected: bool) {
        let tooltip = if connected {
            "WaveKeys"
        } else {
            "WaveKeys – Wave Link is not running"
        };
        if let Err(error) = self.icon.set_tooltip(Some(tooltip)) {
            tracing::debug!(%error, "could not update the tray tooltip");
        }
    }
}
