#![doc = include_str!("../README.md")]

#[cfg(feature = "view")]
mod view;
#[cfg(feature = "view")]
pub use view::{ForeignView, bind_view};

use async_channel::{Receiver, Sender, TryRecvError, TrySendError};
use maui_bridge::{Activation, Scene, SceneError};
use maui_protocol::{Batch, DecodeError, NodeId, WindowId};
use std::{
    collections::HashMap,
    num::NonZeroU64,
    sync::{
        Arc, LazyLock, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum Status {
    Ok = 0,
    InvalidBatch = 1,
    VersionMismatch = 2,
    InvalidWindow = 3,
    RevisionConflict = 4,
    InvalidNode = 5,
    InvalidTree = 6,
    WrongKind = 7,
    Unbound = 8,
    Limit = 9,
    InvalidArgument = 10,
    NoEvent = 11,
    QueueFull = 12,
    Closed = 13,
    BufferTooSmall = 14,
    Unsupported = 15,
    Busy = 16,
    InternalError = 17,
}

impl From<DecodeError> for Status {
    fn from(error: DecodeError) -> Self {
        match error {
            DecodeError::VersionMismatch => Self::VersionMismatch,
            DecodeError::InvalidLength
            | DecodeError::InvalidHeader
            | DecodeError::InvalidText
            | DecodeError::InvalidCommand
            | DecodeError::InvalidId => Self::InvalidBatch,
        }
    }
}

impl From<SceneError> for Status {
    fn from(error: SceneError) -> Self {
        match error {
            SceneError::Decode(e) => e.into(),
            SceneError::WrongWindow => Self::InvalidWindow,
            SceneError::RevisionConflict => Self::RevisionConflict,
            SceneError::InvalidNode => Self::InvalidNode,
            SceneError::InvalidTree => Self::InvalidTree,
            SceneError::WrongKind => Self::WrongKind,
            SceneError::Unbound => Self::Unbound,
            SceneError::Limit => Self::Limit,
            SceneError::Empty => Self::InvalidBatch,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct MauiEvent {
    pub window: u64,
    pub revision: u64,
    pub request: u64,
    pub kind: u32,
    pub node: u32,
    pub binding: u32,
    pub reserved: u32,
}

/// Per-window snapshot. An unmounted view has not yet produced a frame.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MauiCapabilityState {
    pub mounted: u32,
    pub supported: u32,
    pub pending: u32,
    pub inactive: u32,
}

/// Detailed records share the same bounded event stream as MauiEvent.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct MauiDetailedEvent {
    pub event: MauiEvent,
    pub phase: u32,
    pub modifiers: u32,
    pub x: f32,
    pub y: f32,
    pub delta: f32,
    pub key_len: u32,
    pub key: [u8; 32],
}

impl From<MauiEvent> for MauiDetailedEvent {
    fn from(event: MauiEvent) -> Self {
        Self {
            event,
            ..Default::default()
        }
    }
}
struct Surface {
    id: u64,
    scene: Mutex<Scene>,
    tx: Sender<MauiDetailedEvent>,
    rx: Receiver<MauiDetailedEvent>,
    #[cfg(feature = "view")]
    bound: AtomicBool,
    capabilities: Mutex<MauiCapabilityState>,
    overflow: AtomicBool,
    redraw: Sender<()>,
    frames: Receiver<()>,
}

impl Surface {
    fn lock(&self) -> Result<MutexGuard<'_, Scene>, Status> {
        let scene = self.scene.lock().map_err(|_| Status::InternalError)?;
        if self.tx.is_closed() {
            return Err(Status::Closed);
        }
        Ok(scene)
    }

    fn close(&self) {
        if let Ok(mut state) = self.capabilities.lock() {
            *state = MauiCapabilityState::default();
        }
        self.tx.close();
        self.redraw.close();
    }

    fn activate(&self, event: Activation) -> Result<(), Status> {
        self.publish(event, 1)
    }

    fn publish(&self, event: Activation, kind: u32) -> Result<(), Status> {
        self.tx
            .try_send(
                MauiEvent {
                    window: self.id,
                    revision: event.revision,
                    request: event.request.0.get(),
                    node: event.node.get(),
                    binding: event.binding.get(),
                    kind,
                    reserved: 0,
                }
                .into(),
            )
            .map_err(|err| match err {
                TrySendError::Full(_) => Status::QueueFull,
                TrySendError::Closed(_) => Status::Closed,
            })
    }

    fn event(&self, wait: bool) -> Result<MauiDetailedEvent, Status> {
        if self.overflow.swap(false, Ordering::AcqRel) {
            return Ok(MauiEvent {
                window: self.id,
                kind: 3,
                ..Default::default()
            }
            .into());
        }
        if wait {
            #[cfg(not(target_family = "wasm"))]
            return self.rx.recv_blocking().map_err(|_| Status::Closed);
            #[cfg(target_family = "wasm")]
            return Err(Status::Unsupported);
        }
        self.rx.try_recv().map_err(|e| match e {
            TryRecvError::Empty => Status::NoEvent,
            TryRecvError::Closed => Status::Closed,
        })
    }
}

// A handle never exposes a pointer or gets reused. Only lookup takes the global
// lock. Parsing, mutation, waiting and rendering never hold that lock.
static WINDOWS: LazyLock<Mutex<HashMap<u64, Arc<Surface>>>> = LazyLock::new(Mutex::default);
static NEXT: AtomicU64 = AtomicU64::new(1);

fn lookup(id: u64) -> Result<Arc<Surface>, Status> {
    WINDOWS
        .lock()
        .map_err(|_| Status::InternalError)?
        .get(&id)
        .cloned()
        .ok_or(Status::InvalidWindow)
}

fn boundary(f: impl FnOnce() -> Result<(), Status> + std::panic::UnwindSafe) -> i32 {
    match std::panic::catch_unwind(f) {
        Ok(Ok(())) => Status::Ok as i32,
        Ok(Err(code)) => code as i32,
        Err(_) => Status::InternalError as i32,
    }
}

fn check_output<T>(out: *mut T) -> Result<(), Status> {
    if out.is_null() || !out.is_aligned() {
        return Err(Status::InvalidArgument);
    }
    Ok(())
}

// The borrowed batch cannot escape the call, even through a return value.
unsafe fn with_batch(
    bytes: *const u8,
    len: usize,
    call: impl FnOnce(&Batch<'_>) -> Result<(), Status>,
) -> Result<(), Status> {
    if bytes.is_null() || len > isize::MAX as usize {
        return Err(Status::InvalidBatch);
    }
    // SAFETY: The caller guarantees a single readable, immutable allocation
    // for the call. Null pointers and oversized regions were rejected above.
    let input = unsafe { std::slice::from_raw_parts(bytes, len) };
    call(&Batch::parse(input)?)
}

/// Validate framing and every instruction without changing a window.
/// # Safety
/// Non-null input must be readable and immutable for `len` bytes in one allocation until return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn maui_validate_batch(bytes: *const u8, len: usize) -> i32 {
    // SAFETY: The public input contract is the one required by with_batch.
    boundary(|| unsafe {
        with_batch(bytes, len, |batch| {
            batch.commands().try_for_each(|op| op.map(drop))?;
            Ok(())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn maui_window_create() -> u64 {
    std::panic::catch_unwind(|| {
        let Ok(id) = NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
        else {
            return 0;
        };
        let Some(nonzero) = NonZeroU64::new(id) else {
            return 0;
        };
        let (tx, rx) = async_channel::bounded(256);
        let (redraw, frames) = async_channel::bounded(1);
        let window = Arc::new(Surface {
            id,
            scene: Mutex::new(Scene::new(WindowId(nonzero))),
            tx,
            rx,
            #[cfg(feature = "view")]
            bound: AtomicBool::new(false),
            capabilities: Default::default(),
            overflow: AtomicBool::new(false),
            redraw,
            frames,
        });
        let Ok(mut windows) = WINDOWS.lock() else {
            return 0;
        };
        windows.insert(id, window);
        id
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn maui_window_destroy(id: u64) -> i32 {
    boundary(|| {
        let window = WINDOWS
            .lock()
            .map_err(|_| Status::InternalError)?
            .remove(&id)
            .ok_or(Status::InvalidWindow)?;
        window.close();
        Ok(())
    })
}

/// Commit one batch, using the window ID and expected revision in its header.
/// # Safety
/// Non-null input must be readable and immutable for `len` bytes in one allocation until return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn maui_submit(bytes: *const u8, len: usize) -> i32 {
    // SAFETY: The public input contract is the one required by with_batch.
    boundary(|| unsafe {
        with_batch(bytes, len, |batch| {
            if len > 24 * 1024 * 1024 {
                return Err(Status::Limit);
            }
            let window = lookup(batch.window.0.get())?;
            window.lock()?.submit(batch)?;
            // Coalesce notifications while preserving every committed update.
            if window.frames.is_empty() {
                let _ = window.redraw.try_send(());
            }
            Ok(())
        })
    })
}

/// # Safety
/// `out` must be writable, aligned and exclusively accessible until return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn maui_window_revision(id: u64, out: *mut u64) -> i32 {
    boundary(|| {
        check_output(out)?;
        let revision = lookup(id)?.lock()?.revision();
        // SAFETY: The caller supplies a valid, exclusive output location.
        unsafe { out.write(revision) };
        Ok(())
    })
}

/// Read all masks under one lock so a frame transition cannot mix their values.
/// # Safety
/// The result must be an aligned exclusive output location.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn maui_window_capability_state(
    id: u64,
    out: *mut MauiCapabilityState,
) -> i32 {
    boundary(|| {
        check_output(out)?;
        let snapshot = *lookup(id)?
            .capabilities
            .lock()
            .map_err(|_| Status::InternalError)?;
        // SAFETY: the caller provided an exclusive writable output.
        unsafe { out.write(snapshot) };
        Ok(())
    })
}

/// Current WindowCapabilities bits. Returns zero until the view is mounted.
/// # Safety
/// The output must be aligned, writable and exclusively accessible.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn maui_window_capabilities(id: u64, out: *mut u32) -> i32 {
    boundary(|| {
        check_output(out)?;
        let bits = lookup(id)?
            .capabilities
            .lock()
            .map_err(|_| Status::InternalError)?
            .supported;
        // SAFETY: caller provided an exclusive writable u32.
        unsafe { out.write(bits) };
        Ok(())
    })
}

/// # Safety
/// `length` must be a writable usize. A non-null `out` must refer to a disjoint,
/// writable buffer of at least `capacity` bytes. Neither pointer is retained.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn maui_read_text(
    id: u64,
    node: u32,
    out: *mut u8,
    capacity: usize,
    length: *mut usize,
) -> i32 {
    boundary(|| {
        check_output(length)?;
        if out.is_null() && capacity != 0 {
            return Err(Status::InvalidArgument);
        }
        let window = lookup(id)?;
        let scene = window.lock()?;
        let text = scene.text(NodeId::new(node).map_err(|_| Status::InvalidNode)?)?;
        // SAFETY: The caller owns this length output.
        unsafe { length.write(text.len()) };
        if out.is_null() {
            return Ok(());
        }
        if capacity < text.len() {
            return Err(Status::BufferTooSmall);
        }
        // SAFETY: The locked string stays readable and the disjoint destination
        // has at least text.len() writable bytes by the caller's contract.
        unsafe { std::ptr::copy_nonoverlapping(text.as_ptr(), out, text.len()) };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn maui_activate(id: u64, node: u32) -> i32 {
    boundary(|| {
        let window = lookup(id)?;
        let event = window
            .lock()?
            .activation(NodeId::new(node).map_err(|_| Status::InvalidNode)?)?;
        window.activate(event)
    })
}

/// # Safety
/// `out` must be a writable aligned MauiEvent, exclusively owned until return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn maui_poll_event(id: u64, out: *mut MauiEvent) -> i32 {
    boundary(|| {
        check_output(out)?;
        let event = lookup(id)?.event(false)?;
        // SAFETY: The caller supplied a valid, exclusive event output.
        unsafe { out.write(event.event) };
        Ok(())
    })
}

/// Consume one record with keyboard, focus and gesture data.
/// Set wait to 1 only on a foreign worker thread, or 0 to poll.
/// # Safety
/// The result must be an aligned exclusive output location.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn maui_next_event(id: u64, wait: u32, out: *mut MauiDetailedEvent) -> i32 {
    boundary(|| {
        check_output(out)?;
        if wait > 1 {
            return Err(Status::InvalidArgument);
        }
        let event = lookup(id)?.event(wait == 1)?;
        // SAFETY: the caller retains exclusive access through the wait.
        unsafe { out.write(event) };
        Ok(())
    })
}

/// Wait on a foreign worker thread, never on the native UI thread.
/// # Safety
/// `out` must be a writable aligned MauiEvent, exclusively owned until return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn maui_wait_event(id: u64, out: *mut MauiEvent) -> i32 {
    boundary(|| {
        check_output(out)?;
        let event = lookup(id)?.event(true)?;
        // SAFETY: The caller retains exclusive access throughout the wait.
        unsafe { out.write(event.event) };
        Ok(())
    })
}

cfg_select! {
    all(
        feature = "native",
        any(
            target_os = "macos",
            target_os = "ios",
            target_os = "tvos",
            target_os = "watchos",
            target_os = "windows",
            target_os = "freebsd",
            all(target_os = "linux", not(target_env = "ohos"))
        )
    ) => {
        mod native;
    }
    _ => {
        mod native {
            pub(super) fn run(_: std::sync::Arc<super::Surface>) -> Result<(), super::Status> {
                Err(super::Status::Unsupported)
            }
        }
    }
}

/// Run the native application once, on the process main thread.
#[unsafe(no_mangle)]
pub extern "C" fn maui_window_run(id: u64) -> i32 {
    boundary(|| native::run(lookup(id)?))
}

#[cfg(test)]
mod tests;
