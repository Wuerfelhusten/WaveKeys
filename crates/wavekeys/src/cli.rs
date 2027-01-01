// Copyright (c) Modding Forge

//! Diagnostic command line.

use crate::platform::{autostart, instance};
use anyhow::Context as _;
use clap::{Parser, Subcommand, ValueEnum};
use std::time::Duration;
use wavekeys_core::Config;
use wavelink::{Client, Snapshot};

/// Routes the Windows media keys to Elgato Wave Link. Without a command,
/// starts the tray app.
#[derive(Debug, Parser)]
#[command(name = "wavekeys", version)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,
    /// Started by the installer after an update: wait until the previous
    /// instance has exited instead of activating it.
    #[arg(long, hide = true)]
    pub after_update: bool,
}

#[derive(Clone, Copy, Debug, Subcommand)]
pub enum Command {
    /// Print the mixes, channels and output devices Wave Link reports.
    Inspect,
    /// Print Wave Link notifications until Ctrl+C.
    Listen,
    /// Start WaveKeys with Windows.
    Autostart {
        #[arg(value_enum)]
        action: AutostartAction,
    },
    /// End the running WaveKeys; the uninstaller does this first.
    Quit,
    /// Start the tray app (the default; accepted for 1.x autostart entries).
    #[command(hide = true)]
    Serve,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum AutostartAction {
    Enable,
    Disable,
    Status,
}

/// How long `quit` waits for the running instance to exit.
const QUIT_WAIT: Duration = Duration::from_secs(10);

/// Runs a diagnostic command.
pub fn run(command: Command) -> anyhow::Result<()> {
    match command {
        Command::Autostart { action } => {
            match action {
                AutostartAction::Enable => autostart::set(true)?,
                AutostartAction::Disable => autostart::set(false)?,
                AutostartAction::Status => {}
            }
            let state = if autostart::is_enabled() {
                "enabled"
            } else {
                "disabled"
            };
            println!("Start with Windows: {state}");
            Ok(())
        }
        Command::Quit => instance::quit_running(QUIT_WAIT),
        Command::Inspect => block_on(inspect()),
        Command::Listen => block_on(listen()),
        Command::Serve => unreachable!("handled by main"),
    }
}

fn block_on(future: impl Future<Output = anyhow::Result<()>>) -> anyhow::Result<()> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(future)
}

async fn connect() -> anyhow::Result<(Client, wavelink::Notifications)> {
    let config = Config::load().unwrap_or_default();
    let endpoint = if config.endpoint == "auto" {
        wavelink::discover().await?
    } else {
        config.endpoint
    };
    println!("Wave Link: {endpoint}");
    Client::connect(&endpoint, Duration::from_millis(config.rpc_timeout_ms))
        .await
        .context("connect to Wave Link")
}

async fn inspect() -> anyhow::Result<()> {
    let (client, _) = connect().await?;
    let snapshot = Snapshot::fetch(&client).await?;
    println!("mixes: {}", serde_json::to_string_pretty(&snapshot.mixes)?);
    println!(
        "channels: {}",
        serde_json::to_string_pretty(&snapshot.channels)?
    );
    println!(
        "output devices: {}",
        serde_json::to_string_pretty(&snapshot.output_devices)?
    );
    Ok(())
}

async fn listen() -> anyhow::Result<()> {
    let (_client, mut notifications) = connect().await?;
    println!("Listening, press Ctrl+C to stop.");
    loop {
        tokio::select! {
            notification = notifications.recv() => {
                let Some(notification) = notification else {
                    println!("Wave Link closed the connection.");
                    return Ok(());
                };
                println!("{}: {:#}", notification.method, notification.params);
            }
            result = tokio::signal::ctrl_c() => return result.map_err(Into::into),
        }
    }
}
