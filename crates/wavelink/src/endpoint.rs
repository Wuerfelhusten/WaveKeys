// Copyright (c) Modding Forge

use crate::{Error, Result, client};
use std::{env, fs, ops::RangeInclusive, path::PathBuf, time::Duration};
use tokio::time::timeout;
use tracing::debug;

/// Ports the official Stream Deck plugin probes when `ws-info.json` is missing.
const FALLBACK_PORTS: RangeInclusive<u16> = 1884..=1893;
const PROBE_TIMEOUT: Duration = Duration::from_millis(250);

/// Finds the WebSocket URL of the running Wave Link instance.
///
/// Reads the port Wave Link writes to its `ws-info.json` and falls back to
/// probing the port range the official plugin uses.
pub async fn discover() -> Result<String> {
    let path = ws_info_path();
    let port_file = path.as_ref().and_then(|path| fs::read_to_string(path).ok());
    if let Some(port) = port_file.as_deref().and_then(parse_ws_info) {
        debug!(port, "Wave Link port from ws-info.json");
        return Ok(url(port));
    }
    debug!(
        path = ?path,
        found = port_file.is_some(),
        "no port in ws-info.json; probing the default ports"
    );
    for port in FALLBACK_PORTS {
        let endpoint = url(port);
        if let Ok(Ok(_)) = timeout(PROBE_TIMEOUT, client::open(&endpoint)).await {
            debug!(port, "Wave Link answered on a probed port");
            return Ok(endpoint);
        }
    }
    Err(Error::NotFound)
}

fn url(port: u16) -> String {
    format!("ws://127.0.0.1:{port}")
}

fn ws_info_path() -> Option<PathBuf> {
    let local_app_data = env::var_os("LOCALAPPDATA")?;
    Some(
        PathBuf::from(local_app_data)
            .join(r"Packages\Elgato.WaveLink_g54w8ztgkx496\LocalState\ws-info.json"),
    )
}

fn parse_ws_info(text: &str) -> Option<u16> {
    #[derive(serde::Deserialize)]
    struct WsInfo {
        port: u16,
    }
    serde_json::from_str::<WsInfo>(text)
        .ok()
        .map(|info| info.port)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_is_read_from_ws_info() {
        assert_eq!(parse_ws_info(r#"{ "port": 1885 }"#), Some(1885));
        assert_eq!(parse_ws_info("not json"), None);
        assert_eq!(parse_ws_info(r#"{ "port": 99999 }"#), None);
    }
}
