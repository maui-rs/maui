//! Virtual scrolling with two independent axes.
use crate::{
    AnyElement, App, AvailableSpace, ElementId, Pixels, ScrollHandle, Window, canvas, div, point,
    prelude::*, px, size,
};

type CellBuilder = Box<dyn FnMut(usize, usize, &mut Window, &mut App) -> AnyElement>;

/// A fixed-row-height viewport with variable column widths. Layout of child
/// elements is deferred until the scrolled viewport bounds are known.
#[derive(crate::IntoElement)]
pub struct VirtualGrid {
    id: ElementId,
    rows: usize,
    height: Pixels,
    edges: Vec<Pixels>,
    build: CellBuilder,
    row_key: Option<Box<dyn Fn(usize) -> ElementId>>,
    keyboard: bool,
    handle: Option<ScrollHandle>,
}
impl VirtualGrid {
    /// Cells are built for visible (row, column) pairs only.
    pub fn new<E: IntoElement>(
        id: impl Into<ElementId>,
        rows: usize,
        height: Pixels,
        widths: impl IntoIterator<Item = Pixels>,
        mut build: impl FnMut(usize, usize, &mut Window, &mut App) -> E + 'static,
    ) -> Self {
        let mut edges = vec![px(0.)];
        for width in widths {
            edges.push(*edges.last().unwrap() + width.max(px(1.)))
        }
        Self {
            id: id.into(),
            rows,
            height: height.max(px(1.)),
            edges,
            build: Box::new(move |r, c, w, cx| build(r, c, w, cx).into_any_element()),
            row_key: None,
            keyboard: false,
            handle: None,
        }
    }
    /// Preserve per-cell state when rows are sorted or reordered.
    pub fn row_key(mut self, key: impl Fn(usize) -> ElementId + 'static) -> Self {
        self.row_key = Some(Box::new(key));
        self
    }
    /// Move between cells with the arrow keys and keep the active cell visible.
    pub fn keyboard_navigation(mut self, enabled: bool) -> Self {
        self.keyboard = enabled;
        self
    }
    /// Share an application-owned handle for programmatic scrolling.
    pub fn track(mut self, handle: &ScrollHandle) -> Self {
        self.handle = Some(handle.clone());
        self
    }
}
impl RenderOnce for VirtualGrid {
    fn render(mut self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let handle = self.handle.unwrap_or_else(|| {
            w.use_keyed_state((self.id.clone(), "grid"), cx, |_, _| ScrollHandle::new())
                .read(cx)
                .clone()
        });
        let width = *self.edges.last().unwrap();
        let height = self.height;
        let rows = self.rows;
        let active = (self.keyboard && rows > 0 && self.edges.len() > 1).then(|| {
            w.use_keyed_state((self.id.clone(), "active-cell"), cx, |_, cx| {
                (cx.focus_handle().tab_stop(true), 0usize, 0usize)
            })
        });
        let navigation = active.as_ref().map(|s| (s.clone(), self.edges.clone()));
        let content = canvas(
            move |b, w, cx| {
                let clip = b.intersect(&w.content_mask().bounds);
                let mut cells = Vec::new();
                if clip.is_empty() {
                    return cells;
                }
                let first_row =
                    (f32::from(clip.top() - b.top()) / f32::from(height)).floor() as usize;
                let end_row =
                    (f32::from(clip.bottom() - b.top()) / f32::from(height)).ceil() as usize;
                let rtl = w.system_preferences().right_to_left;
                let (start, end) = if rtl {
                    (b.right() - clip.right(), b.right() - clip.left())
                } else {
                    (clip.left() - b.left(), clip.right() - b.left())
                };
                let first_col = self
                    .edges
                    .partition_point(|x| *x <= start)
                    .saturating_sub(1);
                let end_col = self
                    .edges
                    .partition_point(|x| *x < end)
                    .min(self.edges.len() - 1);
                for r in first_row..end_row.min(self.rows) {
                    let key = self.row_key.as_ref().map(|key| key(r));
                    for c in first_col..end_col {
                        let width = self.edges[c + 1] - self.edges[c];
                        let left = if rtl {
                            b.right() - self.edges[c + 1]
                        } else {
                            b.left() + self.edges[c]
                        };
                        let origin = point(left, b.top() + height * r as f32);
                        let mut el = div()
                            .id(key.clone().map_or_else(
                                || ElementId::from(r * (self.edges.len() - 1) + c),
                                |row| (row, c.to_string()).into(),
                            ))
                            .when_some(active.as_ref(), |el, state| {
                                let (focus, ri, ci) = state.read(cx);
                                let selected = focus.is_focused(w) && (r, c) == (*ri, *ci);
                                let state = state.clone();
                                el.when(selected, |el| {
                                    el.border_1().border_color(w.text_style().color)
                                })
                                .on_mouse_down(
                                    crate::MouseButton::Left,
                                    move |_, w, cx| {
                                        state.update(cx, |(focus, row, col), cx| {
                                            *row = r;
                                            *col = c;
                                            focus.focus(w, cx);
                                            cx.notify();
                                        });
                                    },
                                )
                            })
                            .w(width)
                            .h(height)
                            .overflow_hidden()
                            .child((self.build)(r, c, w, cx))
                            .into_any_element();
                        el.layout_as_root(size(width, height).map(AvailableSpace::Definite), w, cx);
                        el.prepaint_at(origin, w, cx);
                        cells.push(el);
                    }
                }
                cells
            },
            |_, cells, w, cx| {
                for mut cell in cells {
                    cell.paint(w, cx)
                }
            },
        )
        .w(width)
        .h(height * self.rows as f32)
        .flex_none();
        div()
            .id(self.id)
            .size_full()
            .overflow_scroll()
            .track_scroll(&handle)
            .when_some(navigation, |el, (state, edges)| {
                el.track_focus(&state.read(cx).0)
                    .on_key_down(move |event, w, cx| {
                        if event.keystroke.modifiers.modified() || w.default_prevented() {
                            return;
                        }
                        let (_, r, c) = state.read(cx);
                        let (mut row, mut col) = ((*r).min(rows - 1), (*c).min(edges.len() - 2));
                        let rtl = w.system_preferences().right_to_left;
                        match event.keystroke.key.as_str() {
                            "up" => row = row.saturating_sub(1),
                            "down" => row = (row + 1).min(rows - 1),
                            key @ ("left" | "right") => {
                                if (key == "right") ^ rtl {
                                    col = (col + 1).min(edges.len() - 2)
                                } else {
                                    col = col.saturating_sub(1)
                                }
                            }
                            "home" => col = 0,
                            "end" => col = edges.len() - 2,
                            _ => return,
                        }
                        let reveal = |pos: Pixels, lo: Pixels, hi: Pixels, extent: Pixels| {
                            -(-pos).clamp((hi - extent).min(lo), lo)
                        };
                        let b = handle.bounds().size;
                        let old = handle.offset();
                        let (left, right) = if rtl {
                            (width - edges[col + 1], width - edges[col])
                        } else {
                            (edges[col], edges[col + 1])
                        };
                        handle.set_offset(point(
                            reveal(old.x, left, right, b.width),
                            reveal(
                                old.y,
                                height * row as f32,
                                height * (row + 1) as f32,
                                b.height,
                            ),
                        ));
                        state.update(cx, |s, cx| {
                            s.1 = row;
                            s.2 = col;
                            cx.notify()
                        });
                        w.prevent_default();
                        cx.stop_propagation()
                    })
            })
            .child(content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[crate::test]
    fn builds_only_visible_cells_after_scrolling_both_axes(cx: &mut crate::TestAppContext) {
        struct Grid {
            cells: std::rc::Rc<std::cell::RefCell<Vec<(usize, usize)>>>,
            scroll: ScrollHandle,
        }
        impl crate::Render for Grid {
            fn render(&mut self, _: &mut Window, _: &mut crate::Context<Self>) -> impl IntoElement {
                let cells = self.cells.clone();
                div().w(px(200.)).h(px(100.)).child(
                    VirtualGrid::new(
                        "grid",
                        100_000,
                        px(50.),
                        vec![px(100.); 1000],
                        move |r, c, _, _| {
                            cells.borrow_mut().push((r, c));
                            div()
                        },
                    )
                    .track(&self.scroll),
                )
            }
        }
        let (root, cx) = cx.add_window_view(|_, _| Grid {
            cells: Default::default(),
            scroll: ScrollHandle::new(),
        });
        cx.run_until_parked();
        root.update_in(cx, |s, _, cx| {
            assert_eq!(&*s.cells.borrow(), &[(0, 0), (0, 1), (1, 0), (1, 1)]);
            s.cells.borrow_mut().clear();
            s.scroll.set_offset(point(px(-500.), px(-2500.)));
            cx.notify()
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert_eq!(
                &*root.read(cx).cells.borrow(),
                &[(50, 5), (50, 6), (51, 5), (51, 6)]
            )
        });
    }
}
