// Copyright (c) Modding Forge

//! Wave Link connection, state mirror and key handling on a dedicated thread.

use crate::platform::hook::Key;
use anyhow::Context as _;
use std::{
    iter,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, watch};
use tracing::{debug, info, warn};
use wavekeys_core::{
    Action, Change, Config, Feedback, Focus, ForegroundApp, OutputTarget, Target, target::resolve,
};
use wavelink::{Applied, Client, Notifications, Snapshot};

const KEY_QUEUE: usize = 64;
const RECONNECT_MIN: Duration = Duration::from_millis(500);
const RECONNECT_MAX: Duration = Duration::from_secs(10);
/// How much earlier than our own foreground event Wave Link's
/// `focusedAppChanged` may arrive and still be about the same window.
const FOCUS_SLACK: Duration = Duration::from_millis(500);

/// What the backend reports to the UI thread.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Connection state or the available mixes and outputs changed.
    Connection(Connection),
    /// A change was applied; show it in the overlay.
    Feedback(Feedback),
}

/// Connection state and what can be selected as target.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Connection {
    /// Whether Wave Link is connected.
    pub connected: bool,
    /// Mix IDs and names.
    pub mixes: Vec<(String, String)>,
    /// Channel IDs and names.
    pub channels: Vec<(String, String)>,
    /// Device outputs and display names.
    pub outputs: Vec<(OutputTarget, String)>,
}

/// Inputs of the backend, owned by the UI thread.
pub struct Handles {
    /// Media key presses.
    pub keys: mpsc::Sender<Key>,
    /// Current settings.
    pub config: watch::Sender<Config>,
    /// Application of the foreground window.
    pub foreground: watch::Sender<Option<ForegroundApp>>,
    /// Whether the user paused WaveKeys.
    pub paused: watch::Sender<bool>,
    /// Whether the keyboard hook should take over media keys.
    pub key_gate: Arc<AtomicBool>,
    /// Actions from the overlay (slider drag, icon click).
    pub actions: mpsc::UnboundedSender<Action>,
}

/// Starts the backend thread.
pub fn spawn(config: Config, events: mpsc::UnboundedSender<Event>) -> anyhow::Result<Handles> {
    let (keys_tx, keys) = mpsc::channel(KEY_QUEUE);
    let (actions_tx, actions) = mpsc::unbounded_channel();
    let (config_tx, config) = watch::channel(config);
    let (foreground_tx, foreground) = watch::channel(None);
    let (paused_tx, paused) = watch::channel(false);
    let key_gate = Arc::new(AtomicBool::new(false));
    let backend = Backend {
        config,
        foreground,
        paused,
        keys,
        actions,
        key_gate: Arc::clone(&key_gate),
        events,
        published: None,
        foreground_changed: None,
    };
    thread::Builder::new()
        .name("wave-link".to_owned())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("build the backend runtime");
            runtime.block_on(backend.run());
        })
        .context("start the backend thread")?;
    Ok(Handles {
        keys: keys_tx,
        actions: actions_tx,
        config: config_tx,
        foreground: foreground_tx,
        paused: paused_tx,
        key_gate,
    })
}

struct Backend {
    config: watch::Receiver<Config>,
    foreground: watch::Receiver<Option<ForegroundApp>>,
    paused: watch::Receiver<bool>,
    keys: mpsc::Receiver<Key>,
    actions: mpsc::UnboundedReceiver<Action>,
    key_gate: Arc<AtomicBool>,
    events: mpsc::UnboundedSender<Event>,
    published: Option<Connection>,
    /// When the foreground window last changed.
    foreground_changed: Option<Instant>,
}

/// A live connection with its state mirror.
struct Link {
    endpoint: String,
    client: Client,
    notifications: Notifications,
    snapshot: Snapshot,
    /// When Wave Link last reported the focused app.
    focus_reported: Option<Instant>,
}

/// Why [`Backend::serve`] returned.
enum Disconnect {
    /// The connection failed; reconnect with backoff.
    Lost,
    /// Connection settings changed; reconnect right away.
    Reconfigured,
    /// The UI thread is gone.
    Shutdown,
}

impl Backend {
    async fn run(mut self) {
        self.publish(None);
        let mut attempt = 0;
        loop {
            match self.connect().await {
                Ok(link) => {
                    log_connected(&link);
                    attempt = 0;
                    match self.serve(link).await {
                        Disconnect::Shutdown => return,
                        Disconnect::Reconfigured => {
                            info!("connection settings changed; reconnecting");
                            continue;
                        }
                        Disconnect::Lost => info!("lost the connection to Wave Link"),
                    }
                }
                // The first failure explains why the keys go to Windows;
                // the retries every few seconds are details.
                Err(error) if attempt == 0 => {
                    info!(%error, "Wave Link is not reachable; retrying in the background");
                }
                Err(error) => debug!(%error, attempt, "Wave Link is still not reachable"),
            }
            self.key_gate.store(false, Ordering::Relaxed);
            self.publish(None);
            let delay = RECONNECT_MIN
                .saturating_mul(2_u32.saturating_pow(attempt))
                .min(RECONNECT_MAX);
            attempt = attempt.saturating_add(1);
            tokio::select! {
                () = tokio::time::sleep(delay) => {}
                changed = self.config.changed() => if changed.is_err() { return },
            }
        }
    }

    async fn connect(&self) -> wavelink::Result<Link> {
        let (endpoint, timeout) = {
            let config = self.config.borrow();
            (
                config.endpoint.clone(),
                Duration::from_millis(config.rpc_timeout_ms),
            )
        };
        let endpoint = if endpoint == "auto" {
            wavelink::discover().await?
        } else {
            endpoint
        };
        debug!(%endpoint, "connecting to Wave Link");
        let started = Instant::now();
        let (client, notifications) = Client::connect(&endpoint, timeout).await?;
        let snapshot = Snapshot::fetch(&client).await?;
        debug!(
            elapsed_ms = started.elapsed().as_millis(),
            "Wave Link state fetched"
        );
        Ok(Link {
            endpoint,
            client,
            notifications,
            snapshot,
            focus_reported: None,
        })
    }

    async fn serve(&mut self, mut link: Link) -> Disconnect {
        let connection_settings = self.connection_settings();
        self.publish(Some(&link.snapshot));
        self.update_gate(Some(&link));
        loop {
            tokio::select! {
                notification = link.notifications.recv() => {
                    let Some(notification) = notification else { return Disconnect::Lost };
                    match link.snapshot.apply(&notification) {
                        Applied::State => self.publish(Some(&link.snapshot)),
                        Applied::Focus => {
                            link.focus_reported = Some(Instant::now());
                            debug!(channel = ?link.snapshot.focused_channel, "Wave Link focus");
                        }
                        Applied::Ignored => {}
                        Applied::Stale => {
                            debug!("Wave Link reported a change without details; refreshing");
                            if link.refresh().await.is_err() {
                                return Disconnect::Lost;
                            }
                            self.publish(Some(&link.snapshot));
                        }
                    }
                }
                key = self.keys.recv() => {
                    let Some(key) = key else { return Disconnect::Shutdown };
                    let actions = coalesce(key, &mut self.keys);
                    debug!(?key, ?actions, "media key");
                    if let Err(disconnect) = self.perform_all(&mut link, actions).await {
                        return disconnect;
                    }
                }
                action = self.actions.recv() => {
                    let Some(action) = action else { return Disconnect::Shutdown };
                    let pending = iter::from_fn(|| self.actions.try_recv().ok());
                    let actions = squash_sets(iter::once(action).chain(pending));
                    if let Err(disconnect) = self.perform_all(&mut link, actions).await {
                        return disconnect;
                    }
                }
                changed = self.config.changed() => {
                    if changed.is_err() {
                        return Disconnect::Shutdown;
                    }
                    if self.connection_settings() != connection_settings {
                        return Disconnect::Reconfigured;
                    }
                }
                changed = self.foreground.changed() => {
                    if changed.is_err() {
                        return Disconnect::Shutdown;
                    }
                    self.foreground_changed = Some(Instant::now());
                    debug!(
                        names = ?self.foreground.borrow().as_ref().map(ForegroundApp::names),
                        "foreground app"
                    );
                }
                changed = self.paused.changed() => {
                    if changed.is_err() {
                        return Disconnect::Shutdown;
                    }
                    info!(paused = *self.paused.borrow(), "media keys paused from the tray");
                }
            }
            self.update_gate(Some(&link));
        }
    }

    /// Performs `actions` in order; a failed request ends the connection or
    /// refreshes the mirror.
    async fn perform_all(&self, link: &mut Link, actions: Vec<Action>) -> Result<(), Disconnect> {
        for action in actions {
            if let Err(error) = self.perform(link, action).await {
                warn!(%error, ?action, "could not change the volume");
                if is_transport(&error) {
                    return Err(Disconnect::Lost);
                }
                // A rejected request may mean the mirror is outdated.
                if link.refresh().await.is_err() {
                    return Err(Disconnect::Lost);
                }
            }
        }
        Ok(())
    }

    async fn perform(&self, link: &mut Link, action: Action) -> wavelink::Result<()> {
        // Without change notifications the mirror may be outdated.
        if !link.snapshot.receives_updates {
            link.refresh().await?;
        }
        let config = self.config.borrow().clone();
        let foreground = self.foreground.borrow().clone();
        let focus = self.focus(link, foreground.as_ref());
        let resolved = match resolve(&config, &link.snapshot, focus) {
            Ok(resolved) => resolved,
            Err(reason) => {
                debug!(%reason, ?action, "key press has no target");
                return Ok(());
            }
        };
        let change = action.plan(config.step_percent, &resolved);
        debug!(
            ?action,
            target = ?resolved.target,
            name = %resolved.name,
            from = resolved.level,
            to = change.level,
            muted = change.muted,
            "changing volume"
        );
        link.apply(&change).await?;
        if config.overlay.enabled {
            let feedback = Feedback::of(&resolved, &change);
            let _ = self.events.send(Event::Feedback(feedback));
        }
        Ok(())
    }

    /// Lets the hook take over media keys only when a key press would change
    /// something; otherwise Windows keeps handling them.
    fn update_gate(&self, link: Option<&Link>) {
        let foreground = self.foreground.borrow();
        let target = link.map(|link| {
            let focus = self.focus(link, foreground.as_ref());
            resolve(&self.config.borrow(), &link.snapshot, focus)
        });
        let enabled = !*self.paused.borrow() && matches!(target, Some(Ok(_)));
        if self.key_gate.swap(enabled, Ordering::Relaxed) != enabled {
            match &target {
                _ if *self.paused.borrow() => debug!("media keys go to Windows: paused"),
                None => debug!("media keys go to Windows: not connected"),
                Some(Err(reason)) => debug!(%reason, "media keys go to Windows"),
                Some(Ok(resolved)) => debug!(name = %resolved.name, "media keys go to Wave Link"),
            }
        }
    }

    /// Sends the connection state if it changed since the last report.
    fn publish(&mut self, snapshot: Option<&Snapshot>) {
        let connection = snapshot.map_or_else(Connection::default, |snapshot| Connection {
            connected: true,
            mixes: snapshot
                .mixes
                .iter()
                .map(|mix| (mix.id.clone(), mix.name.clone()))
                .collect(),
            channels: snapshot
                .channels
                .iter()
                .map(|channel| (channel.id.clone(), channel.name.clone()))
                .collect(),
            outputs: snapshot
                .output_devices
                .iter()
                .flat_map(|device| {
                    device.outputs.iter().map(move |output| {
                        let target = OutputTarget {
                            device_id: device.id.clone(),
                            output_id: output.id.clone(),
                        };
                        (target, device.output_label(output))
                    })
                })
                .collect(),
        });
        if self.published.as_ref() != Some(&connection) {
            self.published = Some(connection.clone());
            let _ = self.events.send(Event::Connection(connection));
        }
    }

    /// The focus as Wave Link and the foreground window report it.
    fn focus<'a>(&self, link: &Link, app: Option<&'a ForegroundApp>) -> Focus<'a> {
        // Our event and Wave Link's react to the same switch, in either order.
        let wave_link_current = match (link.focus_reported, self.foreground_changed) {
            (Some(reported), Some(changed)) => reported + FOCUS_SLACK >= changed,
            (Some(_), None) => true,
            (None, _) => false,
        };
        Focus {
            app,
            wave_link_current,
        }
    }

    fn connection_settings(&self) -> (String, u64) {
        let config = self.config.borrow();
        (config.endpoint.clone(), config.rpc_timeout_ms)
    }
}

impl Link {
    /// Fetches a fresh snapshot, keeping what only notifications provide.
    async fn refresh(&mut self) -> wavelink::Result<()> {
        let mut fresh = Snapshot::fetch(&self.client).await?;
        fresh.focused_channel = self.snapshot.focused_channel.take();
        fresh.receives_updates = self.snapshot.receives_updates;
        self.snapshot = fresh;
        Ok(())
    }

    async fn apply(&mut self, change: &Change) -> wavelink::Result<()> {
        let Change {
            target,
            level,
            muted,
        } = change;
        match target {
            Target::Mix(id) => {
                self.client.set_mix(id, *level, *muted).await?;
                self.snapshot.record_mix(id, *level, *muted);
            }
            Target::Channel(id) => {
                self.client.set_channel(id, *level, *muted).await?;
                self.snapshot.record_channel(id, *level, *muted);
            }
            Target::ChannelMix { channel, mix } => {
                self.client
                    .set_channel_mix(channel, mix, *level, *muted)
                    .await?;
                self.snapshot
                    .record_channel_mix(channel, mix, *level, *muted);
            }
            Target::Output(output) => {
                self.client
                    .set_output(&output.device_id, &output.output_id, *level, *muted)
                    .await?;
                self.snapshot
                    .record_output(&output.device_id, &output.output_id, *level, *muted);
            }
        }
        Ok(())
    }
}

fn is_transport(error: &wavelink::Error) -> bool {
    matches!(
        error,
        wavelink::Error::Closed | wavelink::Error::WebSocket(_) | wavelink::Error::Timeout(_)
    )
}

/// Keeps only the last of consecutive `Set` actions: while dragging, only the
/// latest slider position matters.
fn squash_sets(actions: impl Iterator<Item = Action>) -> Vec<Action> {
    let mut squashed: Vec<Action> = Vec::new();
    for action in actions {
        if let (Action::Set(_), Some(Action::Set(_))) = (action, squashed.last()) {
            squashed.pop();
        }
        squashed.push(action);
    }
    squashed
}

/// Turns `first` and all queued key presses into actions. Consecutive volume
/// steps are summed so that a held key causes one request per batch.
fn coalesce(first: Key, queue: &mut mpsc::Receiver<Key>) -> Vec<Action> {
    let mut actions = Vec::new();
    let mut steps = 0;
    for key in iter::once(first).chain(iter::from_fn(|| queue.try_recv().ok())) {
        match key {
            Key::VolumeUp => steps += 1,
            Key::VolumeDown => steps -= 1,
            Key::Mute => {
                if steps != 0 {
                    actions.push(Action::Step(steps));
                    steps = 0;
                }
                actions.push(Action::ToggleMute);
            }
        }
    }
    if steps != 0 {
        actions.push(Action::Step(steps));
    }
    actions
}

/// One line per connection with what Wave Link reported, to explain later
/// choices of targets.
fn log_connected(link: &Link) {
    let snapshot = &link.snapshot;
    info!(
        endpoint = %link.endpoint,
        mixes = snapshot.mixes.len(),
        channels = snapshot.channels.len(),
        outputs = snapshot
            .output_devices
            .iter()
            .map(|device| device.outputs.len())
            .sum::<usize>(),
        notifications = snapshot.receives_updates,
        "connected to Wave Link"
    );
    debug!(
        mixes = ?snapshot.mixes.iter().map(|mix| &mix.name).collect::<Vec<_>>(),
        channels = ?snapshot.channels.iter().map(|channel| &channel.name).collect::<Vec<_>>(),
        main_output = ?snapshot.main_output,
        "Wave Link state"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queued(keys: &[Key]) -> mpsc::Receiver<Key> {
        let (sender, receiver) = mpsc::channel(16);
        for key in keys {
            sender.try_send(*key).unwrap();
        }
        receiver
    }

    #[test]
    fn queued_steps_are_summed() {
        let mut queue = queued(&[Key::VolumeUp, Key::VolumeUp, Key::VolumeDown]);
        assert_eq!(coalesce(Key::VolumeUp, &mut queue), [Action::Step(2)]);
    }

    #[test]
    fn mute_keeps_its_position() {
        let mut queue = queued(&[Key::Mute, Key::VolumeDown]);
        assert_eq!(
            coalesce(Key::VolumeUp, &mut queue),
            [Action::Step(1), Action::ToggleMute, Action::Step(-1)]
        );
    }

    #[test]
    fn only_the_last_of_consecutive_sets_is_kept() {
        let actions = [
            Action::Set(0.1),
            Action::Set(0.2),
            Action::ToggleMute,
            Action::Set(0.3),
            Action::Set(0.4),
        ];
        assert_eq!(
            squash_sets(actions.into_iter()),
            [Action::Set(0.2), Action::ToggleMute, Action::Set(0.4)]
        );
    }

    #[test]
    fn opposite_steps_cancel_out() {
        let mut queue = queued(&[Key::VolumeDown]);
        assert_eq!(coalesce(Key::VolumeUp, &mut queue), []);
    }
}
