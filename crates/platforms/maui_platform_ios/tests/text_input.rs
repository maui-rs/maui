#[cfg(target_os = "ios")]
#[path = "../src/ios/accessibility.rs"]
mod accessibility;
#[cfg(target_os = "ios")]
#[path = "../src/ios/text_input.rs"]
mod text_input;

// Native protocol construction does not need a MAUI window, renderer, or a
// second text model. This fixture deliberately has no registered input handler.
#[cfg(target_os = "ios")]
mod window {
    use maui::PlatformInputHandler;
    use std::{
        cell::{Cell, RefCell},
        rc::Weak,
    };

    thread_local! {
        static HANDLER_QUERIES: Cell<usize> = const { Cell::new(0) };
    }

    pub(crate) fn handler_queries() -> usize {
        HANDLER_QUERIES.with(Cell::get)
    }

    pub(crate) struct IosWindowState;

    impl IosWindowState {
        pub(crate) fn editor_key(&self, _: &str, _: maui::Modifiers) -> bool {
            panic!("an unregistered input handler cannot submit a form")
        }

        pub(crate) fn with_input_handler<R>(
            &self,
            _callback: impl FnOnce(&mut PlatformInputHandler) -> R,
        ) -> Option<R> {
            None
        }
    }

    #[derive(Default)]
    pub(crate) struct WindowReference(pub(crate) RefCell<Weak<IosWindowState>>);

    impl WindowReference {
        pub(crate) fn with_window<R>(
            &self,
            callback: impl FnOnce(&IosWindowState) -> R,
        ) -> Option<R> {
            HANDLER_QUERIES.with(|queries| queries.set(queries.get() + 1));
            self.0.borrow().upgrade().map(|window| callback(&window))
        }
    }
}

#[cfg(target_os = "ios")]
fn validation_hint(mtm: objc2::MainThreadMarker) {
    use maui::accesskit::{Invalid, Node, NodeId, Rect, Role, TreeId, TreeInfo, TreeUpdate};
    use objc2::MainThreadOnly;
    use objc2_ui_kit::{UIAccessibilityElement, UIView};

    let container = UIView::new(mtm);
    // SAFETY: UIView is a UIKit accessibility container retained for both frames.
    let peer = unsafe {
        UIAccessibilityElement::initWithAccessibilityContainer(
            UIAccessibilityElement::alloc(mtm),
            &container,
        )
    };
    let mut host = maui::HostSemantics::default();
    host.init(
        maui::A11yCallbacks {
            activation: Box::new(|| None),
            action: Box::new(|_| {}),
            deactivation: Box::new(|| {}),
        },
        true,
    );
    let id = NodeId(1);
    for message in [Some("必填项"), None] {
        let mut field = Node::new(Role::TextInput);
        field.set_bounds(Rect::new(0., 0., 220., 48.));
        field.set_label("姓名");
        if let Some(text) = message {
            field.set_invalid(Invalid::True);
            field.set_description(text);
        }
        assert!(host.update(
            TreeUpdate {
                tree_id: TreeId::ROOT,
                tree: Some(TreeInfo::new(id)),
                nodes: vec![(id, field)],
                focus: id,
            },
            1.
        ));
        accessibility::update_element(&peer, &host.changed().unwrap()[0]);
        assert_eq!(peer.accessibilityLabel().unwrap().to_string(), "姓名");
        assert_eq!(
            peer.accessibilityHint().map(|s| s.to_string()).as_deref(),
            message
        );
    }
}

fn main() {
    #[cfg(target_os = "ios")]
    {
        let main_thread = objc2::MainThreadMarker::new().expect("native test runs on main thread");
        text_input::tests::native_protocol_smoke_test(main_thread);
        text_input::tests::stale_objects_do_not_route_to_handler(
            main_thread,
            window::handler_queries,
        );
        println!("UIKit text input native protocol smoke test passed");
        validation_hint(main_thread);
        println!("UIKit validation hint test passed");
    }
}
