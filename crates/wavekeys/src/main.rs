// Copyright (c) Modding Forge

//! WaveKeys: routes the Windows media keys to Elgato Wave Link.

#![windows_subsystem = "windows"]

mod app;
mod backend;
mod cli;
mod logging;
mod overlay;
mod platform;
mod settings;
mod tray;
mod ui;
mod update;

use clap::Parser as _;
use cli::{Cli, Command};
use std::process::ExitCode;

fn main() -> ExitCode {
    // A GUI-subsystem process has no console; reuse the terminal it was
    // started from so diagnostic commands can print.
    if std::env::args_os().len() > 1 {
        platform::attach_console();
    }
    let cli = Cli::parse();
    let result = match cli.command {
        None | Some(Command::Serve) => app::run(cli.after_update),
        Some(command) => {
            logging::to_stderr();
            cli::run(command)
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!("{error:#}");
            eprintln!("wavekeys: {error:#}");
            ExitCode::FAILURE
        }
    }
}
