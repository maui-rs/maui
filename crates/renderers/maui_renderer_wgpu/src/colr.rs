//! COLR v1 paint graphs, used by Android's Noto Color Emoji. Swash handles
//! monochrome outlines, bitmap strikes and COLR v0 in the normal glyph path.
use cosmic_text::skrifa::{
    FontRef, GlyphId, MetadataProvider, OutlineGlyphCollection,
    color::{self, Brush, ColorGlyphFormat, ColorPainter, CompositeMode, Extend},
    instance::{LocationRef, NormalizedCoord, Size},
    metrics::BoundingBox,
    outline::{DrawSettings, OutlinePen},
};
use swash::{
    scale::{
        Source,
        image::{Content, Image},
    },
    zeno::{Placement, Vector},
};
use tiny_skia::{
    BlendMode, Color, FillRule, GradientStop, LinearGradient, Mask, Paint, Path, PathBuilder,
    Pixmap, PixmapPaint, Point, RadialGradient, Rect, Shader, SpreadMode, SweepGradient, Transform,
};

// A glyph can contain nested clip masks and compositing layers. Bound their
// combined storage, including when a custom font declares an excessive box.
const MAX_BYTES: usize = 16 * 1024 * 1024;

/// Some emoji have a clipping box and a paint graph but no monochrome outline.
pub(super) fn clip_bounds(
    font: &cosmic_text::Font,
    glyph: u16,
    coords: &[i16],
) -> Option<BoundingBox> {
    let font = FontRef::from_index(font.data(), font.as_peniko().index).ok()?;
    let glyph = font
        .color_glyphs()
        .get_with_format(GlyphId::new(glyph.into()), ColorGlyphFormat::ColrV1)?;
    let coords: Vec<_> = coords
        .iter()
        .copied()
        .map(NormalizedCoord::from_bits)
        .collect();
    glyph.bounding_box(LocationRef::new(&coords), Size::unscaled())
}

pub(super) fn render(
    font: &cosmic_text::Font,
    glyph: u16,
    coords: &[i16],
    size: f32,
    offset: Vector,
) -> Option<Image> {
    let font = FontRef::from_index(font.data(), font.as_peniko().index).ok()?;
    let glyph = font
        .color_glyphs()
        .get_with_format(GlyphId::new(glyph.into()), ColorGlyphFormat::ColrV1)?;
    let palettes = font.color_palettes();
    let palette = palettes.get(0)?;
    let coords: Vec<_> = coords
        .iter()
        .copied()
        .map(NormalizedCoord::from_bits)
        .collect();
    let location = LocationRef::new(&coords);
    let metrics = font.metrics(Size::unscaled(), location);
    let scale = size / f32::from(metrics.units_per_em);
    let bounds = glyph
        .bounding_box(location, Size::unscaled())
        .or(metrics.bounds)?;
    let left = (bounds.x_min * scale + offset.x).floor();
    let top = (bounds.y_max * scale + offset.y).ceil();
    let width = ((bounds.x_max * scale + offset.x).ceil() - left) as u32;
    let height = (top - (bounds.y_min * scale + offset.y).floor()) as u32;
    if !scale.is_finite()
        || scale <= 0.
        || u64::from(width) * u64::from(height) > (MAX_BYTES / 4) as u64
    {
        return None;
    }
    let mut painter = Painter {
        outlines: font.outline_glyphs(),
        location,
        palette: palette.colors(),
        surface: Pixmap::new(width, height)?,
        transform: Transform::from_row(scale, 0., 0., -scale, offset.x - left, top - offset.y),
        transforms: Vec::new(),
        clips: Vec::new(),
        layers: Vec::new(),
        failed: false,
    };
    glyph.paint(location, &mut painter).ok()?;
    if painter.failed || !painter.layers.is_empty() {
        return None;
    }

    // tiny-skia composites premultiplied colors. Swash's bitmap path and
    // the MAUI atlas take straight RGBA, converted to BGRA by the caller.
    let mut data = Vec::with_capacity(painter.surface.data().len());
    for pixel in painter.surface.pixels() {
        let color = pixel.demultiply();
        data.extend([color.red(), color.green(), color.blue(), color.alpha()]);
    }
    Some(Image {
        source: Source::ColorOutline(0),
        content: Content::Color,
        placement: Placement {
            left: left as i32,
            top: top as i32,
            width,
            height,
        },
        data,
    })
}

struct Painter<'a> {
    outlines: OutlineGlyphCollection<'a>,
    location: LocationRef<'a>,
    palette: &'a [color::Color],
    surface: Pixmap,
    transform: Transform,
    transforms: Vec<Transform>,
    clips: Vec<Mask>,
    layers: Vec<(Pixmap, BlendMode)>,
    failed: bool,
}

impl Painter<'_> {
    fn reserve(&mut self, bytes_per_pixel: usize) -> bool {
        let stride = (1 + self.layers.len()) * 4 + self.clips.len() + bytes_per_pixel;
        self.failed |= self.surface.pixels().len() > MAX_BYTES / stride;
        !self.failed
    }

    fn clip(&mut self, path: Option<Path>) {
        if !self.reserve(1) {
            return;
        }
        let Some(mut mask) = Mask::new(self.surface.width(), self.surface.height()) else {
            self.failed = true;
            return;
        };
        if let Some(path) = path {
            mask.fill_path(&path, FillRule::Winding, true, self.transform);
            if let Some(parent) = self.clips.last() {
                for (value, &coverage) in mask.data_mut().iter_mut().zip(parent.data()) {
                    *value = ((u16::from(*value) * u16::from(coverage) + 127) / 255) as u8;
                }
            }
        }
        self.clips.push(mask);
    }

    fn color(&self, index: u16, alpha: f32) -> Color {
        // 0xffff is the foreground color. As for a plain glyph in the
        // polychrome atlas, use black when no application color is available.
        let (r, g, b, a) = self
            .palette
            .get(index as usize)
            .map_or((0, 0, 0, 255), |c| (c.red, c.green, c.blue, c.alpha));
        Color::from_rgba8(r, g, b, (f32::from(a) * alpha).round() as u8)
    }

    fn shader(&self, brush: Brush<'_>) -> Option<Shader<'static>> {
        let stops = |stops: &[color::ColorStop]| {
            stops
                .iter()
                .map(|s| GradientStop::new(s.offset, self.color(s.palette_index, s.alpha)))
                .collect()
        };
        let spread = |extend| match extend {
            Extend::Repeat => SpreadMode::Repeat,
            Extend::Reflect => SpreadMode::Reflect,
            _ => SpreadMode::Pad,
        };
        match brush {
            Brush::Solid {
                palette_index,
                alpha,
            } => Some(Shader::SolidColor(self.color(palette_index, alpha))),
            Brush::LinearGradient {
                p0,
                p1,
                color_stops,
                extend,
            } => LinearGradient::new(
                Point::from_xy(p0.x, p0.y),
                Point::from_xy(p1.x, p1.y),
                stops(color_stops),
                spread(extend),
                self.transform,
            ),
            Brush::RadialGradient {
                c0,
                r0,
                c1,
                r1,
                color_stops,
                extend,
            } => RadialGradient::new(
                Point::from_xy(c0.x, c0.y),
                r0,
                Point::from_xy(c1.x, c1.y),
                r1,
                stops(color_stops),
                spread(extend),
                self.transform,
            ),
            Brush::SweepGradient {
                c0,
                start_angle,
                end_angle,
                color_stops,
                extend,
            } => SweepGradient::new(
                Point::from_xy(c0.x, -c0.y),
                start_angle,
                end_angle,
                stops(color_stops),
                spread(extend),
                self.transform.pre_scale(1., -1.),
            ),
        }
    }
}

impl ColorPainter for Painter<'_> {
    fn push_transform(&mut self, t: color::Transform) {
        self.transforms.push(self.transform);
        self.transform = self
            .transform
            .pre_concat(Transform::from_row(t.xx, t.yx, t.xy, t.yy, t.dx, t.dy));
    }

    fn pop_transform(&mut self) {
        if let Some(transform) = self.transforms.pop() {
            self.transform = transform;
        }
    }

    fn push_clip_glyph(&mut self, id: GlyphId) {
        let path = self.outlines.get(id).and_then(|glyph| {
            let mut pen = Pen(PathBuilder::new());
            glyph
                .draw(
                    DrawSettings::unhinted(Size::unscaled(), self.location),
                    &mut pen,
                )
                .ok()?;
            pen.0.finish()
        });
        self.clip(path);
    }

    fn push_clip_box(&mut self, bounds: BoundingBox) {
        self.clip(
            Rect::from_ltrb(bounds.x_min, bounds.y_min, bounds.x_max, bounds.y_max)
                .map(PathBuilder::from_rect),
        );
    }

    fn pop_clip(&mut self) {
        self.clips.pop();
    }

    fn fill(&mut self, brush: Brush<'_>) {
        if self.failed {
            return;
        }
        let Some(shader) = self.shader(brush) else {
            return;
        };
        let rect = Rect::from_xywh(
            0.,
            0.,
            self.surface.width() as f32,
            self.surface.height() as f32,
        )
        .expect("a glyph surface is nonempty");
        let paint = Paint {
            shader,
            ..Default::default()
        };
        self.surface
            .fill_rect(rect, &paint, Transform::identity(), self.clips.last());
    }

    fn push_layer(&mut self, mode: CompositeMode) {
        if !self.reserve(4) {
            return;
        }
        let Some(target) = Pixmap::new(self.surface.width(), self.surface.height()) else {
            self.failed = true;
            return;
        };
        self.layers.push((
            std::mem::replace(&mut self.surface, target),
            blend_mode(mode),
        ));
    }

    fn pop_layer(&mut self) {
        if let Some((mut parent, blend_mode)) = self.layers.pop() {
            let paint = PixmapPaint {
                blend_mode,
                ..Default::default()
            };
            parent.draw_pixmap(
                0,
                0,
                self.surface.as_ref(),
                &paint,
                Transform::identity(),
                None,
            );
            self.surface = parent;
        }
    }
}

fn blend_mode(mode: CompositeMode) -> BlendMode {
    use CompositeMode as C;
    match mode {
        C::Clear => BlendMode::Clear,
        C::Src => BlendMode::Source,
        C::Dest => BlendMode::Destination,
        C::SrcOver | C::Unknown => BlendMode::SourceOver,
        C::DestOver => BlendMode::DestinationOver,
        C::SrcIn => BlendMode::SourceIn,
        C::DestIn => BlendMode::DestinationIn,
        C::SrcOut => BlendMode::SourceOut,
        C::DestOut => BlendMode::DestinationOut,
        C::SrcAtop => BlendMode::SourceAtop,
        C::DestAtop => BlendMode::DestinationAtop,
        C::Xor => BlendMode::Xor,
        C::Plus => BlendMode::Plus,
        C::Screen => BlendMode::Screen,
        C::Overlay => BlendMode::Overlay,
        C::Darken => BlendMode::Darken,
        C::Lighten => BlendMode::Lighten,
        C::ColorDodge => BlendMode::ColorDodge,
        C::ColorBurn => BlendMode::ColorBurn,
        C::HardLight => BlendMode::HardLight,
        C::SoftLight => BlendMode::SoftLight,
        C::Difference => BlendMode::Difference,
        C::Exclusion => BlendMode::Exclusion,
        C::Multiply => BlendMode::Multiply,
        C::HslHue => BlendMode::Hue,
        C::HslSaturation => BlendMode::Saturation,
        C::HslColor => BlendMode::Color,
        C::HslLuminosity => BlendMode::Luminosity,
    }
}

struct Pen(PathBuilder);

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.0.quad_to(cx0, cy0, x, y);
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.cubic_to(cx0, cy0, cx1, cy1, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}
