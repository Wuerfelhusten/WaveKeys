// Copyright (c) Modding Forge

//! Log setup: a daily file for the tray app, stderr for diagnostic commands.

use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::EnvFilter;
use wavekeys_core::Config;

const KEPT_LOG_FILES: usize = 7;

/// Logs to `%APPDATA%\WaveKeys\logs\wavekeys.<date>.log`, keeping a week.
/// Writes are synchronous so nothing is lost when the process aborts.
pub fn to_file(filter: &str) {
    let appender = Config::directory().ok().and_then(|directory| {
        let directory = directory.join("logs");
        // The appender prunes old files at start and complains if the folder is missing.
        std::fs::create_dir_all(&directory).ok()?;
        RollingFileAppender::builder()
            .rotation(Rotation::DAILY)
            .filename_prefix("wavekeys")
            .filename_suffix("log")
            .max_log_files(KEPT_LOG_FILES)
            .build(directory)
            .ok()
    });
    let builder = tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_new(filter).unwrap_or_else(|_| EnvFilter::new("info")))
        .with_ansi(false)
        .with_target(false);
    match appender {
        Some(appender) => builder.with_writer(appender).init(),
        None => builder.with_writer(std::io::stderr).init(),
    }
    log_panics();
}

/// Logs warnings to stderr.
pub fn to_stderr() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::new("warn"))
        .with_writer(std::io::stderr)
        .with_target(false)
        .init();
}

fn log_panics() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!("{info}");
        default(info);
    }));
}
