//! Single-window, host-driven mobile event loop. Native callbacks queue input.
//! A display tick drains the queue outside the native input callback.
use anyhow::{Result, anyhow, ensure};
use futures::channel::oneshot;
use maui::*;
use maui_renderer_wgpu::{CosmicTextSystem, GpuContext, WgpuRenderer, WgpuSurfaceConfig};
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle as RawHandle,
};
use std::{
    cell::{Cell, RefCell},
    ffi::{OsString, c_void},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

cfg_select! {
    target_os="android" => {
        use maui_platform_android::{AndroidWindow as Native, system_font_paths};
        const UI_FONTS: &[&str] = &["Roboto", "Noto Sans"];
        const OS: OperatingSystem = OperatingSystem::Android;
    },
    _ => {
        use maui_platform_ohos::{OhosWindow as Native, system_font_paths};
        const UI_FONTS: &[&str] = &["HarmonyOS Sans", "HarmonyOS Sans SC", "Huawei Sans", "Noto Sans"];
        const OS: OperatingSystem = OperatingSystem::Ohos;
    }
}

struct Host {
    // The dispatcher owns a worker pool. Keep it across Activity recreation.
    dispatcher: Arc<ThreadedDispatcher>,
    platform: RefCell<Option<Rc<Mobile>>>,
    app: RefCell<Option<ApplicationHandle>>,
}
thread_local! {
    static HOST: Host = Host {
        dispatcher: Arc::new(ThreadedDispatcher::new()),
        platform: RefCell::default(),
        app: RefCell::default(),
    };
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Metrics {
    pixels: Size<DevicePixels>,
    scale: f32,
}
impl Metrics {
    fn logical(self) -> Size<Pixels> {
        size(
            px(self.pixels.width.0 as f32 / self.scale),
            px(self.pixels.height.0 as f32 / self.scale),
        )
    }
    fn config(self) -> WgpuSurfaceConfig {
        WgpuSurfaceConfig {
            size: self.pixels,
            transparent: false,
            preferred_present_mode: None,
        }
    }
}

#[derive(Debug)]
struct Display(Cell<Metrics>);
impl PlatformDisplay for Display {
    fn id(&self) -> DisplayId {
        DisplayId::new(1)
    }
    fn uuid(&self) -> Result<uuid::Uuid> {
        Ok(uuid::Uuid::from_u128(1))
    }
    fn bounds(&self) -> Bounds<Pixels> {
        Bounds::new(Default::default(), self.0.get().logical())
    }
    fn refresh_interval(&self) -> Option<Duration> {
        None
    }
}

type Callback<F> = RefCell<Option<Box<F>>>;
struct Mobile {
    // Drop the GPU surface before the retained native window.
    renderer: RefCell<Option<WgpuRenderer>>,
    context: GpuContext,
    native: RefCell<Option<Native>>,
    display: Rc<Display>,
    text: Arc<CosmicTextSystem>,
    executor: ForegroundExecutor,
    handle: Cell<Option<AnyWindowHandle>>,
    active: Cell<bool>,
    foreground: Cell<bool>,
    dirty: Cell<bool>,
    pending: RefCell<Vec<TouchEvent>>,
    frame: Callback<dyn FnMut(RequestFrameOptions)>,
    input: Callback<dyn FnMut(PlatformInput) -> DispatchEventResult>,
    resize: Callback<dyn FnMut(Size<Pixels>, f32)>,
    focus: Callback<dyn FnMut(bool)>,
    visibility: Callback<dyn FnMut(WindowVisibility)>,
    lifecycle: Callback<dyn FnMut(AppLifecyclePhase)>,
    exit: Callback<dyn FnMut() -> bool>,
}

pub(crate) fn text_system() -> Arc<CosmicTextSystem> {
    Arc::new(CosmicTextSystem::new_mobile(
        system_font_paths(),
        UI_FONTS,
        "IBM Plex Sans",
        include_bytes!("../fonts/IBMPlexSans-Regular.ttf"),
    ))
}

impl Mobile {
    fn new() -> Self {
        Self {
            renderer: Default::default(),
            context: Default::default(),
            native: Default::default(),
            display: Rc::new(Display(Cell::new(Metrics {
                pixels: size(DevicePixels(1), DevicePixels(1)),
                scale: 1.,
            }))),
            text: text_system(),
            executor: ForegroundExecutor::new(HOST.with(|host| host.dispatcher.clone())),
            handle: Cell::new(None),
            active: Cell::new(false),
            foreground: Cell::new(false),
            dirty: Cell::new(true),
            pending: RefCell::default(),
            frame: Default::default(),
            input: Default::default(),
            resize: Default::default(),
            focus: Default::default(),
            visibility: Default::default(),
            lifecycle: Default::default(),
            exit: Default::default(),
        }
    }

    fn attach(&self, native: Native, metrics: Metrics) -> Result<()> {
        let mut slot = self.renderer.borrow_mut();
        if let Some(renderer) = slot.as_mut() {
            renderer.unconfigure_surface();
            let context = self.context.borrow();
            let gpu = context.as_ref().ok_or_else(|| anyhow!("no mobile GPU"))?;
            renderer.replace_surface(&native, metrics.config(), &gpu.instance)?;
        } else {
            *slot = Some(WgpuRenderer::new(
                self.context.clone(),
                &native,
                metrics.config(),
                None,
            )?);
        }
        self.native.replace(Some(native));
        self.display.0.set(metrics);
        self.dirty.set(true);
        Ok(())
    }

    fn activity(&self, active: bool) {
        if self.active.replace(active) == active {
            return;
        }
        if let Some(f) = self.lifecycle.borrow_mut().as_mut() {
            if active {
                f(AppLifecyclePhase::Foreground);
                f(AppLifecyclePhase::Active)
            } else {
                f(AppLifecyclePhase::Inactive);
                f(AppLifecyclePhase::Background)
            }
        }
        if let Some(f) = self.focus.borrow_mut().as_mut() {
            f(active)
        }
        if let Some(f) = self.visibility.borrow_mut().as_mut() {
            f(if active {
                WindowVisibility::Visible
            } else {
                WindowVisibility::Hidden
            })
        }
    }

    fn tick(&self) {
        let available = self.native.borrow().is_some();
        self.activity(available && self.foreground.get());
        if !self.active.get() {
            return;
        }
        let dirty = self.dirty.replace(false);
        let metrics = self.display.0.get();
        if dirty && let Some(f) = self.resize.borrow_mut().as_mut() {
            f(metrics.logical(), metrics.scale)
        }
        let mut events = self.pending.take();
        if let Some(input) = self.input.borrow_mut().as_mut() {
            for event in events.drain(..) {
                input(PlatformInput::Touch(event));
            }
        }
        if self.pending.borrow().is_empty() {
            events.clear();
            self.pending.replace(events);
        }
        if let Some(f) = self.frame.borrow_mut().as_mut() {
            f(RequestFrameOptions {
                force_render: dirty,
                require_presentation: dirty,
                ..Default::default()
            });
        }
    }
}

pub(crate) fn current_platform() -> Rc<dyn Platform> {
    session().unwrap_or_else(|| Rc::new(Mobile::new()))
}
fn session() -> Option<Rc<Mobile>> {
    HOST.with(|host| host.platform.borrow().clone())
}

/// Called on the host UI queue with a live native window. A recreated surface
/// reuses the application, atlas and device.
///
/// # Safety
/// The caller must pass the correct platform's live native window pointer and
/// call detach on the same thread before that surface is destroyed.
#[doc(hidden)]
pub unsafe fn connect(
    ptr: *mut c_void,
    width: i32,
    height: i32,
    scale: f32,
    launch: fn(&mut App),
) -> Result<()> {
    ensure!(
        width > 0 && height > 0 && scale.is_finite() && scale > 0.,
        "invalid mobile viewport"
    );
    let metrics = Metrics {
        pixels: size(DevicePixels(width), DevicePixels(height)),
        scale,
    };
    // SAFETY: the host retains its reference for the entire connect call.
    let native = unsafe { Native::retain(ptr) }.map_err(|_| anyhow!("invalid native window"))?;
    if let Some(platform) = session() {
        return platform.attach(native, metrics);
    }
    let platform = Rc::new(Mobile::new());
    platform.attach(native, metrics)?;
    HOST.with(|host| {
        host.platform.replace(Some(platform.clone()));
        let app = Application::with_platform(platform).run_embedded(launch);
        host.app.replace(Some(app));
    });
    Ok(())
}

/// Deliver deferred UI work from the host display scheduler.
pub fn frame() {
    HOST.with(|host| host.dispatcher.run_ready_main_tasks());
    if let Some(p) = session() {
        p.tick()
    }
}
/// Supply device-pixel coordinates from the host input queue.
pub fn touch(action: i32, id: i32, x: f32, y: f32) {
    let phase = match action {
        0 => TouchPhase::Started,
        1 => TouchPhase::Ended,
        2 => TouchPhase::Moved,
        3 => TouchPhase::Cancelled,
        _ => return,
    };
    if id < 0 || !x.is_finite() || !y.is_finite() {
        return;
    }
    let Some(p) = session() else { return };
    let scale = p.display.0.get().scale;
    let event = TouchEvent {
        id: TouchId(id as u64),
        phase,
        position: point(px(x / scale), px(y / scale)),
        ..Default::default()
    };
    p.pending.borrow_mut().push(event);
}
/// Invoked from the host's scheduled foreground task, outside native OS callbacks.
pub fn lifecycle(event: i32) {
    let Some(p) = session() else { return };
    match event {
        0 => {
            p.foreground.set(false);
            p.activity(false);
            p.pending.borrow_mut().clear();
        }
        1 => {
            p.foreground.set(true);
            p.dirty.set(true);
        }
        2 => {
            if let Some(renderer) = p.renderer.borrow_mut().as_mut() {
                renderer.unconfigure_surface()
            }
            p.native.take();
            p.pending.borrow_mut().clear();
        }
        3 => {
            p.activity(false);
            if let Some(f) = p.lifecycle.borrow_mut().as_mut() {
                f(AppLifecyclePhase::Disconnected)
            }
            if let Some(mut quit) = p.exit.take() {
                quit();
            }
            HOST.with(|host| {
                host.app.take();
                host.platform.take();
            });
        }
        _ => {}
    }
}

struct Layout;
impl PlatformKeyboardLayout for Layout {
    fn id(&self) -> &str {
        "mobile"
    }
    fn name(&self) -> &str {
        "System"
    }
}
fn unsupported<T>() -> Task<Result<T>> {
    Task::ready(Err(anyhow!("requires a mobile platform plugin")))
}
fn prompt<T>() -> oneshot::Receiver<Result<Option<T>>> {
    let (tx, rx) = oneshot::channel();
    let _ = tx.send(Err(anyhow!("install a file picker plugin")));
    rx
}

impl Platform for Mobile {
    fn platform_info(&self) -> PlatformInfo {
        PlatformInfo {
            os: OS,
            target: PlatformTarget::Native,
        }
    }
    fn foreground_executor(&self) -> ForegroundExecutor {
        self.executor.clone()
    }
    fn text_system(&self) -> Arc<dyn PlatformTextSystem> {
        self.text.clone()
    }
    fn run(&self, f: Box<dyn FnOnce()>) {
        f()
    }
    fn quit(&self) {
        self.foreground.set(false)
    }
    fn restart(&self, _: Option<PathBuf>, _: Vec<OsString>) {}
    fn activate(&self, _: bool) {}
    fn hide(&self) {}
    fn displays(&self) -> Vec<Rc<dyn PlatformDisplay>> {
        vec![self.display.clone()]
    }
    fn primary_display(&self) -> Option<Rc<dyn PlatformDisplay>> {
        Some(self.display.clone())
    }
    fn on_displays_changed(&self, _: Box<dyn FnMut()>) {}
    fn active_window(&self) -> Option<AnyWindowHandle> {
        self.handle.get().filter(|_| self.active.get())
    }
    fn open_window(
        &self,
        handle: AnyWindowHandle,
        _: WindowParams,
    ) -> Result<Box<dyn PlatformWindow>> {
        ensure!(
            self.handle.get().is_none(),
            "mobile hosts support one window"
        );
        ensure!(
            self.renderer.borrow().is_some(),
            "a native mobile surface must be attached first"
        );
        self.handle.set(Some(handle));
        // The host installs this reference before invoking the launch closure.
        Ok(Box::new(MobileWindow(
            session().ok_or_else(|| anyhow!("missing mobile host"))?,
            None,
        )))
    }
    fn window_appearance(&self) -> WindowAppearance {
        WindowAppearance::Light
    }
    fn open_url(&self, _: &str) {}
    fn on_open_urls(&self, _: Box<dyn FnMut(Vec<String>)>) {}
    fn register_url_scheme(&self, _: &str) -> Task<Result<()>> {
        unsupported()
    }
    fn prompt_for_paths(
        &self,
        _: PathPromptOptions,
    ) -> oneshot::Receiver<Result<Option<Vec<PathBuf>>>> {
        prompt()
    }
    fn prompt_for_new_path(
        &self,
        _: &Path,
        _: Option<&str>,
    ) -> oneshot::Receiver<Result<Option<PathBuf>>> {
        prompt()
    }
    fn reveal_path(&self, _: &Path) {}
    fn open_with_system(&self, _: &Path) {}
    fn on_quit(&self, f: Box<dyn FnMut() -> bool>) {
        self.exit.replace(Some(f));
    }
    fn on_reopen(&self, _: Box<dyn FnMut()>) {}
    fn on_app_lifecycle(&self, f: Box<dyn FnMut(AppLifecyclePhase)>) {
        self.lifecycle.replace(Some(f));
    }
    fn prevent_idle_sleep(&self, _: &str) -> Task<Result<ActivityGuard>> {
        unsupported()
    }
    fn app_path(&self) -> Result<PathBuf> {
        Ok(std::env::current_exe()?)
    }
    fn path_for_auxiliary_executable(&self, _: &str) -> Result<PathBuf> {
        Err(anyhow!("no auxiliary executables"))
    }
    fn set_cursor_style(&self, _: CursorStyle) {}
    fn hide_cursor_until_mouse_moves(&self) {}
    fn is_cursor_visible(&self) -> bool {
        false
    }
    fn should_auto_hide_scrollbars(&self) -> bool {
        true
    }
    fn read_from_clipboard(&self) -> Option<ClipboardItem> {
        None
    }
    fn write_to_clipboard_async(&self, _: ClipboardItem) -> Task<Result<(), ClipboardError>> {
        Task::ready(Err(ClipboardError::Unavailable))
    }
    #[cfg(target_env = "ohos")]
    fn read_from_primary(&self) -> Option<ClipboardItem> {
        None
    }
    #[cfg(target_env = "ohos")]
    fn write_to_primary(&self, _: ClipboardItem) {}
    fn write_credentials(&self, _: &str, _: &str, _: &[u8]) -> Task<Result<()>> {
        unsupported()
    }
    fn read_credentials(&self, _: &str) -> Task<Result<Option<(String, Vec<u8>)>>> {
        unsupported()
    }
    fn delete_credentials(&self, _: &str) -> Task<Result<()>> {
        unsupported()
    }
    fn keyboard_layout(&self) -> Box<dyn PlatformKeyboardLayout> {
        Box::new(Layout)
    }
    fn on_keyboard_layout_change(&self, _: Box<dyn FnMut()>) {}
}

struct MobileWindow(Rc<Mobile>, Option<PlatformInputHandler>);
// A surface can disappear while the Rust window is still alive. Never lend a
// raw handle that may outlive the current native surface.
impl HasWindowHandle for MobileWindow {
    fn window_handle(&self) -> Result<RawHandle<'_>, HandleError> {
        Err(HandleError::Unavailable)
    }
}
impl HasDisplayHandle for MobileWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Err(HandleError::Unavailable)
    }
}

impl PlatformWindow for MobileWindow {
    fn bounds(&self) -> Bounds<Pixels> {
        self.0.display.bounds()
    }
    fn is_maximized(&self) -> bool {
        true
    }
    fn window_bounds(&self) -> WindowBounds {
        WindowBounds::Fullscreen(self.bounds())
    }
    fn content_size(&self) -> Size<Pixels> {
        self.bounds().size
    }
    fn resize(&mut self, _: Size<Pixels>) {}
    fn scale_factor(&self) -> f32 {
        self.0.display.0.get().scale
    }
    fn appearance(&self) -> WindowAppearance {
        self.0.window_appearance()
    }
    fn display(&self) -> Option<Rc<dyn PlatformDisplay>> {
        self.0.primary_display()
    }
    fn mouse_position(&self) -> Point<Pixels> {
        Default::default()
    }
    fn modifiers(&self) -> Modifiers {
        Default::default()
    }
    fn capslock(&self) -> Capslock {
        Default::default()
    }
    fn set_input_handler(&mut self, h: PlatformInputHandler) {
        self.1 = Some(h)
    }
    fn take_input_handler(&mut self) -> Option<PlatformInputHandler> {
        self.1.take()
    }
    fn prompt(
        &self,
        _: PromptLevel,
        _: &str,
        _: Option<&str>,
        _: &[PromptButton],
    ) -> Option<oneshot::Receiver<usize>> {
        None
    }
    fn activate(&self) {}
    fn is_active(&self) -> bool {
        self.0.active.get()
    }
    fn visibility(&self) -> WindowVisibility {
        if self.is_active() {
            WindowVisibility::Visible
        } else {
            WindowVisibility::Hidden
        }
    }
    fn is_hovered(&self) -> bool {
        false
    }
    fn background_appearance(&self) -> WindowBackgroundAppearance {
        WindowBackgroundAppearance::Opaque
    }
    fn set_title(&mut self, _: &str) {}
    fn set_background_appearance(&self, _: WindowBackgroundAppearance) {}
    fn minimize(&self) {}
    fn zoom(&self) {}
    fn toggle_fullscreen(&self) {}
    fn is_fullscreen(&self) -> bool {
        true
    }
    fn on_request_frame(&self, f: Box<dyn FnMut(RequestFrameOptions)>) {
        self.0.frame.replace(Some(f));
    }
    fn on_input(&self, f: Box<dyn FnMut(PlatformInput) -> DispatchEventResult>) {
        self.0.input.replace(Some(f));
    }
    fn on_active_status_change(&self, f: Box<dyn FnMut(bool)>) {
        self.0.focus.replace(Some(f));
    }
    fn on_visibility_change(&self, f: Box<dyn FnMut(WindowVisibility)>) {
        self.0.visibility.replace(Some(f));
    }
    fn on_hover_status_change(&self, _: Box<dyn FnMut(bool)>) {}
    fn on_resize(&self, f: Box<dyn FnMut(Size<Pixels>, f32)>) {
        self.0.resize.replace(Some(f));
    }
    fn on_moved(&self, _: Box<dyn FnMut()>) {}
    fn on_display_changed(&self, _: Box<dyn FnMut()>) {}
    fn on_should_close(&self, _: Box<dyn FnMut() -> bool>) {}
    fn on_hit_test_window_control(&self, _: Box<dyn FnMut() -> Option<WindowControlArea>>) {}
    fn on_close(&self, _: Box<dyn FnOnce()>) {}
    fn on_appearance_changed(&self, _: Box<dyn FnMut()>) {}
    fn draw(&self, scene: &Scene) {
        let mut renderer = self.0.renderer.borrow_mut();
        if let Some(r) = renderer.as_mut()
            && let Some(window) = self.0.native.borrow().as_ref()
        {
            if r.device_lost() && r.recover(window).is_err() {
                self.0.dirty.set(true);
                return;
            }
            if !r.draw(scene) {
                self.0.dirty.set(true)
            }
        }
    }
    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        self.0
            .renderer
            .borrow()
            .as_ref()
            .expect("renderer exists while window is alive")
            .sprite_atlas()
            .clone()
    }
    fn is_subpixel_rendering_supported(&self) -> bool {
        false
    }
    fn gpu_specs(&self) -> Option<GpuSpecs> {
        self.0.renderer.borrow().as_ref()?.gpu_specs()
    }
    fn update_ime_position(&self, _: Bounds<Pixels>) {}
}

#[cfg(target_os = "android")]
#[doc(hidden)]
pub use maui_platform_android::with_surface;

/// Bind the app's launch callback to the generated host. One entry per cdylib.
#[macro_export]
macro_rules! mobile_entry {
    ($launch:path) => {
        mod maui_entry {
            use super::*;
            use std::ffi::c_void;
            use $crate::mobile;
            fn attach(ptr: *mut c_void, w: i32, h: i32, scale: f32) -> bool {
                // SAFETY: both entry points retain a native window until this call returns.
                match unsafe { mobile::connect(ptr, w, h, scale, $launch) } {
                    Ok(()) => true,
                    Err(error) => {
                        eprintln!("MAUI surface error: {error:#}");
                        false
                    }
                }
            }
            #[cfg(target_os = "android")]
            // SAFETY: the generated Activity declares exactly this JNI signature.
            #[unsafe(no_mangle)]
            pub unsafe extern "system" fn Java_dev_maui_MauiActivity_connect(
                env: *mut c_void,
                _: *mut c_void,
                surface: *mut c_void,
                w: i32,
                h: i32,
                scale: f32,
            ) -> u8 {
                // SAFETY: JNI supplies live local references for the duration of this call.
                unsafe { mobile::with_surface(env, surface, |ptr| attach(ptr, w, h, scale)) as u8 }
            }
            #[cfg(target_env = "ohos")]
            // SAFETY: the host adapter supplies a retained OHNativeWindow.
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn maui_connect(
                ptr: *mut c_void,
                w: i32,
                h: i32,
                scale: f32,
            ) -> bool {
                attach(ptr, w, h, scale)
            }
            #[cfg(target_env = "ohos")]
            // SAFETY: unique symbol with the signature declared in the OHOS N-API module.
            #[unsafe(no_mangle)]
            pub extern "C" fn maui_touch(action: i32, id: i32, x: f32, y: f32) {
                mobile::touch(action, id, x, y)
            }
            #[cfg(target_os = "android")]
            // SAFETY: JNI method declared by MauiActivity.
            #[unsafe(no_mangle)]
            pub extern "system" fn Java_dev_maui_MauiActivity_frame(
                _: *mut c_void,
                _: *mut c_void,
            ) {
                mobile::frame()
            }
            #[cfg(target_env = "ohos")]
            // SAFETY: unique symbol with the signature declared in the OHOS N-API module.
            #[unsafe(no_mangle)]
            pub extern "C" fn maui_frame() {
                mobile::frame()
            }
            #[cfg(target_os = "android")]
            // SAFETY: JNI method declared by MauiActivity.
            #[unsafe(no_mangle)]
            pub extern "system" fn Java_dev_maui_MauiActivity_lifecycle(
                _: *mut c_void,
                _: *mut c_void,
                event: i32,
            ) {
                mobile::lifecycle(event)
            }
            #[cfg(target_env = "ohos")]
            // SAFETY: unique symbol with the signature declared in the OHOS N-API module.
            #[unsafe(no_mangle)]
            pub extern "C" fn maui_lifecycle(event: i32) {
                mobile::lifecycle(event)
            }
            #[cfg(target_os = "android")]
            // SAFETY: JNI method declared by MauiActivity.
            #[unsafe(no_mangle)]
            pub extern "system" fn Java_dev_maui_MauiActivity_touch(
                _: *mut c_void,
                _: *mut c_void,
                action: i32,
                id: i32,
                x: f32,
                y: f32,
            ) {
                mobile::touch(action, id, x, y)
            }
        }
    };
}
