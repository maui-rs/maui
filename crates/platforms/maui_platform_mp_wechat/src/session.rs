use super::{Event, Host, Page, RequestId, Route, Value, json, platform::PagePlatform};
use maui::plugin::Services;
use maui::{AppContext as _, Application, ApplicationHandle, Entity, TouchPhase, WindowOptions};
use std::rc::Rc;

type Register = fn(&mut Services) -> Result<(), maui::plugin::RegistrationError>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Signal {
    Load,
    Show,
    Hide,
    Resize,
    Tick,
    Resolve,
    Reject,
    Unload,
    Press,
    Move,
    Release,
    Cancel,
    Edit,
    Blur,
    Confirm,
    Download,
    DownloadFailed,
    Clipboard,
    Host,
    Touch,
}

impl TryFrom<u32> for Signal {
    type Error = &'static str;
    fn try_from(tag: u32) -> Result<Self, Self::Error> {
        Ok(match tag {
            1 => Self::Load,
            2 => Self::Show,
            3 => Self::Hide,
            4 => Self::Resize,
            5 => Self::Tick,
            6 => Self::Resolve,
            7 => Self::Reject,
            8 => Self::Unload,
            9 => Self::Press,
            10 => Self::Move,
            11 => Self::Release,
            12 => Self::Cancel,
            13 => Self::Edit,
            14 => Self::Blur,
            15 => Self::Download,
            16 => Self::DownloadFailed,
            17 => Self::Clipboard,
            18 => Self::Host,
            19 => Self::Touch,
            20 => Self::Confirm,
            _ => return Err("invalid page event"),
        })
    }
}

struct Running<P: Page> {
    // Fields drop in declaration order. Release the page before its app checks for live handles.
    view: Entity<P>,
    app: ApplicationHandle,
}

impl<P: Page> Running<P> {
    fn event(&self, event: Event) {
        self.app.update(|cx| {
            self.view.update(cx, |page, cx| {
                page.event(event, cx.global_mut::<Host>());
                cx.notify();
            })
        });
    }
}

enum State<P: Page> {
    New,
    Ready(Running<P>),
    Unloaded,
}

/// One embedded app and window per page. No platform code owns the view tree.
pub struct Session<P: Page> {
    platform: Rc<PagePlatform>,
    state: State<P>,
    register: Register,
    input: Vec<u16>,
    download: Option<(u32, Vec<u8>)>,
    plugin_data: Vec<u8>,
    output: Vec<u16>,
    keyboard: Option<Value>,
}

impl<P: Page> Default for Session<P> {
    fn default() -> Self {
        Self::with_plugins(|_| Ok(()))
    }
}

impl<P: Page> Session<P> {
    pub fn with_plugins(register: Register) -> Self {
        Self {
            register,
            platform: PagePlatform::new(),
            state: State::New,
            input: Vec::new(),
            download: None,
            plugin_data: Vec::new(),
            output: Vec::new(),
            keyboard: None,
        }
    }

    /// Borrowed until the next exported call. The host writes UTF-16 code units.
    pub fn input(&mut self, units: usize) -> Option<&mut [u16]> {
        if units > 524_288 {
            return None;
        }
        self.input.resize(units, 0);
        Some(&mut self.input)
    }

    fn packet(&self, id: u32) -> Option<Rc<maui::plugin::host::Buffer>> {
        let State::Ready(running) = &self.state else {
            return None;
        };
        running.app.update(|cx| cx.global::<Host>().packet(id))
    }

    /// Move a single request out of the queue while JS copies it into an ArrayBuffer.
    #[doc(hidden)]
    pub fn read_plugin(&mut self, id: u32) -> i32 {
        let Some(bytes) = self.packet(id).and_then(|buffer| buffer.take()) else {
            return -1;
        };
        self.plugin_data = bytes;
        i32::try_from(self.plugin_data.len()).unwrap_or(-1)
    }

    #[doc(hidden)]
    pub fn plugin_data(&self) -> *const u8 {
        self.plugin_data.as_ptr()
    }

    #[doc(hidden)]
    pub fn release_plugin(&mut self) {
        self.plugin_data = Vec::new();
    }

    /// The caller synchronously copies the reply before dispatching the result.
    #[doc(hidden)]
    pub fn reply_plugin(&self, id: u32, len: usize) -> *mut u8 {
        let Some(packet) = self.packet(id) else {
            return std::ptr::null_mut();
        };
        let mut bytes = Vec::new();
        if len > i32::MAX as usize || bytes.try_reserve_exact(len).is_err() {
            return std::ptr::null_mut();
        }
        bytes.resize(len, 0);
        let ptr = bytes.as_mut_ptr();
        packet.reply(bytes);
        ptr
    }

    /// Only the host may fill this buffer, immediately before the corresponding event.
    #[doc(hidden)]
    pub fn download_buffer(&mut self, id: u32, len: usize) -> Option<&mut [u8]> {
        if !self.platform.downloads.accepts(id, len) {
            return None;
        }
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(len).ok()?;
        bytes.resize(len, 0);
        Some(&mut self.download.insert((id, bytes)).1)
    }

    pub fn output(&self) -> &[u16] {
        &self.output
    }

    fn read(&mut self) -> Result<Value, &'static str> {
        let result =
            serde_json::from_str(&String::from_utf16(&self.input).map_err(|_| "invalid UTF-16")?)
                .map_err(|_| "invalid host JSON");
        self.input.clear();
        result
    }

    pub fn instances(&self) -> std::cell::Ref<'_, [[f32; 16]]> {
        std::cell::Ref::map(self.platform.drawing.borrow(), |f| f.instances())
    }

    #[doc(hidden)]
    pub fn drawing(&self) -> std::cell::Ref<'_, maui_renderer_webgl::Frame> {
        self.platform.drawing.borrow()
    }

    pub fn frame(&self) -> u32 {
        self.platform.drawing.borrow().epoch()
    }
    pub fn wake_in(&self) -> Option<u32> {
        self.platform.wake_in()
    }

    pub fn dispatch(&mut self, kind: u32, a: u32, b: u32) -> Result<(), String> {
        self.output.clear();
        let signal = Signal::try_from(kind)?;
        if signal == Signal::Load {
            if !matches!(self.state, State::New) {
                return Err("page already loaded".into());
            }
            let data = self.read()?;
            let mut host = Host::default();
            if let Some(route) = data["route"].as_str()
                && !route.is_empty()
            {
                host.route = Route::parse(route.into())?;
            }
            let scale = data["scale"].as_f64().unwrap_or(1.) as f32;
            self.platform
                .viewport(a, b, scale)
                .map_err(|_| "invalid page viewport")?;
            let mut services = host.services();
            (self.register)(&mut services).map_err(|error| error.to_string())?;
            let app = P::configure(Application::with_platform(self.platform.clone())).run_embedded(
                move |cx| {
                    cx.set_global(host);
                    cx.set_services(services);
                },
            );
            let view = app.update(|cx| cx.new(|_| P::default()));
            let root = view.clone();
            let running = Running { view, app };
            running.event(Event::Loaded {
                query: data["query"].clone(),
                width: a,
                height: b,
            });
            running.app.update(|cx| {
                cx.open_window(WindowOptions::default(), move |_, _| root)
                    .detach()
            });
            self.platform.pump();
            if !self.platform.opened() {
                return Err("could not open MAUI window".into());
            }
            self.state = State::Ready(running);
        }
        let data = match signal {
            Signal::Resolve
            | Signal::Reject
            | Signal::Resize
            | Signal::Edit
            | Signal::Confirm
            | Signal::DownloadFailed
            | Signal::Host
            | Signal::Touch
            | Signal::Clipboard => self.read()?,
            Signal::Load
            | Signal::Show
            | Signal::Hide
            | Signal::Tick
            | Signal::Unload
            | Signal::Press
            | Signal::Move
            | Signal::Release
            | Signal::Cancel
            | Signal::Download
            | Signal::Blur => Value::Null,
        };
        let State::Ready(running) = &self.state else {
            return Err("page is not active".into());
        };
        match signal {
            Signal::Load | Signal::Tick => {}
            Signal::Show => {
                self.platform.visible(true);
                running.event(Event::Shown)
            }
            Signal::Hide => {
                self.platform.clipboard.cancel_all();
                self.platform.visible(false);
                running.event(Event::Hidden)
            }
            Signal::Resize => {
                self.platform
                    .viewport(a, b, data.as_f64().ok_or("missing scale")? as f32)
                    .map_err(|_| "invalid page viewport")?;
                running.event(Event::Resized {
                    width: a,
                    height: b,
                })
            }
            Signal::Resolve | Signal::Reject => {
                let request = RequestId(a);
                let result = if signal == Signal::Resolve {
                    Ok(data)
                } else {
                    Err(data)
                };
                if let Some(event) = running
                    .app
                    .update(|cx| cx.global::<Host>().reply(request, result))?
                {
                    running.event(event);
                }
            }
            Signal::Clipboard => self.platform.clipboard.complete(
                a as i32,
                b as i32,
                data.as_str().map(str::to_owned),
            ),
            Signal::Download => {
                let result = self
                    .download
                    .take()
                    .filter(|(id, _)| *id == a)
                    .map(|(_, bytes)| (b, bytes))
                    .ok_or_else(|| anyhow::anyhow!("missing response buffer"));
                self.platform.downloads.finish(a, result);
            }
            Signal::DownloadFailed => {
                self.platform.downloads.finish(
                    a,
                    Err(anyhow::anyhow!(
                        "{}",
                        data.as_str().unwrap_or("request failed")
                    )),
                );
            }
            Signal::Unload => {
                self.platform.clipboard.cancel_all();
                self.download = None;
                self.platform.downloads.close();
                running.event(Event::Unloaded);
                running.app.update(|cx| cx.shutdown());
                self.platform.visible(false);
                self.state = State::Unloaded;
                return Ok(());
            }
            Signal::Press => self.platform.touch(1, TouchPhase::Started, a, b),
            Signal::Move => self.platform.touch(1, TouchPhase::Moved, a, b),
            Signal::Release => self.platform.touch(1, TouchPhase::Ended, a, b),
            Signal::Cancel => self.platform.touch(1, TouchPhase::Cancelled, a, b),
            Signal::Host if data["type"] == "plugin" => {
                let plugin = data["plugin"].as_str().ok_or("missing plugin")?;
                let topic = data["topic"].as_str().ok_or("missing plugin topic")?;
                running.app.update(|cx| {
                    cx.global::<Host>()
                        .emit(plugin, topic, data["value"].clone())
                });
            }
            Signal::Host if data["type"] == "fontLoaded" => {
                self.platform.text.fonts_changed();
                running.app.update(|cx| {
                    cx.text_system().fonts_changed();
                    cx.refresh_windows();
                });
            }
            Signal::Host => self.platform.host_event(&data),
            Signal::Touch => {
                let id = data["id"].as_u64().ok_or("invalid touch id")?;
                let phase = match data["phase"].as_u64() {
                    Some(9) => TouchPhase::Started,
                    Some(10) => TouchPhase::Moved,
                    Some(11) => TouchPhase::Ended,
                    Some(12) => TouchPhase::Cancelled,
                    _ => return Err("invalid touch phase".into()),
                };
                self.platform.touch(id, phase, a, b)
            }
            Signal::Edit => self
                .platform
                .edit(b, data.as_str().ok_or("invalid editor input")?, a),
            Signal::Confirm => {
                self.platform
                    .confirm(b, data.as_str().ok_or("invalid editor input")?, a)
            }
            Signal::Blur => self.platform.blur(b),
        }
        self.platform.tick(matches!(
            signal,
            Signal::Load | Signal::Show | Signal::Resize
        ));
        let calls = running.app.update(|cx| cx.global::<Host>().take_calls());
        let keyboard = self.platform.keyboard_text();
        let downloads = self.platform.downloads.commands();
        let clipboard = self
            .platform
            .clipboard
            .start(|id, text| (id, json!({"id":id, "text":text})));
        let semantics = self
            .platform
            .semantics
            .borrow_mut()
            .changed()
            .map(|nodes| json!(nodes));
        if calls.is_empty()
            && semantics.is_none()
            && downloads.is_empty()
            && clipboard.is_none()
            && self.keyboard == keyboard
        {
            return Ok(());
        }
        let mut packet = json!({"calls": calls, "downloads": downloads});
        // Omit unchanged editors. An explicit null closes the native input.
        if self.keyboard != keyboard {
            packet["editor"] = keyboard.clone().unwrap_or(Value::Null);
        }
        if let Some(nodes) = semantics {
            packet["semantics"] = nodes;
        }
        let request = clipboard.map(|(id, value)| {
            packet["clipboard"] = value;
            id
        });
        let mut text = packet.to_string();
        if text.len() > 1_048_576
            && let Some(id) = request
        {
            // Preserve the rest of the update if a clipboard write exceeds the host limit.
            self.platform.clipboard.complete(id, 3, None);
            packet["clipboard"] = Value::Null;
            text = packet.to_string();
        }
        if text.len() > 1_048_576 {
            return Err("MAUI update exceeds 1 MiB".into());
        }
        self.keyboard = keyboard;
        self.output.extend(text.encode_utf16());
        Ok(())
    }

    /// A negative length identifies a diagnostic in the output buffer.
    #[cfg(all(target_arch = "wasm32", target_os = "wasi"))]
    #[doc(hidden)]
    pub fn dispatch_wasm(&mut self, kind: u32, a: u32, b: u32) -> i32 {
        match self.dispatch(kind, a, b) {
            Ok(()) => self.output.len() as i32,
            Err(reason) => {
                self.output.clear();
                self.output.extend(reason.encode_utf16());
                -(self.output.len() as i32)
            }
        }
    }
}

#[test]
fn clipboard_availability_tracks_app_and_page_independently() {
    use futures::FutureExt;
    use maui::{
        CapabilityStatus::*, Context, IntoElement, Render, Window, WindowCapabilities as C,
    };
    #[derive(Default)]
    struct Probe;
    impl Page for Probe {}
    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            maui::div()
        }
    }
    let mut s = Session::<Probe>::default();
    for (kind, data, expected, visible, active) in [
        (1, json!({"scale":1}), Pending, true, true),
        (
            18,
            json!({"type":"settings","clipboard":true,"locale":"az_Arab"}),
            Available,
            true,
            true,
        ),
        (
            18,
            json!({"type":"active","value":false}),
            Inactive,
            true,
            false,
        ),
        (3, Value::Null, Inactive, false, false),
        (
            18,
            json!({"type":"active","value":true}),
            Inactive,
            false,
            false,
        ),
        (2, Value::Null, Available, true, true),
        (
            18,
            json!({"type":"settings","clipboard":false}),
            Unsupported,
            true,
            true,
        ),
    ] {
        let bytes = data.to_string().encode_utf16().collect::<Vec<_>>();
        s.input(bytes.len()).unwrap().copy_from_slice(&bytes);
        s.dispatch(kind, 360, 640).unwrap();
        s.dispatch(5, 0, 0).unwrap();
        let State::Ready(state) = &s.state else {
            panic!("no page")
        };
        state.app.update(|cx| {
            cx.windows()[0]
                .update(cx, |_, w, cx| {
                    assert_eq!(w.capability_status(C::CLIPBOARD), expected);
                    assert_eq!(
                        w.capability_status(C::LOCALE | C::LAYOUT_DIRECTION),
                        match expected {
                            Inactive | Available => Available,
                            other => other,
                        }
                    );
                    assert_eq!(w.capability_status(C::REDUCE_MOTION), Unsupported);
                    assert_eq!(
                        w.system_preferences().right_to_left,
                        matches!(expected, Inactive | Available)
                    );
                    assert_eq!((w.is_visible(), w.is_window_active()), (visible, active));
                    if expected == Inactive {
                        assert!(matches!(
                            cx.read_from_clipboard_async().now_or_never(),
                            Some(Err(maui::ClipboardError::Unavailable))
                        ));
                    }
                })
                .unwrap()
        });
    }
}
