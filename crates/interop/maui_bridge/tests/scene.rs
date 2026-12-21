use maui_bridge::{Scene, SceneError};
use maui_protocol::{Batch, NodeId, WindowId};

type Op = (u16, u32, u32, u32);
fn batch(revision: u64, ops: &[Op], data: &str) -> Vec<u8> {
    let mut out = b"MAUI\x01\0\0\0".to_vec();
    for n in [1, 9, revision] {
        out.extend(n.to_le_bytes());
    }
    out.extend((ops.len() as u32).to_le_bytes());
    out.extend((data.len() as u32).to_le_bytes());
    for &(op, id, a, b) in ops {
        out.extend(op.to_le_bytes());
        out.extend([0, 0]);
        for n in [id, a, b] {
            out.extend(n.to_le_bytes());
        }
    }
    out.extend(data.as_bytes());
    out
}
fn submit(scene: &mut Scene, ops: &[Op], data: &str) -> Result<u64, SceneError> {
    let bytes = batch(scene.revision(), ops, data);
    scene.submit(&Batch::parse(&bytes).unwrap())
}

fn scene() -> Scene {
    let mut s = Scene::new(WindowId(1.try_into().unwrap()));
    submit(
        &mut s,
        &[
            (1, 1, 1, 0),
            (5, 1, 0, 0),
            (1, 2, 3, 0),
            (3, 1, 2, 0),
            (10, 2, 100f32.to_bits(), 0),
            (11, 2, 50f32.to_bits(), 0),
            (12, 2, 0xffdd44ff, 0),
            (20, 2, 0, 3),
            (30, 2, 1, 8),
        ],
        "old",
    )
    .unwrap();
    s
}

#[test]
fn atomic_edits_reject_bad_trees_and_retire_stale_handles() {
    let mut s = scene();
    let button = NodeId::new(2).unwrap();
    let previous = s.activation(button).unwrap();
    for bad in [
        (1, 2, 1, 0),
        (1, 9, 2, 0),
        (3, 1, 2, 0),
        (20, 1, 0, 1),
        (3, 2, 1, 0),
        (5, 2, 0, 0),
        (30, 1, 1, 3),
        (11, 2, f32::NAN.to_bits(), 0),
        (20, 2, 0, 99),
    ] {
        assert!(submit(&mut s, &[(20, 2, 0, 3), (31, 2, 1, 0), bad], "new").is_err());
        assert_eq!(s.text(button), Ok("old"));
        assert_eq!(s.activation(button).unwrap(), previous);
        assert_eq!(s.revision(), 1);
    }
    assert_eq!(submit(&mut s, &[(31, 2, 1, 0)], ""), Ok(2));
    assert_eq!(s.activation(button), Err(SceneError::Unbound));
    assert_eq!(
        submit(&mut s, &[(2, 2, 0, 0), (1, 2, 2, 0)], ""),
        Err(SceneError::InvalidNode)
    );
    let next = (1 << 20) | 2;
    assert_eq!(
        submit(
            &mut s,
            &[
                (2, 2, 0, 0),
                (1, next, 2, 0),
                (3, 1, next, 0),
                (20, next, 0, 6)
            ],
            "你好"
        ),
        Ok(3)
    );
    assert_eq!(s.text(button), Err(SceneError::InvalidNode));
    assert_eq!(s.text(NodeId::new(next).unwrap()), Ok("你好"));
    assert_eq!(submit(&mut s, &[(2, 1, 0, 0)], ""), Ok(4));
    assert_eq!(
        s.text(NodeId::new(next).unwrap()),
        Err(SceneError::InvalidNode)
    );
}

#[test]
fn cycles_and_overdeep_trees_are_rejected() {
    let mut s = scene();
    assert_eq!(
        submit(&mut s, &[(1, 3, 1, 0), (3, 1, 3, 0), (3, 3, 1, 0)], ""),
        Err(SceneError::InvalidTree)
    );
    let mut ops = vec![];
    for i in 3..=66 {
        ops.extend([(1, i, 1, 0), (3, if i == 3 { 1 } else { i - 1 }, i, 0)]);
    }
    assert_eq!(submit(&mut s, &ops, ""), Err(SceneError::Limit));
    assert_eq!(s.revision(), 1);
}

#[cfg(feature = "view")]
#[maui::test]
fn rendered_button_delivers_the_bound_event(cx: &mut maui::TestAppContext) {
    use maui::{Context, Modifiers, Render, Window, point, px};
    use std::{cell::Cell, rc::Rc};
    struct Rendered(Scene, Rc<Cell<u32>>);
    impl Render for Rendered {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl maui::IntoElement {
            let binding = self.1.clone();
            self.0.element(maui_bridge::ViewHandlers {
                activate: Rc::new(move |event| binding.set(event.binding.get())),
                edit: Rc::new(|_, _, _, _| false),
                interact: Rc::new(|_, _| {}),
                read: Rc::new(|_| {}),
            })
        }
    }
    let binding = Rc::new(Cell::new(0));
    let copy = binding.clone();
    let (_, cx) = cx.add_window_view(move |_, _| Rendered(scene(), copy));
    cx.run_until_parked();
    cx.simulate_click(point(px(30.), px(20.)), Modifiers::none());
    assert_eq!(binding.get(), 8);
}

#[test]
fn input_changes_are_atomic_and_obey_the_displayed_binding() {
    let mut s = Scene::new(WindowId(1.try_into().unwrap()));
    submit(
        &mut s,
        &[
            (1, 1, 4, 0),
            (5, 1, 0, 0),
            (1, 2, 5, 0),
            (3, 1, 2, 0),
            (1, 3, 6, 0),
            (3, 2, 3, 0),
            (1, 4, 7, 0),
            (3, 2, 4, 0),
            (20, 4, 0, 1),
            (30, 4, 4, 9),
        ],
        "a",
    )
    .unwrap();
    let id = NodeId::new(4).unwrap();
    let binding = 9.try_into().unwrap();
    assert_eq!(
        s.edit(id, binding, "a", "中文🦀".into()).unwrap().revision,
        2
    );
    assert_eq!(s.text(id), Ok("中文🦀"));
    assert_eq!(
        s.edit(id, binding, "a", "old".into()),
        Err(SceneError::RevisionConflict)
    );
    assert!(submit(&mut s, &[(30, 3, 4, 1)], "").is_err());
    assert_eq!(submit(&mut s, &[(31, 4, 4, 0)], ""), Ok(3));
    assert_eq!(
        s.edit(id, binding, "中文🦀", "old".into()),
        Err(SceneError::Unbound)
    );
}

#[test]
fn list_listeners_are_independent_and_transactional() {
    let mut s = Scene::new(WindowId(1.try_into().unwrap()));
    let root = NodeId::new(1).unwrap();
    assert_eq!(
        submit(
            &mut s,
            &[
                (1, 1, 8, 0),
                (5, 1, 0, 0),
                (1, 2, 3, 0),
                (3, 1, 2, 0),
                (30, 1, 5, 11),
                (30, 1, 6, 12),
                (30, 1, 8, 14)
            ],
            ""
        ),
        Ok(1)
    );
    assert_eq!(s.listener(root, 5).unwrap().binding.get(), 11);
    assert_eq!(s.listener(root, 8).unwrap().binding.get(), 14);
    assert!(submit(&mut s, &[(31, 1, 5, 0), (3, 1, 1, 0)], "").is_err());
    assert!(s.listener(root, 5).is_some());
    assert_eq!(submit(&mut s, &[(31, 1, 5, 0)], ""), Ok(2));
    assert_eq!(s.listener(root, 5), None);
    assert_eq!(s.listener(root, 6).unwrap().binding.get(), 12);
}
