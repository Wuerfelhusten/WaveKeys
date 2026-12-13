// Copyright (c) Modding Forge

//! Tray app: wires the backend, keyboard hook, overlay, settings and tray
//! together and runs the UI event loop.

use crate::{
    backend::{self, Event},
    logging,
    overlay::Overlay,
    platform::{
        self, autostart, focus, hook,
        instance::{self, Startup},
        theme,
    },
    settings::Settings,
    tray::{self, Tray},
    update::Updater,
};
use anyhow::Context as _;
use std::{rc::Rc, time::Duration};
use tokio::sync::mpsc;
use tracing::{info, warn};
use wavekeys_core::Config;

/// Runs the tray app. `after_update` is set when the installer starts the new
/// version.
/// How long a start after an update waits for the old instance to exit.
const UPDATE_WAIT: Duration = Duration::from_secs(15);

pub fn run(after_update: bool) -> anyhow::Result<()> {
    platform::init_com();
    select_ui_backend()?;
    let (commands_tx, mut commands) = mpsc::unbounded_channel();
    let activate = commands_tx.clone();
    let _instance = match instance::acquire(
        move || {
            let _ = activate.send(tray::Command::OpenSettings);
        },
        if after_update {
            UPDATE_WAIT
        } else {
            Duration::ZERO
        },
    )? {
        Startup::First(guard) => guard,
        Startup::AlreadyRunning => return Ok(()),
    };

    let first_start = Config::path().is_ok_and(|path| !path.exists());
    let config = Config::load();
    logging::to_file(config.as_ref().map_or("info", |config| &config.log_level));
    info!(version = env!("CARGO_PKG_VERSION"), "WaveKeys started");
    info!(
        windows_build = theme::windows_build(),
        transparency = theme::transparency_enabled(),
        dark = theme::apps_use_dark_mode(),
        "display"
    );
    let config = config.unwrap_or_else(|error| {
        warn!(%error, "using default settings");
        Config::default()
    });
    if let Err(error) = autostart::refresh() {
        warn!(%error, "could not update the autostart entry");
    }

    let (events_tx, mut events) = mpsc::unbounded_channel();
    let backend = backend::spawn(config, events_tx)?;
    hook::install(backend.keys.clone(), backend.key_gate.clone())?;
    let _foreground = focus::watch(backend.foreground)?;

    let overlay = Overlay::new(theme::accent_for_dark_mode(), backend.actions.clone())?;
    let settings = Settings::new(backend.config, Rc::clone(&overlay));
    let tray = Rc::new(Tray::create(commands_tx)?);
    let _updater = Updater::start(Rc::clone(&settings));

    // Follow accent color and theme changes live.
    let (colors_tx, mut colors) = mpsc::unbounded_channel();
    let _color_watcher = theme::ColorWatcher::new(move || {
        let _ = colors_tx.send(());
    })
    .inspect_err(|error| warn!(%error, "accent color changes are not followed"))
    .ok();
    let (ui_overlay, ui_settings) = (Rc::clone(&overlay), Rc::clone(&settings));
    slint::spawn_local(async move {
        while colors.recv().await.is_some() {
            ui_overlay
                .borrow_mut()
                .set_accent(theme::accent_for_dark_mode());
            ui_settings.refresh_colors();
        }
    })
    .context("start the color handler")?;

    let (ui_settings, ui_tray) = (Rc::clone(&settings), Rc::clone(&tray));
    slint::spawn_local(async move {
        while let Some(event) = events.recv().await {
            match event {
                Event::Feedback(feedback) => overlay
                    .borrow_mut()
                    .show(&feedback, &ui_settings.overlay_config()),
                Event::Connection(connection) => {
                    ui_tray.set_connected(connection.connected);
                    ui_settings.set_connection(connection);
                }
            }
        }
    })
    .context("start the event handler")?;

    let paused = backend.paused;
    let ui_settings = Rc::clone(&settings);
    slint::spawn_local(async move {
        while let Some(command) = commands.recv().await {
            match command {
                tray::Command::OpenSettings => ui_settings.show(),
                tray::Command::TogglePause => {
                    paused.send_replace(tray.is_paused());
                }
                tray::Command::Quit => {
                    let _ = slint::quit_event_loop();
                }
            }
        }
    })
    .context("start the command handler")?;

    if first_start {
        settings.show();
    }
    slint::run_event_loop_until_quit().context("run the UI event loop")?;
    info!("WaveKeys stopped");
    Ok(())
}

/// Slint on winit, drawn with Direct3D 12 and presented through
/// DirectComposition like WinUI: DWM then puts Mica behind the transparent
/// pixels on every graphics card. (OpenGL windows turn black on AMD.) Mica is
/// requested when a window is created, so it is in place before the window
/// first appears. The graphics device is only created with the first window.
fn select_ui_backend() -> anyhow::Result<()> {
    use slint::{
        wgpu_30::{WGPUConfiguration, WGPUSettings, wgpu},
        winit_030::winit::platform::windows::{BackdropType, WindowAttributesExtWindows},
    };
    let mut wgpu_settings = WGPUSettings::default();
    wgpu_settings.backends = wgpu::Backends::DX12;
    wgpu_settings.backend_options.dx12.presentation_system =
        wgpu::Dx12SwapchainKind::DxgiFromVisual;
    slint::BackendSelector::new()
        .backend_name("winit".to_owned())
        .renderer_name("femtovg-wgpu".to_owned())
        .require_wgpu_30(WGPUConfiguration::Automatic(wgpu_settings))
        .with_winit_window_attributes_hook(|attributes| {
            if crate::ui::mica() {
                attributes.with_system_backdrop(BackdropType::MainWindow)
            } else {
                attributes
            }
        })
        .select()
        .context("initialize the UI backend")
}
