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
    this: std::rc::Weak<PagePlatform>,
    atlas: Arc<Atlas>,
    display: Rc<Display>,
    text: Arc<super::text::CanvasText>,
    executor: ForegroundExecutor,
    handle: Cell<Option<AnyWindowHandle>>,
    active: Cell<bool>,
    dirty: Cell<bool>,
    frame: Callback<dyn FnMut(RequestFrameOptions)>,
    input: Callback<dyn FnMut(PlatformInput) -> DispatchEventResult>,
    resize: Callback<dyn FnMut(Size<Pixels>, f32)>,
    focus: Callback<dyn FnMut(bool)>,
    visibility: Callback<dyn FnMut(WindowVisibility)>,
    lifecycle: Callback<dyn FnMut(AppLifecyclePhase)>,
    exit: Callback<dyn FnMut() -> bool>,
}

enum PageTask {
    Run(RunnableVariant),
    Callback(Box<dyn FnOnce() + Send>),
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
    fn spawn_worker(&self, _: String, job: WorkerJob) {
        // WXWebAssembly page memory is private. A wx Worker cannot poll
        // Rust futures belonging to the page's instance.
        job(WorkerMode::Cooperative)
    }
    fn spawn_realtime(&self, f: Box<dyn FnOnce() + Send>) {
        self.0.push(Priority::High, PageTask::Callback(f))
    }
}

impl PagePlatform {
    pub(crate) fn new() -> Rc<Self> {
        let queue = Arc::new(Dispatcher::default());
        let atlas = Arc::new(Atlas::with_host_glyphs());
        Rc::new_cyclic(|weak| Self {
            this: weak.clone(),
            clipboard: Default::default(),
            downloads: Default::default(),
            drawing: RefCell::new(Frame::with_atlas(atlas.clone())),
            atlas,
            editor: Default::default(),
            keyboard: Cell::new(false),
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
        if self.active.replace(visible) != visible {
            if let Some(f) = self.visibility.borrow_mut().as_mut() {
                f(if visible {
                    WindowVisibility::Visible
                } else {
                    WindowVisibility::Hidden
                });
            }
            if let Some(f) = self.focus.borrow_mut().as_mut() {
                f(visible)
            }
            self.dirty.set(visible);
        }
    }

    pub(crate) fn touch(&self, phase: TouchPhase, x: u32, y: u32) {
        if let Some(f) = self.input.borrow_mut().as_mut() {
            f(PlatformInput::Touch(TouchEvent {
                id: TouchId(1),
                phase,
                position: point(px(x as f32 / 64.), px(y as f32 / 64.)),
                ..Default::default()
            }));
        }
    }

    pub(crate) fn edit(&self, text: &str) {
        if let Some(mut handler) = self.editor.take() {
            handler.replace_text_in_range(Some(0..u32::MAX as usize), text);
            self.editor.replace(Some(handler));
        }
    }

    pub(crate) fn keyboard_text(&self) -> Option<String> {
        if !self.keyboard.get() {
            return None;
        }
        let mut handler = self.editor.take()?;
        let value = handler.text_for_range(0..u32::MAX as usize, &mut None);
        self.editor.replace(Some(handler));
        value
    }

    pub(crate) fn opened(&self) -> bool {
        self.handle.get().is_some()
    }
    pub(crate) fn blur(&self) {
        self.keyboard.set(false)
    }

    pub(crate) fn pump(&self) {
        self.queue.0.pump(Instant::now(), 256, |task| match task {
            PageTask::Run(r) => {
                r.run();
            }
            PageTask::Callback(f) => f(),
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
        WindowAppearance::Light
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
        self.0.drawing.borrow_mut().encode(scene);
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
    fn show_soft_keyboard(&self) {
        self.0.keyboard.set(true)
    }
    fn hide_soft_keyboard(&self) {
        self.0.keyboard.set(false)
    }
    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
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
