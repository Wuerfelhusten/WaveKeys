// Copyright (c) Modding Forge

use crate::{Channel, Error, MainOutput, Mix, OutputDevice, Result};
use futures_util::{
    SinkExt, StreamExt,
    stream::{SplitSink, SplitStream},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::{
    net::TcpStream,
    sync::{Mutex as AsyncMutex, mpsc, oneshot},
    task::JoinHandle,
    time::timeout,
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async,
    tungstenite::{Message, client::IntoClientRequest, http::HeaderValue, http::header::ORIGIN},
};
use tracing::{debug, trace, warn};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
type Reply = std::result::Result<Value, RpcFailure>;
type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Reply>>>>;

/// A server-initiated message, such as `mixChanged`.
#[derive(Clone, Debug, PartialEq)]
pub struct Notification {
    /// Notification method name.
    pub method: String,
    /// Notification payload.
    pub params: Value,
}

/// Notifications of one connection. Yields `None` once the connection closes.
pub type Notifications = mpsc::UnboundedReceiver<Notification>;

/// One connection to Wave Link. Cheap to clone; requests may run concurrently.
#[derive(Clone, Debug)]
pub struct Client {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    sink: AsyncMutex<SplitSink<Socket, Message>>,
    pending: Pending,
    next_id: AtomicU64,
    timeout: Duration,
    reader: JoinHandle<()>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

#[derive(Debug, Deserialize)]
struct RpcFailure {
    #[serde(default)]
    code: i64,
    #[serde(default)]
    message: String,
}

#[derive(Deserialize)]
struct Incoming {
    id: Option<u64>,
    method: Option<String>,
    #[serde(default)]
    params: Value,
    result: Option<Value>,
    error: Option<RpcFailure>,
}

#[derive(Deserialize)]
struct ApplicationInfo {
    #[serde(rename = "appID")]
    app_id: String,
}

impl Client {
    /// Connects to `endpoint`, verifies that it is Wave Link and subscribes to
    /// focus changes. `timeout` applies to the connection and every request.
    pub async fn connect(endpoint: &str, timeout: Duration) -> Result<(Self, Notifications)> {
        let socket = tokio::time::timeout(timeout, open(endpoint))
            .await
            .map_err(|_| Error::Timeout(timeout))??;
        let (sink, stream) = socket.split();
        let pending = Pending::default();
        let (notifications_tx, notifications) = mpsc::unbounded_channel();
        let reader = tokio::spawn(read_loop(stream, Arc::clone(&pending), notifications_tx));
        let client = Self {
            inner: Arc::new(Inner {
                sink: AsyncMutex::new(sink),
                pending,
                next_id: AtomicU64::new(1),
                timeout,
                reader,
            }),
        };
        let info: ApplicationInfo = client.request("getApplicationInfo", Value::Null).await?;
        if info.app_id != "EWL" {
            return Err(Error::NotWaveLink);
        }
        client
            .call(
                "setSubscription",
                json!({ "focusedAppChanged": { "isEnabled": true } }),
            )
            .await?;
        Ok((client, notifications))
    }

    /// Sends a JSON-RPC request and returns its `result`.
    pub async fn call(&self, method: &str, params: Value) -> Result<Value> {
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let (reply_tx, reply) = oneshot::channel();
        lock(&self.inner.pending).insert(id, reply_tx);
        let request = json!({ "id": id, "jsonrpc": "2.0", "method": method, "params": params });
        trace!(%method, id, "Wave Link request");
        let sent = self
            .inner
            .sink
            .lock()
            .await
            .send(Message::text(request.to_string()))
            .await;
        if let Err(error) = sent {
            lock(&self.inner.pending).remove(&id);
            return Err(error.into());
        }
        match timeout(self.inner.timeout, reply).await {
            Ok(Ok(Ok(result))) => Ok(result),
            Ok(Ok(Err(failure))) => Err(Error::Rpc {
                method: method.to_owned(),
                code: failure.code,
                message: failure.message,
            }),
            Ok(Err(_)) => Err(Error::Closed),
            Err(_) => {
                lock(&self.inner.pending).remove(&id);
                Err(Error::Timeout(self.inner.timeout))
            }
        }
    }

    /// Sends a request and deserializes its result.
    pub async fn request<T: DeserializeOwned>(&self, method: &str, params: Value) -> Result<T> {
        let result = self.call(method, params).await?;
        serde_json::from_value(result)
            .map_err(|error| Error::Protocol(format!("{method}: {error}")))
    }

    /// All mixes.
    pub async fn mixes(&self) -> Result<Vec<Mix>> {
        list(&self.call("getMixes", Value::Null).await?, "mixes")
    }

    /// All channels with their routed applications and per-mix levels.
    pub async fn channels(&self) -> Result<Vec<Channel>> {
        list(&self.call("getChannels", Value::Null).await?, "channels")
    }

    /// All output devices and the output Wave Link currently uses.
    pub async fn output_devices(&self) -> Result<(Vec<OutputDevice>, Option<MainOutput>)> {
        let response = self.call("getOutputDevices", Value::Null).await?;
        Ok((list(&response, "outputDevices")?, main_output(&response)))
    }

    /// Sets the overall level and mute state of a channel.
    pub async fn set_channel(&self, channel_id: &str, level: f32, muted: bool) -> Result<()> {
        self.call("setChannel", set_channel_params(channel_id, level, muted))
            .await
            .map(drop)
    }

    /// Sets the level and mute state of a whole mix.
    pub async fn set_mix(&self, mix_id: &str, level: f32, muted: bool) -> Result<()> {
        self.call("setMix", set_mix_params(mix_id, level, muted))
            .await
            .map(drop)
    }

    /// Sets the level and mute state of one channel within one mix.
    pub async fn set_channel_mix(
        &self,
        channel_id: &str,
        mix_id: &str,
        level: f32,
        muted: bool,
    ) -> Result<()> {
        self.call(
            "setChannel",
            set_channel_mix_params(channel_id, mix_id, level, muted),
        )
        .await
        .map(drop)
    }

    /// Sets the level and mute state of one output of an output device.
    pub async fn set_output(
        &self,
        device_id: &str,
        output_id: &str,
        level: f32,
        muted: bool,
    ) -> Result<()> {
        self.call(
            "setOutputDevice",
            set_output_params(device_id, output_id, level, muted),
        )
        .await
        .map(drop)
    }
}

/// Opens a WebSocket with the `Origin` header the official plugin sends.
pub(crate) async fn open(endpoint: &str) -> Result<Socket> {
    let mut request = endpoint.into_client_request()?;
    request
        .headers_mut()
        .insert(ORIGIN, HeaderValue::from_static("streamdeck://"));
    let (socket, _) = connect_async(request).await?;
    Ok(socket)
}

async fn read_loop(
    mut stream: SplitStream<Socket>,
    pending: Pending,
    notifications: mpsc::UnboundedSender<Notification>,
) {
    while let Some(frame) = stream.next().await {
        let text = match frame {
            Ok(Message::Text(text)) => text,
            Ok(Message::Close(_)) => break,
            Ok(_) => continue,
            Err(error) => {
                debug!(%error, "Wave Link connection lost");
                break;
            }
        };
        let message: Incoming = match serde_json::from_str(text.as_str()) {
            Ok(message) => message,
            Err(error) => {
                warn!(%error, "ignoring malformed Wave Link message");
                continue;
            }
        };
        if let Some(id) = message.id {
            if let Some(reply) = lock(&pending).remove(&id) {
                let _ = reply.send(match message.error {
                    Some(failure) => Err(failure),
                    None => Ok(message.result.unwrap_or_default()),
                });
            }
        } else if let Some(method) = message.method {
            trace!(%method, "Wave Link notification");
            let _ = notifications.send(Notification {
                method,
                params: message.params,
            });
        }
    }
    // Dropping the reply senders fails all pending requests with `Error::Closed`.
    lock(&pending).clear();
}

/// Parses `response[key]` as a list, skipping (and logging) malformed entries.
fn list<T: DeserializeOwned>(response: &Value, key: &str) -> Result<Vec<T>> {
    let items = response
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| Error::Protocol(format!("response has no `{key}` list")))?;
    Ok(items
        .iter()
        .filter_map(|item| {
            serde_json::from_value(item.clone())
                .inspect_err(|error| warn!(%error, %key, "skipping malformed Wave Link entry"))
                .ok()
        })
        .collect())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn set_mix_params(mix_id: &str, level: f32, muted: bool) -> Value {
    // Wave Link 3 needs `mixId` for level changes; the official plugin sends both.
    json!({ "id": mix_id, "mixId": mix_id, "isMuted": muted, "level": level })
}

/// `mainOutput` of a `getOutputDevices` result or `outputDevicesChanged` notification.
pub(crate) fn main_output(response: &Value) -> Option<MainOutput> {
    serde_json::from_value(response.get("mainOutput")?.clone()).ok()
}

fn set_channel_params(channel_id: &str, level: f32, muted: bool) -> Value {
    json!({ "id": channel_id, "isMuted": muted, "level": level })
}

fn set_channel_mix_params(channel_id: &str, mix_id: &str, level: f32, muted: bool) -> Value {
    json!({ "id": channel_id, "mixes": [{ "id": mix_id, "isMuted": muted, "level": level }] })
}

fn set_output_params(device_id: &str, output_id: &str, level: f32, muted: bool) -> Value {
    json!({
        "outputDevice": {
            "id": device_id,
            "outputs": [{ "id": output_id, "isMuted": muted, "level": level }]
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;
    use tokio_tungstenite::accept_async;

    #[test]
    fn set_requests_match_the_protocol() {
        assert_eq!(
            set_mix_params("m", 0.5, false),
            json!({ "id": "m", "mixId": "m", "isMuted": false, "level": 0.5 })
        );
        assert_eq!(
            set_channel_params("c", 0.5, false),
            json!({ "id": "c", "isMuted": false, "level": 0.5 })
        );
        assert_eq!(
            set_channel_mix_params("c", "m", 0.25, true),
            json!({ "id": "c", "mixes": [{ "id": "m", "isMuted": true, "level": 0.25 }] })
        );
        assert_eq!(
            set_output_params("d", "o", 0.75, false),
            json!({ "outputDevice": { "id": "d", "outputs": [
                { "id": "o", "isMuted": false, "level": 0.75 }
            ]}})
        );
    }

    #[test]
    fn malformed_list_entries_are_skipped() {
        let response = json!({ "mixes": [
            { "id": "a", "name": "Personal", "level": 0.5 },
            { "id": "broken" }
        ]});
        let mixes: Vec<Mix> = list(&response, "mixes").unwrap();
        assert_eq!(mixes.len(), 1);
        assert!(list::<Mix>(&json!({}), "mixes").is_err());
    }

    /// Minimal fake Wave Link: answers the handshake, then replies to every
    /// request with `{ "ok": <method> }` after sending one notification.
    async fn fake_wave_link() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = accept_async(stream).await.unwrap();
            while let Some(Ok(Message::Text(text))) = socket.next().await {
                let request: Value = serde_json::from_str(text.as_str()).unwrap();
                let method = request["method"].as_str().unwrap().to_owned();
                let result = match method.as_str() {
                    "getApplicationInfo" => json!({ "appID": "EWL", "interfaceRevision": 1 }),
                    "fail" => {
                        let error = json!({ "id": request["id"], "jsonrpc": "2.0",
                            "error": { "code": -32601, "message": "Method not found" } });
                        socket.send(Message::text(error.to_string())).await.unwrap();
                        continue;
                    }
                    _ => json!({ "ok": method }),
                };
                let notification =
                    json!({ "jsonrpc": "2.0", "method": "mixChanged", "params": { "id": "a" } });
                socket
                    .send(Message::text(notification.to_string()))
                    .await
                    .unwrap();
                let response = json!({ "id": request["id"], "jsonrpc": "2.0", "result": result });
                socket
                    .send(Message::text(response.to_string()))
                    .await
                    .unwrap();
            }
        });
        format!("ws://{address}")
    }

    #[tokio::test]
    async fn requests_are_correlated_and_notifications_forwarded() {
        let endpoint = fake_wave_link().await;
        let (client, mut notifications) = Client::connect(&endpoint, Duration::from_secs(2))
            .await
            .unwrap();
        assert_eq!(
            client.call("getMixes", Value::Null).await.unwrap(),
            json!({ "ok": "getMixes" })
        );
        let notification = notifications.recv().await.unwrap();
        assert_eq!(notification.method, "mixChanged");
        assert!(matches!(
            client.call("fail", Value::Null).await,
            Err(Error::Rpc { code: -32601, .. })
        ));
    }

    #[tokio::test]
    async fn closed_connection_ends_notifications() {
        let endpoint = fake_wave_link().await;
        let (client, mut notifications) = Client::connect(&endpoint, Duration::from_secs(2))
            .await
            .unwrap();
        drop(client);
        while notifications.recv().await.is_some() {}
    }
}
