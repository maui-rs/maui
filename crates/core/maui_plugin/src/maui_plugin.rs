#![doc = include_str!("../README.md")]

use std::{
    any::{Any, TypeId},
    collections::HashMap,
    rc::Rc,
};

#[cfg(feature = "host")]
pub mod host;
#[cfg(target_env = "ohos")]
pub mod ohos;
#[cfg(feature = "swiftpm")]
pub mod swiftpm;

/// An application or native host transition. Listeners are local to one registry.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Lifecycle {
    Active,
    Inactive,
    Background,
    Foreground,
    Disconnected,
    /// Window activation is independent of application visibility.
    WindowActivationChanged {
        active: bool,
    },
}

type Listener = Rc<dyn Fn(Lifecycle) -> Reply<'static, ()>>;

/// The public name of the failing plugin and its original registration error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegistrationError {
    pub plugin: &'static str,
    pub reason: &'static str,
}

impl std::fmt::Display for RegistrationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "could not register {}: {}", self.plugin, self.reason)
    }
}

impl std::error::Error for RegistrationError {}

/// Construct one registry per application on its owning thread.
#[derive(Default)]
pub struct Services {
    entries: HashMap<TypeId, Box<dyn Any>>,
    registered: Vec<&'static str>,
    registering: Option<&'static str>,
    // Reuse one rollback log. Service lookups never touch it.
    pending: Vec<TypeId>,
    #[cfg(feature = "host")]
    host: Option<Rc<dyn host::Transport>>,
    cleanup: Vec<Box<dyn FnOnce()>>,
    listeners: Vec<Listener>,
    #[cfg(feature = "host")]
    scopes: Vec<host::Scope>,
    #[cfg(feature = "host")]
    standalone: host::Scope,
    closed: bool,
}

impl Services {
    /// Run a generated registration under the public interface name, even when
    /// the implementation came from an override or a renamed Cargo dependency.
    #[doc(hidden)]
    pub fn register_plugin(
        &mut self,
        interface: &'static str,
        register: impl FnOnce(&mut Self) -> Result<(), &'static str>,
    ) -> Result<(), RegistrationError> {
        let failure = |reason| RegistrationError {
            plugin: interface,
            reason,
        };
        if self.closed {
            return Err(failure("registry closed"));
        }
        if self.registering.is_some() {
            return Err(failure("nested plugin registration"));
        }
        if self.is_registered(interface) {
            return Err(failure("duplicate plugin registration"));
        }
        let cleanup_start = self.cleanup.len();
        let listeners = self.listeners.len();
        #[cfg(feature = "host")]
        self.scopes.push(host::Scope::new(interface));
        self.registering = Some(interface);
        let result = register(self);
        self.registering = None;
        if result.is_err() || self.closed || self.pending.is_empty() {
            self.listeners.truncate(listeners);
            #[cfg(feature = "host")]
            if let Some(scope) = self.scopes.pop() {
                scope.close();
            }
            if self.cleanup.len() > cleanup_start {
                for detach in self.cleanup.drain(cleanup_start..).rev() {
                    detach();
                }
            }
            for key in self.pending.drain(..) {
                self.entries.remove(&key);
            }
            return Err(failure(
                result.err().unwrap_or("plugin did not register a service"),
            ));
        }
        self.pending.clear();
        self.registered.push(interface);
        Ok(())
    }

    /// Register a concrete service or a trait object. A duplicate is returned to its caller.
    ///
    /// ```
    /// use maui_plugin::Services;
    /// use std::rc::Rc;
    ///
    /// trait DeviceInfo {
    ///     fn os(&self) -> &'static str;
    /// }
    ///
    /// struct LocalDevice;
    ///
    /// impl DeviceInfo for LocalDevice {
    ///     fn os(&self) -> &'static str {
    ///         std::env::consts::OS
    ///     }
    /// }
    ///
    /// let mut services = Services::default();
    /// assert!(services.register::<dyn DeviceInfo>(Rc::new(LocalDevice)).is_ok());
    /// let device = services.get::<dyn DeviceInfo>().expect("registered service");
    /// assert_eq!(device.os(), std::env::consts::OS);
    /// ```
    pub fn register<S: ?Sized + 'static>(&mut self, service: Rc<S>) -> Result<(), Rc<S>> {
        use std::collections::hash_map::Entry;
        if self.closed {
            return Err(service);
        }
        match self.entries.entry(TypeId::of::<S>()) {
            Entry::Vacant(entry) => {
                if self.registering.is_some() {
                    self.pending.push(*entry.key());
                }
                entry.insert(Box::new(service));
                Ok(())
            }
            Entry::Occupied(_) => Err(service),
        }
    }

    /// Cloning the handle releases the registry borrow before invoking the service.
    pub fn get<S: ?Sized + 'static>(&self) -> Option<Rc<S>> {
        self.entries
            .get(&TypeId::of::<S>())?
            .downcast_ref::<Rc<S>>()
            .cloned()
    }

    pub fn registered(&self) -> &[&'static str] {
        &self.registered
    }

    pub fn is_registered(&self, interface: &str) -> bool {
        self.registered.contains(&interface)
    }

    /// Release host listeners even when a consumer still holds a service handle.
    pub fn on_detach(&mut self, cleanup: impl FnOnce() + 'static) {
        if self.closed {
            cleanup();
        } else {
            self.cleanup.push(Box::new(cleanup));
        }
    }

    /// Bind an event source to this registration, including rollback.
    pub fn events<T: Clone + 'static>(&mut self) -> Rc<Events<T>> {
        let source = Rc::new(Events::default());
        let events = source.clone();
        self.on_detach(move || events.close());
        source
    }

    /// The application runs the returned futures on its owning UI executor.
    pub fn on_lifecycle<F: Future<Output = ()> + 'static>(
        &mut self,
        listener: impl Fn(Lifecycle) -> F + 'static,
    ) {
        if self.closed {
            return;
        }
        // Dropping the listener on rollback or shutdown closes the channel and
        // wakes tasks that were already handed to the application executor.
        let (live, closed) = async_channel::bounded::<()>(1);
        self.listeners.push(Rc::new(move |event| {
            let _keep_alive = &live;
            let closed = closed.clone();
            let task = listener(event);
            Box::pin(async move {
                let mut end = std::pin::pin!(closed.recv());
                let mut task = std::pin::pin!(task);
                std::future::poll_fn(|cx| {
                    if end.as_mut().poll(cx).is_ready() {
                        return std::task::Poll::Ready(());
                    }
                    task.as_mut().poll(cx)
                })
                .await
            })
        }));
    }

    pub fn lifecycle(&self, event: Lifecycle) -> Vec<Reply<'static, ()>> {
        self.listeners
            .iter()
            .map(|callback| callback(event))
            .collect()
    }

    /// Detach in reverse registration order, once per application.
    pub fn shutdown(&mut self) {
        self.closed = true;
        self.listeners.clear();
        #[cfg(feature = "host")]
        {
            self.standalone.close();
            for scope in self.scopes.drain(..).rev() {
                scope.close();
            }
        }
        while let Some(cleanup) = self.cleanup.pop() {
            cleanup();
        }
        self.entries.clear();
        self.registered.clear();
        #[cfg(feature = "host")]
        {
            self.host = None;
        }
    }
}

impl Drop for Services {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// A service can return this type from an object-safe asynchronous method.
pub type Reply<'a, T> = std::pin::Pin<Box<dyn Future<Output = T> + 'a>>;

/// Typed, bounded, non-blocking fan-out. Each subscriber has its own queue.
pub struct Events<T> {
    senders: std::cell::RefCell<Vec<async_channel::Sender<T>>>,
    closed: std::cell::Cell<bool>,
    missed: std::cell::Cell<u64>,
}

pub use async_channel::Receiver;

impl<T> Default for Events<T> {
    fn default() -> Self {
        Self {
            senders: Default::default(),
            closed: Default::default(),
            missed: Default::default(),
        }
    }
}

impl<T: Clone> Events<T> {
    pub fn subscribe(&self, capacity: std::num::NonZeroUsize) -> Receiver<T> {
        let (tx, rx) = async_channel::bounded(capacity.get());
        if self.closed.get() {
            tx.close();
            return rx;
        }
        let mut senders = self.senders.borrow_mut();
        senders.retain(|s| !s.is_closed());
        senders.push(tx);
        rx
    }

    /// Returns the number of full queues that missed this event.
    #[must_use]
    pub fn emit(&self, value: T) -> usize {
        let mut missed = 0;
        self.senders
            .borrow_mut()
            .retain(|tx| match tx.try_send(value.clone()) {
                Ok(()) => true,
                Err(async_channel::TrySendError::Full(_)) => {
                    missed += 1;
                    true
                }
                Err(async_channel::TrySendError::Closed(_)) => false,
            });
        self.missed
            .set(self.missed.get().saturating_add(missed as u64));
        missed
    }

    /// For state updates, evict the oldest item from a full queue.
    pub fn emit_latest(&self, value: T) {
        let mut missed = 0;
        self.senders
            .borrow_mut()
            .retain(|tx| match tx.force_send(value.clone()) {
                Ok(old) => {
                    missed += u64::from(old.is_some());
                    true
                }
                Err(_) => false,
            });
        self.missed.set(self.missed.get().saturating_add(missed));
    }

    /// True after the owning registration or native host has been closed.
    pub fn is_closed(&self) -> bool {
        self.closed.get()
    }

    pub fn dropped(&self) -> u64 {
        self.missed.get()
    }

    #[cfg(feature = "host")]
    fn queues(&self) -> (usize, usize) {
        self.senders
            .borrow()
            .iter()
            .filter(|tx| !tx.is_closed())
            .fold((0, 0), |(listeners, queued), tx| {
                (listeners + 1, queued + tx.len())
            })
    }

    pub fn close(&self) {
        self.closed.set(true);
        for tx in self.senders.take() {
            tx.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detached_lifecycle_tasks_do_not_run_again() {
        let mut services = Services::default();
        let polls = Rc::new(std::cell::Cell::new(0));
        let count = polls.clone();
        services.on_lifecycle(move |_| {
            let count = count.clone();
            std::future::poll_fn(move |_| {
                count.set(count.get() + 1);
                std::task::Poll::Pending
            })
        });
        let mut task = services.lifecycle(Lifecycle::Active).pop().unwrap();
        let mut late = services.lifecycle(Lifecycle::Background).pop().unwrap();
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(task.as_mut().poll(&mut cx).is_pending());
        services.shutdown();
        assert!(task.as_mut().poll(&mut cx).is_ready());
        assert!(late.as_mut().poll(&mut cx).is_ready());
        assert_eq!(polls.get(), 1);
    }

    #[test]
    fn services_are_local_to_one_application() {
        trait Picker {}
        struct SystemPicker;
        impl Picker for SystemPicker {}
        let mut first = Services::default();
        let second = Services::default();
        let picker: Rc<dyn Picker> = Rc::new(SystemPicker);
        assert!(first.register(picker.clone()).is_ok());
        assert!(first.register::<dyn Picker>(Rc::new(SystemPicker)).is_err());
        assert!(Rc::ptr_eq(&first.get::<dyn Picker>().unwrap(), &picker));
        assert!(second.get::<dyn Picker>().is_none());
    }

    #[test]
    fn failed_registration_releases_only_its_own_services_and_cleanup() {
        let mut services = Services::default();
        let detached = Rc::new(std::cell::Cell::new(false));
        services
            .register_plugin("first", |s| {
                s.register(Rc::new(7_u32)).map_err(|_| "duplicate")
            })
            .unwrap();
        let result = services.register_plugin("camera", |s| {
            s.register(Rc::new(1_i32)).map_err(|_| "duplicate")?;
            let flag = detached.clone();
            s.on_detach(move || flag.set(true));
            Err("unavailable")
        });
        assert_eq!(
            result,
            Err(RegistrationError {
                plugin: "camera",
                reason: "unavailable"
            })
        );
        assert!(detached.get());
        assert_eq!(services.registered(), &["first"]);
        assert_eq!(*services.get::<u32>().unwrap(), 7);
        assert!(services.get::<i32>().is_none());
        services
            .register_plugin("camera", |s| {
                s.register(Rc::new(2_i32)).map_err(|_| "duplicate")
            })
            .unwrap();
        assert_eq!(*services.get::<i32>().unwrap(), 2);
    }

    #[test]
    fn plugin_registration_requires_a_service_and_preserves_existing_bindings() {
        let mut services = Services::default();
        assert!(services.register_plugin("empty", |_| Ok(())).is_err());
        assert!(!services.is_registered("empty"));
        services
            .register_plugin("example", |registry| {
                registry.register(Rc::new(1_u32)).map_err(|_| "duplicate")
            })
            .unwrap();
        assert!(
            services
                .register_plugin("example", |_| panic!("duplicate initializer"))
                .is_err()
        );
        assert_eq!(services.registered(), &["example"]);
        assert_eq!(*services.get::<u32>().unwrap(), 1);
    }

    #[test]
    fn lifecycle_and_bounded_event_delivery_are_per_application() {
        let events = Rc::new(super::Events::default());
        let stream = events.subscribe(std::num::NonZeroUsize::MIN);
        let order = Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut services = Services::default();
        services
            .register_plugin("example", |s| {
                s.register(Rc::new(1)).map_err(|_| "duplicate")
            })
            .unwrap();
        assert!(services.is_registered("example"));
        for i in 0..2 {
            let order = order.clone();
            services.on_detach(move || order.borrow_mut().push(i));
        }
        services.on_detach({
            let events = events.clone();
            move || events.close()
        });
        assert_eq!(events.emit(1), 0);
        assert_eq!(events.emit(2), 1);
        assert_eq!(stream.try_recv(), Ok(1));
        services.shutdown();
        services.shutdown();
        assert_eq!(*order.borrow(), vec![1, 0]);
        assert!(stream.is_closed());
        assert!(!services.is_registered("example"));
        assert!(services.register(Rc::new(1)).is_err());
    }
}
