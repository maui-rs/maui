//! Typed calls from a Rust service to its own platform adapter.
use super::{Reply, Services};
use serde::de::DeserializeOwned;
pub use serde_json::{Value, json};
use std::{
    fmt,
    rc::{Rc, Weak},
};

/// A host request can outlive its calling view, but never the host session.
#[derive(Debug)]
pub enum Error {
    Disconnected,
    Rejected(Value),
    InvalidReply(serde_json::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Disconnected => f.write_str("plugin host disconnected"),
            Self::Rejected(reason) => write!(f, "plugin request rejected: {reason}"),
            Self::InvalidReply(error) => write!(f, "invalid plugin response: {error}"),
        }
    }
}

impl std::error::Error for Error {}

/// Implemented by the platform that owns the host event loop.
#[doc(hidden)]
pub trait Transport {
    fn invoke(
        &self,
        interface: &'static str,
        method: &'static str,
        args: Vec<Value>,
    ) -> Reply<'static, Result<Value, Error>>;
}

/// A handle bound to one implementation and one application.
#[derive(Clone)]
pub struct Adapter {
    host: Weak<dyn Transport>,
    interface: &'static str,
}

impl Adapter {
    /// Invoke an exported method. Method names and JSON stay inside the plugin.
    pub async fn call<T: DeserializeOwned>(
        &self,
        method: &'static str,
        args: Vec<Value>,
    ) -> Result<T, Error> {
        let reply =
            self.host
                .upgrade()
                .ok_or(Error::Disconnected)?
                .invoke(self.interface, method, args);
        serde_json::from_value(reply.await?).map_err(Error::InvalidReply)
    }
}

impl Services {
    #[doc(hidden)]
    pub fn with_host(host: Rc<dyn Transport>) -> Self {
        let mut services = Self::default();
        services.host = Some(host);
        services
    }

    /// Capture the current plugin's adapter during registration.
    pub fn adapter(&self) -> Result<Adapter, &'static str> {
        let host = self.host.clone();
        #[cfg(any(target_os = "android", target_env = "ohos"))]
        let host = host.or_else(mobile::transport);
        Ok(Adapter {
            host: Rc::downgrade(&host.ok_or("missing platform host")?),
            interface: self
                .registering
                .ok_or("adapter requested outside plugin registration")?,
        })
    }
}

/// Transport for MAUI's single-window Android and HarmonyOS event loop.
/// Kotlin and ArkTS each dispatch the drained calls in their native host.
/// Mini Program pages supply their own transport via `Services::with_host`.
#[cfg(any(target_os = "android", target_env = "ohos", test))]
#[doc(hidden)]
pub mod mobile;

#[cfg(target_vendor = "apple")]
pub mod swift;
