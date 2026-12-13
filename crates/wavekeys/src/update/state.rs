// Copyright (c) Modding Forge

//! What the updater remembers between starts, in `%APPDATA%\WaveKeys\update.toml`:
//! the ignored version and the version that ran last (for "What's new").

use super::version::Version;
use anyhow::Context as _;
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};
use tracing::warn;
use wavekeys_core::Config;

#[derive(Debug, Default, Deserialize, Serialize)]
pub struct UpdateState {
    /// Version the user chose to ignore; newer versions are offered again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ignored: Option<String>,
    /// Version that ran last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_version: Option<String>,
}

impl UpdateState {
    /// Reads the file; missing or unreadable state starts empty.
    pub fn load() -> Self {
        let Ok(path) = path() else {
            return Self::default();
        };
        match fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|error| {
                warn!(%error, "ignoring invalid update state");
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) {
        let result = path().and_then(|path| {
            if let Some(directory) = path.parent() {
                fs::create_dir_all(directory)?;
            }
            fs::write(&path, toml::to_string(self)?).context("write update state")
        });
        if let Err(error) = result {
            warn!(%error, "could not save the update state");
        }
    }

    /// Whether `version` is the ignored one.
    pub fn is_ignored(&self, version: &Version) -> bool {
        self.ignored
            .as_deref()
            .and_then(|ignored| ignored.parse::<Version>().ok())
            .is_some_and(|ignored| ignored == *version)
    }

    /// The version that ran before this one, if it is older. Records the
    /// current version for the next start.
    pub fn take_previous_version(&mut self) -> Option<Version> {
        let current = Version::current();
        let previous = self
            .last_version
            .replace(current.to_string())
            .and_then(|text| text.parse::<Version>().ok());
        previous.filter(|previous| *previous < current)
    }
}

fn path() -> anyhow::Result<PathBuf> {
    Ok(Config::directory()?.join("update.toml"))
}
