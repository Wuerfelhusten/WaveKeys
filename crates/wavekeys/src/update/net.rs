// Copyright (c) Modding Forge

//! HTTPS through the Windows HTTP stack (`Windows.Web.Http`): no TLS library
//! of our own, and the system proxy settings apply. Blocking; call from a
//! worker thread.

use anyhow::Context as _;
use windows::{
    Foundation::Uri,
    Security::Cryptography::{
        Core::{HashAlgorithmNames, HashAlgorithmProvider},
        CryptographicBuffer,
    },
    Web::Http::{
        Filters::{HttpBaseProtocolFilter, HttpCacheReadBehavior},
        HttpClient, HttpProgress,
    },
    core::{Array, HSTRING, h},
};
use windows_future::AsyncOperationProgressHandler;

/// A downloaded file and its SHA-256.
pub struct Download {
    pub bytes: Vec<u8>,
    /// Lowercase hex.
    pub sha256: String,
}

pub struct Http {
    client: HttpClient,
}

impl Http {
    pub fn new() -> anyhow::Result<Self> {
        // Always ask GitHub; a cached release list would hide new versions.
        let filter = HttpBaseProtocolFilter::new()?;
        filter
            .CacheControl()?
            .SetReadBehavior(HttpCacheReadBehavior::NoCache)?;
        let client = HttpClient::Create(&filter)?;
        let headers = client.DefaultRequestHeaders()?;
        // GitHub rejects API requests without a user agent.
        headers.UserAgent()?.TryParseAdd(&HSTRING::from(format!(
            "WaveKeys/{}",
            env!("CARGO_PKG_VERSION")
        )))?;
        headers.TryAppendWithoutValidation(h!("Accept"), h!("application/vnd.github+json"))?;
        Ok(Self { client })
    }

    /// The body of `url` as text.
    pub fn text(&self, url: &str) -> anyhow::Result<String> {
        let text = self
            .client
            .GetStringAsync(&uri(url)?)?
            .join()
            .with_context(|| format!("GET {url}"))?;
        Ok(text.to_string_lossy())
    }

    /// Downloads `url`; `progress` receives the bytes received and the total
    /// size when known.
    pub fn download(
        &self,
        url: &str,
        progress: impl Fn(u64, Option<u64>) + Send + Sync + 'static,
    ) -> anyhow::Result<Download> {
        let operation = self.client.GetBufferAsync(&uri(url)?)?;
        operation.SetProgress(&AsyncOperationProgressHandler::new(
            move |_, status: windows::core::Ref<'_, HttpProgress>| {
                let total = status
                    .TotalBytesToReceive
                    .as_ref()
                    .and_then(|total| total.Value().ok());
                progress(status.BytesReceived, total);
                Ok(())
            },
        ))?;
        let buffer = operation.join().with_context(|| format!("GET {url}"))?;

        let sha256 = HashAlgorithmProvider::OpenAlgorithm(&HashAlgorithmNames::Sha256()?)?
            .HashData(&buffer)?;
        let sha256 = CryptographicBuffer::EncodeToHexString(&sha256)?
            .to_string_lossy()
            .to_ascii_lowercase();
        let mut bytes = Array::<u8>::new();
        CryptographicBuffer::CopyToByteArray(&buffer, &mut bytes)?;
        Ok(Download {
            bytes: bytes.to_vec(),
            sha256,
        })
    }
}

fn uri(url: &str) -> anyhow::Result<Uri> {
    Uri::CreateUri(&HSTRING::from(url)).with_context(|| format!("invalid URL {url}"))
}
