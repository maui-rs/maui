//! A page owns an embedded MAUI window. All callbacks are driven after
//! the host has returned to its event loop, including timer wake-ups.
use anyhow::{Context as _, Result, anyhow, ensure};
use futures::channel::oneshot;
use maui::*;
use maui_renderer_webgl::{Atlas, Frame};
use maui_scheduler::CooperativeQueue;

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle as RawHandle,
};
use std::{
    cell::{Cell, RefCell},
    ffi::OsString,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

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
pub(crate) struct PagePlatform {
    pub(crate) clipboard: HostClipboard,
    pub(crate) downloads: Arc<super::http::Downloads>,
    queue: Arc<Dispatcher>,
    pub(crate) drawing: RefCell<Frame>,
    editor: RefCell<Option<PlatformInputHandler>>,
    keyboard: Cell<bool>,
    editor_id: Cell<Option<FocusId>>,
    generation: Cell<u32>,
    page_visible: Cell<bool>,
    settings_received: Cell<bool>,
    this: std::rc::Weak<PagePlatform>,
    atlas: Rc<Atlas>,
    display: Rc<Display>,
    pub(crate) text: Arc<super::text::CanvasText>,
    executor: ForegroundExecutor,
    handle: Cell<Option<AnyWindowHandle>>,
    active: Cell<bool>,
    dirty: Cell<bool>,
    frame: Callback<dyn FnMut(RequestFrameOptions)>,
    input: Callback<dyn FnMut(PlatformInput) -> DispatchEventResult>,
    resize: Callback<dyn FnMut(Size<Pixels>, f32)>,
    focus: Callback<dyn FnMut(bool)>,
    visibility: Callback<dyn FnMut(WindowVisibility)>,
    pub(crate) semantics: RefCell<HostSemantics>,
    app_active: Cell<Option<bool>>,
    preferences: RefCell<SystemPreferences>,
    dark: Cell<bool>,
    capabilities: Cell<WindowCapabilities>,
    insets: RefCell<WindowInsets>,
    inset_change: Callback<dyn FnMut(WindowInsets)>,
    theme_change: Callback<dyn FnMut()>,
    scale_change: Callback<dyn FnMut()>,
    pressure: Callback<dyn FnMut()>,
    config: RefCell<TextInputConfiguration>,
    lifecycle: Callback<dyn FnMut(AppLifecyclePhase)>,
    exit: Callback<dyn FnMut() -> bool>,
}

enum PageTask {
    Run(RunnableVariant),
}
#[derive(Default)]
struct Dispatcher(CooperativeQueue<PageTask>);
impl PlatformDispatcher for Dispatcher {
    fn is_main_thread(&self) -> bool {
        true
    }
    fn dispatch(&self, r: RunnableVariant, p: Priority) {
        self.0.push(p, PageTask::Run(r))
    }
    fn dispatch_on_main_thread(&self, r: RunnableVariant, p: Priority) {
        self.dispatch(r, p)
    }
    fn dispatch_after(&self, duration: Duration, r: RunnableVariant) {
        self.0.at(Instant::now() + duration, PageTask::Run(r))
    }
    fn spawn_worker(&self, _: String, _: ThreadPriority, job: WorkerJob) {
        // WXWebAssembly page memory is private. A wx Worker cannot poll
        // Rust futures belonging to the page's instance.
        job(WorkerMode::Cooperative)
    }
}

impl PagePlatform {
    pub(crate) fn new() -> Rc<Self> {
        let queue = Arc::new(Dispatcher::default());
        let atlas = Rc::new(Atlas::with_host_glyphs());
        Rc::new_cyclic(|weak| Self {
            this: weak.clone(),
            clipboard: Default::default(),
            downloads: Default::default(),
            drawing: RefCell::new(Frame::with_atlas(atlas.clone())),
            atlas,
            editor: Default::default(),
            keyboard: Cell::new(false),
            editor_id: Default::default(),
            generation: Cell::new(1),
            page_visible: Cell::new(true),
            settings_received: Cell::new(false),
            text: Arc::new(super::text::CanvasText::default()),
            display: Rc::new(Display(Cell::new(Metrics {
                pixels: size(DevicePixels(1), DevicePixels(1)),
                scale: 1.,
            }))),
            executor: ForegroundExecutor::new(queue.clone()),
            queue,
            active: Cell::new(true),
            dirty: Cell::new(true),
            handle: Default::default(),
            frame: Default::default(),
            input: Default::default(),
            resize: Default::default(),
            focus: Default::default(),
            visibility: Default::default(),
            semantics: Default::default(),
            app_active: Default::default(),
            preferences: Default::default(),
            dark: Default::default(),
            capabilities: Default::default(),
            insets: Default::default(),
            inset_change: Default::default(),
            theme_change: Default::default(),
            scale_change: Default::default(),
            pressure: Default::default(),
            config: Default::default(),
            lifecycle: Default::default(),
            exit: Default::default(),
        })
    }

    pub(crate) fn viewport(&self, w: u32, h: u32, scale: f32) -> Result<()> {
        ensure!(
            (1..=32768).contains(&w) && (1..=32768).contains(&h) && (0.25..=16.).contains(&scale),
            "invalid page size"
        );
        let metrics = Metrics {
            pixels: size(
                DevicePixels((w as f32 * scale).round() as i32),
                DevicePixels((h as f32 * scale).round() as i32),
            ),
            scale,
        };
        if self.display.0.replace(metrics) != metrics {
            self.dirty.set(true);
            if let Some(f) = self.resize.borrow_mut().as_mut() {
                f(metrics.logical(), scale)
            }
        }
        Ok(())
    }

    pub(crate) fn visible(&self, visible: bool) {
        if self.page_visible.replace(visible) != visible {
            if let Some(f) = self.visibility.borrow_mut().as_mut() {
                f(if visible {
                    WindowVisibility::Visible
                } else {
                    WindowVisibility::Hidden
                });
            }
            self.update_activity();
        }
    }

    fn update_activity(&self) {
        let active = self.page_visible.get() && self.app_active.get() != Some(false);
        if self.active.replace(active) == active {
            return;
        }
        if !active {
            self.clipboard.cancel_all();
            self.dismiss_editor();
        }
        self.dirty.set(active);
        if let Some(f) = self.focus.borrow_mut().as_mut() {
            f(active)
        }
    }

    pub(crate) fn host_event(&self, event: &super::Value) {
        use WindowCapabilities as Caps;
        let flag = |name: &str| event[name].as_bool().unwrap_or_default();
        let number = |name: &str| event[name].as_f64().unwrap_or_default() as f32;
        match event["type"].as_str() {
            Some("semantics") if self.active.get() => {
                if let Some(id) = event["id"].as_str() {
                    let name = event["action"].as_str().unwrap_or(if flag("focus") {
                        "focus"
                    } else {
                        "click"
                    });
                    let range =
                        event["start"]
                            .as_u64()
                            .zip(event["end"].as_u64())
                            .and_then(|(a, b)| {
                                Some([usize::try_from(a).ok()?, usize::try_from(b).ok()?])
                            });
                    self.semantics
                        .borrow()
                        .dispatch(id, name, event["text"].as_str(), range);
                }
            }
            Some("memory") => {
                if let Some(f) = self.pressure.borrow_mut().as_mut() {
                    f()
                }
            }
            Some("active") => {
                let active = flag("value");
                if self.app_active.replace(Some(active)) == Some(active) {
                    return;
                }
                self.update_activity();
                use AppLifecyclePhase::*;
                if let Some(f) = self.lifecycle.borrow_mut().as_mut() {
                    for phase in if active {
                        [Foreground, Active]
                    } else {
                        [Inactive, Background]
                    } {
                        f(phase)
                    }
                }
            }
            Some("settings") => {
                let mut caps = Caps::empty();
                for (name, cap) in [
                    ("theme", Caps::SYSTEM_THEME),
                    ("lifecycle", Caps::APP_LIFECYCLE),
                    ("memory", Caps::MEMORY_WARNING),
                    ("insets", Caps::INSETS),
                    ("clipboard", Caps::CLIPBOARD),
                ] {
                    caps.set(cap, flag(name))
                }
                let mut prefs =
                    SystemPreferences::from_locale(event["locale"].as_str().map(str::to_owned));
                let scale = number("scale");
                if scale.is_finite() && scale > 0. {
                    caps |= Caps::TEXT_SCALE;
                    prefs.text_scale = scale.clamp(0.5, 4.);
                }
                if let Some(rtl) = event["rtl"].as_bool() {
                    caps |= Caps::LAYOUT_DIRECTION;
                    prefs.right_to_left = rtl;
                }
                let caps_changed = self.capabilities.replace(caps) != caps;
                let initialized = !self.settings_received.replace(true);
                let previous = self.preferences.replace(prefs.clone());
                if previous.text_scale != prefs.text_scale
                    && let Some(f) = self.scale_change.borrow_mut().as_mut()
                {
                    f()
                }
                if self.dark.replace(flag("dark")) != flag("dark")
                    || previous != prefs
                    || caps_changed
                    || initialized
                {
                    self.dirty.set(true);
                    if let Some(f) = self.theme_change.borrow_mut().as_mut() {
                        f()
                    }
                }
                let edge = |k: &str| px(number(k).max(0.));
                let insets = WindowInsets {
                    safe_area: Edges {
                        top: edge("top"),
                        bottom: edge("bottom"),
                        left: edge("left"),
                        right: edge("right"),
                    },
                    ime: Edges {
                        bottom: edge("ime"),
                        ..Default::default()
                    },
                    ..Default::default()
                };
                if self.insets.replace(insets.clone()) != insets
                    && let Some(f) = self.inset_change.borrow_mut().as_mut()
                {
                    f(insets)
                }
            }
            _ => {}
        }
    }

    pub(crate) fn touch(&self, id: u64, phase: TouchPhase, x: u32, y: u32) {
        if self.active.get()
            && let Some(f) = self.input.borrow_mut().as_mut()
        {
            f(PlatformInput::Touch(TouchEvent {
                id: TouchId(id),
                phase,
                position: point(px(x as f32 / 64.), px(y as f32 / 64.)),
                ..Default::default()
            }));
        }
    }

    fn next_editor(&self) {
        self.generation
            .set(self.generation.get().wrapping_add(1).max(1));
    }

    fn dismiss_editor(&self) {
        if self.keyboard.replace(false) {
            self.next_editor()
        }
    }

    fn accepts(&self, session: u32) -> bool {
        self.active.get() && self.keyboard.get() && self.generation.get() == session
    }

    pub(crate) fn edit(&self, session: u32, text: &str, cursor: u32) {
        self.apply_edit(session, text, cursor);
    }

    fn apply_edit(&self, session: u32, text: &str, cursor: u32) -> bool {
        if !self.accepts(session) {
            return false;
        }
        if let Some(mut handler) = self.editor.take() {
            let cursor = if cursor == 0 {
                text.encode_utf16().count()
            } else {
                cursor as usize - 1
            };
            let applied = HostEdit {
                text: text.to_owned(),
                start: cursor,
                end: cursor,
                mark: None,
            }
            .apply(&mut handler);
            self.editor.replace(Some(handler));
            return applied;
        }
        false
    }

    pub(crate) fn keyboard_text(&self) -> Option<super::Value> {
        if !self.keyboard.get() {
            return None;
        }
        let mut handler = self.editor.take()?;
        let value = HostEdit::read(&mut handler).map(|edit| {
            let config = self.config.borrow();
            let kind = match config.purpose {
                TextInputPurpose::Number | TextInputPurpose::Phone => "number",
                TextInputPurpose::Decimal => "digit",
                _ => "text",
            };
            let action = match config.input_action {
                TextInputAction::Search => "search",
                TextInputAction::Send => "send",
                TextInputAction::Next => "next",
                TextInputAction::Go => "go",
                _ => "done",
            };
            super::json!({
                "session":self.generation.get(),
                "text": edit.text,
                "start": edit.start,
                "end": edit.end,
                "password": config.purpose == TextInputPurpose::Password,
                "kind": kind,
                "action": action,
                "multiline": config.multiline && config.purpose != TextInputPurpose::Password,
                "newline": config.multiline && matches!(config.input_action, TextInputAction::Enter | TextInputAction::Unspecified),
            })
        });
        self.editor.replace(Some(handler));
        value
    }

    pub(crate) fn opened(&self) -> bool {
        self.handle.get().is_some()
    }
    pub(crate) fn blur(&self, session: u32) {
        if self.accepts(session) {
            self.dismiss_editor();
        }
    }

    pub(crate) fn confirm(&self, session: u32, text: &str, cursor: u32) {
        if !self.apply_edit(session, text, cursor) || !self.accepts(session) {
            return;
        }
        if let Some(input) = self.input.borrow_mut().as_mut() {
            for event in PlatformInput::key_press("enter", Modifiers::default()) {
                input(event);
            }
        }
    }

    pub(crate) fn pump(&self) {
        self.queue.0.pump(Instant::now(), 256, |task| match task {
            PageTask::Run(r) => {
                r.run();
            }
        });
    }

    pub(crate) fn tick(&self, force: bool) {
        self.pump();
        if self.active.get()
            && let Some(f) = self.frame.borrow_mut().as_mut()
        {
            self.dirty.set(false);
            f(RequestFrameOptions {
                force_render: force,
                require_presentation: force,
                ..Default::default()
            });
        }
    }

    pub(crate) fn wake_in(&self) -> Option<u32> {
        if !self.active.get() {
            return None;
        }
        if self.dirty.get() {
            return Some(0);
        }
        self.queue
            .0
            .wake_in(Instant::now())
            .map(|delay| delay.as_nanos().div_ceil(1_000_000).min(i32::MAX as u128) as u32)
    }
}

struct Layout;
impl PlatformKeyboardLayout for Layout {
    fn id(&self) -> &str {
        "mp-wechat"
    }
    fn name(&self) -> &str {
        "System"
    }
}
fn unsupported<T>() -> Task<Result<T>> {
    Task::ready(Err(anyhow!("requires a WeChat plugin")))
}
fn prompt<T>() -> oneshot::Receiver<Result<Option<T>>> {
    let (tx, rx) = oneshot::channel();
    let _ = tx.send(Err(anyhow!("install a file picker plugin")));
    rx
}

impl Platform for PagePlatform {
    fn http_client(&self) -> Arc<dyn maui::http_client::HttpClient> {
        self.downloads.clone()
    }

    fn platform_info(&self) -> PlatformInfo {
        PlatformInfo {
            os: OperatingSystem::Unknown,
            target: PlatformTarget::MpWechat,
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
        self.active.set(false)
    }
    fn restart(&self, _: Option<PathBuf>, _: Vec<OsString>) {}
    fn activate(&self, _: bool) {}
    fn prevent_app_nap(&self, _: &str) -> ActivityGuard {
        ActivityGuard::noop()
    }
    #[cfg(target_os = "macos")]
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
        ensure!(self.handle.get().is_none(), "a WeChat page owns one window");
        self.handle.set(Some(handle));
        Ok(Box::new(PageWindow(
            self.this.upgrade().context("page disposed")?,
        )))
    }
    fn window_appearance(&self) -> WindowAppearance {
        if self.dark.get() {
            WindowAppearance::Dark
        } else {
            WindowAppearance::Light
        }
    }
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
    fn on_memory_warning(&self, f: Box<dyn FnMut()>) {
        self.pressure.replace(Some(f));
    }
    fn text_scale_factor(&self) -> f32 {
        self.preferences.borrow().text_scale
    }
    fn on_text_scale_factor_change(&self, f: Box<dyn FnMut()>) {
        self.scale_change.replace(Some(f));
    }
    fn on_app_lifecycle(&self, f: Box<dyn FnMut(AppLifecyclePhase)>) {
        self.lifecycle.replace(Some(f));
    }
    fn prevent_idle_sleep(&self, _: &str) -> Task<Result<ActivityGuard>> {
        unsupported()
    }
    fn app_path(&self) -> Result<PathBuf> {
        Err(anyhow!("a mini program has no executable path"))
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
    fn read_from_clipboard_async(&self) -> Task<Result<Option<ClipboardItem>, ClipboardError>> {
        if !self.active.get() {
            return Task::ready(Err(ClipboardError::Unavailable));
        }
        self.clipboard.read(&self.executor)
    }
    fn write_to_clipboard_async(&self, item: ClipboardItem) -> Task<Result<(), ClipboardError>> {
        if !self.active.get() {
            return Task::ready(Err(ClipboardError::Unavailable));
        }
        self.clipboard.write(item, &self.executor)
    }
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    fn read_from_primary(&self) -> Option<ClipboardItem> {
        None
    }
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    fn write_to_primary(&self, _: ClipboardItem) {}
    #[cfg(target_os = "macos")]
    fn read_from_find_pasteboard(&self) -> Option<ClipboardItem> {
        None
    }
    #[cfg(target_os = "macos")]
    fn write_to_find_pasteboard(&self, _: ClipboardItem) {}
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

struct PageWindow(Rc<PagePlatform>);
// The page's canvas has no native window or display handle.
impl HasWindowHandle for PageWindow {
    fn window_handle(&self) -> Result<RawHandle<'_>, HandleError> {
        Err(HandleError::Unavailable)
    }
}
impl HasDisplayHandle for PageWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Err(HandleError::Unavailable)
    }
}

impl PlatformWindow for PageWindow {
    fn a11y_init(&self, c: A11yCallbacks) {
        self.0.semantics.borrow_mut().init(c, true);
    }
    fn a11y_tree_update(&self, t: accesskit::TreeUpdate) {
        self.0.semantics.borrow_mut().update(t, self.scale_factor());
    }
    fn pending_capabilities(&self) -> WindowCapabilities {
        use WindowCapabilities as C;
        if self.0.settings_received.get() {
            C::empty()
        } else {
            C::CLIPBOARD
                | C::APP_LIFECYCLE
                | C::INSETS
                | C::SYSTEM_THEME
                | C::TEXT_SCALE
                | C::LOCALE
                | C::LAYOUT_DIRECTION
                | C::MEMORY_WARNING
        }
    }
    fn inactive_capabilities(&self) -> WindowCapabilities {
        if self.0.active.get() {
            WindowCapabilities::empty()
        } else {
            WindowCapabilities::CLIPBOARD
        }
    }
    fn capabilities(&self) -> maui::WindowCapabilities {
        use maui::WindowCapabilities as Caps;
        Caps::ACCESSIBILITY | Caps::TEXT_ENTRY | Caps::SOFT_KEYBOARD | self.0.capabilities.get()
    }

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
        if self.0.editor_id.replace(Some(h.focus_id())) != Some(h.focus_id()) {
            self.0.next_editor();
        }
        self.0.editor.replace(Some(h));
    }
    fn take_input_handler(&mut self) -> Option<PlatformInputHandler> {
        self.0.editor.take()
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
        if self.0.page_visible.get() {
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
    #[cfg(target_os = "windows")]
    fn on_hit_test_window_control(&self, _: Box<dyn FnMut() -> Option<WindowControlArea>>) {}
    fn on_close(&self, _: Box<dyn FnOnce()>) {}
    fn on_appearance_changed(&self, f: Box<dyn FnMut()>) {
        self.0.theme_change.replace(Some(f));
    }
    fn insets(&self) -> WindowInsets {
        self.0.insets.borrow().clone()
    }
    fn on_insets_changed(&self, f: Box<dyn FnMut(WindowInsets)>) {
        self.0.inset_change.replace(Some(f));
    }
    fn system_preferences(&self) -> SystemPreferences {
        self.0.preferences.borrow().clone()
    }
    fn set_text_input_configuration(&mut self, config: TextInputConfiguration) {
        // Changing the native editor invalidates callbacks from the old control.
        let mode = (config.multiline, config.purpose);
        let previous = self.0.config.replace(config);
        if self.0.keyboard.get() && mode != (previous.multiline, previous.purpose) {
            self.0.next_editor();
        }
    }
    fn draw(&self, scene: &Scene) -> DrawOutcome {
        self.0.drawing.borrow_mut().encode(scene);
        DrawOutcome::Presented
    }
    fn frame_waker(&self) -> Option<Rc<dyn Fn()>> {
        let window = self.0.this.clone();
        Some(Rc::new(move || {
            if let Some(platform) = window.upgrade() {
                platform.dirty.set(true)
            }
        }))
    }
    fn schedule_frame(&self) {
        self.0.dirty.set(true)
    }
    fn text_input_state_changed(&self, change: TextInputStateChange) {
        match change {
            TextInputStateChange::FocusGained => self.show_soft_keyboard(),
            TextInputStateChange::FocusLost => {
                self.0.editor_id.set(None);
                self.hide_soft_keyboard();
            }
            _ => {}
        }
    }
    fn show_soft_keyboard(&self) {
        self.0.keyboard.set(self.0.active.get())
    }
    fn hide_soft_keyboard(&self) {
        self.0.dismiss_editor()
    }
    fn sprite_atlas(&self) -> Rc<dyn PlatformAtlas> {
        self.0.atlas.clone()
    }
    fn is_subpixel_rendering_supported(&self) -> bool {
        false
    }
    fn gpu_specs(&self) -> Option<GpuSpecs> {
        None
    }
    fn update_ime_position(&self, _: Bounds<Pixels>) {}
}

#[cfg(test)]
mod tests {
    use super::{PagePlatform, PageWindow};
    #[cfg(target_os = "windows")]
    use maui::PlatformWindow;
    use maui::{ClipboardError, Platform};
    use raw_window_handle::{HandleError, HasDisplayHandle, HasWindowHandle};

    #[test]
    fn unavailable_clipboard_does_not_report_empty() {
        let platform = PagePlatform::new();
        let read = platform.read_from_clipboard_async();
        let id = platform
            .clipboard
            .start(|id, text| {
                assert!(text.is_none());
                id
            })
            .unwrap();
        platform.clipboard.complete(id, 1, None);
        platform.pump();
        assert!(matches!(
            futures::executor::block_on(read),
            Err(ClipboardError::Unavailable)
        ));
    }

    #[test]
    fn canvas_has_no_native_window_handle() {
        let window = PageWindow(PagePlatform::new());
        assert!(matches!(
            window.window_handle(),
            Err(HandleError::Unavailable)
        ));
        assert!(matches!(
            window.display_handle(),
            Err(HandleError::Unavailable)
        ));
        #[cfg(target_os = "windows")]
        assert!(window.get_raw_handle().0.is_null());
    }
}
