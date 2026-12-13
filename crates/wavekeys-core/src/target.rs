// Copyright (c) Modding Forge

//! Which Wave Link mixes, channels or outputs a key press changes.

use crate::{Config, ControlScope, MixKind, OutputTarget};
use tracing::warn;
use wavelink::{Channel, Mix, Snapshot};

/// Something whose level and mute state can be set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A whole mix.
    Mix(String),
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
    /// The WaveKeys icon.
    #[default]
    App,
    /// A symbolic Wave Link icon such as `headphones` or `stream`.
    Named(String),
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
    /// The focused application is not routed into a Wave Link channel.
    #[error("the focused application has no Wave Link channel")]
    NoFocusedChannel,
    /// Wave Link has no mix of this kind.
    #[error("Wave Link has no {}", .0.label())]
    MixNotFound(MixKind),
    /// None of the selected mixes or outputs exists.
    #[error("none of the selected mixes or devices are available")]
    NothingAvailable,
}

/// Resolves what a key press changes.
///
/// `foreground_app` is the normalized executable name of the foreground window
/// (see [`normalize_app_name`]), if known.
pub fn resolve(
    config: &Config,
    snapshot: &Snapshot,
    foreground_app: Option<&str>,
) -> Result<Vec<Resolved>, ResolveError> {
    match config.control_scope {
        ControlScope::Focus => {
            let mix = mix_of_kind(snapshot, config.target_mix)?;
            let channel =
                focused_channel(snapshot, foreground_app).ok_or(ResolveError::NoFocusedChannel)?;
            let state = channel
                .mixes
                .iter()
                .find(|entry| entry.mix_id == mix.id)
                .ok_or(ResolveError::NoFocusedChannel)?;
            Ok(vec![Resolved {
                target: Target::ChannelMix {
                    channel: channel.id.clone(),
                    mix: mix.id.clone(),
                },
                name: channel.name.clone(),
                icon: channel_icon(channel),
                level: state.level,
                muted: state.is_muted,
            }])
        }
        ControlScope::Global if !config.has_explicit_targets() => Ok(vec![resolved_mix(
            mix_of_kind(snapshot, config.target_mix)?,
        )]),
        ControlScope::Global => {
            let mixes = config.target_mix_ids.iter().filter_map(|id| {
                let mix = snapshot.mix(id);
                if mix.is_none() {
                    warn!(mix_id = %id, "selected mix is not available, skipping");
                }
                mix.map(resolved_mix)
            });
            let outputs = config.target_outputs.iter().filter_map(|selected| {
                let Some((device, output)) =
                    snapshot.output(&selected.device_id, &selected.output_id)
                else {
                    warn!(device_id = %selected.device_id, output_id = %selected.output_id,
                        "selected output is not available, skipping");
                    return None;
                };
                Some(Resolved {
                    target: Target::Output(selected.clone()),
                    name: device.output_label(output),
                    icon: Icon::Named("headphones".to_owned()),
                    level: output.level,
                    muted: output.is_muted,
                })
            });
            let resolved: Vec<_> = mixes.chain(outputs).collect();
            if resolved.is_empty() {
                Err(ResolveError::NothingAvailable)
            } else {
                Ok(resolved)
            }
        }
    }
}

/// The Wave Link mix whose name contains the kind's name, e.g. "Personal Mix".
pub fn mix_of_kind(snapshot: &Snapshot, kind: MixKind) -> Result<&Mix, ResolveError> {
    snapshot
        .mixes
        .iter()
        .find(|mix| mix.name.to_ascii_lowercase().contains(kind.name_hint()))
        .ok_or(ResolveError::MixNotFound(kind))
}

/// Channel of the foreground application.
///
/// The foreground window is authoritative: Wave Link's own `focusedAppChanged`
/// can arrive late and would point at the previous app. It is only used when
/// the foreground executable is unknown, for example for elevated windows.
#[must_use]
pub fn focused_channel<'a>(
    snapshot: &'a Snapshot,
    foreground_app: Option<&str>,
) -> Option<&'a Channel> {
    match foreground_app {
        Some(app) => snapshot.channels.iter().find(|channel| {
            channel.apps.iter().any(|routed| {
                [&routed.id, &routed.name]
                    .into_iter()
                    .any(|name| !name.is_empty() && normalize_app_name(name) == app)
            })
        }),
        None => snapshot
            .focused_channel
            .as_deref()
            .and_then(|id| snapshot.channel(id)),
    }
}

/// Lower-case executable name without directory and `.exe`, as used to match
/// applications: `C:\Apps\Spotify.exe` → `spotify`.
#[must_use]
pub fn normalize_app_name(name: &str) -> String {
    let file = name.rsplit(['\\', '/']).next().unwrap_or(name);
    let lower = file.to_ascii_lowercase();
    lower.strip_suffix(".exe").unwrap_or(&lower).to_owned()
}

fn resolved_mix(mix: &Mix) -> Resolved {
    Resolved {
        target: Target::Mix(mix.id.clone()),
        name: mix.name.clone(),
        icon: mix
            .image
            .as_ref()
            .and_then(|image| image.name.clone())
            .map_or(Icon::App, Icon::Named),
        level: mix.level,
        muted: mix.is_muted,
    }
}

fn channel_icon(channel: &Channel) -> Icon {
    channel
        .image
        .as_ref()
        .and_then(|image| image.img_data.clone())
        .map_or(Icon::App, Icon::Png)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn snapshot() -> Snapshot {
        Snapshot {
            mixes: serde_json::from_value(json!([
                { "id": "p", "name": "Personal Mix", "level": 0.5, "image": { "name": "headphones" } },
                { "id": "s", "name": "Stream Mix", "level": 0.8, "isMuted": true }
            ]))
            .unwrap(),
            channels: serde_json::from_value(json!([{
                "id": "music", "name": "Music", "image": { "imgData": "iVBOR" },
                "apps": [{ "id": "C:\\Program Files\\Spotify\\Spotify.exe", "name": "Spotify" }],
                "mixes": [{ "mixId": "p", "level": 0.3 }, { "mixId": "s", "level": 0.6 }]
            }]))
            .unwrap(),
            output_devices: serde_json::from_value(json!([{ "id": "xlr", "name": "Wave XLR",
                "outputs": [{ "id": "phones", "name": "Headphones", "level": 0.7 }] }]))
            .unwrap(),
            ..Snapshot::default()
        }
    }

    fn global(mix_ids: &[&str], outputs: &[(&str, &str)]) -> Config {
        Config {
            control_scope: ControlScope::Global,
            target_mix_ids: mix_ids.iter().map(ToString::to_string).collect(),
            target_outputs: outputs
                .iter()
                .map(|(device, output)| OutputTarget {
                    device_id: (*device).to_owned(),
                    output_id: (*output).to_owned(),
                })
                .collect(),
            ..Config::default()
        }
    }

    #[test]
    fn app_names_are_normalized() {
        assert_eq!(normalize_app_name(r"C:\Apps\Spotify.EXE"), "spotify");
        assert_eq!(normalize_app_name("discord"), "discord");
        assert_eq!(normalize_app_name("/usr/bin/obs"), "obs");
    }

    #[test]
    fn focus_mode_targets_the_foreground_apps_channel_in_the_selected_mix() {
        let resolved = resolve(&Config::default(), &snapshot(), Some("spotify")).unwrap();
        assert_eq!(
            resolved,
            [Resolved {
                target: Target::ChannelMix {
                    channel: "music".into(),
                    mix: "p".into()
                },
                name: "Music".into(),
                icon: Icon::Png("iVBOR".into()),
                level: 0.3,
                muted: false,
            }]
        );
    }

    #[test]
    fn focus_mode_without_routed_app_has_no_target() {
        assert_eq!(
            resolve(&Config::default(), &snapshot(), Some("notepad")),
            Err(ResolveError::NoFocusedChannel)
        );
    }

    #[test]
    fn unknown_foreground_falls_back_to_wave_links_focus() {
        let mut state = snapshot();
        state.focused_channel = Some("music".into());
        assert!(resolve(&Config::default(), &state, None).is_ok());
    }

    #[test]
    fn global_mode_without_selection_uses_the_mix_kind() {
        let config = Config {
            control_scope: ControlScope::Global,
            target_mix: MixKind::Stream,
            ..Config::default()
        };
        let resolved = resolve(&config, &snapshot(), None).unwrap();
        assert_eq!(resolved[0].target, Target::Mix("s".into()));
        assert!(resolved[0].muted);
        assert_eq!(
            resolve(
                &Config {
                    target_mix: MixKind::Chat,
                    ..config
                },
                &snapshot(),
                None
            ),
            Err(ResolveError::MixNotFound(MixKind::Chat))
        );
    }

    #[test]
    fn global_selection_keeps_order_and_skips_missing_targets() {
        let config = global(&["gone", "s", "p"], &[("xlr", "phones"), ("xlr", "gone")]);
        let resolved = resolve(&config, &snapshot(), None).unwrap();
        let targets: Vec<_> = resolved.iter().map(|r| r.target.clone()).collect();
        assert_eq!(
            targets,
            [
                Target::Mix("s".into()),
                Target::Mix("p".into()),
                Target::Output(OutputTarget {
                    device_id: "xlr".into(),
                    output_id: "phones".into()
                }),
            ]
        );
        assert_eq!(resolved[1].icon, Icon::Named("headphones".into()));
        assert_eq!(resolved[2].name, "Wave XLR");
    }

    #[test]
    fn global_selection_with_nothing_available_is_an_error() {
        let config = global(&["gone"], &[("gone", "gone")]);
        assert_eq!(
            resolve(&config, &snapshot(), None),
            Err(ResolveError::NothingAvailable)
        );
    }
}
