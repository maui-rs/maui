use super::*;

#[test]
fn validates_the_reference_vector_at_the_c_boundary() {
    let validate = |data: &[u8]| {
        // SAFETY: The input slice is alive throughout the call.
        unsafe { maui_validate_batch(data.as_ptr(), data.len()) }
    };
    let mut batch = *include_bytes!("../../maui_protocol/tests/set_text.bin");
    assert_eq!(validate(&batch), 0);
    batch[56] = 0xff;
    assert_eq!(validate(&batch), 1);
    batch[4] = 2;
    assert_eq!(validate(&batch), 2);
    // SAFETY: A null pointer is explicitly allowed and rejected before access.
    assert_eq!(unsafe { maui_validate_batch(std::ptr::null(), 0) }, 1);
}

fn submit(window: u64, revision: u64, ops: &[(u16, u32, u32, u32)], text: &str) -> i32 {
    let mut batch = b"MAUI\x01\0\0\0".to_vec();
    for n in [window, 123, revision] {
        batch.extend(n.to_le_bytes());
    }
    batch.extend((ops.len() as u32).to_le_bytes());
    batch.extend((text.len() as u32).to_le_bytes());
    for &(op, id, a, b) in ops {
        batch.extend(op.to_le_bytes());
        batch.extend([0, 0]);
        for n in [id, a, b] {
            batch.extend(n.to_le_bytes());
        }
    }
    batch.extend(text.as_bytes());
    // SAFETY: The vector remains immutable and live for the whole call.
    unsafe { maui_submit(batch.as_ptr(), batch.len()) }
}

#[test]
fn submits_polls_and_closes_without_crossing_window_boundaries() {
    assert_eq!(std::mem::size_of::<MauiEvent>(), 40);
    let id = maui_window_create();
    let other = maui_window_create();
    assert_ne!(id, 0);
    assert_ne!(id, other);
    assert_eq!(
        submit(
            id,
            0,
            &[(1, 3, 3, 0), (5, 3, 0, 0), (20, 3, 0, 3), (30, 3, 1, 42)],
            "abc"
        ),
        0
    );
    assert_eq!(
        submit(id, 0, &[(20, 3, 0, 1)], "x"),
        Status::RevisionConflict as i32
    );
    assert_eq!(
        submit(id, 1, &[(20, 3, 0, 1), (2, 9, 0, 0)], "x"),
        Status::InvalidNode as i32
    );
    assert_eq!(maui_activate(other, 3), Status::InvalidNode as i32);
    let mut event = MauiEvent::default();
    let mut revision = 0;
    let mut length = 0;
    let mut data = [0; 3];
    // SAFETY: All outputs are disjoint live values, and capacities fit the array.
    unsafe {
        assert_eq!(maui_window_revision(id, &mut revision), 0);
        assert_eq!(revision, 1);
        assert_eq!(
            maui_read_text(id, 3, std::ptr::null_mut(), 0, &mut length),
            0
        );
        assert_eq!(length, 3);
        assert_eq!(
            maui_read_text(id, 3, data.as_mut_ptr(), 2, &mut length),
            Status::BufferTooSmall as i32
        );
        assert_eq!(data, [0; 3]);
        assert_eq!(maui_read_text(id, 3, data.as_mut_ptr(), 3, &mut length), 0);
        assert_eq!(&data, b"abc");
        assert_eq!(maui_poll_event(id, &mut event), Status::NoEvent as i32);
        for _ in 0..256 {
            assert_eq!(maui_activate(id, 3), 0);
        }
        assert_eq!(maui_activate(id, 3), Status::QueueFull as i32);
        assert_eq!(
            maui_poll_event(id, std::ptr::null_mut()),
            Status::InvalidArgument as i32
        );
        assert_eq!(maui_poll_event(id, &mut event), 0);
    }
    assert_eq!(
        (
            event.kind,
            event.window,
            event.request,
            event.revision,
            event.node,
            event.binding
        ),
        (1, id, 123, 1, 3, 42)
    );
    assert_eq!(maui_window_destroy(id), 0);
    assert_eq!(maui_window_destroy(id), Status::InvalidWindow as i32);
    assert_eq!(maui_activate(id, 3), Status::InvalidWindow as i32);
    assert_eq!(maui_window_destroy(other), 0);
}

#[cfg(feature = "view")]
#[maui::test]
fn embedded_view_wakes_once_and_releases_its_event_queue(cx: &mut maui::TestAppContext) {
    use std::{cell::Cell, rc::Rc};
    let id = maui_window_create();
    let view = cx.update(|app| bind_view(id, app)).unwrap();
    assert!(matches!(
        cx.update(|app| bind_view(id, app)),
        Err(Status::Busy)
    ));
    let surface = lookup(id).unwrap();
    assert_eq!(surface.event(false).unwrap().event.kind, 2);
    let notices = Rc::new(Cell::new(0));
    cx.update(|app| {
        let count = notices.clone();
        app.observe(&view, move |_, _| count.set(count.get() + 1))
            .detach();
    });
    cx.run_until_parked();
    assert_eq!(
        submit(id, 0, &[(1, 3, 2, 0), (5, 3, 0, 0), (20, 3, 0, 3)], "one"),
        0
    );
    assert_eq!(submit(id, 1, &[(20, 3, 0, 3)], "two"), 0);
    cx.run_until_parked();
    assert_eq!(notices.get(), 1);
    cx.update(|_| drop(view));
    cx.run_until_parked();
    assert!(matches!(surface.event(false), Err(Status::Closed)));
    assert!(matches!(
        cx.update(|app| bind_view(id, app)),
        Err(Status::Closed)
    ));
    assert_eq!(maui_window_destroy(id), 0);
}

#[cfg(feature = "view")]
#[maui::test]
fn bound_button_reports_mount_focus_and_keyboard(cx: &mut maui::TestAppContext) {
    struct Host(maui::Entity<ForeignView>);
    impl maui::Render for Host {
        fn render(
            &mut self,
            _: &mut maui::Window,
            _: &mut maui::Context<Self>,
        ) -> impl maui::IntoElement {
            self.0.clone()
        }
    }
    let id = maui_window_create();
    let queue = lookup(id).unwrap();
    assert_eq!(
        submit(
            id,
            0,
            &[
                (1, 1, 3, 0),
                (5, 1, 0, 0),
                (20, 1, 0, 4),
                (30, 1, 1, 8),
                (30, 1, 5, 9),
                (30, 1, 6, 10)
            ],
            "Send"
        ),
        0
    );
    let mut snapshot = MauiCapabilityState::default();
    // SAFETY: snapshot is writable for the duration of the call.
    assert_eq!(
        unsafe { maui_window_capability_state(id, &mut snapshot) },
        0
    );
    assert_eq!(snapshot.mounted, 0);
    let (_root, cx) = cx.add_window_view(move |_, cx| Host(bind_view(id, cx).unwrap()));
    cx.run_until_parked();
    // SAFETY: the same exclusive output is still live.
    assert_eq!(
        unsafe { maui_window_capability_state(id, &mut snapshot) },
        0
    );
    assert_eq!(snapshot.mounted, 1);
    assert_eq!(snapshot.supported & snapshot.pending, 0);
    assert_eq!(queue.event(false).unwrap().event.kind, 2);
    assert_eq!(queue.event(false).unwrap().event.kind, 9);
    cx.update(|w, cx| w.focus_next(cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.simulate_event(maui::KeyUpEvent {
        keystroke: maui::Keystroke::parse("enter").unwrap(),
    });
    let events: Vec<_> = std::iter::from_fn(|| queue.event(false).ok()).collect();
    assert!(
        events
            .iter()
            .any(|e| e.event.kind == 5 && e.phase == 1 && e.event.binding == 9),
        "{events:?}"
    );
    assert!(
        events
            .iter()
            .any(|e| e.event.kind == 6 && &e.key[..e.key_len as usize] == b"enter"),
        "{events:?}"
    );
    assert!(
        events
            .iter()
            .any(|e| e.event.kind == 1 && e.event.binding == 8),
        "{events:?}"
    );
    // An external entity can outlive its host window. Its last snapshot must clear.
    cx.update(|w, _| w.remove_window());
    cx.run_until_parked();
    // SAFETY: snapshot remains exclusively writable.
    assert_eq!(
        unsafe { maui_window_capability_state(id, &mut snapshot) },
        0
    );
    assert_eq!(snapshot.mounted, 0);
    assert!(matches!(queue.event(false), Err(Status::Closed)));
    assert_eq!(maui_window_destroy(id), 0);
}
