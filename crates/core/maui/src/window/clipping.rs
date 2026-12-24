//! Clip painted primitives without changing their geometry, sprite UVs, or
//! gradient coordinates. Most content is completely inside a rounded clip.
//! Only intersecting edges require disjoint device-pixel scissor rectangles.
use super::*;
use crate::scene::{Primitive, SpriteAnimation};

impl RoundedClip {
    fn span(&self, y: f32) -> (f32, f32) {
        let top = y - self.bounds.top().0;
        let bottom = self.bounds.bottom().0 - y;
        let inset = |d: f32, r: ScaledPixels| {
            if d < r.0 {
                r.0 - (d * (2. * r.0 - d)).max(0.).sqrt()
            } else {
                0.
            }
        };
        let r = self.radii;
        (
            self.bounds.left().0 + inset(top, r.top_left).max(inset(bottom, r.bottom_left)),
            self.bounds.right().0 - inset(top, r.top_right).max(inset(bottom, r.bottom_right)),
        )
    }
    fn covers(&self, b: Bounds<ScaledPixels>) -> bool {
        [b.top(), b.bottom()].into_iter().all(|y| {
            let (left, right) = self.span(y.0);
            left <= b.left().0 && right >= b.right().0
        })
    }
}

impl Window {
    /// Clip painting to a filled path in window coordinates. Nested clips
    /// intersect. This affects painting only, not layout or pointer targeting.
    pub fn with_clip_path<R>(&mut self, path: &Path, paint: impl FnOnce(&mut Self) -> R) -> R {
        self.path_clips.push(path.clone());
        let result = paint(self);
        self.path_clips.pop();
        result
    }

    #[inline]
    pub(super) fn paint_primitive(&mut self, primitive: impl Into<Primitive>) {
        if self.rounded_clips.is_empty() && self.path_clips.is_empty() {
            self.rendered_frame.insert_primitive(primitive);
        } else {
            self.paint_clipped(primitive.into(), None);
        }
    }
    pub(super) fn paint_clipped(
        &mut self,
        primitive: Primitive,
        animation: Option<SpriteAnimation>,
    ) {
        let emit = |frame: &mut Frame, p: Primitive| {
            if let (Some(animation), Primitive::MonochromeSprite(sprite)) = (animation, &p) {
                frame.insert_animated_sprite(*sprite, animation);
            } else {
                frame.insert_primitive(p)
            }
        };
        let b = primitive.clipped_bounds();
        if b.is_empty() {
            return;
        }
        let geometry = match &primitive {
            Primitive::Quad(q) => Some((q.bounds, q.corner_radii)),
            Primitive::PolychromeSprite(s) => Some((s.bounds, s.corner_radii)),
            _ => None,
        };
        if self.path_clips.is_empty()
            && self.rounded_clips.iter().all(|clip| {
                clip.covers(b)
                    || geometry.is_some_and(|(bounds, r)| {
                        bounds == clip.bounds
                            && r.top_left >= clip.radii.top_left
                            && r.top_right >= clip.radii.top_right
                            && r.bottom_left >= clip.radii.bottom_left
                            && r.bottom_right >= clip.radii.bottom_right
                    })
            })
        {
            emit(&mut self.rendered_frame, primitive);
            return;
        }
        let scale = self.scale_factor();
        let bands = clip_bands(b, &self.rounded_clips, &self.path_clips, scale);
        for band in bands {
            let mut part = primitive.clone();
            part.content_mask_mut().bounds = band;
            emit(&mut self.rendered_frame, part);
        }
    }
}

fn clip_bands(
    bounds: Bounds<ScaledPixels>,
    corners: &[RoundedClip],
    paths: &[Path],
    scale: f32,
) -> Vec<Bounds<ScaledPixels>> {
    let mut bands: Vec<Bounds<ScaledPixels>> = Vec::new();
    let mut events = vec![];
    let mut spans = vec![];
    let mut ranges = vec![];
    let mut result = vec![];
    // Quantize both ends with one half-open convention so neighbouring
    // pieces neither leave cracks nor blend the same pixel twice.
    let pixel = |x: f32| (x - 0.5).ceil();
    let top = pixel(bounds.top().0) as i32;
    let bottom = pixel(bounds.bottom().0) as i32;
    for row in top..bottom {
        let y = row as f32 + 0.5;
        let mut left = bounds.left().0;
        let mut right = bounds.right().0;
        for clip in corners {
            let (l, r) = clip.span(y);
            left = left.max(l);
            right = right.min(r);
        }
        if left >= right {
            continue;
        }
        ranges.clear();
        ranges.push((left, right));
        for path in paths {
            path.spans(y, scale, &mut events, &mut spans);
            result.clear();
            let (mut a, mut b) = (0, 0);
            while a < ranges.len() && b < spans.len() {
                let l = ranges[a].0.max(spans[b].0);
                let r = ranges[a].1.min(spans[b].1);
                if l < r {
                    result.push((l, r))
                }
                if ranges[a].1 < spans[b].1 {
                    a += 1
                } else {
                    b += 1
                }
            }
            std::mem::swap(&mut ranges, &mut result);
            if ranges.is_empty() {
                break;
            }
        }
        for &(l, r) in &ranges {
            let (l, r) = (ScaledPixels(pixel(l)), ScaledPixels(pixel(r)));
            if l >= r {
                continue;
            }
            if let Some(last) = bands.last_mut()
                && last.bottom().0 == row as f32
                && last.left() == l
                && last.right() == r
            {
                last.size.height.0 += 1.;
            } else {
                bands.push(Bounds::from_corners(
                    point(l, ScaledPixels(row as f32)),
                    point(r, ScaledPixels((row + 1) as f32)),
                ));
            }
        }
    }
    bands
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offset_child_is_trimmed_at_the_rounded_corner() {
        let bounds = Bounds::new(point(px(0.), px(0.)), size(px(100.), px(100.))).scale(1.);
        let corner = RoundedClip {
            bounds,
            radii: Corners::all(ScaledPixels(20.)),
        };
        let child = Bounds::new(point(px(1.), px(1.)), size(px(20.), px(56.))).scale(1.);
        let bands = clip_bands(child, &[corner], &[], 1.);
        assert!(bands[0].left().0 > 8.);
        assert_eq!(bands.last().unwrap().left().0, 1.);
        assert!(bands.len() < 20);
        assert_eq!(bands.iter().map(|b| b.size.height.0).sum::<f32>(), 56.);
    }
    #[test]
    fn path_clips_respect_scale_and_intersect() {
        let mut p = crate::PathBuilder::fill();
        for x in [0., 6.] {
            p.move_to(point(px(x), px(0.)));
            p.line_to(point(px(x + 4.), px(0.)));
            p.line_to(point(px(x + 4.), px(5.)));
            p.line_to(point(px(x), px(5.)));
            p.close();
        }
        let mut mask = crate::PathBuilder::fill();
        mask.move_to(point(px(0.), px(0.)));
        mask.line_to(point(px(5.), px(0.)));
        mask.line_to(point(px(5.), px(10.)));
        mask.line_to(point(px(0.), px(10.)));
        mask.close();
        let bounds = Bounds::new(point(px(0.), px(0.)), size(px(20.), px(20.))).scale(2.);
        let shape = p.build().unwrap();
        let bands = clip_bands(bounds, &[], std::slice::from_ref(&shape), 2.);
        assert_eq!(
            bands
                .iter()
                .map(|b| b.size.width.0 * b.size.height.0)
                .sum::<f32>(),
            160.
        );
        let clipped = clip_bands(bounds, &[], &[shape, mask.build().unwrap()], 2.);
        assert_eq!(clipped.len(), 1);
        assert_eq!(clipped[0].right().0, 8.);
        assert_eq!(clipped[0].bottom().0, 10.);
    }
}
