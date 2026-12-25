use crate::display::WebDisplay;
use crate::event_translation::TouchIds;
use crate::events::{ClickState, EventListenerHandle, WebEventListeners, is_mac_platform};
use crate::ime_mirror::ImeMirror;
use crate::platform::WebWindowLifecycle;
use crate::viewport::WebViewport;
use std::{cell::Cell, cell::RefCell, rc::Rc};

use maui::{
    AnyWindowHandle, Bounds, Capslock, Decorations, DevicePixels, DispatchEventResult,
    FrameRequestSource, GpuSpecs, Modifiers, MouseButton, Pixels, PlatformAtlas, PlatformDisplay,
    PlatformInput, PlatformInputHandler, PlatformWindow, Point, PromptButton, PromptLevel,
    RequestFrameOptions, ResizeEdge, Scene, Size, TextInputConfiguration, TextInputStateChange,
    WindowAppearance, WindowBackgroundAppearance, WindowBounds, WindowControls, WindowInsets,
    WindowParams, WindowVisibility, px,
};
use maui_renderer_wgpu::{WgpuContext, WgpuRenderer, WgpuSurfaceConfig, wgpu};
use wasm_bindgen::prelude::*;

#[derive(Default)]
pub(crate) struct WebWindowCallbacks {
    pub(crate) request_frame: Option<Box<dyn FnMut(RequestFrameOptions)>>,
    pub(crate) input: Option<Box<dyn FnMut(PlatformInput) -> DispatchEventResult>>,
    pub(crate) active_status_change: Option<Box<dyn FnMut(bool)>>,
    pub(crate) visibility_change: Option<Box<dyn FnMut(WindowVisibility)>>,
    pub(crate) hover_status_change: Option<Box<dyn FnMut(bool)>>,
    pub(crate) resize: Option<Box<dyn FnMut(Size<Pixels>, f32)>>,
    pub(crate) visual_viewport_changed: Option<Box<dyn FnMut()>>,
    pub(crate) moved: Option<Box<dyn FnMut()>>,
    pub(crate) should_close: Option<Box<dyn FnMut() -> bool>>,
    pub(crate) close: Option<Box<dyn FnOnce()>>,
    pub(crate) appearance_changed: Option<Box<dyn FnMut()>>,
}

pub(crate) struct WebWindowMutableState {
    pub(crate) renderer: WgpuRenderer,
    background_appearance: WindowBackgroundAppearance,
    pub(crate) bounds: Bounds<Pixels>,
    pub(crate) scale_factor: f32,
    pub(crate) max_texture_dimension: u32,
    pub(crate) input_handler: Option<PlatformInputHandler>,
    pub(crate) is_fullscreen: bool,
    pub(crate) is_active: bool,
    pub(crate) visibility: WindowVisibility,
    pub(crate) is_hovered: bool,
    pub(crate) mouse_position: Point<Pixels>,
    pub(crate) modifiers: Modifiers,
    pub(crate) capslock: Capslock,
}

pub(crate) struct WebWindowInner {
    pub(crate) browser_window: web_sys::Window,
    pub(crate) canvas: web_sys::HtmlCanvasElement,
    pub(crate) ime_mirror: ImeMirror,
    pub(crate) viewport: RefCell<WebViewport>,
    pub(crate) has_device_pixel_support: bool,
    pub(crate) is_mac: bool,
    pub(crate) touch_input: bool,
    pub(crate) state: RefCell<WebWindowMutableState>,
    pub(crate) callbacks: RefCell<WebWindowCallbacks>,
    pub(crate) click_state: RefCell<ClickState>,
    pub(crate) touch_ids: RefCell<TouchIds>,
    pub(crate) pressed_button: Cell<Option<MouseButton>>,
    pub(crate) last_physical_size: Cell<(u32, u32)>,
    pub(crate) notify_scale: Cell<bool>,
    // A single DOM textarea serves every field. Only its original editor
    // can consume updates from a composition started before a focus change.
    pub(crate) composition_owner: Cell<Option<maui::FocusId>>,
    // An asynchronous image paste is valid only for the original selection.
    pub(crate) paste_revision: Cell<u64>,
    /// Set while the hidden input is refocused to show or hide the keyboard.
    /// That is a keyboard-visibility hint, not a real activity change;
    /// letting the focus/blur listeners report it would re-enter MAUI
    /// synchronously from inside an input dispatch, and a `RefCell`
    /// double-borrow panic on wasm never unwinds, wedging the app.
    pub(crate) suppress_focus_status_events: Cell<bool>,
    /// The visual viewport height when the current pointer gesture began.
    /// A mid-gesture change means the software keyboard opened or closed and
    /// reflowed the layout, so the release position no longer refers to what
    /// the user aimed at.
    pub(crate) gesture_start_visual_viewport_height: Cell<f64>,
    /// A touch that may still resolve into a tap: its pointer id and starting
    /// position, cleared once it travels beyond touch slop. Virtual keyboard
    /// and IME focus may only change when a touch release completes a tap;
    /// pans must leave them untouched, or scrolling over editable content
    /// flickers the keyboard and drags the caret around.
    pub(crate) touch_tap_candidate: Cell<Option<(i32, Point<Pixels>)>>,
    mql_handle: RefCell<Option<MqlHandle>>,
    pending_physical_size: Cell<Option<(u32, u32)>>,
    raf_id: Cell<Option<i32>>,
    raf_function: RefCell<Option<js_sys::Function>>,
}

// Stable DOM peers preserve assistive focus across canvas redraws.
#[derive(Default)]
struct DomSemantics {
    adapter: maui::HostSemantics,
    root: Option<web_sys::Element>,
    listeners: Vec<EventListenerHandle>,
    nodes: std::collections::HashMap<String, web_sys::Element>,
}

impl Drop for DomSemantics {
    fn drop(&mut self) {
        if let Some(root) = self.root.take() {
            root.remove()
        }
    }
}

pub struct WebWindow {
    semantics: Rc<RefCell<DomSemantics>>,
    inner: Rc<WebWindowInner>,
    display: Rc<dyn PlatformDisplay>,
    lifecycle: Rc<Cell<WebWindowLifecycle>>,
    active_window: Rc<RefCell<Option<AnyWindowHandle>>>,
    _raf_closure: Closure<dyn FnMut()>,
    _resize_observer: Option<web_sys::ResizeObserver>,
    _resize_observer_closure: Closure<dyn FnMut(js_sys::Array)>,
    _safe_area_observer: Option<web_sys::ResizeObserver>,
    _safe_area_observer_closure: Closure<dyn FnMut(js_sys::Array)>,
    _event_listeners: WebEventListeners,
}

impl WebWindow {
    pub(crate) fn prepare_canvas(
        browser_window: &web_sys::Window,
    ) -> anyhow::Result<web_sys::HtmlCanvasElement> {
        let document = browser_window
            .document()
            .ok_or_else(|| anyhow::anyhow!("No `document` found on window"))?;
        let canvas: web_sys::HtmlCanvasElement = document
            .create_element("canvas")
            .map_err(|error| anyhow::anyhow!("Failed to create canvas element: {error:?}"))?
            .dyn_into()
            .map_err(|error| anyhow::anyhow!("Created element is not a canvas: {error:?}"))?;
        canvas.set_tab_index(-1);

        let style = canvas.style();
        for (property, value) in [
            ("width", "100%"),
            ("height", "100%"),
            ("display", "block"),
            ("outline", "none"),
            ("touch-action", "none"),
            ("-webkit-touch-callout", "none"),
            ("user-select", "none"),
            ("-webkit-user-select", "none"),
        ] {
            style.set_property(property, value).map_err(|error| {
                anyhow::anyhow!("Failed to set canvas {property} style: {error:?}")
            })?;
        }

        let body = document
            .body()
            .ok_or_else(|| anyhow::anyhow!("No `body` found on document"))?;
        body.append_child(&canvas)
            .map_err(|error| anyhow::anyhow!("Failed to append canvas to body: {error:?}"))?;
        Ok(canvas)
    }

    pub(crate) fn new(
        _handle: AnyWindowHandle,
        params: WindowParams,
        context: &WgpuContext,
        canvas: web_sys::HtmlCanvasElement,
        surface: wgpu::Surface<'static>,
        browser_window: web_sys::Window,
        lifecycle: Rc<Cell<WebWindowLifecycle>>,
        active_window: Rc<RefCell<Option<AnyWindowHandle>>>,
    ) -> anyhow::Result<Self> {
        let document = browser_window
            .document()
            .ok_or_else(|| anyhow::anyhow!("No `document` found on window"))?;
        let body = document
            .body()
            .ok_or_else(|| anyhow::anyhow!("No `body` found on document"))?;
        let dpr = browser_window.device_pixel_ratio() as f32;
        let max_texture_dimension = context.device.limits().max_texture_dimension_2d;
        let has_device_pixel_support = check_device_pixel_support();
        let renderer_config = WgpuSurfaceConfig {
            size: Size {
                width: DevicePixels(0),
                height: DevicePixels(0),
            },
            transparent: false,
            preferred_present_mode: None,
        };
        let renderer = WgpuRenderer::new_from_surface(context, surface, renderer_config)?;

        let touch_input = browser_window
            .match_media("(pointer: coarse)")
            .ok()
            .flatten()
            .is_some_and(|query| query.matches());
        let ime_mirror = ImeMirror::new(&document, &body, touch_input)?;
        let mut viewport = WebViewport::new(&document)?;
        viewport.update(&browser_window, &canvas)?;

        let display: Rc<dyn PlatformDisplay> = Rc::new(WebDisplay::new(browser_window.clone()));

        let initial_bounds = Bounds {
            origin: Point::default(),
            size: Size::default(),
        };

        let mutable_state = WebWindowMutableState {
            renderer,
            background_appearance: WindowBackgroundAppearance::Opaque,
            bounds: initial_bounds,
            scale_factor: dpr,
            max_texture_dimension,
            input_handler: None,
            is_fullscreen: false,
            is_active: document_is_active(&browser_window),
            visibility: document_visibility(&browser_window),
            is_hovered: false,
            mouse_position: Point::default(),
            modifiers: Modifiers::default(),
            capslock: Capslock::default(),
        };

        let is_mac = is_mac_platform(&browser_window);

        let inner = Rc::new(WebWindowInner {
            browser_window,
            canvas,
            ime_mirror,
            viewport: RefCell::new(viewport),
            has_device_pixel_support,
            is_mac,
            touch_input,
            state: RefCell::new(mutable_state),
            callbacks: RefCell::new(WebWindowCallbacks::default()),
            click_state: RefCell::new(ClickState::default()),
            touch_ids: RefCell::new(TouchIds::default()),
            pressed_button: Cell::new(None),
            last_physical_size: Cell::new((0, 0)),
            notify_scale: Cell::new(false),
            composition_owner: Cell::new(None),
            paste_revision: Cell::new(0),
            suppress_focus_status_events: Cell::new(false),
            gesture_start_visual_viewport_height: Cell::new(0.0),
            touch_tap_candidate: Cell::new(None),
            mql_handle: RefCell::new(None),
            pending_physical_size: Cell::new(None),
            raf_id: Cell::new(None),
            raf_function: RefCell::new(None),
        });

        let raf_closure = inner.create_raf_closure();
        inner.wake_frame_loop();

        let resize_observer_closure = Self::create_resize_observer_closure(Rc::clone(&inner));
        let resize_observer =
            web_sys::ResizeObserver::new(resize_observer_closure.as_ref().unchecked_ref()).ok();

        if let Some(ref observer) = resize_observer {
            inner.observe_canvas(observer);
            inner.watch_dpr_changes(observer);
        }

        let event_listeners = inner.register_event_listeners();
        let safe_area_observer_closure = Closure::wrap(Box::new({
            let inner = Rc::downgrade(&inner);
            move |_: js_sys::Array| {
                if let Some(inner) = inner.upgrade() {
                    inner.notify_viewport_changed();
                }
            }
        }) as Box<dyn FnMut(js_sys::Array)>);
        let safe_area_observer =
            match web_sys::ResizeObserver::new(safe_area_observer_closure.as_ref().unchecked_ref())
            {
                Ok(observer) => {
                    inner.viewport.borrow().observe_safe_area(&observer);
                    Some(observer)
                }
                Err(error) => {
                    log::warn!("Failed to observe safe area: {error:?}");
                    None
                }
            };

        if let Some(title) = params.titlebar.and_then(|titlebar| titlebar.title) {
            document.set_title(&title);
        }

        Ok(Self {
            inner,
            display,
            lifecycle,
            active_window,
            _raf_closure: raf_closure,
            _resize_observer: resize_observer,
            _resize_observer_closure: resize_observer_closure,
            semantics: Default::default(),
            _event_listeners: event_listeners,
            _safe_area_observer: safe_area_observer,
            _safe_area_observer_closure: safe_area_observer_closure,
        })
    }

    fn create_resize_observer_closure(
        inner: Rc<WebWindowInner>,
    ) -> Closure<dyn FnMut(js_sys::Array)> {
        Closure::new(move |entries: js_sys::Array| {
            let entry: web_sys::ResizeObserverEntry = match entries.get(0).dyn_into().ok() {
                Some(entry) => entry,
                None => return,
            };

            let dpr = inner.browser_window.device_pixel_ratio();
            let dpr_f32 = dpr as f32;

            let (physical_width, physical_height, logical_width, logical_height) =
                if inner.has_device_pixel_support {
                    let size: web_sys::ResizeObserverSize = entry
                        .device_pixel_content_box_size()
                        .get(0)
                        .unchecked_into();
                    let pw = size.inline_size() as u32;
                    let ph = size.block_size() as u32;
                    let lw = pw as f64 / dpr;
                    let lh = ph as f64 / dpr;
                    (pw, ph, lw as f32, lh as f32)
                } else {
                    // Safari fallback: use contentRect (always CSS px).
                    let rect = entry.content_rect();
                    let lw = rect.width() as f32;
                    let lh = rect.height() as f32;
                    let pw = (lw as f64 * dpr).round() as u32;
                    let ph = (lh as f64 * dpr).round() as u32;
                    (pw, ph, lw, lh)
                };

            let scale_changed = inner.notify_scale.replace(false);
            let prev = inner.last_physical_size.get();
            let size_changed = prev != (physical_width, physical_height);

            if !scale_changed && !size_changed {
                return;
            }
            inner
                .last_physical_size
                .set((physical_width, physical_height));

            // Skip rendering to a zero-size canvas (e.g. display:none).
            if physical_width == 0 || physical_height == 0 {
                {
                    let mut s = inner.state.borrow_mut();
                    s.bounds.size = Size::default();
                    s.scale_factor = dpr_f32;
                }
                // Still fire the callback so MAUI knows the window is gone.
                inner.with_callback(
                    |callbacks| &mut callbacks.resize,
                    |callback| callback(Size::default(), dpr_f32),
                );
                return;
            }

            let max_texture_dimension = inner.state.borrow().max_texture_dimension;
            let clamped_width = physical_width.min(max_texture_dimension);
            let clamped_height = physical_height.min(max_texture_dimension);

            // Recompute the logical size from the clamped physical size so
            // that scale_factor still maps MAUI's logical bounds exactly onto
            // the surface; otherwise clamping would silently distort the
            // effective scale.
            let (logical_width, logical_height) =
                if (clamped_width, clamped_height) != (physical_width, physical_height) {
                    (
                        (clamped_width as f64 / dpr) as f32,
                        (clamped_height as f64 / dpr) as f32,
                    )
                } else {
                    (logical_width, logical_height)
                };

            inner
                .pending_physical_size
                .set(Some((clamped_width, clamped_height)));

            {
                let mut s = inner.state.borrow_mut();
                s.bounds.size = Size {
                    width: px(logical_width),
                    height: px(logical_height),
                };
                s.scale_factor = dpr_f32;
            }

            let new_size = Size {
                width: px(logical_width),
                height: px(logical_height),
            };

            inner.with_callback(
                |callbacks| &mut callbacks.resize,
                |callback| callback(new_size, dpr_f32),
            );

            // ResizeObserver runs after layout but before the browser paints.
            // Render synchronously here so the newly resized CSS canvas is
            // never presented with its previous backing image stretched into
            // the new viewport dimensions.
            inner.with_callback(
                |callbacks| &mut callbacks.request_frame,
                |callback| {
                    callback(RequestFrameOptions {
                        require_presentation: true,
                        force_render: true,
                        signal_at: None,
                        signal_source: FrameRequestSource::NativeCallback,
                    })
                },
            );
        })
    }
}

impl WebWindowInner {
    fn sample_viewport(&self) -> bool {
        match self
            .viewport
            .borrow_mut()
            .update(&self.browser_window, &self.canvas)
        {
            Ok(changed) => changed,
            Err(error) => {
                log::warn!("Failed to update browser viewport: {error:#}");
                false
            }
        }
    }

    pub(crate) fn notify_viewport_changed(&self) {
        self.with_callback(
            |callbacks| &mut callbacks.visual_viewport_changed,
            |callback| callback(),
        );
    }

    pub(crate) fn refresh_active_status(&self) {
        let active = document_is_active(&self.browser_window);
        if std::mem::replace(&mut self.state.borrow_mut().is_active, active) != active {
            self.with_callback(
                |callbacks| &mut callbacks.active_status_change,
                |callback| callback(active),
            );
        }
    }

    /// Invokes a registered callback with take/call/restore semantics.
    ///
    /// The callback is removed from the slot for the duration of the call, so
    /// the `RefCell` is not borrowed while user code runs: a callback that
    /// re-enters the platform window (dispatching input, registering
    /// handlers) would otherwise panic with a `BorrowMutError`. A re-entrant
    /// invocation of the same callback finds the slot empty and is a no-op.
    pub(crate) fn with_callback<C, R>(
        &self,
        select: impl Fn(&mut WebWindowCallbacks) -> &mut Option<C>,
        invoke: impl FnOnce(&mut C) -> R,
    ) -> Option<R> {
        let mut callback = select(&mut self.callbacks.borrow_mut()).take()?;
        let result = invoke(&mut callback);
        *select(&mut self.callbacks.borrow_mut()) = Some(callback);
        Some(result)
    }

    fn create_raf_closure(self: &Rc<Self>) -> Closure<dyn FnMut()> {
        let this = Rc::clone(self);
        let closure = Closure::new(move || {
            // The request that fired is no longer pending; clear it before
            // running the frame so wakeups issued while the frame executes
            // (e.g. views invalidated during draw) schedule the next request
            // instead of being swallowed.
            this.raf_id.set(None);
            this.with_callback(
                |callbacks| &mut callbacks.request_frame,
                |callback| {
                    callback(RequestFrameOptions {
                        require_presentation: false,
                        force_render: false,
                        signal_at: None,
                        signal_source: FrameRequestSource::NativeCallback,
                    })
                },
            );
        });

        let js_func: js_sys::Function =
            closure.as_ref().unchecked_ref::<js_sys::Function>().clone();
        *self.raf_function.borrow_mut() = Some(js_func);

        closure
    }

    pub(crate) fn wake_frame_loop(&self) {
        if self.raf_id.get().is_some() {
            return;
        }
        let raf_function = self.raf_function.borrow();
        if let Some(func) = raf_function.as_ref() {
            self.raf_id
                .set(self.browser_window.request_animation_frame(func).ok());
        }
    }

    fn observe_canvas(&self, observer: &web_sys::ResizeObserver) {
        observer.unobserve(&self.canvas);
        if self.has_device_pixel_support {
            let options = web_sys::ResizeObserverOptions::new();
            options.set_box(web_sys::ResizeObserverBoxOptions::DevicePixelContentBox);
            observer.observe_with_options(&self.canvas, &options);
        } else {
            observer.observe(&self.canvas);
        }
    }

    fn watch_dpr_changes(self: &Rc<Self>, observer: &web_sys::ResizeObserver) {
        let current_dpr = self.browser_window.device_pixel_ratio();
        let media_query =
            format!("(resolution: {current_dpr}dppx), (-webkit-device-pixel-ratio: {current_dpr})");
        let Some(mql) = self.browser_window.match_media(&media_query).ok().flatten() else {
            return;
        };

        let this = Rc::clone(self);
        let observer = observer.clone();

        let closure = Closure::<dyn FnMut(JsValue)>::new(move |_event: JsValue| {
            this.notify_scale.set(true);
            this.observe_canvas(&observer);
            this.watch_dpr_changes(&observer);
        });

        mql.add_event_listener_with_callback("change", closure.as_ref().unchecked_ref())
            .ok();

        *self.mql_handle.borrow_mut() = Some(MqlHandle {
            mql,
            _closure: closure,
        });
    }

    pub(crate) fn register_visibility_change(self: &Rc<Self>) -> Option<EventListenerHandle> {
        let document = self.browser_window.document()?;
        let this = Rc::clone(self);

        Some(EventListenerHandle::add(
            document.as_ref(),
            "visibilitychange",
            move |_event: JsValue| {
                let visibility = document_visibility(&this.browser_window);
                let visibility_changed = {
                    let mut state = this.state.borrow_mut();
                    std::mem::replace(&mut state.visibility, visibility) != visibility
                };
                this.refresh_active_status();
                if visibility_changed {
                    this.with_callback(
                        |callbacks| &mut callbacks.visibility_change,
                        |callback| callback(visibility),
                    );
                }
            },
        ))
    }

    /// Tracks `fullscreenchange` instead of toggling a local flag: the user
    /// can exit fullscreen with Esc, and `requestFullscreen` can be rejected,
    /// so the document is the only reliable source of truth.
    pub(crate) fn register_fullscreen_change(self: &Rc<Self>) -> Option<EventListenerHandle> {
        let document = self.browser_window.document()?;
        let this = Rc::clone(self);

        Some(EventListenerHandle::add(
            document.as_ref(),
            "fullscreenchange",
            move |_event: JsValue| {
                let is_fullscreen = this
                    .browser_window
                    .document()
                    .is_some_and(|document| document.fullscreen_element().is_some());
                this.state.borrow_mut().is_fullscreen = is_fullscreen;
            },
        ))
    }

    pub(crate) fn with_input_handler<R>(
        &self,
        f: impl FnOnce(&mut PlatformInputHandler) -> R,
    ) -> Option<R> {
        let mut handler = self.state.borrow_mut().input_handler.take()?;
        let result = f(&mut handler);
        self.state.borrow_mut().input_handler = Some(handler);
        Some(result)
    }

    pub(crate) fn register_appearance_change(
        self: &Rc<Self>,
        query: &str,
    ) -> Option<EventListenerHandle> {
        let mql = self.browser_window.match_media(query).ok()??;

        let this = Rc::clone(self);
        Some(EventListenerHandle::add(
            mql.as_ref(),
            "change",
            move |_event: JsValue| {
                this.with_callback(
                    |callbacks| &mut callbacks.appearance_changed,
                    |callback| callback(),
                );
            },
        ))
    }
}

impl Drop for WebWindow {
    fn drop(&mut self) {
        // Cancel the pending requestAnimationFrame callback before
        // `_raf_closure` is freed, and disconnect the resize observer before
        // `_resize_observer_closure` is freed; a late invocation of either
        // would throw "closure invoked after being dropped".
        if let Some(raf_id) = self.inner.raf_id.take() {
            self.inner
                .browser_window
                .cancel_animation_frame(raf_id)
                .ok();
        }
        // A frame waker that outlives this window must not re-schedule the
        // freed closure; without a stored function, `wake_frame_loop` no-ops.
        self.inner.raf_function.borrow_mut().take();
        if let Some(ref observer) = self._resize_observer {
            observer.disconnect();
        }
        if let Some(observer) = &self._safe_area_observer {
            observer.disconnect();
        }

        // The DPR media-query closure captures an `Rc<WebWindowInner>` and is
        // stored inside the inner itself, forming a reference cycle; take it
        // out so the inner can actually be freed.
        self.inner.mql_handle.borrow_mut().take();

        let canvas: &web_sys::Element = self.inner.canvas.as_ref();
        canvas.remove();
        self.inner.ime_mirror.remove();
        self.active_window.borrow_mut().take();
        self.lifecycle.set(WebWindowLifecycle::Closed);
    }
}

fn current_appearance(browser_window: &web_sys::Window) -> WindowAppearance {
    let is_dark = browser_window
        .match_media("(prefers-color-scheme: dark)")
        .ok()
        .flatten()
        .map(|mql| mql.matches())
        .unwrap_or(false);

    if is_dark {
        WindowAppearance::Dark
    } else {
        WindowAppearance::Light
    }
}

/// The Page Visibility API: `hidden` when the tab is in the background or the
/// browser window is minimized. A missing document reads as visible.
fn document_visibility(browser_window: &web_sys::Window) -> WindowVisibility {
    let is_visible = browser_window
        .document()
        .and_then(|document| js_sys::Reflect::get(&document, &"visibilityState".into()).ok())
        .and_then(|value| value.as_string())
        .is_none_or(|state| state == "visible");

    if is_visible {
        WindowVisibility::Visible
    } else {
        WindowVisibility::Hidden
    }
}

fn document_is_active(browser_window: &web_sys::Window) -> bool {
    document_visibility(browser_window).is_visible()
        && browser_window
            .document()
            .and_then(|document| document.has_focus().ok())
            .unwrap_or(true)
}

struct MqlHandle {
    mql: web_sys::MediaQueryList,
    _closure: Closure<dyn FnMut(JsValue)>,
}

impl Drop for MqlHandle {
    fn drop(&mut self) {
        self.mql
            .remove_event_listener_with_callback("change", self._closure.as_ref().unchecked_ref())
            .ok();
    }
}

// Safari does not support `devicePixelContentBoxSize`, so detect whether it's available.
fn check_device_pixel_support() -> bool {
    let global: JsValue = js_sys::global().into();
    let Ok(constructor) = js_sys::Reflect::get(&global, &"ResizeObserverEntry".into()) else {
        return false;
    };
    let Ok(prototype) = js_sys::Reflect::get(&constructor, &"prototype".into()) else {
        return false;
    };
    let descriptor = js_sys::Object::get_own_property_descriptor(
        &prototype.unchecked_into::<js_sys::Object>(),
        &"devicePixelContentBoxSize".into(),
    );
    !descriptor.is_undefined()
}

impl raw_window_handle::HasWindowHandle for WebWindow {
    fn window_handle(
        &self,
    ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        let canvas_ref: &JsValue = self.inner.canvas.as_ref();
        let obj = std::ptr::NonNull::from(canvas_ref).cast::<std::ffi::c_void>();
        let handle = raw_window_handle::WebCanvasWindowHandle::new(obj);
        Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(handle.into()) })
    }
}

impl raw_window_handle::HasDisplayHandle for WebWindow {
    fn display_handle(
        &self,
    ) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        Ok(raw_window_handle::DisplayHandle::web())
    }
}

impl PlatformWindow for WebWindow {
    fn a11y_init(&self, callbacks: maui::A11yCallbacks) {
        let Some(document) = self.inner.browser_window.document() else {
            return;
        };
        let (Some(body), Ok(root)) = (document.body(), document.create_element("div")) else {
            return;
        };
        if body.append_child(&root).is_err() {
            return;
        }
        let mut dom = self.semantics.borrow_mut();
        for name in ["click", "focusin", "keydown", "input", "select"] {
            let weak = Rc::downgrade(&self.semantics);
            dom.listeners.push(EventListenerHandle::add(
                root.as_ref(),
                name,
                move |event| {
                    if let Some(dom) = weak.upgrade()
                        && let Some(target) = event.unchecked_ref::<web_sys::Event>().target()
                        && let Ok(element) = target.dyn_into::<web_sys::Element>()
                        && let Some(id) = element.get_attribute("data-maui-semantic")
                    {
                        let adapter = &dom.borrow().adapter;
                        if name == "click" && element.tag_name() == "A" {
                            event.unchecked_ref::<web_sys::Event>().prevent_default();
                        }
                        match name {
                            "keydown" => {
                                let key = event.unchecked_ref::<web_sys::KeyboardEvent>();
                                let action = match key.key().as_str() {
                                    "ArrowUp" | "ArrowRight" => "increment",
                                    "ArrowDown" | "ArrowLeft" => "decrement",
                                    "PageUp" => "up",
                                    "PageDown" => "down",
                                    "Enter" | " " if element.tag_name() != "INPUT" => "click",
                                    _ => return,
                                };
                                if adapter.dispatch(&id, action, None, None) {
                                    key.prevent_default();
                                    key.stop_propagation();
                                }
                            }
                            "input" | "select" => {
                                let Some(input) = element.dyn_ref::<web_sys::HtmlInputElement>()
                                else {
                                    return;
                                };
                                if name == "input" {
                                    adapter.dispatch(&id, "setValue", Some(&input.value()), None);
                                } else if let (Ok(Some(a)), Ok(Some(b))) =
                                    (input.selection_start(), input.selection_end())
                                {
                                    adapter.dispatch(
                                        &id,
                                        "select",
                                        None,
                                        Some([a as usize, b as usize]),
                                    );
                                }
                            }
                            _ => {
                                adapter.perform(&id, name == "focusin");
                            }
                        }
                    }
                },
            ));
        }
        dom.root = Some(root);
        dom.adapter.init(callbacks, true);
    }
    fn a11y_tree_update(&self, tree: maui::accesskit::TreeUpdate) {
        let mut dom = self.semantics.borrow_mut();
        let DomSemantics {
            root: Some(root),
            nodes,
            adapter,
            ..
        } = &mut *dom
        else {
            return;
        };
        if !adapter.update(tree, self.scale_factor()) {
            return;
        }
        let Some(document) = self.inner.browser_window.document() else {
            return;
        };
        let rect = self.inner.canvas.get_bounding_client_rect();
        let mut old = std::mem::take(nodes);
        // Initial layout may expose some controls only on the next frame.
        // Keep DOM traversal in tree order even when a sibling is inserted
        // before an existing control. Leave already ordered peers attached.
        let mut previous = std::collections::HashMap::<Option<&str>, web_sys::Element>::new();
        for node in adapter.changed().unwrap_or_default() {
            let href = node.url.as_deref().filter(|url| {
                !node.disabled
                    && node.role == "link"
                    && !url.chars().any(char::is_control)
                    && (url.starts_with("https://")
                        || url.starts_with("http://")
                        || url.starts_with("mailto:")
                        || url.starts_with("tel:")
                        || url.starts_with("sms:")
                        || (url.starts_with('/') && !url.starts_with("//") && !url.contains('\\')))
            });
            let tag =
                if node.role == "textbox" && node.actions.contains(&"setValue") && !node.password {
                    "input"
                } else if href.is_some() {
                    "a"
                } else {
                    "div"
                };
            let Some(element) = old
                .remove(&node.id)
                .and_then(|el| {
                    if el.tag_name().eq_ignore_ascii_case(tag) {
                        Some(el)
                    } else {
                        el.remove();
                        None
                    }
                })
                .or_else(|| document.create_element(tag).ok())
            else {
                continue;
            };
            if let Some(url) = href {
                let _ = element.set_attribute("href", url);
                let _ = element.set_attribute("rel", "noopener noreferrer");
            }
            let label = if let Some(input) = element.dyn_ref::<web_sys::HtmlInputElement>() {
                if input.value() != node.value {
                    input.set_value(&node.value);
                }
                input.set_disabled(node.disabled);
                node.label.clone()
            } else {
                format!("{} {}", node.label, node.value)
            };
            for (key, flag) in [
                ("aria-checked", node.checked),
                ("aria-expanded", node.expanded),
                ("aria-invalid", node.invalid.then_some(true)),
                ("aria-readonly", node.read_only.then_some(true)),
                ("aria-multiline", node.multiline.then_some(true)),
                ("aria-selected", node.selected),
            ] {
                if let Some(flag) = flag {
                    let _ = element.set_attribute(key, if flag { "true" } else { "false" });
                } else {
                    let _ = element.remove_attribute(key);
                }
            }
            for (key, value) in [
                ("aria-orientation", node.orientation),
                ("aria-sort", node.sort),
            ] {
                if let Some(value) = value {
                    let _ = element.set_attribute(key, value);
                } else {
                    let _ = element.remove_attribute(key);
                }
            }
            if node.mixed {
                let _ = element.set_attribute("aria-checked", "mixed");
            }
            if node.description.is_empty() {
                let _ = element.remove_attribute("aria-description");
            } else {
                let _ = element.set_attribute("aria-description", &node.description);
            }
            for (index, key) in ["aria-valuemin", "aria-valuenow", "aria-valuemax"]
                .into_iter()
                .enumerate()
            {
                if let Some(range) = node.range {
                    let _ = element.set_attribute(key, &range[index].to_string());
                } else {
                    let _ = element.remove_attribute(key);
                }
            }
            let _ = element.set_attribute("data-maui-semantic", &node.id);
            let _ = element.set_attribute("role", node.role);
            let _ = element.set_attribute("aria-label", label.trim());
            let _ = element.set_attribute(
                "aria-disabled",
                if node.disabled { "true" } else { "false" },
            );
            let _ = element.set_attribute(
                "tabindex",
                if (node.focus || node.click) && !node.disabled {
                    "0"
                } else {
                    "-1"
                },
            );
            let _ = element.set_attribute(
                "style",
                &format!(
                    "position:fixed;pointer-events:none;opacity:0;border:0;padding:0;left:{}px;top:{}px;width:{}px;height:{}px;",
                    rect.left() + node.x,
                    rect.top() + node.y,
                    node.width,
                    node.height
                ),
            );
            let parent = node
                .parent
                .as_ref()
                .and_then(|id| nodes.get(id))
                .unwrap_or(root);
            let sibling = match previous.insert(node.parent.as_deref(), element.clone()) {
                Some(prev) => prev.next_sibling(),
                None => parent.first_child(),
            };
            if !element.is_same_node(sibling.as_ref()) {
                let _ = parent.insert_before(&element, sibling.as_ref());
            }
            nodes.insert(node.id.clone(), element);
        }
        for stale in old.values() {
            stale.remove();
        }
    }
    fn system_preferences(&self) -> maui::SystemPreferences {
        let w = &self.inner.browser_window;
        let media = |q: &str| w.match_media(q).ok().flatten().is_some_and(|m| m.matches());
        maui::SystemPreferences {
            reduce_motion: media("(prefers-reduced-motion: reduce)"),
            reduce_transparency: media("(prefers-reduced-transparency: reduce)"),
            high_contrast: media("(prefers-contrast: more)"),
            ..maui::SystemPreferences::from_locale(w.navigator().language())
        }
    }
    fn capabilities(&self) -> maui::WindowCapabilities {
        use maui::WindowCapabilities as Caps;
        let fullscreen = self
            .inner
            .browser_window
            .document()
            .is_some_and(|doc| doc.fullscreen_enabled());
        let mut caps = Caps::APP_LIFECYCLE
            | Caps::RESIZE
            | Caps::CURSOR
            | Caps::OPEN_URLS
            | Caps::LAUNCH_URLS
            | Caps::REOPEN
            | Caps::ACCESSIBILITY
            | Caps::TEXT_INPUT
            | Caps::TEXT_ENTRY
            | Caps::SOFT_KEYBOARD
            | Caps::KEYBOARD
            | Caps::INSETS
            | Caps::SYSTEM_THEME;
        caps.set(
            Caps::CLIPBOARD,
            crate::platform::supports_text_clipboard(&self.inner.browser_window),
        );
        let media = |query| {
            self.inner
                .browser_window
                .match_media(query)
                .ok()
                .flatten()
                .is_some_and(|m| m.matches())
        };
        caps.set(
            Caps::REDUCE_MOTION,
            media("(prefers-reduced-motion: reduce), (prefers-reduced-motion: no-preference)"),
        );
        caps.set(Caps::HIGH_CONTRAST,media("(prefers-contrast: more), (prefers-contrast: less), (prefers-contrast: custom), (prefers-contrast: no-preference)"));
        caps.set(Caps::REDUCE_TRANSPARENCY, media("(prefers-reduced-transparency: reduce), (prefers-reduced-transparency: no-preference)"));
        caps.set(Caps::FULLSCREEN, fullscreen);
        caps
    }

    fn bounds(&self) -> Bounds<Pixels> {
        self.inner.state.borrow().bounds
    }

    fn is_maximized(&self) -> bool {
        false
    }

    fn window_bounds(&self) -> WindowBounds {
        WindowBounds::Windowed(self.bounds())
    }

    fn content_size(&self) -> Size<Pixels> {
        self.inner.state.borrow().bounds.size
    }

    fn resize(&mut self, size: Size<Pixels>) {
        let style = self.inner.canvas.style();
        style
            .set_property("width", &format!("{}px", f32::from(size.width)))
            .ok();
        self.inner
            .viewport
            .borrow_mut()
            .set_canvas_height(&self.inner.canvas, &format!("{}px", f32::from(size.height)));
    }

    fn scale_factor(&self) -> f32 {
        self.inner.state.borrow().scale_factor
    }

    fn appearance(&self) -> WindowAppearance {
        current_appearance(&self.inner.browser_window)
    }

    fn display(&self) -> Option<Rc<dyn PlatformDisplay>> {
        Some(self.display.clone())
    }

    fn mouse_position(&self) -> Point<Pixels> {
        self.inner.state.borrow().mouse_position
    }

    fn modifiers(&self) -> Modifiers {
        self.inner.state.borrow().modifiers
    }

    fn capslock(&self) -> Capslock {
        self.inner.state.borrow().capslock
    }

    fn set_input_handler(&mut self, input_handler: PlatformInputHandler) {
        if let Some(owner) = self.inner.composition_owner.get()
            && input_handler.focus_id() != owner
        {
            self.inner.composition_owner.set(None);
            ImeMirror::schedule_sync(&self.inner);
        }
        self.inner.state.borrow_mut().input_handler = Some(input_handler);
    }

    fn take_input_handler(&mut self) -> Option<PlatformInputHandler> {
        self.inner.state.borrow_mut().input_handler.take()
    }

    fn set_text_input_configuration(&mut self, configuration: TextInputConfiguration) {
        self.inner.ime_mirror.apply_configuration(&configuration);
    }

    fn show_soft_keyboard(&self) {
        self.inner.show_virtual_keyboard();
    }

    fn hide_soft_keyboard(&self) {
        if !self.inner.touch_input {
            return;
        }
        self.inner.set_virtual_keyboard_enabled(false);
        // Restart the browser input session without a software keyboard, but
        // keep receiving hardware keys that can move the caret back into an
        // editable region. MAUI focus, not this DOM element, owns their target.
        self.inner.suppress_focus_status_events.set(true);
        self.inner.ime_mirror.blur();
        self.inner.suppress_focus_status_events.set(false);
        // Chrome can coalesce a same-task blur/focus and leave the keyboard
        // visible. Restore the hardware-key receiver after this task instead.
        let callback = Closure::once_into_js({
            let inner = Rc::downgrade(&self.inner);
            move || {
                if let Some(inner) = inner.upgrade()
                    && !inner.ime_mirror.virtual_keyboard_enabled()
                    && inner.state.borrow().is_active
                {
                    inner.suppress_focus_status_events.set(true);
                    inner.ime_mirror.focus();
                    inner.suppress_focus_status_events.set(false);
                }
            }
        });
        if let Err(error) = self
            .inner
            .browser_window
            .set_timeout_with_callback(callback.unchecked_ref())
        {
            log::warn!("failed to restore keyboard event receiver: {error:?}");
        }
    }

    fn visual_viewport_bounds(&self) -> Bounds<Pixels> {
        self.inner.viewport.borrow().visible_bounds
    }

    fn prepare_frame(&self) -> bool {
        self.inner.sample_viewport()
    }

    fn on_visual_viewport_changed(&self, callback: Box<dyn FnMut()>) {
        self.inner.callbacks.borrow_mut().visual_viewport_changed = Some(callback);
    }

    fn insets(&self) -> WindowInsets {
        self.inner.viewport.borrow().insets.clone()
    }

    fn text_input_state_changed(&self, change: TextInputStateChange) {
        self.inner.invalidate_paste();
        if matches!(change, TextInputStateChange::FocusLost) {
            self.inner.composition_owner.set(None);
        }
        // React to editability transitions, not each frame: manually dismissing
        // the keyboard must remain effective until another editing gesture.
        // On desktop, the DOM input remains the keyboard event receiver even
        // when MAUI focuses a read-only surface. Blurring it would also disable
        // hardware shortcuts, unlike a native window.
        if self.inner.touch_input {
            match change {
                TextInputStateChange::FocusGained => self.inner.show_virtual_keyboard(),
                TextInputStateChange::FocusLost => self.hide_soft_keyboard(),
                TextInputStateChange::SelectionChanged | TextInputStateChange::ContentChanged => {}
            }
            return;
        }
        match change {
            TextInputStateChange::FocusGained => {
                self.inner.ime_mirror.set_read_only(false);
                if !self.inner.ime_mirror.is_focused() {
                    self.inner.focus_ime_mirror();
                }
            }
            TextInputStateChange::FocusLost => {
                self.inner.ime_mirror.set_read_only(true);
            }
            TextInputStateChange::SelectionChanged | TextInputStateChange::ContentChanged => {}
        }
    }

    fn prompt(
        &self,
        _level: PromptLevel,
        _msg: &str,
        _detail: Option<&str>,
        _answers: &[PromptButton],
    ) -> Option<futures::channel::oneshot::Receiver<usize>> {
        None
    }

    fn activate(&self) {
        self.inner.state.borrow_mut().is_active = true;
    }

    fn is_active(&self) -> bool {
        self.inner.state.borrow().is_active
    }

    fn visibility(&self) -> WindowVisibility {
        self.inner.state.borrow().visibility
    }

    fn is_hovered(&self) -> bool {
        self.inner.state.borrow().is_hovered
    }

    fn background_appearance(&self) -> WindowBackgroundAppearance {
        self.inner.state.borrow().background_appearance
    }

    fn get_title(&self) -> String {
        self.inner
            .browser_window
            .document()
            .map(|document| document.title())
            .unwrap_or_default()
    }

    fn set_title(&mut self, title: &str) {
        if let Some(document) = self.inner.browser_window.document() {
            document.set_title(title);
        }
    }

    fn set_background_appearance(&self, background: WindowBackgroundAppearance) {
        let mut state = self.inner.state.borrow_mut();
        state.background_appearance = background;
        state
            .renderer
            .update_transparency(background != WindowBackgroundAppearance::Opaque);
    }

    fn minimize(&self) {
        log::warn!("WebWindow::minimize is not supported in the browser");
    }

    fn zoom(&self) {
        log::warn!("WebWindow::zoom is not supported in the browser");
    }

    fn toggle_fullscreen(&self) {
        let Some(document) = self.inner.browser_window.document() else {
            return;
        };

        // Keep the trusted user gesture on this stack. Observe rejection asynchronously
        // and let fullscreenchange be the only source of the actual fullscreen state.
        let (target, method): (&JsValue, &str) = if document.fullscreen_element().is_some() {
            (document.as_ref(), "exitFullscreen")
        } else if document.fullscreen_enabled() {
            (self.inner.canvas.as_ref(), "requestFullscreen")
        } else {
            return;
        };
        let call = js_sys::Reflect::get(target, &method.into())
            .and_then(|f| f.dyn_into::<js_sys::Function>())
            .and_then(|f| f.call0(target));
        match call {
            Ok(result) => wasm_bindgen_futures::spawn_local(async move {
                if let Err(err) =
                    wasm_bindgen_futures::JsFuture::from(js_sys::Promise::resolve(&result)).await
                {
                    log::warn!("Fullscreen transition refused: {err:?}");
                }
            }),
            Err(err) => log::warn!("Fullscreen transition failed: {err:?}"),
        }
    }

    fn is_fullscreen(&self) -> bool {
        self.inner.state.borrow().is_fullscreen
    }

    fn frame_waker(&self) -> Option<Rc<dyn Fn()>> {
        // Hold the inner window weakly: the waker is stored in the window's
        // invalidator, and `callbacks.request_frame` captures a clone of that
        // invalidator, so a strong reference here would form a cycle and leak
        // the window on close.
        let inner = Rc::downgrade(&self.inner);
        Some(Rc::new(move || {
            if let Some(inner) = inner.upgrade() {
                inner.wake_frame_loop();
            }
        }))
    }

    fn on_request_frame(&self, callback: Box<dyn FnMut(RequestFrameOptions)>) {
        self.inner.callbacks.borrow_mut().request_frame = Some(callback);
    }

    fn on_input(&self, callback: Box<dyn FnMut(PlatformInput) -> DispatchEventResult>) {
        self.inner.callbacks.borrow_mut().input = Some(callback);
    }

    fn on_active_status_change(&self, callback: Box<dyn FnMut(bool)>) {
        self.inner.callbacks.borrow_mut().active_status_change = Some(callback);
    }

    fn on_visibility_change(&self, callback: Box<dyn FnMut(WindowVisibility)>) {
        self.inner.callbacks.borrow_mut().visibility_change = Some(callback);
    }

    fn on_hover_status_change(&self, callback: Box<dyn FnMut(bool)>) {
        self.inner.callbacks.borrow_mut().hover_status_change = Some(callback);
    }

    fn on_resize(&self, callback: Box<dyn FnMut(Size<Pixels>, f32)>) {
        self.inner.callbacks.borrow_mut().resize = Some(callback);
    }

    fn on_moved(&self, callback: Box<dyn FnMut()>) {
        self.inner.callbacks.borrow_mut().moved = Some(callback);
    }

    // The browser is the only display, and it never changes.
    fn on_display_changed(&self, _callback: Box<dyn FnMut()>) {}

    fn on_should_close(&self, callback: Box<dyn FnMut() -> bool>) {
        self.inner.callbacks.borrow_mut().should_close = Some(callback);
    }

    fn on_close(&self, callback: Box<dyn FnOnce()>) {
        self.inner.callbacks.borrow_mut().close = Some(callback);
    }

    fn on_appearance_changed(&self, callback: Box<dyn FnMut()>) {
        self.inner.callbacks.borrow_mut().appearance_changed = Some(callback);
    }

    fn draw(&self, scene: &Scene) -> maui::DrawOutcome {
        if let Some((width, height)) = self.inner.pending_physical_size.take() {
            if self.inner.canvas.width() != width || self.inner.canvas.height() != height {
                self.inner.canvas.set_width(width);
                self.inner.canvas.set_height(height);
            }

            let mut state = self.inner.state.borrow_mut();
            state.renderer.update_drawable_size(Size {
                width: DevicePixels(width as i32),
                height: DevicePixels(height as i32),
            });
            drop(state);
        }

        self.inner.state.borrow_mut().renderer.draw(scene)
    }

    fn sprite_atlas(&self) -> Rc<dyn PlatformAtlas> {
        self.inner.state.borrow().renderer.sprite_atlas().clone()
    }

    fn is_subpixel_rendering_supported(&self) -> bool {
        self.inner
            .state
            .borrow()
            .renderer
            .supports_dual_source_blending()
    }

    fn gpu_specs(&self) -> Option<GpuSpecs> {
        self.inner.state.borrow().renderer.gpu_specs()
    }

    fn update_ime_position(&self, _bounds: Bounds<Pixels>) {}

    fn show_window_menu(&self, _position: Point<Pixels>) {}

    fn start_window_move(&self) {}

    fn start_window_resize(&self, _edge: ResizeEdge) {}

    fn window_decorations(&self) -> Decorations {
        Decorations::Server
    }

    fn set_app_id(&mut self, _app_id: &str) {}

    fn window_controls(&self) -> WindowControls {
        WindowControls {
            fullscreen: self
                .inner
                .browser_window
                .document()
                .is_some_and(|d| d.fullscreen_enabled()),
            maximize: false,
            minimize: false,
            window_menu: false,
        }
    }

    fn set_client_inset(&self, _inset: Pixels) {}
}
