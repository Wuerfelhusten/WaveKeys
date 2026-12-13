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
};
use anyhow::Context as _;
use std::{cell::RefCell, rc::Rc};
use tokio::sync::mpsc;
use tracing::{info, warn};
use wavekeys_core::Config;

pub fn run() -> anyhow::Result<()> {
    platform::init_com();
    let (commands_tx, mut commands) = mpsc::unbounded_channel();
    let activate = commands_tx.clone();
    let _instance = match instance::acquire(move || {
        let _ = activate.send(tray::Command::OpenSettings);
    })? {
        Startup::First(guard) => guard,
        Startup::AlreadyRunning => return Ok(()),
    };

    let first_start = Config::path().is_ok_and(|path| !path.exists());
    let config = Config::load();
    logging::to_file(config.as_ref().map_or("info", |config| &config.log_level));
    info!(version = env!("CARGO_PKG_VERSION"), "WaveKeys started");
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

    let overlay = Rc::new(RefCell::new(Overlay::new(theme::accent_for_dark_mode())?));
    let settings = Settings::new(backend.config, Rc::clone(&overlay))?;
    let tray = Rc::new(Tray::create(commands_tx)?);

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
