use std::rc::Rc;

use maui::{Bounds, ScaledPixels};
use x11rb::{
    protocol::{
        ErrorKind, Event,
        xproto::{self, ConnectionExt as _},
    },
    xcb_ffi::XCBConnection,
};
use xim::{
    AHashMap, AttributeName, Client, ClientCore, ClientError, ClientHandler, InputStyle, Request,
    x11rb::X11rbClient,
};

pub(crate) enum XimCallbackEvent {
    XimXEvent(x11rb::protocol::Event),
    XimPreeditEvent(xproto::Window, String),
    XimCommitEvent(xproto::Window, String),
}

#[derive(Default)]
enum InputContext {
    #[default]
    Opening,
    Idle,
    Creating(xproto::Window),
    Active(u16),
}

#[derive(Default)]
pub(crate) struct XimHandler {
    server_window: Option<xproto::Window>,
    im_id: u16,
    context: InputContext,
    style: Option<InputStyle>,
    window: Option<xproto::Window>,
    spot: Option<xim::Point>,
    preedit: String,
    pub(super) last_callback_event: Option<XimCallbackEvent>,
}

impl XimHandler {
    // X11 focus and XIM negotiation can complete in either order. Never create
    // a context for window 0 or send keyboard events before CreateIcReply.
    fn create_context(&mut self, client: &mut impl Client) -> Result<(), ClientError> {
        let (InputContext::Idle, Some(window), Some(style)) =
            (&self.context, self.window, self.style)
        else {
            return Ok(());
        };
        let attributes = client
            .build_ic_attributes()
            .push(AttributeName::InputStyle, style)
            .push(AttributeName::ClientWindow, window)
            .push(AttributeName::FocusWindow, window)
            .build();
        client.create_ic(self.im_id, attributes)?;
        self.context = InputContext::Creating(window);
        Ok(())
    }

    pub(super) fn focus(
        &mut self,
        client: &mut impl Client,
        window: xproto::Window,
    ) -> Result<(), ClientError> {
        if self.window != Some(window) {
            self.blur(client)?;
            self.window = Some(window);
        }
        self.create_context(client)
    }

    pub(super) fn blur(&mut self, client: &mut impl Client) -> Result<(), ClientError> {
        self.window = None;
        self.spot = None;
        self.preedit.clear();
        if let InputContext::Active(id) = self.context {
            self.context = InputContext::Idle;
            client.unset_focus(self.im_id, id)?;
            client.destroy_ic(self.im_id, id)?;
        }
        Ok(())
    }

    fn active_window(&self, id: u16) -> Option<xproto::Window> {
        match self.context {
            InputContext::Active(current) if current == id => self.window,
            _ => None,
        }
    }

    pub(super) fn forward(
        &self,
        client: &mut impl Client<XEvent = xproto::KeyPressEvent>,
        event: &xproto::KeyPressEvent,
    ) -> Result<bool, ClientError> {
        if let InputContext::Active(id) = self.context
            && self.window == Some(event.event)
        {
            client.forward_event(self.im_id, id, xim::ForwardEventFlag::empty(), event)?;
            return Ok(true);
        }
        Ok(false)
    }

    pub(super) fn set_spot(
        &mut self,
        client: &mut impl Client,
        window: xproto::Window,
        bounds: Bounds<ScaledPixels>,
    ) -> Result<(), ClientError> {
        if self.window != Some(window) {
            return Ok(());
        }
        let point = xim::Point {
            x: (bounds.origin.x + bounds.size.width).0 as i16,
            y: (bounds.origin.y + bounds.size.height).0 as i16,
        };
        if self.spot.as_ref() != Some(&point) {
            self.spot = Some(point);
            if let InputContext::Active(id) = self.context {
                self.send_spot(client, id)?;
            }
        }
        Ok(())
    }

    fn send_spot(&self, client: &mut impl Client, id: u16) -> Result<(), ClientError> {
        if let Some(spot) = &self.spot {
            let attributes = client
                .build_ic_attributes()
                .nested_list(AttributeName::PreeditAttributes, |list| {
                    list.push(AttributeName::SpotLocation, spot.clone());
                })
                .build();
            client.set_ic_values(self.im_id, id, attributes)?;
        }
        Ok(())
    }

    pub(super) fn reset(&mut self, client: &mut impl ClientCore) -> Result<(), ClientError> {
        if let InputContext::Active(id) = self.context {
            self.preedit.clear();
            client.send_req(Request::ResetIc {
                input_method_id: self.im_id,
                input_context_id: id,
            })?;
        }
        Ok(())
    }

    fn server_gone(&self, event: &Event) -> bool {
        match event {
            Event::DestroyNotify(e) => Some(e.window) == self.server_window,
            Event::Error(e) => {
                e.error_kind == ErrorKind::Window && Some(e.bad_value) == self.server_window
            }
            _ => false,
        }
    }

    pub(super) fn filter_event(
        &mut self,
        client: &mut X11rbClient<Rc<XCBConnection>>,
        event: &Event,
        connection: &XCBConnection,
        xconnect: xproto::Atom,
    ) -> Result<bool, ClientError> {
        if self.server_gone(event) {
            return Err(ClientError::NoXimServer);
        }
        let handled = client.filter_event(event, self)?;
        // Only trust a handshake accepted by the client for its own communication window.
        // Watch the server side so a crash releases the keyboard before another key is sent.
        if handled
            && let Event::ClientMessage(msg) = event
            && msg.type_ == xconnect
            && msg.format == 32
        {
            let server = msg.data.as_data32()[0];
            connection
                .change_window_attributes(
                    server,
                    &xproto::ChangeWindowAttributesAux::new()
                        .event_mask(xproto::EventMask::STRUCTURE_NOTIFY),
                )?
                .check()?;
            self.server_window = Some(server);
        }
        Ok(handled)
    }
}

impl<C: ClientCore<XEvent = xproto::KeyPressEvent>> ClientHandler<C> for XimHandler {
    fn handle_connect(&mut self, client: &mut C) -> Result<(), ClientError> {
        client.open("C")
    }

    fn handle_open(&mut self, client: &mut C, input_method_id: u16) -> Result<(), ClientError> {
        client.get_im_values(input_method_id, &[AttributeName::QueryInputStyle])
    }

    fn handle_get_im_values(
        &mut self,
        client: &mut C,
        input_method_id: u16,
        attributes: AHashMap<AttributeName, Vec<u8>>,
    ) -> Result<(), ClientError> {
        let styles = attributes
            .get(&AttributeName::QueryInputStyle)
            .map(|bytes| xim::read::<xim::InputStyleList>(bytes))
            .transpose()?;
        let preferred = InputStyle::PREEDIT_CALLBACKS | InputStyle::STATUS_NOTHING;
        self.style = Some(if let Some(styles) = styles {
            [
                preferred,
                InputStyle::PREEDIT_CALLBACKS | InputStyle::STATUS_NONE,
                InputStyle::PREEDIT_NOTHING | InputStyle::STATUS_NOTHING,
                InputStyle::PREEDIT_NOTHING | InputStyle::STATUS_NONE,
                InputStyle::PREEDIT_NONE | InputStyle::STATUS_NONE,
            ]
            .into_iter()
            .find(|style| styles.styles.contains(style))
            .ok_or(ClientError::InvalidReply)?
        } else {
            preferred
        });
        self.im_id = input_method_id;
        self.context = InputContext::Idle;
        self.create_context(client)
    }

    fn handle_create_ic(
        &mut self,
        client: &mut C,
        input_method_id: u16,
        input_context_id: u16,
    ) -> Result<(), ClientError> {
        let InputContext::Creating(requested) = self.context else {
            return Err(ClientError::InvalidReply);
        };
        if self.window != Some(requested) {
            // Focus changed while the server was preparing this context.
            client.destroy_ic(input_method_id, input_context_id)?;
            self.context = InputContext::Idle;
            return self.create_context(client);
        }
        client.set_focus(input_method_id, input_context_id)?;
        self.context = InputContext::Active(input_context_id);
        self.send_spot(client, input_context_id)
    }

    fn handle_commit(
        &mut self,
        _client: &mut C,
        _input_method_id: u16,
        input_context_id: u16,
        text: &str,
    ) -> Result<(), ClientError> {
        if let Some(window) = self.active_window(input_context_id) {
            self.preedit.clear();
            self.last_callback_event =
                Some(XimCallbackEvent::XimCommitEvent(window, text.to_owned()));
        }
        Ok(())
    }

    fn handle_forward_event(
        &mut self,
        _client: &mut C,
        _input_method_id: u16,
        input_context_id: u16,
        _flag: xim::ForwardEventFlag,
        xev: C::XEvent,
    ) -> Result<(), ClientError> {
        if self.active_window(input_context_id) != Some(xev.event) {
            return Ok(());
        }
        match xev.response_type {
            x11rb::protocol::xproto::KEY_PRESS_EVENT => {
                self.last_callback_event = Some(XimCallbackEvent::XimXEvent(Event::KeyPress(xev)));
            }
            x11rb::protocol::xproto::KEY_RELEASE_EVENT => {
                self.last_callback_event =
                    Some(XimCallbackEvent::XimXEvent(Event::KeyRelease(xev)));
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_close(&mut self, client: &mut C, _input_method_id: u16) -> Result<(), ClientError> {
        client.disconnect()
    }

    fn handle_preedit_start(
        &mut self,
        client: &mut C,
        input_method_id: u16,
        input_context_id: u16,
    ) -> Result<(), ClientError> {
        let active = self.active_window(input_context_id).is_some();
        if active {
            self.preedit.clear();
        }
        client.send_req(Request::PreeditStartReply {
            input_method_id,
            input_context_id,
            // Accept an arbitrary number of characters for the focused window.
            return_value: if active { -1 } else { 0 },
        })
    }

    fn handle_preedit_done(
        &mut self,
        _client: &mut C,
        _input_method_id: u16,
        input_context_id: u16,
    ) -> Result<(), ClientError> {
        if !self.preedit.is_empty()
            && let Some(window) = self.active_window(input_context_id)
        {
            self.preedit.clear();
            self.last_callback_event =
                Some(XimCallbackEvent::XimPreeditEvent(window, String::new()));
        }
        Ok(())
    }

    fn handle_preedit_draw(
        &mut self,
        _client: &mut C,
        _input_method_id: u16,
        input_context_id: u16,
        _caret: i32,
        chg_first: i32,
        chg_len: i32,
        _status: xim::PreeditDrawStatus,
        preedit_string: &str,
        _feedbacks: Vec<xim::Feedback>,
    ) -> Result<(), ClientError> {
        if let Some(window) = self.active_window(input_context_id) {
            // XIM sends edits in characters. MAUI replaces the entire marked string.
            let byte_offset = |index: i32| {
                self.preedit
                    .char_indices()
                    .nth(index.max(0) as usize)
                    .map_or(self.preedit.len(), |(offset, _)| offset)
            };
            let start = byte_offset(chg_first);
            let end = byte_offset(chg_first.saturating_add(chg_len.max(0)));
            if start == end && preedit_string.is_empty() {
                return Ok(());
            }
            self.preedit.replace_range(start..end, preedit_string);
            self.last_callback_event = Some(XimCallbackEvent::XimPreeditEvent(
                window,
                self.preedit.clone(),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct TestClient {
        attributes: AHashMap<AttributeName, u16>,
        requests: Vec<Request>,
    }

    impl ClientCore for TestClient {
        type XEvent = xproto::KeyPressEvent;
        fn set_attrs(&mut self, _: Vec<xim::Attr>, _: Vec<xim::Attr>) {
            unreachable!()
        }
        fn ic_attributes(&self) -> &AHashMap<AttributeName, u16> {
            &self.attributes
        }
        fn im_attributes(&self) -> &AHashMap<AttributeName, u16> {
            &self.attributes
        }
        fn serialize_event(&self, _: &Self::XEvent) -> xim::XEvent {
            unreachable!()
        }
        fn deserialize_event(&self, _: &xim::XEvent) -> Self::XEvent {
            unreachable!()
        }
        fn send_req(&mut self, request: Request) -> Result<(), ClientError> {
            self.requests.push(request);
            Ok(())
        }
    }

    #[test]
    fn xim_waits_for_both_focus_and_negotiation() -> Result<(), ClientError> {
        for focus_first in [true, false] {
            let mut handler = XimHandler::default();
            let mut client = TestClient::default();
            if focus_first {
                handler.focus(&mut client, 11)?;
            }
            handler.handle_get_im_values(&mut client, 1, AHashMap::default())?;
            if !focus_first {
                assert!(client.requests.is_empty());
                handler.focus(&mut client, 11)?;
            }
            handler.focus(&mut client, 11)?;
            handler.handle_create_ic(&mut client, 1, 5)?;
            handler.focus(&mut client, 11)?;
            handler.reset(&mut client)?;
            handler.blur(&mut client)?;
            assert!(matches!(
                client.requests.as_slice(),
                [
                    Request::CreateIc {
                        input_method_id: 1,
                        ..
                    },
                    Request::SetIcFocus {
                        input_context_id: 5,
                        ..
                    },
                    Request::ResetIc {
                        input_context_id: 5,
                        ..
                    },
                    Request::UnsetIcFocus {
                        input_context_id: 5,
                        ..
                    },
                    Request::DestroyIc {
                        input_context_id: 5,
                        ..
                    },
                ]
            ));
        }
        Ok(())
    }

    #[test]
    fn a_late_reply_cannot_send_text_to_another_window() -> Result<(), ClientError> {
        let mut client = TestClient::default();
        let mut handler = XimHandler::default();
        handler.handle_get_im_values(&mut client, 1, AHashMap::default())?;
        handler.focus(&mut client, 11)?;
        handler.focus(&mut client, 12)?;
        handler.handle_create_ic(&mut client, 1, 5)?;
        handler.handle_create_ic(&mut client, 1, 6)?;
        assert!(matches!(
            client.requests.as_slice(),
            [
                Request::CreateIc { .. },
                Request::DestroyIc {
                    input_context_id: 5,
                    ..
                },
                Request::CreateIc { .. },
                Request::SetIcFocus {
                    input_context_id: 6,
                    ..
                },
            ]
        ));
        handler.handle_commit(&mut client, 1, 5, "old")?;
        assert!(handler.last_callback_event.is_none());
        handler.handle_commit(&mut client, 1, 6, "你好")?;
        assert!(
            matches!(handler.last_callback_event, Some(XimCallbackEvent::XimCommitEvent(12, ref text)) if text == "你好")
        );
        Ok(())
    }

    #[test]
    fn preedit_replaces_character_ranges_and_clears_on_cancel() -> Result<(), ClientError> {
        let mut client = TestClient::default();
        let mut handler = XimHandler {
            context: InputContext::Active(5),
            window: Some(11),
            ..Default::default()
        };
        handler.handle_preedit_start(&mut client, 1, 5)?;
        for (start, len, text) in [(0, 0, "你hao"), (1, 3, "好")] {
            handler.handle_preedit_draw(
                &mut client,
                1,
                5,
                0,
                start,
                len,
                xim::PreeditDrawStatus::empty(),
                text,
                vec![],
            )?;
        }
        assert!(
            matches!(handler.last_callback_event.take(), Some(XimCallbackEvent::XimPreeditEvent(11, text)) if text == "你好")
        );
        handler.handle_preedit_done(&mut client, 1, 5)?;
        assert!(
            matches!(handler.last_callback_event.take(), Some(XimCallbackEvent::XimPreeditEvent(11, text)) if text.is_empty())
        );
        Ok(())
    }

    #[test]
    fn commit_finishes_preedit_without_a_second_edit() -> Result<(), ClientError> {
        let mut client = TestClient::default();
        let mut handler = XimHandler {
            context: InputContext::Active(5),
            window: Some(11),
            preedit: "ni".into(),
            ..Default::default()
        };
        handler.handle_commit(&mut client, 1, 5, "你")?;
        handler.last_callback_event.take();
        handler.handle_preedit_draw(
            &mut client,
            1,
            5,
            0,
            0,
            2,
            xim::PreeditDrawStatus::NO_STRING,
            "",
            vec![],
        )?;
        handler.handle_preedit_done(&mut client, 1, 5)?;
        assert!(handler.last_callback_event.is_none());
        Ok(())
    }

    #[test]
    fn server_loss_is_scoped_to_the_xim_communication_window() {
        let handler = XimHandler {
            window: Some(11),
            server_window: Some(42),
            ..Default::default()
        };
        let destroyed = |window| {
            Event::DestroyNotify(xproto::DestroyNotifyEvent {
                response_type: xproto::DESTROY_NOTIFY_EVENT,
                sequence: 0,
                event: window,
                window,
            })
        };
        let error = |error_kind, bad_value| {
            Event::Error(x11rb::x11_utils::X11Error {
                error_kind,
                error_code: 3,
                sequence: 0,
                bad_value,
                minor_opcode: 0,
                major_opcode: 0,
                extension_name: None,
                request_name: None,
            })
        };
        assert!(handler.server_gone(&destroyed(42)));
        assert!(handler.server_gone(&error(ErrorKind::Window, 42)));
        assert!(!handler.server_gone(&destroyed(11)));
        assert!(!handler.server_gone(&error(ErrorKind::Window, 11)));
        assert!(!handler.server_gone(&error(ErrorKind::Atom, 42)));
        assert!(!XimHandler::default().server_gone(&destroyed(42)));
    }
}
