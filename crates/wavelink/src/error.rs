// Copyright (c) Modding Forge

use std::time::Duration;
use tokio_tungstenite::tungstenite;

/// Failure while talking to Wave Link.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// No running Wave Link instance was found.
    #[error("Wave Link is not running")]
    NotFound,
    /// The WebSocket transport failed.
    #[error("Wave Link connection failed: {0}")]
    WebSocket(Box<tungstenite::Error>),
    /// A request got no answer in time.
    #[error("Wave Link did not answer within {0:?}")]
    Timeout(Duration),
    /// The connection was closed while a request was pending.
    #[error("the connection to Wave Link was closed")]
    Closed,
    /// Wave Link answered with a JSON-RPC error.
    #[error("Wave Link rejected {method}: {message} (code {code})")]
    Rpc {
        /// Requested method.
        method: String,
        /// JSON-RPC error code.
        code: i64,
        /// Error message from Wave Link.
        message: String,
    },
    /// A message did not have the expected shape.
    #[error("unexpected data from Wave Link: {0}")]
    Protocol(String),
    /// The server on the Wave Link port is not Wave Link.
    #[error("the local server is not Elgato Wave Link")]
    NotWaveLink,
}

impl From<tungstenite::Error> for Error {
    fn from(error: tungstenite::Error) -> Self {
        Self::WebSocket(Box::new(error))
    }
}

/// Result type of this crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;
