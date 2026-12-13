// Copyright (c) Modding Forge

//! Which Wave Link mix, channel or output a key press changes.

use crate::{Config, ControlScope, MixKind, OutputTarget, config::ChannelLevel};
use wavelink::{Channel, Mix, Snapshot};

/// Something whose level and mute state can be set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A whole mix.
    Mix(String),
    /// The overall level of a channel.
    Channel(String),
    /// One channel within one mix.
    ChannelMix {
        /// Channel ID.
        channel: String,
        /// Mix ID.
        mix: String,
    },
    /// One output of an output device.
    Output(OutputTarget),
}

/// Icon shown in the overlay.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Icon {
    /// The speaker icon of the Windows volume flyout.
    #[default]
    Speaker,
    /// A base64-encoded PNG, usually an application icon.
    Png(String),
}

/// A target with its current state.
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    /// What to change.
    pub target: Target,
    /// Display name.
    pub name: String,
    /// Overlay icon.
    pub icon: Icon,
    /// Current level, `0.0..=1.0`.
    pub level: f32,
    /// Current mute state.
    pub muted: bool,
}

/// Why no target could be resolved. Key presses then go to Windows.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ResolveError {
    /// The foreground app is not routed into a Wave Link channel.
    #[error("the foreground app has no Wave Link channel")]
    NoFocusedChannel,
    /// Wave Link has no mix of this kind.
    #[error("Wave Link has no {}", .0.label())]
    MixNotFound(MixKind),
    /// The selected mix does not exist (anymore).
    #[error("the selected mix is not available")]
    MixUnavailable,
    /// Channel mode without a selected channel.
    #[error("no channel is selected")]
    NoChannelSelected,
    /// The selected channel does not exist (anymore).
    #[error("the selected channel is not available")]
    ChannelUnavailable,
    /// The selected channel is not routed into the selected mix.
    #[error("the selected channel is not part of the selected mix")]
    ChannelNotInMix,
    /// Wave Link reports no output in use.
    #[error("Wave Link reports no active output")]
    NoActiveOutput,
    /// The selected output does not exist (anymore).
    #[error("the selected output device is not available")]
    OutputUnavailable,
}

/// The application of the foreground window, by every name Wave Link may
/// list it under.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForegroundApp {
    names: Vec<String>,
}

impl ForegroundApp {
    /// An app known by its executable path or name and, if available, the
    /// file description and product name from its version information.
    ///
    /// Wave Link 3 lists apps by display name, such as "Grand Theft Auto V"
    /// for `GTA5_Enhanced.exe`, and older versions by executable.
    pub fn new<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        let mut normalized: Vec<String> = Vec::new();
        for name in names.into_iter().map(normalize_app_name) {
            if !name.is_empty() && !normalized.contains(&name) {
                normalized.push(name);
            }
        }
        Self { names: normalized }
    }

    /// Normalized names, the executable first.
    #[must_use]
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// Whether Wave Link's app entry `name` refers to this app.
    #[must_use]
    pub fn is(&self, name: &str) -> bool {
        let name = normalize_app_name(name);
        !name.is_empty() && self.names.contains(&name)
    }
}

/// What has the focus, for [`ControlScope::Focus`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Focus<'a> {
    /// The foreground app, if its process could be inspected.
    pub app: Option<&'a ForegroundApp>,
    /// Whether Wave Link's last `focusedAppChanged` is about the current
    /// foreground window rather than an earlier one.
    pub wave_link_current: bool,
}

/// Resolves what a key press changes.
pub fn resolve(
    config: &Config,
    snapshot: &Snapshot,
    focus: Focus<'_>,
) -> Result<Resolved, ResolveError> {
    match config.control_scope {
        ControlScope::Focus => {
            let mix = selected_mix(config, snapshot)?;
            let channel = focused_channel(snapshot, focus).ok_or(ResolveError::NoFocusedChannel)?;
            channel_in_mix(channel, mix).ok_or(ResolveError::NoFocusedChannel)
        }
        ControlScope::Mix => Ok(resolved_mix(selected_mix(config, snapshot)?)),
        ControlScope::Channel => {
            let id = config
                .channel_id
                .as_deref()
                .ok_or(ResolveError::NoChannelSelected)?;
            let channel = snapshot
                .channel(id)
                .ok_or(ResolveError::ChannelUnavailable)?;
            match config.channel_level {
                ChannelLevel::Overall => Ok(Resolved {
                    target: Target::Channel(channel.id.clone()),
                    name: channel.name.clone(),
                    icon: channel_icon(channel),
                    level: channel.level.ok_or(ResolveError::ChannelUnavailable)?,
                    muted: channel.is_muted.unwrap_or(false),
                }),
                ChannelLevel::Mix => channel_in_mix(channel, selected_mix(config, snapshot)?)
                    .ok_or(ResolveError::ChannelNotInMix),
            }
        }
        ControlScope::Device => {
            let selected = match &config.output {
                Some(output) => output.clone(),
                None => snapshot
                    .main_output
                    .as_ref()
                    .map(|main| OutputTarget {
                        device_id: main.output_device_id.clone(),
                        output_id: main.output_id.clone(),
                    })
                    .ok_or(ResolveError::NoActiveOutput)?,
            };
            let (device, output) = snapshot
                .output(&selected.device_id, &selected.output_id)
                .ok_or(ResolveError::OutputUnavailable)?;
            Ok(Resolved {
                target: Target::Output(selected),
                name: device.output_label(output),
                icon: Icon::Speaker,
                level: output.level,
                muted: output.is_muted,
            })
        }
    }
}

/// The selected mix, or the one matching the fallback kind.
fn selected_mix<'a>(config: &Config, snapshot: &'a Snapshot) -> Result<&'a Mix, ResolveError> {
    match &config.mix_id {
        Some(id) => snapshot.mix(id).ok_or(ResolveError::MixUnavailable),
        None => mix_of_kind(snapshot, config.target_mix),
    }
}

/// The Wave Link mix whose name contains the kind's name, e.g. "Personal Mix".
pub fn mix_of_kind(snapshot: &Snapshot, kind: MixKind) -> Result<&Mix, ResolveError> {
    snapshot
        .mixes
        .iter()
        .find(|mix| kind.matches(&mix.name))
        .ok_or(ResolveError::MixNotFound(kind))
}

/// Channel of the foreground application.
///
/// The foreground window is authoritative: Wave Link's own `focusedAppChanged`
/// can arrive late and would point at the previous app. It is used when the
/// foreground app is unknown, for example for elevated windows, or when none
/// of its names matches a channel's apps and the report is current.
#[must_use]
pub fn focused_channel<'a>(snapshot: &'a Snapshot, focus: Focus<'_>) -> Option<&'a Channel> {
    let by_name = focus.app.and_then(|app| {
        snapshot.channels.iter().find(|channel| {
            channel
                .apps
                .iter()
                .any(|routed| app.is(&routed.id) || app.is(&routed.name))
        })
    });
    let wave_link = || {
        snapshot
            .focused_channel
            .as_deref()
            .and_then(|id| snapshot.channel(id))
    };
    match focus.app {
        Some(_) if by_name.is_some() => by_name,
        Some(_) if focus.wave_link_current => wave_link(),
        Some(_) => None,
        None => wave_link(),
    }
}

/// Lower-case application name without directory, `.exe`, trademark signs
/// and repeated spaces, as used to match applications:
/// `C:\Apps\Spotify.exe` → `spotify`, `The Sims™ 4` → `the sims 4`.
#[must_use]
pub fn normalize_app_name(name: &str) -> String {
    let file = name.rsplit(['\\', '/']).next().unwrap_or(name);
    let lower = file.trim().to_lowercase();
    let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
    stem.split(|c: char| c.is_whitespace())
        .map(|word| word.replace(['™', '®', '©'], ""))
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn channel_in_mix(channel: &Channel, mix: &Mix) -> Option<Resolved> {
    let entry = channel.mixes.iter().find(|entry| entry.mix_id == mix.id)?;
    Some(Resolved {
        target: Target::ChannelMix {
            channel: channel.id.clone(),
            mix: mix.id.clone(),
        },
        name: channel.name.clone(),
        icon: channel_icon(channel),
        level: entry.level,
        muted: entry.is_muted,
    })
}

fn resolved_mix(mix: &Mix) -> Resolved {
    Resolved {
        target: Target::Mix(mix.id.clone()),
        name: mix.name.clone(),
        icon: Icon::Speaker,
        level: mix.level,
        muted: mix.is_muted,
    }
}

fn channel_icon(channel: &Channel) -> Icon {
    channel
        .image
        .as_ref()
        .and_then(|image| image.img_data.clone())
        .map_or(Icon::Speaker, Icon::Png)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn snapshot() -> Snapshot {
        Snapshot {
            mixes: serde_json::from_value(json!([
                { "id": "p", "name": "Personal Mix", "level": 0.5 },
                { "id": "s", "name": "Stream Mix", "level": 0.8, "isMuted": true },
                { "id": "o", "name": "OBS MC Mix", "level": 0.9 }
            ]))
            .unwrap(),
            channels: serde_json::from_value(json!([{
                "id": "music", "name": "Music", "level": 0.9, "isMuted": false,
                "image": { "imgData": "iVBOR" },
                "apps": [{ "id": "C:\\Program Files\\Spotify\\Spotify.exe", "name": "Spotify" }],
                "mixes": [{ "id": "p", "level": 0.3 }, { "id": "s", "level": 0.6 }]
            }]))
            .unwrap(),
            output_devices: serde_json::from_value(json!([
                { "id": "xlr", "name": "Wave XLR", "outputs": [{ "id": "phones", "name": "Headphones", "level": 0.7 }] },
                { "id": "usb", "name": "Speakers", "outputs": [{ "id": "usb", "name": "Speakers", "level": 0.2 }] }
            ]))
            .unwrap(),
            main_output: serde_json::from_value(json!({ "outputDeviceId": "usb", "outputId": "usb" }))
                .unwrap(),
            ..Snapshot::default()
        }
    }

    fn config(scope: ControlScope) -> Config {
        Config {
            control_scope: scope,
            ..Config::default()
        }
    }

    fn focus(app: &ForegroundApp, wave_link_current: bool) -> Focus<'_> {
        Focus {
            app: Some(app),
            wave_link_current,
        }
    }

    fn output(device: &str, output: &str) -> OutputTarget {
        OutputTarget {
            device_id: device.to_owned(),
            output_id: output.to_owned(),
        }
    }

    #[test]
    fn app_names_are_normalized() {
        assert_eq!(normalize_app_name(r"C:\Apps\Spotify.EXE"), "spotify");
        assert_eq!(normalize_app_name("discord"), "discord");
        assert_eq!(normalize_app_name("/usr/bin/obs"), "obs");
        assert_eq!(normalize_app_name(" The Sims™  4 "), "the sims 4");
    }

    #[test]
    fn focus_mode_targets_the_foreground_apps_channel_in_the_mix() {
        let spotify = ForegroundApp::new([r"C:\Apps\Spotify.exe"]);
        let resolved = resolve(
            &config(ControlScope::Focus),
            &snapshot(),
            focus(&spotify, false),
        )
        .unwrap();
        assert_eq!(
            resolved,
            Resolved {
                target: Target::ChannelMix {
                    channel: "music".into(),
                    mix: "p".into()
                },
                name: "Music".into(),
                icon: Icon::Png("iVBOR".into()),
                level: 0.3,
                muted: false,
            }
        );
    }

    #[test]
    fn focus_mode_without_routed_app_has_no_target() {
        let notepad = ForegroundApp::new(["notepad.exe", "Editor"]);
        assert_eq!(
            resolve(
                &config(ControlScope::Focus),
                &snapshot(),
                focus(&notepad, false)
            ),
            Err(ResolveError::NoFocusedChannel)
        );
    }

    #[test]
    fn apps_match_by_description_or_product_name() {
        let mut state = snapshot();
        state.channels[0].apps[0].id = "Grand Theft Auto V".into();
        state.channels[0].apps[0].name = "Grand Theft Auto V".into();
        let gta = ForegroundApp::new([
            r"G:\Games\GTA5_Enhanced.exe",
            "Grand Theft Auto V Enhanced",
            "Grand Theft Auto V",
        ]);
        assert_eq!(
            gta.names(),
            [
                "gta5_enhanced",
                "grand theft auto v enhanced",
                "grand theft auto v"
            ]
        );
        assert!(resolve(&config(ControlScope::Focus), &state, focus(&gta, false)).is_ok());
    }

    #[test]
    fn a_current_wave_link_report_covers_unmatched_names() {
        let mut state = snapshot();
        state.focused_channel = Some("music".into());
        let player = ForegroundApp::new(["player.exe"]);
        assert!(resolve(&config(ControlScope::Focus), &state, focus(&player, true)).is_ok());
        // An older report is about the previous window.
        assert_eq!(
            resolve(&config(ControlScope::Focus), &state, focus(&player, false)),
            Err(ResolveError::NoFocusedChannel)
        );
    }

    #[test]
    fn a_name_match_wins_over_wave_links_report() {
        let mut state = snapshot();
        state.focused_channel = Some("gone".into());
        let spotify = ForegroundApp::new(["spotify.exe"]);
        assert!(resolve(&config(ControlScope::Focus), &state, focus(&spotify, true)).is_ok());
    }

    #[test]
    fn unknown_foreground_falls_back_to_wave_links_focus() {
        let mut state = snapshot();
        state.focused_channel = Some("music".into());
        assert!(resolve(&config(ControlScope::Focus), &state, Focus::default()).is_ok());
    }

    #[test]
    fn mix_mode_uses_the_selected_mix_or_the_kind() {
        let by_kind = resolve(&config(ControlScope::Mix), &snapshot(), Focus::default()).unwrap();
        assert_eq!(by_kind.target, Target::Mix("p".into()));
        let selected = Config {
            mix_id: Some("o".into()),
            ..config(ControlScope::Mix)
        };
        let by_id = resolve(&selected, &snapshot(), Focus::default()).unwrap();
        assert_eq!(
            (by_id.target, by_id.name.as_str()),
            (Target::Mix("o".into()), "OBS MC Mix")
        );
        let gone = Config {
            mix_id: Some("gone".into()),
            ..config(ControlScope::Mix)
        };
        assert_eq!(
            resolve(&gone, &snapshot(), Focus::default()),
            Err(ResolveError::MixUnavailable)
        );
    }

    #[test]
    fn channel_mode_changes_the_overall_level_or_one_mix() {
        let overall = Config {
            channel_id: Some("music".into()),
            ..config(ControlScope::Channel)
        };
        let resolved = resolve(&overall, &snapshot(), Focus::default()).unwrap();
        assert_eq!(
            (resolved.target, resolved.level),
            (Target::Channel("music".into()), 0.9)
        );

        let in_mix = Config {
            channel_level: ChannelLevel::Mix,
            mix_id: Some("s".into()),
            ..overall.clone()
        };
        assert_eq!(
            resolve(&in_mix, &snapshot(), Focus::default())
                .unwrap()
                .level,
            0.6
        );

        let not_routed = Config {
            mix_id: Some("o".into()),
            ..in_mix
        };
        assert_eq!(
            resolve(&not_routed, &snapshot(), Focus::default()),
            Err(ResolveError::ChannelNotInMix)
        );
        assert_eq!(
            resolve(
                &config(ControlScope::Channel),
                &snapshot(),
                Focus::default()
            ),
            Err(ResolveError::NoChannelSelected)
        );
    }

    #[test]
    fn device_mode_uses_the_selected_or_the_active_output() {
        let active = resolve(&config(ControlScope::Device), &snapshot(), Focus::default()).unwrap();
        assert_eq!(
            (active.target, active.name.as_str()),
            (Target::Output(output("usb", "usb")), "Speakers")
        );
        let fixed = Config {
            output: Some(output("xlr", "phones")),
            ..config(ControlScope::Device)
        };
        assert_eq!(
            resolve(&fixed, &snapshot(), Focus::default())
                .unwrap()
                .level,
            0.7
        );
        let gone = Config {
            output: Some(output("xlr", "gone")),
            ..config(ControlScope::Device)
        };
        assert_eq!(
            resolve(&gone, &snapshot(), Focus::default()),
            Err(ResolveError::OutputUnavailable)
        );
        let mut no_main = snapshot();
        no_main.main_output = None;
        assert_eq!(
            resolve(&config(ControlScope::Device), &no_main, Focus::default()),
            Err(ResolveError::NoActiveOutput)
        );
    }
}
