//! Remote resource loading. Applications can reuse an existing client with
//! [`Application::with_http_client`](crate::Application::with_http_client).

use anyhow::{Result, ensure};
use futures::{AsyncRead, future::BoxFuture};
pub use http::{Response, StatusCode};
use std::{
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};
use url::Url;

#[cfg(not(target_family = "wasm"))]
mod native;
#[cfg(not(target_family = "wasm"))]
pub(crate) use native::native_client;

/// A GET for an HTTP(S) resource. Redirects are handled by the transport.
#[derive(Clone, Debug)]
pub struct HttpRequest {
    /// Absolute resource URL.
    pub url: Url,
    /// Deadline from the start of the transfer through the last response byte.
    pub timeout: Duration,
    /// Maximum allowed response size. Buffered hosts check this before copying into Rust.
    pub max_bytes: u64,
}

impl HttpRequest {
    /// Creates a resource request with the same limits as the built-in image loader.
    pub fn new(url: &str) -> Result<Self> {
        let url = Url::parse(url)?;
        ensure!(
            matches!(url.scheme(), "http" | "https"),
            "expected an HTTP(S) resource URL"
        );
        Ok(Self {
            url,
            timeout: Duration::from_secs(60),
            max_bytes: 32 * 1024 * 1024,
        })
    }
}

/// A streaming response body, read on the asset loader's executor.
pub struct AsyncBody(Pin<Box<dyn AsyncRead + Send>>);

impl AsyncBody {
    /// Wrap a reader without buffering the full resource.
    pub fn from_reader(reader: impl AsyncRead + Send + 'static) -> Self {
        Self(Box::pin(reader))
    }

    /// Return a response backed by a byte buffer.
    pub fn from_bytes(bytes: impl Into<Vec<u8>>) -> Self {
        Self::from_reader(futures::io::Cursor::new(bytes.into()))
    }

    /// Return an empty response body.
    pub fn empty() -> Self {
        Self::from_reader(futures::io::empty())
    }
}

impl AsyncRead for AsyncBody {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut [u8],
    ) -> Poll<std::io::Result<usize>> {
        self.0.as_mut().poll_read(cx, buf)
    }
}

/// The transport for remote assets. HTTP error statuses are returned as responses.
/// An async closure of the form `|request: HttpRequest| async move { ... }` also works.
pub trait HttpClient: Send + Sync + 'static {
    /// Start a resource download without blocking the UI thread.
    fn get(&self, request: HttpRequest) -> BoxFuture<'static, Result<Response<AsyncBody>>>;
}

impl<F, Fut> HttpClient for F
where
    F: Fn(HttpRequest) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<Response<AsyncBody>>> + Send + 'static,
{
    fn get(&self, request: HttpRequest) -> BoxFuture<'static, Result<Response<AsyncBody>>> {
        Box::pin(self(request))
    }
}

#[cfg(any(test, feature = "test-support", feature = "bench-support"))]
pub(crate) fn offline_client() -> std::sync::Arc<dyn HttpClient> {
    std::sync::Arc::new(|_: HttpRequest| async {
        Ok(Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(AsyncBody::empty())?)
    })
}
