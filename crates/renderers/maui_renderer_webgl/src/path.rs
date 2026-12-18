//! WebGL 1 lacks storage buffers. Evaluate MAUI's already binned path tiles
//! once into clipped alpha masks. Color and opacity remain live on the GPU.
use crate::atlas::Texture;
use maui::{Bounds, PaintedPath, PathCurve, PathPaint, PathTile, Point, ScaledPixels, point, size};
use std::{collections::VecDeque, sync::Arc};

#[derive(Default)]
pub(crate) struct Masks {
    entries: VecDeque<(Geometry, Vec<Mask>, usize)>,
    bytes: usize,
}
#[derive(PartialEq)]
struct Geometry {
    tiles: Vec<PathTile>,
    curves: Vec<PathCurve>,
    even_odd: bool,
    clip: [i32; 4],
}
#[derive(Clone)]
pub(crate) struct Mask {
    pub bounds: Bounds<ScaledPixels>,
    pub texture: Arc<Texture>,
}

impl Masks {
    pub(crate) fn resolve(&mut self, path: &PaintedPath) -> (PathPaint, Vec<Mask>) {
        let (mut paints, mut curves, mut tiles) = (Vec::new(), Vec::new(), Vec::new());
        path.append_to(&mut paints, &mut curves, &mut tiles);
        let paint = paints[0];
        let rect = paint
            .bounds
            .dilate(ScaledPixels(1.))
            .intersect(&paint.content_mask.bounds);
        let clip = [
            rect.left().0.floor() as i32,
            rect.top().0.floor() as i32,
            rect.right().0.ceil() as i32,
            rect.bottom().0.ceil() as i32,
        ];
        let geometry = Geometry {
            tiles,
            curves,
            even_odd: paint.even_odd.as_bool(),
            clip,
        };
        if let Some(i) = self.entries.iter().position(|(key, _, _)| key == &geometry)
            && let Some(hit) = self.entries.remove(i)
        {
            let masks = hit.1.clone();
            self.entries.push_front(hit);
            return (paint, masks);
        }
        let masks = geometry.rasterize();
        let bytes = masks.iter().map(|m| m.texture.pixels.len()).sum::<usize>()
            + geometry.curves.len() * size_of::<PathCurve>()
            + geometry.tiles.len() * size_of::<PathTile>();
        const BUDGET: usize = 8 * 1024 * 1024;
        if bytes <= BUDGET {
            while self.bytes + bytes > BUDGET || self.entries.len() >= 128 {
                if let Some((_, _, n)) = self.entries.pop_back() {
                    self.bytes -= n;
                } else {
                    break;
                }
            }
            self.bytes += bytes;
            self.entries.push_front((geometry, masks.clone(), bytes));
        }
        (paint, masks)
    }
}

impl Geometry {
    fn rasterize(&self) -> Vec<Mask> {
        let [left, top, right, bottom] = self.clip;
        let mut masks = Vec::new();
        const SIDE: usize = 1024;
        for y in (top..bottom).step_by(SIDE) {
            for x in (left..right).step_by(SIDE) {
                let w = right.saturating_sub(x).min(SIDE as i32);
                let h = bottom.saturating_sub(y).min(SIDE as i32);
                let mut bytes = Vec::new();
                for t in &self.tiles {
                    // Half-open quads assign each pixel center to exactly one bin.
                    let edge = |v: f32| (v - 0.5).ceil() as i32;
                    let x0 = edge(t.top_left.x).max(x);
                    let y0 = edge(t.top_left.y).max(y);
                    let x1 = edge(t.bottom_right.x).min(x + w);
                    let y1 = edge(t.bottom_right.y).min(y + h);
                    if x1 <= x0 || y1 <= y0 {
                        continue;
                    }
                    if bytes.is_empty() {
                        bytes.resize((w * h) as usize, 0);
                    }
                    let start = t.curve_start as usize;
                    let curves = &self.curves[start..start + t.curve_count as usize];
                    for row in y0..y1 {
                        let start = ((row - y) * w + (x0 - x)) as usize;
                        let span = &mut bytes[start..start + (x1 - x0) as usize];
                        if curves.is_empty() {
                            span.fill(255);
                        } else {
                            for (i, pixel) in span.iter_mut().enumerate() {
                                let center = point((x0 + i as i32) as f32 + 0.5, row as f32 + 0.5);
                                *pixel = coverage(t, curves, center, self.even_odd);
                            }
                        }
                    }
                }
                if !bytes.is_empty() {
                    masks.push(Mask {
                        bounds: Bounds::new(
                            point(ScaledPixels(x as f32), ScaledPixels(y as f32)),
                            size(ScaledPixels(w as f32), ScaledPixels(h as f32)),
                        ),
                        texture: Texture::new(w as u32, h as u32, 1, bytes),
                    });
                }
            }
        }
        masks
    }
}

fn root(a: f32, b: f32, c: f32, dir: f32) -> f32 {
    let d = b + dir * (b * b - 4. * a * c).max(0.).sqrt();
    if d == 0. {
        0.
    } else {
        (-2. * c / d).clamp(0., 1.)
    }
}

// Same two-ray winding and endpoint correction as fs_path_tile in shaders.wgsl.
// Coverage estimate adapted from Slug, Copyright (c) 2017 Eric Lengyel, MIT.
// https://github.com/EricLengyel/Slug/blob/be3c13eb7d63f9e8aa5c583e42d92c374cb91d98/SlugPixelShader.hlsl
fn coverage(t: &PathTile, curves: &[PathCurve], p: Point<f32>, even_odd: bool) -> u8 {
    let mut winding = [t.backdrop as f32; 2];
    let mut weight = [0.0_f32; 2];
    for c in curves {
        let lo = c.p0.x.min(c.p1.x);
        if lo >= p.x + 0.5 {
            break;
        }
        if c.p0.y >= p.y + 0.5 {
            continue;
        }
        let hi = c.p0.x.max(c.p1.x);
        let mut cross = |axis: usize, sign: f32, d: f32| {
            winding[axis] += sign * (d + 0.5).clamp(0., 1.);
            weight[axis] = weight[axis].max(1. - 2. * d.abs());
        };
        if c.p0.y <= p.y && p.y < c.p1.y {
            let u = root(c.a.y, c.b.y, c.p0.y - p.y, 1.);
            cross(0, c.sign, p.x - ((c.a.x * u + c.b.x) * u + c.p0.x));
        }
        if lo <= p.x && p.x < hi {
            let dir = if c.p1.x > c.p0.x { 1. } else { -1. };
            let u = root(c.a.x, c.b.x, c.p0.x - p.x, dir);
            cross(1, -c.sign * dir, p.y - ((c.a.y * u + c.b.y) * u + c.p0.y));
        }
        for (q, step) in [(c.p0, c.sign), (c.p1, -c.sign)] {
            if q.x <= t.reference.x {
                winding[0] -= step * ((q.y <= p.y) as i32 - (q.y <= t.reference.y) as i32) as f32;
            }
            if q.y <= t.reference.y && q.x <= p.x {
                winding[1] += step;
            }
        }
    }
    let [x, y] = winding;
    let [a, b] = weight;
    let value = ((x * a + y * b).abs() / (a + b).max(1. / 65536.)).max(x.abs().min(y.abs()));
    let alpha = if even_odd {
        1. - (1. - value % 2.).abs()
    } else {
        value.min(1.)
    };
    (alpha * 255.).round() as u8
}
