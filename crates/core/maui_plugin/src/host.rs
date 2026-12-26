//! Typed calls from a Rust service to its own platform adapter.
use super::{Reply, Services};
mod scope;
pub(super) use scope::Scope;
pub use scope::{Diagnostics, EventReader, Release};
mod bridge;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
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
    Cancelled,
    PermissionDenied,
    Unavailable,
    Timeout,
    InvalidArgument(String),
    Native {
        code: String,
        message: String,
        details: Value,
    },
    Rejected(Value),
    InvalidReply(serde_json::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("plugin request cancelled"),
            Self::PermissionDenied => f.write_str("permission denied"),
            Self::Unavailable => f.write_str("service unavailable on this platform"),
            Self::Timeout => f.write_str("plugin request timed out"),
            Self::InvalidArgument(reason) => write!(f, "invalid plugin argument: {reason}"),
            Self::Native { code, message, .. } => write!(f, "{code}: {message}"),
            Self::Disconnected => f.write_str("plugin host disconnected"),
            Self::Rejected(reason) => write!(f, "plugin request rejected: {reason}"),
            Self::InvalidReply(error) => write!(f, "invalid plugin response: {error}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidReply(e) => Some(e),
            _ => None,
        }
    }
}

impl Error {
    /// Convert the common native error envelope. Unstructured errors stay intact.
    pub fn rejection(value: Value) -> Self {
        let value = match value {
            Value::String(ref s) => serde_json::from_str::<Value>(s)
                .ok()
                .filter(|v| v["code"].is_string())
                .unwrap_or(value),
            _ => value,
        };
        let Some(code) = value["code"].as_str() else {
            return Self::Rejected(value);
        };
        let message = value["message"].as_str().unwrap_or_default();
        match code {
            "cancelled" => Self::Cancelled,
            "permission_denied" => Self::PermissionDenied,
            "unavailable" => Self::Unavailable,
            "timeout" => Self::Timeout,
            "invalid_argument" => Self::InvalidArgument(message.into()),
            _ => Self::Native {
                code: code.to_owned(),
                message: message.into(),
                details: value,
            },
        }
    }
    pub fn native(message: impl ToString) -> Self {
        Self::rejection(Value::String(message.to_string()))
    }
}

#[derive(Default)]
#[doc(hidden)]
pub struct Topics(
    std::cell::RefCell<
        std::collections::HashMap<(&'static str, &'static str), Weak<crate::Events<Value>>>,
    >,
);
impl Topics {
    pub fn disconnect(&self) {
        for sink in self.0.take().into_values().filter_map(|v| v.upgrade()) {
            sink.close();
        }
    }
    pub fn add(&self, plugin: &'static str, topic: &'static str, sink: Weak<crate::Events<Value>>) {
        let mut topics = self.0.borrow_mut();
        topics.retain(|_, v| v.strong_count() != 0);
        topics.insert((plugin, topic), sink);
    }
    pub fn emit(&self, plugin: &str, topic: &str, value: Value) {
        let sink = self
            .0
            .borrow()
            .iter()
            .find(|((p, t), _)| *p == plugin && *t == topic)
            .and_then(|(_, v)| v.upgrade());
        if let Some(sink) = sink {
            sink.emit_latest(value)
        }
    }
}
impl Drop for Topics {
    fn drop(&mut self) {
        self.disconnect()
    }
}

/// One owned packet per request. Hosts take the payload at dispatch and may
/// return a binary result before completing the corresponding call.
#[doc(hidden)]
pub struct Buffer {
    input: std::cell::Cell<Option<Vec<u8>>>,
    output: Rc<std::cell::Cell<Vec<u8>>>,
}
impl Buffer {
    fn new(data: &[u8]) -> Self {
        Self {
            input: std::cell::Cell::new(Some(data.to_vec())),
            output: Default::default(),
        }
    }
    pub fn take(&self) -> Option<Vec<u8>> {
        self.input.take()
    }
    pub fn reply(&self, bytes: Vec<u8>) {
        self.output.set(bytes);
    }
}
/// Implemented by the platform that owns the host event loop.
#[doc(hidden)]
pub trait Transport {
    /// A reconnecting transport can disarm resources when their native owner disappears.
    fn track_release(&self, _release: &Release) {}
    fn listen(
        &self,
        _plugin: &'static str,
        _topic: &'static str,
        _sink: Weak<crate::Events<Value>>,
    ) -> Result<(), Error> {
        Err(Error::Unavailable)
    }
    fn invoke(
        &self,
        interface: &'static str,
        method: &'static str,
        args: Vec<Value>,
        buffer: Option<Rc<Buffer>>,
    ) -> Reply<'static, Result<Value, Error>>;
}

#[doc(hidden)]
pub type Local = fn(Value) -> Reply<'static, Result<Value, Error>>;

/// A handle bound to one implementation and one application.
#[derive(Clone)]
pub struct Adapter {
    host: Option<Weak<dyn Transport>>,
    local: Option<Local>,
    scope: Scope,
    interface: &'static str,
}

impl Adapter {
    /// Keep local callbacks, including typed browser buffers, in this registration.
    pub async fn run_local<T>(
        &self,
        method: &'static str,
        future: impl Future<Output = Result<T, Error>>,
    ) -> Result<T, Error> {
        if self.local.is_none() {
            return Err(Error::Unavailable);
        }
        self.scope.run(method, future).await
    }
    fn start(
        &self,
        method: &'static str,
        mut args: Vec<Value>,
    ) -> Result<Reply<'static, Result<Value, Error>>, Error> {
        if let Some(local) = self.local {
            if method != "invoke" || args.len() != 1 {
                return Err(Error::Unavailable);
            }
            return Ok(local(args.remove(0)));
        }
        let host = self
            .host
            .as_ref()
            .and_then(Weak::upgrade)
            .ok_or(Error::Disconnected)?;
        Ok(host.invoke(self.interface, method, args, None))
    }

    /// Bind a native release to this registration. The supplied executor must
    /// drive the release future to completion. A successful explicit release
    /// should disarm the returned guard. Only this pre-bound operation can run
    /// during teardown, after normal requests have been cancelled.
    pub fn release_on_drop(
        &self,
        method: &'static str,
        args: Vec<Value>,
        schedule: impl FnOnce(Reply<'static, Result<Value, Error>>) + 'static,
    ) -> Result<Release, Error> {
        let transport = self
            .host
            .as_ref()
            .map(|host| host.upgrade().ok_or(Error::Disconnected))
            .transpose()?;
        let owner = self.clone();
        let release = self.scope.release(move || {
            if let Ok(task) = owner.start(method, args) {
                schedule(task);
            }
        })?;
        if let Some(host) = transport {
            host.track_release(&release);
        }
        Ok(release)
    }

    /// Invoke an exported method. Method names and JSON stay inside the plugin.
    pub async fn call<T: DeserializeOwned>(
        &self,
        method: &'static str,
        args: Vec<Value>,
    ) -> Result<T, Error> {
        self.scope
            .run(method, async {
                let value = self.scope.wait(self.start(method, args)?).await?;
                serde_json::from_value(value).map_err(Error::InvalidReply)
            })
            .await
    }

    pub async fn request<T: DeserializeOwned>(
        &self,
        request: impl serde::Serialize,
    ) -> Result<T, Error> {
        let value =
            serde_json::to_value(request).map_err(|e| Error::InvalidArgument(e.to_string()))?;
        self.call("invoke", vec![value]).await
    }

    /// Transfer bytes outside the JSON envelope. The host receives the payload
    /// as the last argument and can return a separate binary result.
    pub async fn transfer(
        &self,
        method: &'static str,
        args: Vec<Value>,
        bytes: &[u8],
    ) -> Result<(Value, Vec<u8>), Error> {
        if bytes.len() > i32::MAX as usize {
            return Err(Error::InvalidArgument("buffer too large".into()));
        }
        self.scope
            .run(method, async {
                let host = self
                    .host
                    .as_ref()
                    .ok_or(Error::Unavailable)?
                    .upgrade()
                    .ok_or(Error::Disconnected)?;
                let buffer = Rc::new(Buffer::new(bytes));
                // Only the host ticket owns input bytes. Revoking the ticket
                // releases the payload even if the caller never polls again.
                let output = buffer.output.clone();
                let reply = host.invoke(self.interface, method, args, Some(buffer));
                drop(host);
                let value = self.scope.wait(reply).await?;
                Ok((value, output.take()))
            })
            .await
    }

    /// One shared native topic, independent bounded subscriber queues.
    /// A slow subscriber retains the most recent events.
    pub fn subscribe(
        &self,
        topic: &'static str,
        capacity: std::num::NonZeroUsize,
    ) -> Result<crate::Receiver<Value>, Error> {
        if !self.scope.active() {
            return Err(Error::Disconnected);
        }
        let host = self
            .host
            .as_ref()
            .ok_or(Error::Unavailable)?
            .upgrade()
            .ok_or(Error::Disconnected)?;
        let existing = self.scope.channels.borrow().get(topic).cloned();
        if let Some(events) = existing.filter(|source| !source.is_closed()) {
            return Ok(events.subscribe(capacity));
        }
        let events = Rc::new(crate::Events::default());
        let receiver = events.subscribe(capacity);
        host.listen(self.interface, topic, Rc::downgrade(&events))?;
        if let Some(old) = self.scope.channels.borrow_mut().insert(topic, events) {
            self.scope.retire(&old);
        }
        Ok(receiver)
    }
    pub fn diagnostics(&self) -> Diagnostics {
        self.scope.diagnostics()
    }
}

impl Services {
    pub fn diagnostics(&self) -> Vec<Diagnostics> {
        self.scopes.iter().map(Scope::diagnostics).collect()
    }

    #[doc(hidden)]
    pub fn with_host(host: Rc<dyn Transport>) -> Self {
        let mut services = Self::default();
        services.host = Some(host);
        services
    }

    /// Capture the current plugin's adapter during registration.
    pub fn adapter(&self) -> Result<Adapter, &'static str> {
        self.registering
            .ok_or("adapter requested outside plugin registration")?;
        self.bind_adapter(None)
    }

    #[doc(hidden)]
    pub fn bind_adapter(&self, local: Option<Local>) -> Result<Adapter, &'static str> {
        if self.closed {
            return Err("plugin registry closed");
        }
        let host = self.host.clone();
        #[cfg(any(target_os = "android", target_env = "ohos"))]
        let host = host.or_else(mobile::transport);
        if host.is_none() && local.is_none() {
            return Err("missing platform host");
        }
        let scope = if self.registering.is_some() {
            self.scopes.last().ok_or("missing registration")?
        } else {
            &self.standalone
        };
        Ok(Adapter {
            local: if host.is_some() { None } else { local },
            host: host.as_ref().map(Rc::downgrade),
            interface: self.registering.unwrap_or(""),
            scope: scope.clone(),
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

#[doc(hidden)]
pub fn decode_response(text: Option<&str>) -> Result<Value, Error> {
    serde_json::from_str(text.unwrap_or_default()).map_err(Error::InvalidReply)
}
