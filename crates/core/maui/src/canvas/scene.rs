//! The common case is four vec4s (rect, color, material, clip). Only
//! specialized draws reference three extra vec4s in the effect stream.
//! Keep the material tags in sync with the WebGL and Core Graphics backends.
use super::{Atlas, atlas::Texture, path::Masks};
use crate::{
    AtlasTile, Background, BackgroundPaint, BorderStyle, Bounds, ColorSpace, Corners, Hsla,
    PrimitiveBatch, ScaledPixels, Scene, TransformationMatrix, point, px,
};
use std::rc::Rc;
use std::sync::Arc;

type Rect = Bounds<ScaledPixels>;
const SOLID: f32 = -1.;
const FILL: f32 = -2.;
const BORDER: f32 = -3.;
const SHADOW: f32 = -4.;
const WAVE: f32 = -5.;
const SPRITE: f32 = -6.;
const PATH: f32 = -7.;
const REPLACE: f32 = -8.;
const ZERO: [f32; 4] = [0.; 4];

fn rgba(color: Hsla) -> [f32; 4] {
    let c = color.to_rgb();
    [c.r, c.g, c.b, c.a]
}
fn radii(c: Corners<ScaledPixels>) -> [f32; 4] {
    [
        c.top_left.0,
        c.top_right.0,
        c.bottom_right.0,
        c.bottom_left.0,
    ]
}
fn rect(b: Rect) -> [f32; 4] {
    [b.origin.x.0, b.origin.y.0, b.size.width.0, b.size.height.0]
}

/// Ordered instances and their immutable resources for one presentation.
#[derive(Default)]
pub struct Frame {
    epoch: u32,
    instances: Vec<[f32; 16]>,
    effects: Vec<[[f32; 4]; 3]>,
    textures: Vec<Arc<Texture>>,
    paths: Masks,
    atlas: Rc<Atlas>,
}

impl Frame {
    /// Use the same tile store as PlatformWindow::sprite_atlas.
    pub fn with_atlas(atlas: Rc<Atlas>) -> Self {
        Self {
            atlas,
            ..Self::default()
        }
    }
    /// Number of encodes, wrapping at u32::MAX.
    pub fn epoch(&self) -> u32 {
        self.epoch
    }
    /// Ordered drawing commands in device pixels.
    pub fn instances(&self) -> &[[f32; 16]] {
        &self.instances
    }
    /// Additional paint parameters indexed by the drawing commands.
    pub fn effects(&self) -> &[[[f32; 4]; 3]] {
        &self.effects
    }
    /// The descriptor is valid only while this frame is borrowed.
    pub fn texture(&self, slot: usize) -> Option<(u32, u32, u32, u32, &[u8])> {
        self.textures
            .get(slot)
            .map(|t| (t.id, t.width, t.height, t.channels, t.pixels.as_slice()))
    }
    fn bind(&mut self, texture: Arc<Texture>) -> f32 {
        let slot = self.textures.len();
        self.textures.push(texture);
        slot as f32
    }
    fn effect(&mut self, values: [[f32; 4]; 3]) -> f32 {
        let index = self.effects.len();
        self.effects.push(values);
        index as f32
    }
    fn push(&mut self, b: Rect, mask: Rect, color: [f32; 4], material: [f32; 4]) {
        let clip = b.intersect(&mask);
        if !clip.is_empty() {
            self.emit(b, clip, color, material)
        }
    }
    fn emit(&mut self, b: Rect, clip: Rect, color: [f32; 4], material: [f32; 4]) {
        let mut instance = [0.; 16];
        instance[..4].copy_from_slice(&rect(b));
        instance[4..8].copy_from_slice(&color);
        instance[8..12].copy_from_slice(&material);
        instance[12..].copy_from_slice(&rect(clip));
        self.instances.push(instance);
    }

    fn fill(
        &mut self,
        bounds: Rect,
        mask: Rect,
        paint: Background,
        corners: [f32; 4],
        path: Option<super::path::Mask>,
    ) {
        if paint.is_transparent() {
            return;
        }
        let (first, second, params, mode) = match paint.paint() {
            BackgroundPaint::Solid(color) => {
                if path.is_none() && corners == [corners[0]; 4] {
                    self.push(bounds, mask, rgba(color), [SOLID, corners[0], 0., 0.]);
                    return;
                }
                (color, ZERO, ZERO, 0.)
            }
            BackgroundPaint::LinearGradient {
                angle,
                space,
                stops: [a, b],
            } => {
                // Match background_color in shaders.wgsl. The gradient is
                // anchored to the original bounds, even for a clipped mask.
                let (y, x) = (angle % 360. - 90.).to_radians().sin_cos();
                let [_, _, w, h] = rect(bounds);
                let extent = w * x.abs() + h * y.abs();
                // For a hard stop the runtime compares the signed distance with
                // zero, including at the exact boundary. Never divide by zero.
                let hard = b.percentage <= a.percentage;
                let k = if hard {
                    1.
                } else {
                    1. / (b.percentage - a.percentage)
                };
                let scale = k / extent.max(f32::EPSILON);
                let mode = match space {
                    ColorSpace::Srgb => 1.,
                    ColorSpace::Oklab => 2.,
                };
                (
                    a.color,
                    rgba(b.color),
                    [
                        x * scale,
                        y * scale,
                        (0.5 - a.percentage) * k - 0.5 * (w * x + h * y) * scale,
                        if hard { 1. } else { 0. },
                    ],
                    mode,
                )
            }
            BackgroundPaint::Slash {
                color,
                width,
                interval,
            } => (
                color,
                ZERO,
                [width, (width + interval).max(0.001), 0., 0.],
                3.,
            ),
            BackgroundPaint::Checkerboard { color, size } => {
                (color, ZERO, [size.max(0.001), 0., 0., 0.], 4.)
            }
        };
        if let Some(path) = path {
            let delta = path.bounds.origin - bounds.origin;
            let effect = self.effect([[delta.x.0, delta.y.0, 0., 0.], second, params]);
            let slot = self.bind(path.texture);
            self.push(path.bounds, mask, rgba(first), [PATH, effect, mode, slot]);
        } else {
            let effect = self.effect([corners, second, params]);
            self.push(bounds, mask, rgba(first), [FILL, effect, mode, 0.]);
        }
    }

    fn sprite(
        &mut self,
        tile: AtlasTile,
        mut bounds: Rect,
        mask: Rect,
        color: [f32; 4],
        corners: [f32; 4],
        transform: TransformationMatrix,
        grayscale: bool,
    ) {
        if color[3] <= 0. {
            return;
        }
        if let Some(material) = Atlas::glyph(tile) {
            self.push(bounds, mask, color, material);
            return;
        }
        let Some(texture) = self.atlas.texture(tile.texture_id) else {
            return;
        };
        let mode = if texture.channels == 1 {
            2.
        } else if grayscale {
            1.
        } else {
            0.
        };
        let uv = [
            tile.bounds.origin.x.0 as f32,
            tile.bounds.origin.y.0 as f32,
            tile.bounds.size.width.0 as f32,
            tile.bounds.size.height.0 as f32,
        ];
        let [[a, b], [c, d]] = transform.rotation_scale;
        let origin = transform.apply(point(px(bounds.origin.x.0), px(bounds.origin.y.0)));
        bounds.origin = point(ScaledPixels(origin.x.into()), ScaledPixels(origin.y.into()));
        let effect = self.effect([corners, uv, [a, c, b, d]]);
        let slot = self.bind(texture);
        // Clip in device space after rotating/scaling the sprite.
        self.emit(bounds, mask, color, [SPRITE, effect, mode, slot]);
    }

    /// Replace the retained commands and textures with a new presentation.
    pub fn encode(&mut self, scene: &Scene) {
        self.epoch = self.epoch.wrapping_add(1);
        self.instances.clear();
        self.effects.clear();
        self.textures.clear();
        for batch in scene.batches() {
            match batch {
                PrimitiveBatch::Quads(range) => {
                    for q in &scene.quads[range] {
                        let corners = radii(q.corner_radii);
                        self.fill(q.bounds, q.content_mask.bounds, q.background, corners, None);
                        let edges = q.border_widths;
                        let widths = [edges.top.0, edges.right.0, edges.bottom.0, edges.left.0];
                        if widths != ZERO && q.border_color.a > 0. {
                            let dashed = match q.border_style {
                                BorderStyle::Solid => 0.,
                                BorderStyle::Dashed => 1.,
                            };
                            let effect = self.effect([corners, widths, ZERO]);
                            self.push(
                                q.bounds,
                                q.content_mask.bounds,
                                rgba(q.border_color),
                                [BORDER, effect, dashed, 0.],
                            );
                        }
                    }
                }
                PrimitiveBatch::MonochromeSprites { range, .. } => {
                    for s in &scene.monochrome_sprites[range] {
                        self.sprite(
                            s.tile,
                            s.bounds,
                            s.content_mask.bounds,
                            rgba(s.color),
                            ZERO,
                            s.transformation,
                            false,
                        );
                    }
                }
                PrimitiveBatch::SubpixelSprites { range, .. } => {
                    for s in &scene.subpixel_sprites[range] {
                        self.sprite(
                            s.tile,
                            s.bounds,
                            s.content_mask.bounds,
                            rgba(s.color),
                            ZERO,
                            s.transformation,
                            false,
                        );
                    }
                }
                PrimitiveBatch::PolychromeSprites { range, .. } => {
                    for s in &scene.polychrome_sprites[range] {
                        self.sprite(
                            s.tile,
                            s.bounds,
                            s.content_mask.bounds,
                            [1., 1., 1., s.opacity],
                            radii(s.corner_radii),
                            TransformationMatrix::unit(),
                            s.grayscale.as_bool(),
                        );
                    }
                }
                PrimitiveBatch::Paths(range) => {
                    for path in &scene.paths[range] {
                        let (paint, masks) = self.paths.resolve(path);
                        for mask in masks {
                            self.fill(
                                paint.bounds,
                                paint.content_mask.bounds,
                                paint.color,
                                ZERO,
                                Some(mask),
                            );
                        }
                    }
                }
                PrimitiveBatch::Underlines(range) => {
                    for line in &scene.underlines[range] {
                        let material = if line.wavy.as_bool() {
                            [WAVE, line.thickness.0, line.wave_thickness.0, 0.]
                        } else {
                            [SOLID, 0., 0., 0.]
                        };
                        self.push(
                            line.bounds,
                            line.content_mask.bounds,
                            rgba(line.color),
                            material,
                        );
                    }
                }
                PrimitiveBatch::Shadows(range) => {
                    for s in &scene.shadows[range] {
                        let mut shape = rect(s.shape_bounds);
                        shape[0] -= s.bounds.origin.x.0;
                        shape[1] -= s.bounds.origin.y.0;
                        let effect = self.effect([
                            radii(s.shape_corner_radii),
                            shape,
                            radii(s.corner_radii),
                        ]);
                        self.push(
                            s.bounds,
                            s.content_mask.bounds,
                            rgba(s.color),
                            [
                                SHADOW,
                                effect,
                                s.blur_radius.0,
                                f32::from(s.inset.as_bool()),
                            ],
                        );
                    }
                }
                PrimitiveBatch::Backdrops(_) => {}
                PrimitiveBatch::NativeViews(range) => {
                    for view in &scene.native_views[range] {
                        self.push(
                            view.bounds,
                            view.content_mask.bounds,
                            rgba(view.background),
                            [REPLACE, 0., 0., 0.],
                        );
                    }
                }
                // Window::paint_surface takes an Apple CVPixelBuffer and cannot
                // be called on Wasm. Portable video frames use paint_image.
                PrimitiveBatch::Surfaces(range) => {
                    debug_assert!(range.is_empty(), "unsupported pixel buffer on a canvas")
                }
            }
        }
    }
}
