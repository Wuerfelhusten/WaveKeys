// Copyright (c) Modding Forge

//! Wave Link data as returned by `getMixes`, `getChannels` and `getOutputDevices`.
//!
//! Levels are normalized to `0.0..=1.0`. Optional fields default so that newer
//! Wave Link versions with extra or missing fields still parse.

use serde::{Deserialize, Serialize};

/// An output mix such as "Personal Mix" or "Stream Mix".
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mix {
    /// Wave Link ID.
    pub id: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Mix level.
    pub level: f32,
    /// Whether the mix is muted.
    #[serde(default)]
    pub is_muted: bool,
    /// Symbolic mix icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<Image>,
}

/// Icon data attached to a mix or channel.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Image {
    /// Base64-encoded PNG of an application icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub img_data: Option<String>,
    /// Symbolic icon name, for example `headphones`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// An input channel that applications are routed into.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    /// Wave Link ID.
    pub id: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Overall channel level, applied on top of the per-mix levels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<f32>,
    /// Overall channel mute.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_muted: Option<bool>,
    /// Channel artwork.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<Image>,
    /// Applications routed into this channel.
    #[serde(default)]
    pub apps: Vec<App>,
    /// Level and mute state of this channel in each mix.
    #[serde(default)]
    pub mixes: Vec<ChannelMix>,
}

/// An application routed into a channel.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct App {
    /// Usually the executable path or name.
    #[serde(default)]
    pub id: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
}

/// State of one channel within one mix.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelMix {
    /// ID of the mix.
    #[serde(alias = "id")]
    pub mix_id: String,
    /// Channel level in this mix.
    pub level: f32,
    /// Whether the channel is muted in this mix.
    #[serde(default)]
    pub is_muted: bool,
}

/// A physical or virtual output device, such as a headset.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputDevice {
    /// Wave Link ID.
    pub id: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Outputs of this device, each with its own level.
    #[serde(default)]
    pub outputs: Vec<Output>,
}

/// One output of an [`OutputDevice`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Output {
    /// ID within the device.
    pub id: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Output level.
    pub level: f32,
    /// Whether the output is muted.
    #[serde(default)]
    pub is_muted: bool,
}

impl OutputDevice {
    /// Display name of one output: the device name, plus the output name when
    /// the device has several outputs.
    #[must_use]
    pub fn output_label(&self, output: &Output) -> String {
        if self.outputs.len() > 1 && !output.name.is_empty() && output.name != self.name {
            format!("{}: {}", self.name, output.name)
        } else {
            self.name.clone()
        }
    }
}

/// The output Wave Link currently plays the Personal Mix on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MainOutput {
    /// Output device ID.
    pub output_device_id: String,
    /// Output ID within the device.
    pub output_id: String,
}
