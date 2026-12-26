//! Single-window, host-driven mobile event loop. Native callbacks queue input.
//! A display tick drains the queue outside the native input callback.
use anyhow::{Result, anyhow, ensure};
use futures::channel::oneshot;
use maui::*;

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
    any(target_os = "tvos", target_os = "watchos") => {
        mod apple;
        use apple::{OS, Surface};
        pub(crate) use apple::text_system;
        use maui_platform_apple::AppleDispatcher as Dispatcher;
    },
    _ => {
        mod gpu;
        use gpu::{OS, Surface, Native};
        pub(crate) use gpu::text_system;
        use maui::ThreadedDispatcher as Dispatcher;
    }
}

#[cfg(target_env = "ohos")]
#[doc(hidden)]
pub mod ohos;

#[doc(hidden)]
pub mod host;
mod state;
use state::FrameChanges;

struct Host {
    // The dispatcher owns a worker pool. Keep it across Activity recreation.
    dispatcher: Arc<Dispatcher>,
    platform: RefCell<Option<Rc<Mobile>>>,
    // Keep the host's borrowed buffer valid until its next poll.
    #[cfg(not(target_os = "android"))]
    reply: RefCell<String>,
    app: RefCell<Option<ApplicationHandle>>,
}
thread_local! {
    static HOST: Host = Host {
        dispatcher: Arc::new(Dispatcher::new()),
        platform: RefCell::default(),
        #[cfg(not(target_os = "android"))]
        reply: RefCell::default(),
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
#[cfg(any(target_os = "android", target_env = "ohos"))]
#[doc(hidden)]
pub mod clipboard;

struct Mobile {
    host: host::WindowHost,
    memory_warning: Callback<dyn FnMut()>,
    open_urls: Callback<dyn FnMut(Vec<String>)>,
    appearance: Callback<dyn FnMut()>,
    scale_changed: Callback<dyn FnMut()>,
    insets: Callback<dyn FnMut(WindowInsets)>,
    hover: Callback<dyn FnMut(bool)>,
    visible: Cell<bool>,
    app_visible: Cell<bool>,
    page_visible: Cell<bool>,
    window_focused: Cell<bool>,
    should_close: Callback<dyn FnMut() -> bool>,
    close: Callback<dyn FnOnce()>,

    #[cfg(any(target_os = "android", target_env = "ohos"))]
    clipboard: HostClipboard,
    surface: Surface,
    #[cfg(any(target_os = "tvos", target_os = "watchos"))]
    launch: RefCell<Option<Box<dyn FnOnce()>>>,
    display: Rc<Display>,
    text: Arc<dyn PlatformTextSystem>,
    executor: ForegroundExecutor,
    handle: Cell<Option<AnyWindowHandle>>,
    active: Cell<bool>,
    foreground: Cell<bool>,
    changes: Cell<FrameChanges>,
    pending: RefCell<Vec<PlatformInput>>,
    input_handler: RefCell<Option<PlatformInputHandler>>,
    #[cfg(target_env = "ohos")]
    peripherals: ohos::Input,
    frame: Callback<dyn FnMut(RequestFrameOptions)>,
    input: Callback<dyn FnMut(PlatformInput) -> DispatchEventResult>,
    resize: Callback<dyn FnMut(Size<Pixels>, f32)>,
    focus: Callback<dyn FnMut(bool)>,
    visibility: Callback<dyn FnMut(WindowVisibility)>,
    lifecycle: Callback<dyn FnMut(AppLifecyclePhase)>,
    exit: Callback<dyn FnMut() -> bool>,
}

impl Mobile {
    fn new() -> Self {
        Self {
            surface: Surface::default(),
            host: Default::default(),
            memory_warning: Default::default(),
            open_urls: Default::default(),
            appearance: Default::default(),
            scale_changed: Default::default(),
            insets: Default::default(),
            hover: Default::default(),
            visible: Cell::new(false),
            app_visible: Cell::new(false),
            page_visible: Cell::new(true),
            window_focused: Cell::new(true),
            should_close: Default::default(),
            close: Default::default(),

            #[cfg(any(target_os = "tvos", target_os = "watchos"))]
            launch: Default::default(),
            display: Rc::new(Display(Cell::new(Metrics {
                pixels: size(DevicePixels(1), DevicePixels(1)),
                scale: 1.,
            }))),
            text: text_system(),
            #[cfg(any(target_os = "android", target_env = "ohos"))]
            clipboard: Default::default(),
            executor: ForegroundExecutor::new(HOST.with(|host| host.dispatcher.clone())),
            handle: Cell::new(None),
            active: Cell::new(false),
            foreground: Cell::new(false),
            changes: Cell::new(FrameChanges {
                resized: true,
                redraw: true,
            }),
            pending: RefCell::default(),
            input_handler: RefCell::default(),
            #[cfg(target_env = "ohos")]
            peripherals: Default::default(),
            frame: Default::default(),
            input: Default::default(),
            resize: Default::default(),
            focus: Default::default(),
            visibility: Default::default(),
            lifecycle: Default::default(),
            exit: Default::default(),
        }
    }

    fn resize_surface(&self, metrics: Metrics) {
        let resized = self.display.0.replace(metrics) != metrics;
        FrameChanges::request(&self.changes, resized);
    }

    fn phase(&self, phase: AppLifecyclePhase) {
        if let Some(f) = self.lifecycle.borrow_mut().as_mut() {
            f(phase)
        }
    }
    fn app_visibility(&self, visible: bool) {
        if self.app_visible.replace(visible) != visible {
            self.phase(if visible {
                AppLifecyclePhase::Foreground
            } else {
                AppLifecyclePhase::Background
            });
        }
        self.update_window();
    }

    fn resume(&self, resumed: bool) {
        if resumed {
            self.app_visibility(true);
        }
        if self.foreground.replace(resumed) != resumed {
            self.phase(if resumed {
                AppLifecyclePhase::Active
            } else {
                AppLifecyclePhase::Inactive
            });
        }
        self.update_window();
    }

    fn update_window(&self) {
        // Scene visibility, app activation and input focus can change independently.
        let visible =
            self.app_visible.get() && self.page_visible.get() && self.surface.is_attached();
        let active = visible && self.foreground.get() && self.window_focused.get();
        let changed = self.visible.replace(visible) != visible;
        let focus_changed = self.active.replace(active) != active;
        if focus_changed && !active {
            self.pending.borrow_mut().clear();
            self.host.back_origin.set(None);
            self.host.keyboard.set(false);
            self.host.next_editor();
            #[cfg(any(target_os = "android", target_env = "ohos"))]
            self.clipboard.cancel_all();
            #[cfg(target_env = "ohos")]
            self.peripherals.reset();
        }
        if changed && let Some(f) = self.visibility.borrow_mut().as_mut() {
            f(if visible {
                WindowVisibility::Visible
            } else {
                WindowVisibility::Hidden
            })
        }
        if focus_changed && let Some(f) = self.focus.borrow_mut().as_mut() {
            f(active);
        }
        if changed || focus_changed {
            FrameChanges::request(&self.changes, false);
        }
    }
    fn tick(&self) {
        self.update_window();
        if !self.visible.get() || !self.foreground.get() {
            return;
        }
        let changes = self.changes.take();
        let metrics = self.display.0.get();
        if changes.resized
            && let Some(f) = self.resize.borrow_mut().as_mut()
        {
            f(metrics.logical(), metrics.scale)
        }
        let mut events = self.pending.take();
        if self.active.get()
            && let Some(input) = self.input.borrow_mut().as_mut()
        {
            for event in events.drain(..) {
                #[cfg(target_env = "ohos")]
                self.peripherals.dispatch(event, input, &self.input_handler);
                #[cfg(not(target_env = "ohos"))]
                input(event);
            }
        }
        if self.pending.borrow().is_empty() {
            events.clear();
            self.pending.replace(events);
        }
        if let Some(f) = self.frame.borrow_mut().as_mut() {
            f(RequestFrameOptions {
                force_render: changes.redraw,
                require_presentation: changes.redraw,
                ..Default::default()
            });
        }
    }
}

pub(crate) fn current_platform() -> Rc<dyn Platform> {
    session().unwrap_or_else(|| {
        let platform = Rc::new(Mobile::new());
        #[cfg(any(target_os = "tvos", target_os = "watchos"))]
        HOST.with(|host| host.platform.replace(Some(platform.clone())));
        platform
    })
}
fn session() -> Option<Rc<Mobile>> {
    HOST.with(|host| host.platform.borrow().clone())
}

#[cfg(any(target_os = "android", target_env = "ohos"))]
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
    configure: fn(Application) -> Application,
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
        platform.surface.attach(native, metrics)?;
        platform.resize_surface(metrics);
        return Ok(());
    }
    let platform = Rc::new(Mobile::new());
    platform.surface.attach(native, metrics)?;
    platform.resize_surface(metrics);
    HOST.with(|host| {
        host.platform.replace(Some(platform.clone()));
        host.dispatcher.set_main_waker(Arc::new(self::host::wake));
        #[cfg(any(target_os = "android", target_env = "ohos"))]
        maui_plugin::host::mobile::attach(self::host::wake);
        let app = configure(Application::with_platform(platform)).run_embedded(launch);
        host.app.replace(Some(app));
    });
    Ok(())
}

/// Deliver deferred UI work from the host display scheduler.
pub fn frame() {
    #[cfg(any(target_os = "android", target_env = "ohos"))]
    host::begin_frame();
    #[cfg(any(target_os = "android", target_env = "ohos"))]
    HOST.with(|host| host.dispatcher.run_ready_main_tasks());
    if let Some(p) = session() {
        p.tick()
    }
}
/// Supply device-pixel coordinates from the host input queue.
pub fn touch(action: i32, id: i32, x: f32, y: f32, age_ms: i64) {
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
    let Some(p) = session().filter(|p| p.active.get()) else {
        return;
    };
    let scale = p.display.0.get().scale;
    let event = TouchEvent {
        timestamp: Some(
            Instant::now()
                .checked_sub(Duration::from_millis(age_ms.clamp(0, 60000) as u64))
                .unwrap_or_else(Instant::now),
        ),
        id: TouchId(id as u64),
        phase,
        position: point(px(x / scale), px(y / scale)),
        ..Default::default()
    };
    p.pending.borrow_mut().push(PlatformInput::Touch(event));
}
/// A watch crown scrolls the viewport under its center in logical pixels.
#[cfg(any(target_os = "watchos", target_env = "ohos"))]
pub fn crown(delta: f32) {
    if !delta.is_finite() || delta == 0. {
        return;
    }
    let Some(p) = session() else { return };
    let event = ScrollEvent {
        position: p.display.bounds().center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(delta))),
        modifiers: Modifiers::default(),
        touch_phase: TouchPhase::Moved,
        source: ScrollSource::Pointer,
    };
    p.pending.borrow_mut().push(PlatformInput::Scroll(event));
}

/// Ask the application before a system close button ends the window.
#[cfg(target_env = "ohos")]
pub fn should_close() -> bool {
    session().is_none_or(|p| p.should_close.borrow_mut().as_mut().is_none_or(|f| f()))
}

/// Invoked from the host's scheduled foreground task, outside native OS callbacks.
pub fn lifecycle(event: i32) {
    let Some(p) = session() else { return };
    match event {
        4 => p.app_visibility(true),
        5 => {
            p.resume(false);
            p.app_visibility(false);
        }
        6 => {
            if let Some(f) = p.memory_warning.borrow_mut().as_mut() {
                f()
            }
        }
        7 | 8 => {
            p.window_focused.set(event == 7);
            p.update_window();
        }
        9 | 10 => {
            p.page_visible.set(event == 9);
            p.update_window();
        }
        0 | 1 => p.resume(event == 1),
        2 => {
            p.surface.detach();
            p.pending.borrow_mut().clear();
            p.update_window();
        }
        3 => {
            #[cfg(any(target_os = "android", target_env = "ohos"))]
            maui_plugin::host::mobile::detach();
            p.resume(false);
            p.app_visibility(false);
            if let Some(f) = p.close.take() {
                f()
            }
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
        #[cfg(any(target_os = "tvos", target_os = "watchos"))]
        {
            self.launch.replace(Some(f));
            apple::run();
        }
        #[cfg(any(target_os = "android", target_env = "ohos"))]
        f()
    }
    fn quit(&self) {
        self.foreground.set(false)
    }
    fn restart(&self, _: Option<PathBuf>, _: Vec<OsString>) {}
    fn activate(&self, _: bool) {}
    fn prevent_app_nap(&self, _reason: &str) -> ActivityGuard {
        #[cfg(any(target_os = "watchos", target_os = "tvos"))]
        return maui_platform_apple::AppleActivity::prevent_app_nap(_reason);
        #[cfg(not(any(target_os = "watchos", target_os = "tvos")))]
        ActivityGuard::noop()
    }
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
        params: WindowParams,
    ) -> Result<Box<dyn PlatformWindow>> {
        ensure!(
            self.handle.get().is_none(),
            "mobile hosts support one window"
        );
        ensure!(
            self.surface.is_attached(),
            "a native mobile surface must be attached first"
        );
        if let Some(title) = params.titlebar.and_then(|bar| bar.title) {
            self.host.title.set(&title);
            self.host.invalidate();
        }
        self.handle.set(Some(handle));
        // The host installs this reference before invoking the launch closure.
        Ok(Box::new(MobileWindow(
            session().ok_or_else(|| anyhow!("missing mobile host"))?,
        )))
    }
    fn window_appearance(&self) -> WindowAppearance {
        if self.host.dark.get() {
            WindowAppearance::Dark
        } else {
            WindowAppearance::Light
        }
    }
    fn on_memory_warning(&self, f: Box<dyn FnMut()>) {
        self.memory_warning.replace(Some(f));
    }
    fn on_open_urls(&self, f: Box<dyn FnMut(Vec<String>)>) {
        self.open_urls.replace(Some(f));
    }
    fn reduce_motion(&self) -> bool {
        self.host.preferences.borrow().reduce_motion
    }
    fn text_scale_factor(&self) -> f32 {
        self.host.preferences.borrow().text_scale
    }
    fn on_text_scale_factor_change(&self, f: Box<dyn FnMut()>) {
        self.scale_changed.replace(Some(f));
    }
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
    fn set_cursor_style(&self, style: CursorStyle) {
        if self
            .host
            .capabilities
            .get()
            .contains(WindowCapabilities::CURSOR)
            && self.host.cursor.replace(style) != style
        {
            self.host.invalidate()
        }
    }
    fn hide_cursor_until_mouse_moves(&self) {}
    fn is_cursor_visible(&self) -> bool {
        self.host
            .capabilities
            .get()
            .contains(WindowCapabilities::CURSOR)
    }
    fn should_auto_hide_scrollbars(&self) -> bool {
        true
    }
    fn read_from_clipboard(&self) -> Option<ClipboardItem> {
        None
    }
    fn read_from_clipboard_async(&self) -> Task<Result<Option<ClipboardItem>, ClipboardError>> {
        #[cfg(any(target_os = "android", target_env = "ohos"))]
        if self.active.get() {
            return self.clipboard.read(&self.executor);
        }
        Task::ready(Err(ClipboardError::Unavailable))
    }
    fn write_to_clipboard_async(&self, item: ClipboardItem) -> Task<Result<(), ClipboardError>> {
        #[cfg(any(target_os = "android", target_env = "ohos"))]
        if self.active.get() {
            return self.clipboard.write(item, &self.executor);
        }
        #[cfg(any(target_os = "tvos", target_os = "watchos"))]
        let _ = item;
        Task::ready(Err(ClipboardError::Unavailable))
    }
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

struct MobileWindow(Rc<Mobile>);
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
    fn a11y_init(&self, c: A11yCallbacks) {
        let host = &self.0.host;
        host.semantics.borrow_mut().init(c, host.reader.get());
    }
    fn a11y_tree_update(&self, t: accesskit::TreeUpdate) {
        if self
            .0
            .host
            .semantics
            .borrow_mut()
            .update(t, self.scale_factor())
        {
            self.0.host.invalidate();
        }
    }
    fn inactive_capabilities(&self) -> WindowCapabilities {
        if self.0.active.get() {
            WindowCapabilities::empty()
        } else {
            WindowCapabilities::CLIPBOARD
        }
    }
    fn pending_capabilities(&self) -> WindowCapabilities {
        use WindowCapabilities as C;
        if self.0.host.initialized.get() {
            return C::empty();
        }
        let common = C::TEXT_ENTRY
            | C::SOFT_KEYBOARD
            | C::SYSTEM_THEME
            | C::INSETS
            | C::ACCESSIBILITY
            | C::TEXT_SCALE
            | C::LOCALE
            | C::LAYOUT_DIRECTION
            | C::REDUCE_MOTION
            | C::HIGH_CONTRAST
            | C::MEMORY_WARNING
            | C::OPEN_URLS
            | C::LAUNCH_URLS;
        cfg_select! {
            any(target_env="ohos",target_os="android") => common | C::TEXT_INPUT | C::CLIPBOARD | C::KEYBOARD | C::SYSTEM_BACK | C::BACK_INTERCEPTION | C::CURSOR | C::RESIZE | C::MINIMIZE | C::MAXIMIZE | C::FULLSCREEN,
            _=>common
        }
    }
    fn capabilities(&self) -> WindowCapabilities {
        use WindowCapabilities as C;
        let common = C::APP_LIFECYCLE | self.0.host.capabilities.get();
        cfg_select! {
            target_os="tvos"=>common | C::KEYBOARD | C::DIRECTIONAL_FOCUS,
            _=>common
        }
    }
    fn system_preferences(&self) -> SystemPreferences {
        self.0.host.preferences.borrow().clone()
    }
    fn insets(&self) -> WindowInsets {
        self.0.host.insets.borrow().clone()
    }
    fn on_insets_changed(&self, f: Box<dyn FnMut(WindowInsets)>) {
        self.0.insets.replace(Some(f));
    }
    #[cfg(target_os = "android")]
    fn set_system_bar_appearance(&self, appearance: WindowAppearance) {
        let dark = matches!(
            appearance,
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        if self.0.host.dark_bars.replace(Some(dark)) != Some(dark) {
            self.0.host.invalidate();
        }
    }
    fn set_back_enabled(&self, enabled: bool) {
        if self.0.host.back.replace(enabled) != enabled {
            self.0.host.invalidate()
        }
    }
    fn set_text_input_configuration(&mut self, config: TextInputConfiguration) {
        let host = &self.0.host;
        // Changing the native editor invalidates callbacks from the old control.
        let mode = (config.multiline, config.purpose);
        let previous = host.configuration.replace(config);
        if host.keyboard.get() && mode != (previous.multiline, previous.purpose) {
            host.next_editor();
        } else {
            host.invalidate();
        }
    }
    fn text_input_state_changed(&self, change: TextInputStateChange) {
        match change {
            TextInputStateChange::FocusLost => {
                self.0.host.focus.set(None);
                self.hide_soft_keyboard()
            }
            TextInputStateChange::FocusGained => self.show_soft_keyboard(),
            _ => self.0.host.invalidate(),
        }
    }
    fn show_soft_keyboard(&self) {
        self.0.host.show_requested.set(true);
        self.0.host.keyboard.set(true);
        self.0.host.invalidate()
    }
    fn hide_soft_keyboard(&self) {
        if self.0.host.keyboard.replace(false) {
            self.0.host.show_requested.set(false);
            self.0.host.next_editor();
        }
    }

    fn bounds(&self) -> Bounds<Pixels> {
        self.0.display.bounds()
    }
    fn is_maximized(&self) -> bool {
        self.is_fullscreen() || self.0.host.maximized.get()
    }
    fn window_bounds(&self) -> WindowBounds {
        if self.is_fullscreen() {
            WindowBounds::Fullscreen(self.bounds())
        } else if self.is_maximized() {
            WindowBounds::Maximized(self.bounds())
        } else {
            WindowBounds::Windowed(self.bounds())
        }
    }
    fn content_size(&self) -> Size<Pixels> {
        self.bounds().size
    }
    fn resize(&mut self, size: Size<Pixels>) {
        let dims = [f32::from(size.width), f32::from(size.height)];
        if self.capabilities().contains(WindowCapabilities::RESIZE)
            && dims.iter().all(|x| x.is_finite() && *x > 0.)
        {
            self.0.host.requested_size.set(Some(dims));
            self.0.host.invalidate();
        }
    }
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
        cfg_select! {
            target_env = "ohos" => self.0.peripherals.position.get(),
            _ => Default::default()
        }
    }
    fn modifiers(&self) -> Modifiers {
        cfg_select! {
            target_env = "ohos" => self.0.peripherals.modifiers.get(),
            _ => Default::default()
        }
    }
    fn capslock(&self) -> Capslock {
        cfg_select! {
            target_env = "ohos" => self.0.peripherals.capslock.get(),
            _ => Default::default()
        }
    }
    fn set_input_handler(&mut self, h: PlatformInputHandler) {
        if self.0.host.focus.replace(Some(h.focus_id())) != Some(h.focus_id()) {
            self.0.host.next_editor();
        }
        self.0.input_handler.replace(Some(h));
    }
    fn take_input_handler(&mut self) -> Option<PlatformInputHandler> {
        self.0.input_handler.take()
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
        if self.0.visible.get() {
            WindowVisibility::Visible
        } else {
            WindowVisibility::Hidden
        }
    }
    fn is_hovered(&self) -> bool {
        cfg_select! {
            target_env = "ohos" => self.0.peripherals.hovered.get(),
            _ => false
        }
    }
    fn background_appearance(&self) -> WindowBackgroundAppearance {
        WindowBackgroundAppearance::Opaque
    }
    fn get_title(&self) -> String {
        self.0.host.title.get()
    }
    fn set_title(&mut self, title: &str) {
        self.0.host.title.set(title);
        self.0.host.invalidate();
    }
    fn set_background_appearance(&self, _: WindowBackgroundAppearance) {}
    fn minimize(&self) {
        if self.capabilities().contains(WindowCapabilities::MINIMIZE) {
            self.0.host.window_action.set(Some("minimize"));
            self.0.host.invalidate();
        }
    }
    fn zoom(&self) {
        if self.capabilities().contains(WindowCapabilities::MAXIMIZE) {
            self.0.host.window_action.set(Some("zoom"));
            self.0.host.invalidate();
        }
    }
    fn toggle_fullscreen(&self) {
        if self.capabilities().contains(WindowCapabilities::FULLSCREEN) {
            self.0
                .host
                .window_action
                .set(Some(if self.0.host.fullscreen.get() {
                    "restore"
                } else {
                    "fullscreen"
                }));
            self.0.host.invalidate();
        }
    }
    fn is_fullscreen(&self) -> bool {
        !self.capabilities().contains(WindowCapabilities::RESIZE) || self.0.host.fullscreen.get()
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
    fn on_hover_status_change(&self, f: Box<dyn FnMut(bool)>) {
        self.0.hover.replace(Some(f));
    }
    fn on_resize(&self, f: Box<dyn FnMut(Size<Pixels>, f32)>) {
        self.0.resize.replace(Some(f));
    }
    fn on_moved(&self, _: Box<dyn FnMut()>) {}
    fn on_display_changed(&self, _: Box<dyn FnMut()>) {}
    fn on_should_close(&self, f: Box<dyn FnMut() -> bool>) {
        self.0.should_close.replace(Some(f));
    }
    fn on_close(&self, f: Box<dyn FnOnce()>) {
        self.0.close.replace(Some(f));
    }
    fn on_appearance_changed(&self, f: Box<dyn FnMut()>) {
        self.0.appearance.replace(Some(f));
    }
    fn draw(&self, scene: &Scene) -> DrawOutcome {
        self.0.surface.draw(scene)
    }
    #[cfg(any(target_os = "android", target_env = "ohos"))]
    fn frame_waker(&self) -> Option<Rc<dyn Fn()>> {
        Some(Rc::new(host::wake))
    }
    #[cfg(any(target_os = "android", target_env = "ohos"))]
    fn schedule_frame(&self) {
        host::wake()
    }
    #[cfg(any(target_os = "tvos", target_os = "watchos"))]
    fn frame_waker(&self) -> Option<Rc<dyn Fn()>> {
        Some(Rc::new(apple::invalidate))
    }
    #[cfg(any(target_os = "tvos", target_os = "watchos"))]
    fn schedule_frame(&self) {
        apple::invalidate()
    }
    fn sprite_atlas(&self) -> Rc<dyn PlatformAtlas> {
        self.0.surface.sprite_atlas()
    }
    fn is_subpixel_rendering_supported(&self) -> bool {
        false
    }
    fn gpu_specs(&self) -> Option<GpuSpecs> {
        self.0.surface.gpu_specs()
    }
    fn update_ime_position(&self, _: Bounds<Pixels>) {}
}

#[cfg(target_os = "android")]
#[doc(hidden)]
pub use maui_platform_android::with_surface;

#[cfg(any(target_os = "android", target_env = "ohos"))]
/// Bind the app's launch callback to the generated host. One entry per cdylib.
#[macro_export]
macro_rules! mobile_entry {
    ($launch:path) => {
        $crate::mobile_entry!($launch, std::convert::identity);
    };
    ($launch:path,$configure:path) => {
        mod maui_entry {
            use super::*;
            use std::ffi::c_void;
            use $crate::mobile;
            fn attach(ptr: *mut c_void, w: i32, h: i32, scale: f32) -> bool {
                // SAFETY: both entry points retain a native window until this call returns.
                match unsafe { mobile::connect(ptr, w, h, scale, $launch, $configure) } {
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
            pub unsafe extern "system" fn Java_rs_maui_MauiActivity_connect(
                env: *mut c_void,
                _: *mut c_void,
                surface: *mut c_void,
                w: i32,
                h: i32,
                scale: f32,
            ) -> u8 {
                // SAFETY: connect is called from the Activity with a live JNIEnv.
                unsafe {
                    mobile::host::android::install(env);
                }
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
            pub extern "C" fn maui_should_close() -> bool {
                mobile::should_close()
            }
            #[cfg(target_env = "ohos")]
            // SAFETY: unique symbol declared in the N-API module.
            #[unsafe(no_mangle)]
            pub extern "C" fn maui_touch(action: i32, id: i32, x: f32, y: f32, age_ms: i64) {
                mobile::touch(action, id, x, y, age_ms)
            }
            #[cfg(target_os = "android")]
            // SAFETY: unique static JNI symbols on the generated plugin host.
            #[unsafe(no_mangle)]
            pub unsafe extern "system" fn Java_rs_maui_generated_MauiPluginHost_takeBytes(
                env: *mut c_void,
                _: *mut c_void,
                id: i32,
            ) -> *mut c_void {
                // SAFETY: JNI supplies the thread-local environment.
                unsafe { mobile::host::android::take_bytes(env, id) }
            }
            #[cfg(target_os = "android")]
            // SAFETY: unique static JNI symbol on the generated plugin host.
            #[unsafe(no_mangle)]
            pub unsafe extern "system" fn Java_rs_maui_generated_MauiPluginHost_replyBytes(
                env: *mut c_void,
                _: *mut c_void,
                id: i32,
                data: *mut c_void,
            ) {
                // SAFETY: Java keeps the array alive through this call.
                unsafe { mobile::host::android::reply_bytes(env, id, data) }
            }
            #[cfg(target_env = "ohos")]
            // SAFETY: the generated N-API module uses this exact C declaration.
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn maui_take_plugin_buffer(
                id: u32,
                state: *mut c_void,
                copy: unsafe extern "C" fn(*mut c_void, *const u8, usize),
            ) {
                // SAFETY: the N-API callback copies the slice synchronously.
                unsafe { mobile::host::take_plugin_buffer(id, state, copy) }
            }
            #[cfg(target_env = "ohos")]
            // SAFETY: the generated N-API module uses this exact C declaration.
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn maui_reply_plugin_buffer(id: u32, data: *const u8, n: usize) {
                // SAFETY: N-API keeps the ArrayBuffer live for this call.
                unsafe { mobile::host::reply_plugin_buffer(id, data, n) }
            }
            #[cfg(target_os = "android")]
            // SAFETY: declared on MauiActivity, passing only local references.
            #[unsafe(no_mangle)]
            pub unsafe extern "system" fn Java_rs_maui_MauiActivity_host(
                env: *mut c_void,
                _: *mut c_void,
                message: *mut c_void,
            ) -> *mut c_void {
                // SAFETY: the VM retains the arguments until this call returns.
                unsafe { mobile::host::android::exchange(env, message) }
            }
            #[cfg(target_env = "ohos")]
            // SAFETY: only called by the N-API adapter, which copies the response.
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn maui_host(
                message: *const u8,
                n: usize,
                len: *mut usize,
            ) -> *const u8 {
                // SAFETY: the adapter supplies a valid buffer or null and a writable length.
                unsafe { mobile::host::exchange(message, n, len) }
            }
            #[cfg(target_os = "android")]
            // SAFETY: JNI method declared by MauiActivity.
            #[unsafe(no_mangle)]
            pub extern "system" fn Java_rs_maui_MauiActivity_frame(
                _: *mut c_void,
                _: *mut c_void,
            ) -> i32 {
                mobile::frame();
                mobile::clipboard::command()
            }
            #[cfg(target_os = "android")]
            // SAFETY: JNI signature is declared on MauiActivity.
            #[unsafe(no_mangle)]
            pub extern "system" fn Java_rs_maui_MauiActivity_editShortcut(
                _: *mut c_void,
                _: *mut c_void,
                command: i32,
            ) -> u8 {
                u8::from(mobile::clipboard::shortcut(command))
            }
            #[cfg(target_os = "android")]
            // SAFETY: JNI signature is declared on MauiActivity.
            #[unsafe(no_mangle)]
            pub unsafe extern "system" fn Java_rs_maui_MauiActivity_clipboardText(
                env: *mut c_void,
                _: *mut c_void,
            ) -> *mut c_void {
                // SAFETY: the VM supplies this thread's JNIEnv.
                unsafe { mobile::clipboard::text(env) }
            }
            #[cfg(target_os = "android")]
            // SAFETY: JNI signature is declared on MauiActivity.
            #[unsafe(no_mangle)]
            pub unsafe extern "system" fn Java_rs_maui_MauiActivity_clipboardResult(
                env: *mut c_void,
                _: *mut c_void,
                id: i32,
                status: i32,
                text: *mut c_void,
            ) {
                // SAFETY: the VM keeps the local String reference live for this call.
                unsafe { mobile::clipboard::complete(env, id, status, text) }
            }
            #[cfg(target_env = "ohos")]
            // SAFETY: unique symbol with the signature declared in the OHOS N-API module.
            #[unsafe(no_mangle)]
            pub extern "C" fn maui_pointer(
                action: i32,
                button: i32,
                x: f32,
                y: f32,
                flags: u32,
                dx: f32,
                dy: f32,
            ) {
                mobile::ohos::pointer(action, button, x, y, flags, dx, dy)
            }
            #[cfg(target_env = "ohos")]
            // SAFETY: unique symbol with the signature declared in the OHOS N-API module.
            #[unsafe(no_mangle)]
            pub extern "C" fn maui_key(down: bool, code: u32, unicode: u32, flags: u32) {
                mobile::ohos::key(down, code, unicode, flags)
            }
            #[cfg(target_env = "ohos")]
            // SAFETY: unique symbol with the signature declared in the OHOS N-API module.
            #[unsafe(no_mangle)]
            pub extern "C" fn maui_reset_input() {
                mobile::ohos::reset_input()
            }
            #[cfg(target_env = "ohos")]
            // SAFETY: unique symbol with the signature declared in the OHOS N-API module.
            #[unsafe(no_mangle)]
            pub extern "C" fn maui_crown(delta: f32) {
                mobile::crown(delta)
            }
            #[cfg(target_env = "ohos")]
            // SAFETY: unique symbol with the signature declared in the OHOS N-API module.
            #[unsafe(no_mangle)]
            pub extern "C" fn maui_frame() -> i32 {
                mobile::frame();
                mobile::clipboard::command()
            }
            #[cfg(target_env = "ohos")]
            // SAFETY: signature matches the generated N-API adapter.
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn maui_clipboard_text(len: *mut usize) -> *const u8 {
                // SAFETY: the host copies the returned data before reentering MAUI.
                unsafe { mobile::clipboard::text(len) }
            }
            #[cfg(target_env = "ohos")]
            // SAFETY: signature matches the generated N-API adapter.
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn maui_clipboard_result(
                id: i32,
                status: i32,
                text: *const u8,
                len: usize,
            ) {
                // SAFETY: the host passes a temporary UTF-8 buffer or null.
                unsafe { mobile::clipboard::complete(id, status, text, len) }
            }
            #[cfg(target_os = "android")]
            // SAFETY: JNI method declared by MauiActivity.
            #[unsafe(no_mangle)]
            pub extern "system" fn Java_rs_maui_MauiActivity_lifecycle(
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
            pub extern "system" fn Java_rs_maui_MauiActivity_touch(
                _: *mut c_void,
                _: *mut c_void,
                action: i32,
                id: i32,
                x: f32,
                y: f32,
                age_ms: i64,
            ) {
                mobile::touch(action, id, x, y, age_ms)
            }
        }
    };
}
