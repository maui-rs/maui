//! Native, single-window Apple hosts. UIKit / SwiftUI drive the lifetime and
//! request frames. The Swift view never owns a second tree of application views.
use super::*;
use maui_platform_apple::AppleTextSystem;

pub(crate) fn text_system() -> Arc<AppleTextSystem> {
    Arc::new(AppleTextSystem::new())
}

unsafe extern "C" {
    fn maui_apple_run();
    fn maui_apple_invalidate();
}

pub(super) fn run() {
    assert!(maui_platform_apple::main_thread_marker().is_some());
    // SAFETY: the selected Swift host enters its system event loop on the main thread.
    unsafe { maui_apple_run() }
}

pub(super) fn invalidate() {
    // SAFETY: only the window's main-thread frame waker calls into the Swift view.
    unsafe { maui_apple_invalidate() }
}

#[cfg(target_os = "tvos")]
pub(super) const OS: OperatingSystem = OperatingSystem::Tvos;
#[cfg(target_os = "watchos")]
pub(super) const OS: OperatingSystem = OperatingSystem::Watchos;

#[cfg(target_os = "tvos")]
#[derive(Default)]
pub(super) struct Surface {
    renderer: RefCell<Option<maui_renderer_metal::MetalRenderer>>,
    layer: Cell<*mut c_void>,
}

#[cfg(target_os = "tvos")]
impl Surface {
    fn attach(&self, ptr: *mut c_void, metrics: Metrics) -> Result<()> {
        if self.layer.get() != ptr {
            // SAFETY: TVSurface uses CAMetalLayer as its backing layer. MetalRenderer retains it.
            let layer = unsafe { &*ptr.cast::<objc2_quartz_core::CAMetalLayer>() };
            let mut slot = self.renderer.borrow_mut();
            if let Some(renderer) = slot.as_mut() {
                renderer.set_view_layer(Some(layer));
            } else {
                *slot = Some(maui_renderer_metal::MetalRenderer::from_layer(
                    maui_renderer_metal::Context::default(),
                    layer,
                    false,
                )?);
            }
            self.layer.set(ptr);
        }
        if let Some(renderer) = self.renderer.borrow_mut().as_mut() {
            renderer.update_drawable_size(metrics.pixels);
        }
        Ok(())
    }
    pub(super) fn is_attached(&self) -> bool {
        !self.layer.get().is_null()
    }
    pub(super) fn detach(&self) {
        self.layer.set(std::ptr::null_mut());
        if let Some(renderer) = self.renderer.borrow_mut().as_mut() {
            renderer.set_view_layer(None);
        }
    }
    pub(super) fn sprite_atlas(&self) -> Rc<dyn PlatformAtlas> {
        self.renderer
            .borrow()
            .as_ref()
            .expect("attached Metal window")
            .sprite_atlas()
            .clone()
    }
    pub(super) fn draw(&self, scene: &Scene) -> DrawOutcome {
        let mut renderer = self.renderer.borrow_mut();
        let Some(renderer) = renderer.as_mut() else {
            return DrawOutcome::Suspended;
        };
        renderer.draw(scene)
    }
}

#[cfg(target_os = "watchos")]
pub(super) struct Surface {
    atlas: Rc<maui::canvas::Atlas>,
    renderer: RefCell<maui_renderer_coregraphics::Renderer>,
    attached: Cell<bool>,
}

#[cfg(target_os = "watchos")]
impl Default for Surface {
    fn default() -> Self {
        let atlas = Rc::default();
        let renderer = RefCell::new(maui_renderer_coregraphics::Renderer::new(Rc::clone(
            &atlas,
        )));
        Self {
            atlas,
            renderer,
            attached: Cell::new(false),
        }
    }
}

#[cfg(target_os = "watchos")]
impl Surface {
    pub(super) fn is_attached(&self) -> bool {
        self.attached.get()
    }
    pub(super) fn detach(&self) {
        self.attached.set(false);
    }
    pub(super) fn sprite_atlas(&self) -> Rc<dyn PlatformAtlas> {
        self.atlas.clone()
    }
    pub(super) fn draw(&self, scene: &Scene) -> DrawOutcome {
        if !self.is_attached() {
            return DrawOutcome::Suspended;
        }
        self.renderer.borrow_mut().draw(scene);
        DrawOutcome::Presented
    }
}

impl Surface {
    pub(super) fn gpu_specs(&self) -> Option<GpuSpecs> {
        #[cfg(target_os = "tvos")]
        {
            self.renderer.borrow().as_ref().map(|renderer| renderer.gpu_specs())
        }
        #[cfg(target_os = "watchos")]
        {
            None
        }
    }
}

// SAFETY: these are the main-thread callbacks declared by maui_platform_apple/src/host.h.
#[unsafe(no_mangle)]
extern "C" fn maui_apple_frame(ptr: *mut c_void, width: i32, height: i32, scale: f32) {
    if ptr.is_null() || width <= 0 || height <= 0 || !scale.is_finite() || scale <= 0. {
        return;
    }
    let Some(p) = session() else { return };
    let metrics = Metrics {
        pixels: size(DevicePixels(width), DevicePixels(height)),
        scale,
    };
    let changed = !p.surface.is_attached() || p.display.0.get() != metrics;
    #[cfg(target_os = "tvos")]
    let changed = changed || p.surface.layer.get() != ptr;
    #[cfg(target_os = "tvos")]
    {
        if changed && let Err(error) = p.surface.attach(ptr, metrics) {
            eprintln!("MAUI Metal surface: {error:#}");
            return;
        }
    }
    #[cfg(target_os = "watchos")]
    p.surface.attached.set(true);
    if changed {
        p.resize_surface(metrics);
    }
    if let Some(launch) = p.launch.take() {
        launch();
    }
    p.tick();
    #[cfg(target_os = "watchos")]
    // SAFETY: the CGContext belongs to SwiftUI for this synchronous draw only.
    unsafe {
        p.surface.renderer.borrow().present(ptr, scale);
    }
}

// SAFETY: matches the Swift view lifecycle callback.
#[unsafe(no_mangle)]
extern "C" fn maui_apple_activity(event: i32) {
    lifecycle(event)
}

#[cfg(target_os = "watchos")]
// SAFETY: watchOS sends a single touch in device pixels.
#[unsafe(no_mangle)]
extern "C" fn maui_apple_touch(action: i32, x: f32, y: f32) {
    touch(action, 0, x, y, 0)
}

#[cfg(target_os = "watchos")]
// SAFETY: matches the Digital Crown callback in host.h.
#[unsafe(no_mangle)]
extern "C" fn maui_apple_crown(delta: f32) {
    crown(delta)
}

#[cfg(target_os = "tvos")]
// SAFETY: TVSurface translates UIKit remote button presses to these six keys.
#[unsafe(no_mangle)]
extern "C" fn maui_apple_press(key: i32, down: bool) {
    let Some(p) = session() else { return };
    let Some(key) = ["left", "right", "up", "down", "enter", "space"].get(key as usize) else {
        return;
    };
    let keystroke = Keystroke {
        key: (*key).to_owned(),
        key_char: None,
        modifiers: Modifiers::default(),
    };
    let event = if down {
        PlatformInput::KeyDown(KeyDownEvent {
            keystroke,
            is_held: false,
            prefer_character_input: false,
        })
    } else {
        PlatformInput::KeyUp(KeyUpEvent { keystroke })
    };
    p.pending.borrow_mut().push(event);
}

// SAFETY: host.h uses byte counts and a pointer valid until the next poll.
#[unsafe(no_mangle)]
unsafe extern "C" fn maui_apple_exchange(bytes: *const u8, n: usize, len: *mut usize) -> *const u8 {
    // SAFETY: the Swift wrapper keeps Data alive for the call and copies the reply.
    unsafe { host::exchange(bytes, n, len) }
}
