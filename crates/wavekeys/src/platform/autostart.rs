// Copyright (c) Modding Forge

//! Per-user "Start with Windows" entry.

use anyhow::Context as _;
use windows_registry::CURRENT_USER;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "WaveKeys";

/// Whether WaveKeys starts with Windows.
pub fn is_enabled() -> bool {
    CURRENT_USER
        .open(RUN_KEY)
        .and_then(|key| key.get_string(VALUE))
        .is_ok()
}

/// Enables or disables start with Windows.
pub fn set(enabled: bool) -> anyhow::Result<()> {
    let key = CURRENT_USER.create(RUN_KEY).context("open the Run key")?;
    if enabled {
        key.set_string(VALUE, &command()?)
            .context("write the autostart entry")
    } else {
        match key.remove_value(VALUE) {
            Ok(()) => Ok(()),
            // Already absent.
            Err(error)
                if error.code()
                    == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND.to_hresult() =>
            {
                Ok(())
            }
            Err(error) => Err(error).context("remove the autostart entry"),
        }
    }
}

/// Points an existing entry at the running executable. This also replaces
/// the `serve` argument that 1.x wrote.
pub fn refresh() -> anyhow::Result<()> {
    if is_enabled() { set(true) } else { Ok(()) }
}

fn command() -> anyhow::Result<String> {
    let executable = std::env::current_exe().context("locate the executable")?;
    Ok(format!("\"{}\"", executable.display()))
}
