// Copyright (c) Modding Forge

//! Persistent settings in `%APPDATA%\WaveKeys\config.toml`.

use serde::{Deserialize, Serialize};
use std::{
    env, fs, io,
    ops::RangeInclusive,
    path::{Path, PathBuf},
};
use tracing::info;

/// Current settings file format.
pub const VERSION: u32 = 2;
/// Allowed volume change per key press, in percentage points.
pub const STEP_RANGE: RangeInclusive<f32> = 0.1..=100.0;
/// Allowed overlay size factor.
pub const SCALE_RANGE: RangeInclusive<f32> = 0.5..=2.0;
/// Allowed icon and text size factors.
pub const ELEMENT_SCALE_RANGE: RangeInclusive<f32> = 0.5..=1.5;
/// Allowed overlay display time in seconds.
pub const HIDE_AFTER_RANGE: RangeInclusive<f32> = 0.1..=10.0;
/// Font name that selects the Windows UI font.
pub const SYSTEM_FONT: &str = "system";

/// What the volume keys change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ControlScope {
    /// The channel of the foreground app, within the selected mix.
    #[default]
    Focus,
    /// One whole mix.
    #[serde(alias = "global")]
    Mix,
    /// One fixed channel, overall or within the selected mix.
    Channel,
    /// One output device, fixed or the one Wave Link currently uses.
    Device,
}

impl ControlScope {
    /// All scopes in display order.
    pub const ALL: [Self; 4] = [Self::Focus, Self::Mix, Self::Channel, Self::Device];
}

/// Which level of a fixed channel the keys change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelLevel {
    /// The overall channel level.
    #[default]
    Overall,
    /// The channel level within the selected mix.
    Mix,
}

/// One of the standard Wave Link mixes, found by name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MixKind {
    /// The Personal (monitor) mix.
    #[default]
    Monitor,
    /// The Stream mix.
    Stream,
    /// The Chat mix.
    Chat,
}

impl MixKind {
    /// All kinds in display order.
    pub const ALL: [Self; 3] = [Self::Monitor, Self::Stream, Self::Chat];

    /// Lower-case text the Wave Link mix name contains.
    #[must_use]
    pub const fn name_hint(self) -> &'static str {
        match self {
            Self::Monitor => "personal",
            Self::Stream => "stream",
            Self::Chat => "chat",
        }
    }

    /// Whether a Wave Link mix name belongs to this kind, e.g. "Personal Mix".
    #[must_use]
    pub fn matches(self, mix_name: &str) -> bool {
        mix_name.to_ascii_lowercase().contains(self.name_hint())
    }

    /// Display label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Monitor => "Personal Mix",
            Self::Stream => "Stream Mix",
            Self::Chat => "Chat Mix",
        }
    }
}

/// One output of a Wave Link output device.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OutputTarget {
    /// Output device ID.
    pub device_id: String,
    /// Output ID within the device.
    pub output_id: String,
}

/// On-screen volume overlay.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlayConfig {
    /// Whether the overlay is shown after a change.
    pub enabled: bool,
    /// Whether the channel or mix name is shown above the level.
    pub show_name: bool,
    /// Overall size factor.
    pub scale: f32,
    /// Icon size factor.
    pub icon_scale: f32,
    /// Text size factor.
    pub text_scale: f32,
    /// Font family, or [`SYSTEM_FONT`].
    pub font: String,
    /// Seconds after the last change until the overlay hides.
    pub hide_after_seconds: f32,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            show_name: false,
            scale: 1.0,
            icon_scale: 1.0,
            text_scale: 1.0,
            font: SYSTEM_FONT.to_owned(),
            hide_after_seconds: 1.5,
        }
    }
}

/// All persistent settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// File format version.
    pub version: u32,
    /// What the volume keys change.
    pub control_scope: ControlScope,
    /// Selected mix (focus, mix and channel-in-mix modes). When unset, the
    /// mix matching [`Config::target_mix`] is used.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mix_id: Option<String>,
    /// Fallback mix kind; also the 1.x setting.
    pub target_mix: MixKind,
    /// Selected channel (channel mode).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<String>,
    /// Which level of the channel changes (channel mode).
    pub channel_level: ChannelLevel,
    /// Selected output (device mode); unset means the output Wave Link uses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<OutputTarget>,
    /// Volume change per key press, in percentage points.
    pub step_percent: f32,
    /// Wave Link WebSocket URL, or `auto` to discover it.
    pub endpoint: String,
    /// Timeout for Wave Link requests in milliseconds.
    pub rpc_timeout_ms: u64,
    /// `tracing` filter for the log file.
    pub log_level: String,
    /// Volume overlay.
    pub overlay: OverlayConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: VERSION,
            control_scope: ControlScope::default(),
            mix_id: None,
            target_mix: MixKind::default(),
            channel_id: None,
            channel_level: ChannelLevel::default(),
            output: None,
            step_percent: 3.0,
            endpoint: "auto".to_owned(),
            rpc_timeout_ms: 1_500,
            log_level: "info".to_owned(),
            overlay: OverlayConfig::default(),
        }
    }
}

/// Settings file could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// `%APPDATA%` is not set.
    #[error("APPDATA is not set")]
    NoAppData,
    /// Reading or writing the file failed.
    #[error("settings file I/O failed: {0}")]
    Io(#[from] io::Error),
    /// The file is not valid TOML or has wrong value types.
    #[error("settings file is invalid: {0}")]
    Parse(#[from] toml::de::Error),
}

impl Config {
    /// Directory holding the settings file and logs.
    pub fn directory() -> Result<PathBuf, ConfigError> {
        let app_data = env::var_os("APPDATA").ok_or(ConfigError::NoAppData)?;
        Ok(PathBuf::from(app_data).join("WaveKeys"))
    }

    /// Path of the settings file.
    pub fn path() -> Result<PathBuf, ConfigError> {
        Ok(Self::directory()?.join("config.toml"))
    }

    /// Loads the settings file, or returns defaults when there is none.
    pub fn load() -> Result<Self, ConfigError> {
        Self::load_from(&Self::path()?)
    }

    /// Loads settings from `path`, or returns defaults when it does not exist.
    pub fn load_from(path: &Path) -> Result<Self, ConfigError> {
        match fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.into()),
        }
    }

    /// Parses settings, migrating 1.x files and clamping values into range.
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let mut table: toml::Table = text.parse()?;
        if !table.contains_key("version") {
            info!("migrating WaveKeys 1.x settings");
            migrate_v1(&mut table);
        }
        migrate_target_lists(&mut table);
        let config: Self = table.try_into()?;
        Ok(config.sanitized())
    }

    /// Writes the settings file atomically.
    pub fn save(&self) -> Result<(), ConfigError> {
        self.save_to(&Self::path()?)
    }

    /// Writes settings to `path` atomically.
    pub fn save_to(&self, path: &Path) -> Result<(), ConfigError> {
        if let Some(directory) = path.parent() {
            fs::create_dir_all(directory)?;
        }
        let text = toml::to_string_pretty(self).expect("settings always serialize");
        let temporary = path.with_extension("toml.tmp");
        fs::write(&temporary, text)?;
        fs::rename(&temporary, path)?;
        Ok(())
    }

    /// Returns a copy with every value in its allowed range.
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        self.version = VERSION;
        self.step_percent = clamp(self.step_percent, &STEP_RANGE, 3.0);
        self.rpc_timeout_ms = self.rpc_timeout_ms.clamp(100, 30_000);
        if self.endpoint.trim().is_empty() {
            "auto".clone_into(&mut self.endpoint);
        }
        let overlay = &mut self.overlay;
        overlay.scale = clamp(overlay.scale, &SCALE_RANGE, 1.0);
        overlay.icon_scale = clamp(overlay.icon_scale, &ELEMENT_SCALE_RANGE, 1.0);
        overlay.text_scale = clamp(overlay.text_scale, &ELEMENT_SCALE_RANGE, 1.0);
        overlay.hide_after_seconds = clamp(overlay.hide_after_seconds, &HIDE_AFTER_RANGE, 1.5);
        if overlay.font.trim().is_empty() {
            SYSTEM_FONT.clone_into(&mut overlay.font);
        }
        self
    }
}

/// Converts the target lists of 2.0 previews and the 1.x multi-mix
/// contribution into the single selection: the first mix, else the first
/// output (which switches to device mode).
fn migrate_target_lists(table: &mut toml::Table) {
    let mut first = |key: &str| match table.remove(key) {
        Some(toml::Value::Array(items)) => items.into_iter().next(),
        _ => None,
    };
    let mix = first("target_mix_ids");
    let output = first("target_outputs");
    let was_global = table.get("control_scope").and_then(toml::Value::as_str) == Some("global");
    if let Some(mix) = mix {
        table.entry("mix_id").or_insert(mix);
    } else if let Some(output) = output {
        table.entry("output").or_insert(output);
        if was_global {
            table.insert("control_scope".to_owned(), "device".into());
        }
    }
}

fn clamp(value: f32, range: &RangeInclusive<f32>, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(*range.start(), *range.end())
    } else {
        fallback
    }
}

/// Converts a 1.x file: overlay settings move into an `[overlay]` table and
/// removed settings are dropped.
fn migrate_v1(table: &mut toml::Table) {
    const RENAMED: [(&str, &str); 7] = [
        ("overlay_enabled", "enabled"),
        ("overlay_show_target_name", "show_name"),
        ("overlay_scale", "scale"),
        ("overlay_icon_scale", "icon_scale"),
        ("overlay_font_scale", "text_scale"),
        ("overlay_font_family", "font"),
        ("overlay_hide_delay_seconds", "hide_after_seconds"),
    ];
    // Files from before 1.0.1 stored the overlay sizes pre-multiplied.
    let precalibrated = !table.contains_key("overlay_calibration_version")
        && table.contains_key("overlay_scale")
        && table.contains_key("overlay_font_scale");
    let mut overlay = toml::Table::new();
    for (old, new) in RENAMED {
        if let Some(value) = table.remove(old) {
            overlay.insert(new.to_owned(), value);
        }
    }
    if precalibrated {
        for (key, factor) in [("scale", 0.7), ("text_scale", 1.5)] {
            if let Some(value) = overlay.get(key).and_then(number) {
                overlay.insert(key.to_owned(), toml::Value::Float(value / factor));
            }
        }
    }
    for removed in [
        "overlay_calibration_version",
        "fallback",
        "reconnect_initial_ms",
        "reconnect_max_ms",
    ] {
        table.remove(removed);
    }
    table.insert("overlay".to_owned(), toml::Value::Table(overlay));
}

fn number(value: &toml::Value) -> Option<f64> {
    value
        .as_float()
        .or_else(|| value.as_integer().map(|integer| integer as f64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_round_trip() {
        let config = Config {
            control_scope: ControlScope::Channel,
            mix_id: Some("mix".to_owned()),
            channel_id: Some("channel".to_owned()),
            channel_level: ChannelLevel::Mix,
            output: Some(OutputTarget {
                device_id: "device".to_owned(),
                output_id: "output".to_owned(),
            }),
            ..Config::default()
        };
        let text = toml::to_string_pretty(&config).unwrap();
        assert_eq!(Config::parse(&text).unwrap(), config);
    }

    #[test]
    fn version_1_file_is_migrated() {
        let text = r#"
            step_percent = 5.0
            target_mix = "stream"
            target_mix_ids = ["a", "b"]
            control_scope = "global"
            overlay_enabled = false
            overlay_show_target_name = false
            overlay_scale = 1.5
            overlay_icon_scale = 1.2
            overlay_font_scale = 0.8
            overlay_font_family = "Bahnschrift"
            overlay_hide_delay_seconds = 2.5
            overlay_calibration_version = 1
            fallback = "pass_through"
            reconnect_initial_ms = 500
            reconnect_max_ms = 10000
            rpc_timeout_ms = 1500
            log_level = "debug"
            endpoint = "auto"
        "#;
        let config = Config::parse(text).unwrap();
        assert_eq!(config.version, VERSION);
        assert_eq!(config.step_percent, 5.0);
        assert_eq!(config.target_mix, MixKind::Stream);
        assert_eq!(config.mix_id.as_deref(), Some("a"));
        assert_eq!(config.control_scope, ControlScope::Mix);
        assert_eq!(config.log_level, "debug");
        assert_eq!(
            config.overlay,
            OverlayConfig {
                enabled: false,
                show_name: false,
                scale: 1.5,
                icon_scale: 1.2,
                text_scale: 0.8,
                font: "Bahnschrift".to_owned(),
                hide_after_seconds: 2.5,
            }
        );
    }

    #[test]
    fn selected_outputs_switch_global_mode_to_device_mode() {
        let text = "version = 2\ncontrol_scope = \"global\"\ntarget_mix_ids = []\n\n[[target_outputs]]\ndevice_id = \"d\"\noutput_id = \"o\"\n";
        let config = Config::parse(text).unwrap();
        assert_eq!(config.control_scope, ControlScope::Device);
        assert_eq!(
            config.output,
            Some(OutputTarget {
                device_id: "d".to_owned(),
                output_id: "o".to_owned()
            })
        );
    }

    #[test]
    fn precalibrated_version_1_sizes_are_converted() {
        let config = Config::parse("overlay_scale = 0.7\noverlay_font_scale = 1.5\n").unwrap();
        assert!((config.overlay.scale - 1.0).abs() < 1e-6);
        assert!((config.overlay.text_scale - 1.0).abs() < 1e-6);
    }

    #[test]
    fn minimal_version_1_file_keeps_defaults() {
        let config = Config::parse("target_mix = \"chat\"\n").unwrap();
        assert_eq!(config.target_mix, MixKind::Chat);
        assert_eq!(config.overlay, OverlayConfig::default());
        assert_eq!(config.control_scope, ControlScope::Focus);
        assert_eq!(config.mix_id, None);
    }

    #[test]
    fn out_of_range_values_are_clamped() {
        let text = "version = 2\nstep_percent = 500.0\n[overlay]\nscale = 0.1\nfont = \"\"\n";
        let config = Config::parse(text).unwrap();
        assert_eq!(config.step_percent, 100.0);
        assert_eq!(config.overlay.scale, 0.5);
        assert_eq!(config.overlay.font, SYSTEM_FONT);
    }

    #[test]
    fn wrong_types_are_an_error() {
        assert!(Config::parse("version = 2\nstep_percent = \"loud\"\n").is_err());
    }

    #[test]
    fn save_is_atomic_and_loadable() {
        let directory = env::temp_dir().join(format!("wavekeys-test-{}", std::process::id()));
        let path = directory.join("config.toml");
        let config = Config {
            step_percent: 7.5,
            ..Config::default()
        };
        config.save_to(&path).unwrap();
        assert_eq!(Config::load_from(&path).unwrap(), config);
        assert!(!path.with_extension("toml.tmp").exists());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn missing_file_yields_defaults() {
        let path = env::temp_dir()
            .join("wavekeys-does-not-exist")
            .join("config.toml");
        assert_eq!(Config::load_from(&path).unwrap(), Config::default());
    }
}
