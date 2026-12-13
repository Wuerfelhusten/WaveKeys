// Copyright (c) Modding Forge

use crate::{
    Channel, Client, MainOutput, Mix, Notification, Output, OutputDevice, Result,
    client::main_output,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use tracing::{debug, warn};

/// Local mirror of the Wave Link state that volume changes need.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    /// All mixes.
    pub mixes: Vec<Mix>,
    /// All channels.
    pub channels: Vec<Channel>,
    /// All output devices.
    pub output_devices: Vec<OutputDevice>,
    /// The output Wave Link currently uses.
    pub main_output: Option<MainOutput>,
    /// Channel Wave Link last reported as focused (`focusedAppChanged`).
    pub focused_channel: Option<String>,
    /// Whether a change notification arrived on this connection. Until then
    /// the snapshot may be stale, because not every Wave Link version sends them.
    pub receives_updates: bool,
}

/// Effect of [`Snapshot::apply`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applied {
    /// Levels, names or the device list changed.
    State,
    /// Only the Wave Link focus changed.
    Focus,
    /// The notification was not relevant.
    Ignored,
    /// The notification referred to unknown data; fetch a fresh snapshot.
    Stale,
}

impl Snapshot {
    /// Fetches mixes, channels and output devices.
    pub async fn fetch(client: &Client) -> Result<Self> {
        let (mixes, channels, (output_devices, main_output)) =
            tokio::try_join!(client.mixes(), client.channels(), client.output_devices())?;
        Ok(Self {
            mixes,
            channels,
            output_devices,
            main_output,
            focused_channel: None,
            receives_updates: false,
        })
    }

    /// Applies one notification.
    pub fn apply(&mut self, notification: &Notification) -> Applied {
        let params = &notification.params;
        let applied = match notification.method.as_str() {
            "focusedAppChanged" => {
                self.focused_channel = params
                    .pointer("/channel/id")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                return Applied::Focus;
            }
            "mixesChanged" => replace(&mut self.mixes, params, "mixes"),
            "channelsChanged" => replace(&mut self.channels, params, "channels"),
            "outputDevicesChanged" => {
                if let Some(main) = main_output(params) {
                    self.main_output = Some(main);
                }
                replace(&mut self.output_devices, params, "outputDevices")
            }
            "mixChanged" => patch(&mut self.mixes, params, |mix| &mix.id),
            "channelChanged" => patch(&mut self.channels, params, |channel| &channel.id),
            "outputDeviceChanged" => patch(&mut self.output_devices, params, |device| &device.id),
            // Level meters arrive many times a second.
            "levelMeterChanged" => return Applied::Ignored,
            method => {
                debug!(%method, "ignoring Wave Link notification");
                return Applied::Ignored;
            }
        };
        if applied == Applied::State {
            self.receives_updates = true;
        }
        applied
    }

    /// Mix by ID.
    #[must_use]
    pub fn mix(&self, id: &str) -> Option<&Mix> {
        self.mixes.iter().find(|mix| mix.id == id)
    }

    /// Channel by ID.
    #[must_use]
    pub fn channel(&self, id: &str) -> Option<&Channel> {
        self.channels.iter().find(|channel| channel.id == id)
    }

    /// Output device and output by their IDs.
    #[must_use]
    pub fn output(&self, device_id: &str, output_id: &str) -> Option<(&OutputDevice, &Output)> {
        let device = self
            .output_devices
            .iter()
            .find(|device| device.id == device_id)?;
        let output = device
            .outputs
            .iter()
            .find(|output| output.id == output_id)?;
        Some((device, output))
    }

    /// Records a level change this client made, so the next key press builds
    /// on it even before Wave Link confirms it.
    pub fn record_mix(&mut self, mix_id: &str, level: f32, muted: bool) {
        if let Some(mix) = self.mixes.iter_mut().find(|mix| mix.id == mix_id) {
            mix.level = level;
            mix.is_muted = muted;
        }
    }

    /// See [`Snapshot::record_mix`].
    pub fn record_channel(&mut self, channel_id: &str, level: f32, muted: bool) {
        if let Some(channel) = self
            .channels
            .iter_mut()
            .find(|channel| channel.id == channel_id)
        {
            channel.level = Some(level);
            channel.is_muted = Some(muted);
        }
    }

    /// See [`Snapshot::record_mix`].
    pub fn record_channel_mix(&mut self, channel_id: &str, mix_id: &str, level: f32, muted: bool) {
        let entry = self
            .channels
            .iter_mut()
            .find(|channel| channel.id == channel_id)
            .and_then(|channel| channel.mixes.iter_mut().find(|mix| mix.mix_id == mix_id));
        if let Some(entry) = entry {
            entry.level = level;
            entry.is_muted = muted;
        }
    }

    /// See [`Snapshot::record_mix`].
    pub fn record_output(&mut self, device_id: &str, output_id: &str, level: f32, muted: bool) {
        let output = self
            .output_devices
            .iter_mut()
            .find(|device| device.id == device_id)
            .and_then(|device| {
                device
                    .outputs
                    .iter_mut()
                    .find(|output| output.id == output_id)
            });
        if let Some(output) = output {
            output.level = level;
            output.is_muted = muted;
        }
    }
}

fn replace<T: DeserializeOwned>(items: &mut Vec<T>, params: &Value, key: &str) -> Applied {
    let Some(list) = params.get(key).and_then(Value::as_array) else {
        warn!(%key, "change notification without list");
        return Applied::Stale;
    };
    *items = list
        .iter()
        .filter_map(|item| serde_json::from_value(item.clone()).ok())
        .collect();
    Applied::State
}

/// Merges a partial update (`{ "id": ..., <changed fields> }`) into the item
/// with that ID.
fn patch<T: Serialize + DeserializeOwned>(
    items: &mut [T],
    params: &Value,
    id_of: impl Fn(&T) -> &String,
) -> Applied {
    let Some(id) = params.get("id").and_then(Value::as_str) else {
        return Applied::Stale;
    };
    let Some(item) = items.iter_mut().find(|item| id_of(item) == id) else {
        return Applied::Stale;
    };
    let Ok(mut merged) = serde_json::to_value(&*item) else {
        return Applied::Stale;
    };
    merge(&mut merged, params);
    match serde_json::from_value(merged) {
        Ok(updated) => {
            *item = updated;
            Applied::State
        }
        Err(error) => {
            warn!(%error, %id, "could not apply Wave Link update");
            Applied::Stale
        }
    }
}

/// Recursively merges `patch` into `target`. Lists of objects are merged by
/// their `id` or `mixId`; other values are replaced.
fn merge(target: &mut Value, patch: &Value) {
    match (target, patch) {
        (Value::Object(target), Value::Object(patch)) => {
            for (key, value) in patch {
                match target.get_mut(key) {
                    Some(existing) => merge(existing, value),
                    None => {
                        target.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        (Value::Array(target), Value::Array(patch))
            if patch.iter().all(|item| key_of(item).is_some()) =>
        {
            for item in patch {
                match target
                    .iter_mut()
                    .find(|existing| key_of(existing) == key_of(item))
                {
                    Some(existing) => merge(existing, item),
                    None => target.push(item.clone()),
                }
            }
        }
        (target, patch) => *target = patch.clone(),
    }
}

fn key_of(item: &Value) -> Option<&str> {
    item.get("mixId")
        .or_else(|| item.get("id"))
        .and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn snapshot() -> Snapshot {
        let mixes = json!([
            { "id": "personal", "name": "Personal Mix", "level": 0.5, "isMuted": false },
            { "id": "stream", "name": "Stream Mix", "level": 0.8 }
        ]);
        let channels = json!([{
            "id": "music", "name": "Music",
            "apps": [{ "id": "C:\\Spotify\\Spotify.exe", "name": "Spotify" }],
            "mixes": [
                { "mixId": "personal", "level": 0.3, "isMuted": false },
                { "mixId": "stream", "level": 0.6, "isMuted": true }
            ]
        }]);
        let devices = json!([{ "id": "xlr", "name": "Wave XLR", "outputs": [
            { "id": "phones", "name": "Headphones", "level": 0.7 },
            { "id": "line", "name": "Line Out", "level": 0.2 }
        ]}]);
        Snapshot {
            mixes: serde_json::from_value(mixes).unwrap(),
            channels: serde_json::from_value(channels).unwrap(),
            output_devices: serde_json::from_value(devices).unwrap(),
            ..Snapshot::default()
        }
    }

    fn notification(method: &str, params: Value) -> Notification {
        Notification {
            method: method.to_owned(),
            params,
        }
    }

    #[test]
    fn partial_mix_update_keeps_other_fields() {
        let mut state = snapshot();
        let applied = state.apply(&notification(
            "mixChanged",
            json!({ "id": "personal", "level": 0.9 }),
        ));
        assert_eq!(applied, Applied::State);
        let mix = state.mix("personal").unwrap();
        assert_eq!(mix.level, 0.9);
        assert_eq!(mix.name, "Personal Mix");
        assert!(state.receives_updates);
    }

    #[test]
    fn channel_update_merges_one_mix_by_id() {
        let mut state = snapshot();
        state.apply(&notification(
            "channelChanged",
            json!({ "id": "music", "mixes": [{ "mixId": "stream", "isMuted": false }] }),
        ));
        let channel = state.channel("music").unwrap();
        assert_eq!(channel.mixes[0].level, 0.3);
        assert_eq!(channel.mixes[1].level, 0.6);
        assert!(!channel.mixes[1].is_muted);
        assert_eq!(channel.apps.len(), 1);
    }

    #[test]
    fn output_update_merges_one_output_by_id() {
        let mut state = snapshot();
        state.apply(&notification(
            "outputDeviceChanged",
            json!({ "id": "xlr", "outputs": [{ "id": "line", "level": 0.4, "isMuted": true }] }),
        ));
        let (_, output) = state.output("xlr", "line").unwrap();
        assert_eq!(output.level, 0.4);
        assert!(output.is_muted);
        assert_eq!(state.output("xlr", "phones").unwrap().1.level, 0.7);
    }

    #[test]
    fn full_list_notification_replaces_the_list() {
        let mut state = snapshot();
        state.apply(&notification(
            "outputDevicesChanged",
            json!({ "mainOutput": {}, "outputDevices": [] }),
        ));
        assert_eq!(state.output_devices, Vec::new());
    }

    #[test]
    fn unknown_ids_mark_the_snapshot_stale() {
        let mut state = snapshot();
        let applied = state.apply(&notification(
            "mixChanged",
            json!({ "id": "new", "level": 1.0 }),
        ));
        assert_eq!(applied, Applied::Stale);
        assert!(!state.receives_updates);
    }

    #[test]
    fn focus_notification_sets_the_focused_channel() {
        let mut state = snapshot();
        let applied = state.apply(&notification(
            "focusedAppChanged",
            json!({ "id": "app", "name": "Spotify", "channel": { "id": "music" } }),
        ));
        assert_eq!(applied, Applied::Focus);
        assert_eq!(state.focused_channel.as_deref(), Some("music"));
    }

    #[test]
    fn recorded_changes_update_the_cache() {
        let mut state = snapshot();
        state.record_mix("stream", 0.1, true);
        state.record_channel_mix("music", "personal", 0.2, true);
        state.record_output("xlr", "phones", 0.3, true);
        assert_eq!(state.mix("stream").unwrap().level, 0.1);
        assert_eq!(state.channel("music").unwrap().mixes[0].level, 0.2);
        assert_eq!(state.output("xlr", "phones").unwrap().1.level, 0.3);
    }

    #[test]
    fn output_label_names_the_output_only_for_multi_output_devices() {
        let state = snapshot();
        let (device, output) = state.output("xlr", "phones").unwrap();
        assert_eq!(device.output_label(output), "Wave XLR: Headphones");
        let single = OutputDevice {
            id: "h".into(),
            name: "Headset".into(),
            outputs: vec![output.clone()],
        };
        assert_eq!(single.output_label(output), "Headset");
    }
}
