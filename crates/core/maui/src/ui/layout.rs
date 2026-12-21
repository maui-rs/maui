//! Geometry shared by painting, hit testing and native text services.
//! One shaped line per hard paragraph. Soft wrapping uses the text system's
//! glyph positions, including for empty lines and the final trailing newline.
use super::*;
use crate::{TextAlign, WrapAffinity, WrappedLine};

struct Paragraph {
    start: usize,
    top: Pixels,
    line: WrappedLine,
}

pub(super) struct EditorLayout {
    paragraphs: Vec<Paragraph>,
    origin: Point<Pixels>,
    height: Pixels,
    limit: Point<Pixels>,
}

impl EditorLayout {
    fn paragraph(&self, index: usize) -> &Paragraph {
        let i = self.paragraphs.partition_point(|p| p.start <= index);
        &self.paragraphs[i.saturating_sub(1)]
    }

    fn position(&self, index: usize, affinity: WrapAffinity) -> Point<Pixels> {
        let p = self.paragraph(index);
        let placed = p.line.placed(self.height, TextAlign::Left, p.line.width());
        self.origin
            + point(px(0.), p.top)
            + placed
                .position_for_index(index - p.start, affinity)
                .unwrap_or_default()
    }

    pub(super) fn caret(&self, index: usize) -> Point<Pixels> {
        self.position(index, WrapAffinity::Downstream)
    }

    pub(super) fn index_at(&self, position: Point<Pixels>) -> usize {
        let local = position - self.origin;
        let i = self.paragraphs.partition_point(|p| p.top <= local.y);
        let p = &self.paragraphs[i.saturating_sub(1)];
        p.start
            + p.line
                .closest_index_for_position(local - point(px(0.), p.top), self.height)
                .unwrap_or_else(|edge| edge)
    }

    pub(super) fn vertical(&self, index: usize, x: &mut Option<Pixels>, down: bool) -> usize {
        let caret = self.caret(index);
        let offset = if down { 1.5 } else { -0.5 };
        self.index_at(point(
            *x.get_or_insert(caret.x),
            caret.y + self.height * offset,
        ))
    }

    pub(super) fn row_edge(&self, index: usize, end: bool) -> usize {
        let at = self.caret(index);
        self.index_at(point(
            if end { Pixels::MAX } else { Pixels::MIN },
            at.y + self.height / 2.,
        ))
    }

    pub(super) fn rects(&self, range: Range<usize>) -> impl Iterator<Item = Bounds<Pixels>> + '_ {
        let start = self.caret(range.start);
        let end = if range.is_empty() {
            start
        } else {
            self.position(range.end, WrapAffinity::Upstream)
        };
        let count = ((end.y - start.y) / self.height).round().max(0.) as usize;
        (0..=count).map(move |row| {
            let top = start.y + self.height * row;
            let (left, right) = if count == 0 {
                (start.x, end.x)
            } else {
                let right = if row == count {
                    end.x
                } else {
                    let y = top - self.origin.y;
                    let i = self.paragraphs.partition_point(|p| p.top <= y);
                    let p = &self.paragraphs[i.saturating_sub(1)];
                    let row = ((y - p.top) / self.height).round() as usize;
                    self.origin.x + p.line.rows().nth(row).map_or(px(0.), |r| r.width())
                };
                (if row == 0 { start.x } else { self.origin.x }, right)
            };
            Bounds::new(
                point(left.min(right), top),
                size((right - left).abs().max(px(1.)), self.height),
            )
        })
    }

    pub(super) fn first_rect(&self, range: Range<usize>) -> Bounds<Pixels> {
        self.rects(range)
            .next()
            .expect("a caret always has a rectangle")
    }

    pub(super) fn handle(&self, index: usize) -> Point<Pixels> {
        self.caret(index) + point(px(0.), self.height - px(4.))
    }

    fn scroll_to(&self, scroll: Point<Pixels>) -> Point<Pixels> {
        point(
            scroll.x.clamp(px(0.), self.limit.x),
            scroll.y.clamp(px(0.), self.limit.y),
        )
    }
}

impl Field {
    pub(super) fn scroll_by(
        &mut self,
        event: &crate::ScrollEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(layout) = &self.layout {
            let target = layout.scroll_to(self.scroll - event.delta.pixel_delta(layout.height));
            if target != self.scroll {
                self.scroll = target;
                self.reveal = false;
                cx.stop_propagation();
                cx.notify();
            }
        }
    }

    pub(super) fn paint(
        &mut self,
        bounds: Bounds<Pixels>,
        placeholder: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let style = window.text_style();
        let shown = if self.text.is_empty() {
            normalize(placeholder, self.configuration.multiline).into_owned()
        } else {
            self.display_text()
        };
        let mut run = style.to_run(shown.len());
        if self.text.is_empty() {
            run.color = rgb(0x888888).into();
        }
        let font = style.font_size.to_pixels(window.rem_size());
        let multiline = self.configuration.multiline;
        let height = if multiline {
            window.line_height()
        } else {
            bounds.size.height
        }
        .max(px(1.));
        let width = (bounds.size.width - px(1.)).max(px(1.));
        let lines = match window.text_system().shape_text(
            shown.into(),
            font,
            &[run],
            multiline.then_some(width),
            None,
        ) {
            Ok(lines) if !lines.is_empty() => lines,
            Ok(_) => return,
            Err(error) => {
                log::error!("Could not shape input text: {error}");
                return;
            }
        };
        let mut top = px(0.);
        let mut start = 0;
        let mut max_width = px(0.);
        let paragraphs = lines
            .into_iter()
            .map(|line| {
                let p = Paragraph { start, top, line };
                top += height * p.line.row_count();
                max_width = max_width.max(p.line.content_width());
                start += p.line.len() + 1;
                p
            })
            .collect();
        let mut layout = EditorLayout {
            paragraphs,
            origin: Point::default(),
            height,
            limit: point(
                (max_width - width).max(px(0.)),
                (top - bounds.size.height).max(px(0.)),
            ),
        };
        let cursor = self.display_index(self.cursor);
        let focused = self.focus.is_focused(window);
        // Keep the caret in view while editing, without fighting manual scroll.
        if self.reveal
            || self.layout.is_none()
            || self
                .layout
                .as_ref()
                .is_some_and(|l| l.limit != layout.limit)
        {
            let caret = layout.caret(cursor);
            self.scroll.x = self.scroll.x.clamp(caret.x - width, caret.x);
            self.scroll.y = self
                .scroll
                .y
                .clamp(caret.y - (bounds.size.height - height).max(px(0.)), caret.y);
            self.reveal = false;
        }
        self.scroll = layout.scroll_to(self.scroll);
        layout.origin = bounds.origin - self.scroll;
        if focused {
            let selection = self.selection();
            for rect in
                layout.rects(self.display_index(selection.start)..self.display_index(selection.end))
            {
                if rect.intersects(&bounds) {
                    window.paint_quad(fill(
                        rect,
                        if selection.is_empty() {
                            rgba(0x165de8ff)
                        } else {
                            rgba(0x165de844)
                        },
                    ));
                }
            }
            if let Some(marked) = &self.marked {
                for rect in
                    layout.rects(self.display_index(marked.start)..self.display_index(marked.end))
                {
                    window.paint_quad(fill(
                        Bounds::new(
                            point(rect.left(), rect.bottom() - px(1.)),
                            size(rect.size.width, px(1.)),
                        ),
                        rgb(0x165de8),
                    ));
                }
            }
        }
        for p in &layout.paragraphs {
            let origin = layout.origin + point(px(0.), p.top);
            if origin.y >= bounds.bottom() {
                break;
            }
            if origin.y + height * p.line.row_count() <= bounds.top() {
                continue;
            }
            if let Err(err) = p
                .line
                .paint(origin, height, TextAlign::Left, None, window, cx)
            {
                log::error!("Could not draw input text: {err}");
            }
        }
        self.layout = Some(layout);
    }
}
