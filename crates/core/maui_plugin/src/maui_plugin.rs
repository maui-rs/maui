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
    ) -> Result<(), &'static str> {
        if self.closed || self.registering.is_some() || self.is_registered(interface) {
            return Err("invalid or duplicate plugin registration");
        }
        let cleanup_start = self.cleanup.len();
        self.registering = Some(interface);
        let result = register(self);
        self.registering = None;
        if result.is_err() || self.closed || self.pending.is_empty() {
            if self.cleanup.len() > cleanup_start {
                for detach in self.cleanup.drain(cleanup_start..).rev() {
                    detach();
                }
            }
            for key in self.pending.drain(..) {
                self.entries.remove(&key);
            }
            return result.and(Err("plugin did not register a service"));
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

    /// Detach in reverse registration order, once per application.
    pub fn shutdown(&mut self) {
        self.closed = true;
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
}

pub use async_channel::Receiver;

impl<T> Default for Events<T> {
    fn default() -> Self {
        Self {
            senders: Default::default(),
        }
    }
}

impl<T: Clone> Events<T> {
    pub fn subscribe(&self, capacity: std::num::NonZeroUsize) -> Receiver<T> {
        let (tx, rx) = async_channel::bounded(capacity.get());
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
        missed
    }

    pub fn close(&self) {
        for tx in self.senders.borrow_mut().drain(..) {
            tx.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(result, Err("unavailable"));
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
