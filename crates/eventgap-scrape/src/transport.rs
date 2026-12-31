//! The transport seam: fetching is injected, parsing is pure
//! (REQ-EVG-005). This is what keeps every ingest test offline and
//! hermetic.

use std::collections::BTreeMap;

use async_trait::async_trait;

/// HTTP verb the adapters need (GET for reads, POST for the Contracts
/// Finder search).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// GET.
    Get,
    /// POST with a request body.
    Post,
}

/// Errors raised by adapters and transports.
#[derive(Debug, thiserror::Error)]
pub enum ScrapeError {
    /// The HTTP client failed (network, timeout).
    #[error("fetch failed: {0}")]
    Fetch(#[from] fetch_kit::FetchError),
    /// The response body could not be read.
    #[error("body read failed: {0}")]
    Net(String),
    /// An estate.data envelope was rejected (loud loader policy).
    #[error("estate-data kit: {0}")]
    Kit(#[from] estate_data_kit::DataFmtError),
    /// The server answered with a non-success status.
    #[error("http status {0}")]
    Status(u16),
    /// The body was not the shape the adapter promised.
    #[error("parse: {0}")]
    Parse(String),
    /// The source config is wrong (bad path shape, missing field).
    #[error("config: {0}")]
    Config(String),
    /// I/O on a local lane (complaints findings file).
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

/// Anything that can produce a body for a request.
///
/// `headers` carries the *expanded* request headers for authenticated
/// sources — values come from the environment or key files, never from
/// config literals, and are never logged.
#[async_trait]
pub trait Fetcher: Send + Sync {
    /// Perform the request and return the body as text.
    ///
    /// # Errors
    ///
    /// Transport failures and non-success statuses.
    async fn fetch_text(
        &self,
        method: Method,
        url: &str,
        headers: &[(String, String)],
        body: Option<&str>,
    ) -> Result<String, ScrapeError>;
}

/// Production transport over the dogfooded `fetch-kit` client
/// (retries come for free; the breaker is a tuning add-on, not wired
/// in v0).
#[derive(Debug, Clone)]
pub struct FetchKitFetcher {
    client: fetch_kit::Client,
}

impl FetchKitFetcher {
    /// A client identifying itself as `eventgap/<version>`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            client: fetch_kit::Client::builder()
                .user_agent(concat!("eventgap/", env!("CARGO_PKG_VERSION")))
                .retries(2)
                .build(),
        }
    }
}

impl Default for FetchKitFetcher {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Fetcher for FetchKitFetcher {
    async fn fetch_text(
        &self,
        method: Method,
        url: &str,
        headers: &[(String, String)],
        body: Option<&str>,
    ) -> Result<String, ScrapeError> {
        let mut builder = match method {
            Method::Get => self.client.get(url),
            Method::Post => self.client.post(url),
        };
        for (key, value) in headers {
            builder = builder.header(key.as_str(), value.as_str());
        }
        if let Some(payload) = body {
            builder = builder.header("content-type", "application/json");
            // fetch-kit RequestBuilder has no raw-body setter in the
            // surface we use; POST bodies ride the json feature.
            let json_body: serde_json::Value = serde_json::from_str(payload)
                .map_err(|e| ScrapeError::Config(format!("POST body must be JSON: {e}")))?;
            builder = builder.json(&json_body);
        }
        let response = builder.send().await?;
        response
            .text()
            .await
            .map_err(|e| ScrapeError::Net(e.to_string()))
    }
}

/// Canned reply for one URL in a [`MockFetcher`].
#[derive(Debug, Clone)]
pub enum MockReply {
    /// A successful body.
    Body(String),
    /// A non-success status (no body needed).
    Status(u16),
}

/// Hermetic fetcher: maps URLs to canned replies; any URL without an
/// entry is a test bug and fails loudly.
#[derive(Debug, Clone, Default)]
pub struct MockFetcher {
    replies: BTreeMap<String, MockReply>,
}

impl MockFetcher {
    /// An empty mock — register replies with [`MockFetcher::with`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register one URL's reply (builder style).
    #[must_use]
    pub fn with(mut self, url: impl Into<String>, reply: MockReply) -> Self {
        self.replies.insert(url.into(), reply);
        self
    }
}

#[async_trait]
impl Fetcher for MockFetcher {
    async fn fetch_text(
        &self,
        _method: Method,
        url: &str,
        _headers: &[(String, String)],
        _body: Option<&str>,
    ) -> Result<String, ScrapeError> {
        match self.replies.get(url) {
            Some(MockReply::Body(text)) => Ok(text.clone()),
            Some(MockReply::Status(code)) => Err(ScrapeError::Status(*code)),
            None => Err(ScrapeError::Config(format!("no mock registered for {url}"))),
        }
    }
}
