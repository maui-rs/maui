//! MAUI owns line breaking and caret positions. The host canvas measures
//! and shapes a grapheme (or a connected script run) as a unit.
use anyhow::Result;
use maui::*;
use std::{borrow::Cow, collections::HashMap, sync::Mutex};
use unicode_bidi::BidiInfo;
use unicode_script::{Script, UnicodeScript as _};
use unicode_segmentation::UnicodeSegmentation as _;

const FIRST_CLUSTER: u32 = 0x110000;
const CARET: GlyphId = GlyphId(0xffffff);

// Keep joining forms and conjuncts within one canvas shaping call. Limit
// grouping to scripts that need it so ordinary text can reuse cached glyphs.
fn contextual_script(grapheme: &str) -> Option<Script> {
    use Script::*;
    let ch = grapheme.chars().next()?;
    if !ch.is_alphabetic() {
        return None;
    }
    match ch.script() {
        script @ (Arabic | Syriac | Thaana | Nko | Mandaic | Mongolian | Phags_Pa | Devanagari
        | Bengali | Gurmukhi | Gujarati | Oriya | Tamil | Telugu | Kannada
        | Malayalam | Sinhala | Tibetan | Myanmar | Khmer | Hanifi_Rohingya | Adlam) => {
            Some(script)
        }
        _ => None,
    }
}

#[derive(Default)]
pub(crate) struct CanvasText {
    fonts: Mutex<HashMap<Font, FontId>>,
    vertical: Mutex<HashMap<FontId, (f32, f32)>>,
    clusters: Mutex<HashMap<String, GlyphId>>,
    advances: Mutex<HashMap<(FontId, GlyphId, u32), f32>>,
}

#[cfg(target_os = "wasi")]
#[link(wasm_import_module = "maui")]
unsafe extern "C" {
    fn measure(glyph: u32, em: f32, font: u32) -> f32;
    fn measure_vertical(font: u32) -> u32;
    fn install_font(
        family: *const u16,
        len: usize,
        bytes: *const u8,
        size: usize,
        weight: u32,
        italic: u32,
    ) -> u32;
    fn register_font(font: u32, family: *const u16, len: usize, weight: u32, style: u32);
    fn register_cluster(id: u32, text: *const u16, len: usize);
}

impl CanvasText {
    pub(crate) fn fonts_changed(&self) {
        self.advances.lock().unwrap().clear();
        self.vertical.lock().unwrap().clear();
    }
    fn vertical_metrics(&self, font: FontId) -> (f32, f32) {
        *self
            .vertical
            .lock()
            .unwrap()
            .entry(font)
            .or_insert_with(|| {
                #[cfg(target_os = "wasi")]
                {
                    // SAFETY: the host returns two unsigned measurements per 1000 em.
                    let packed = unsafe { measure_vertical(font.0 as u32) };
                    if packed != 0 {
                        return ((packed >> 16) as f32, (packed & 0xffff) as f32);
                    }
                }
                (800., 200.)
            })
    }
    fn glyph(&self, s: &str) -> GlyphId {
        if let Some(c) = s.chars().next()
            && c.len_utf8() == s.len()
        {
            return GlyphId(c as u32);
        }
        let mut table = self.clusters.lock().unwrap();
        if let Some(id) = table.get(s) {
            return *id;
        }
        let id = GlyphId(FIRST_CLUSTER + table.len() as u32);
        if id.0 >= CARET.0 {
            return GlyphId(char::REPLACEMENT_CHARACTER as u32);
        }
        #[cfg(target_os = "wasi")]
        {
            let units = s.encode_utf16().collect::<Vec<_>>();
            // SAFETY: The host copies the UTF-16 string synchronously without re-entry.
            unsafe { register_cluster(id.0, units.as_ptr(), units.len()) };
        }
        table.insert(s.to_owned(), id);
        id
    }
    fn width(&self, font: FontId, glyph: GlyphId, em: f32) -> f32 {
        if glyph == CARET {
            return 0.;
        }
        let mut widths = self.advances.lock().unwrap();
        if widths.len() >= 8192 {
            widths.clear();
        }
        *widths
            .entry((font, glyph, em.to_bits()))
            .or_insert_with(|| {
                #[cfg(target_os = "wasi")]
                {
                    // SAFETY: Synchronous import with scalar arguments only.
                    let value = unsafe { measure(glyph.0, em, font.0 as u32) };
                    if value.is_finite() && value >= 0. {
                        return value;
                    }
                }
                if glyph.0 < 128 { em * 0.6 } else { em }
            })
    }
}

impl PlatformTextSystem for CanvasText {
    fn add_fonts(&self, fonts: Vec<Cow<'static, [u8]>>) -> Result<()> {
        #[cfg(not(target_os = "wasi"))]
        anyhow::ensure!(
            fonts.is_empty(),
            "font registration requires the WeChat canvas host"
        );
        #[cfg(target_os = "wasi")]
        for bytes in fonts {
            let face = ttf_parser::Face::parse(&bytes, 0)
                .map_err(|_| anyhow::anyhow!("invalid TrueType or OpenType font"))?;
            let family = [
                ttf_parser::name_id::TYPOGRAPHIC_FAMILY,
                ttf_parser::name_id::FAMILY,
            ]
            .into_iter()
            .find_map(|id| {
                face.names()
                    .into_iter()
                    .filter(|n| n.name_id == id)
                    .find_map(|n| n.to_string())
            })
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| anyhow::anyhow!("font has no Unicode family name"))?;
            {
                let name = family.encode_utf16().collect::<Vec<_>>();
                // SAFETY: the host copies both slices before returning. Completion is asynchronous.
                let queued = unsafe {
                    install_font(
                        name.as_ptr(),
                        name.len(),
                        bytes.as_ptr(),
                        bytes.len(),
                        face.weight().to_number().into(),
                        face.is_italic().into(),
                    )
                };
                anyhow::ensure!(queued != 0, "WeChat could not load font {family}");
            }
        }
        Ok(())
    }
    fn all_font_names(&self) -> Vec<String> {
        let mut names = vec!["sans-serif".to_string()];
        names.extend(
            self.fonts
                .lock()
                .unwrap()
                .keys()
                .map(|font| font.family.to_string()),
        );
        names.sort();
        names.dedup();
        names
    }
    fn font_id(&self, font: &Font) -> Result<FontId> {
        let mut fonts = self.fonts.lock().unwrap();
        if let Some(id) = fonts.get(font) {
            return Ok(*id);
        }
        let id = FontId(fonts.len());
        #[cfg(target_os = "wasi")]
        {
            let mut family = font.family.to_string();
            if let Some(fallbacks) = &font.fallbacks {
                for name in fallbacks.fallback_list() {
                    family.push(',');
                    family.push_str(name);
                }
            }
            let units = family.encode_utf16().collect::<Vec<_>>();
            let style = match font.style {
                FontStyle::Normal => 0,
                FontStyle::Italic => 1,
                FontStyle::Oblique => 2,
            };
            // SAFETY: The host copies the font family before returning. No callback is run.
            unsafe {
                register_font(
                    id.0 as u32,
                    units.as_ptr(),
                    units.len(),
                    font.weight.0 as u32,
                    style,
                )
            };
        }
        fonts.insert(font.clone(), id);
        Ok(id)
    }
    fn font_metrics(&self, font: FontId) -> FontMetrics {
        let (ascent, descent) = self.vertical_metrics(font);
        FontMetrics {
            units_per_em: 1000,
            ascent,
            descent: -descent,
            line_gap: 0.,
            underline_position: -95.,
            underline_thickness: 60.,
            cap_height: 700.,
            x_height: 500.,
            bounding_box: Bounds::new(point(0., -descent), size(1000., ascent + descent)),
        }
    }
    fn typographic_bounds(&self, font: FontId, glyph: GlyphId) -> Result<Bounds<f32>> {
        Ok(Bounds::new(
            point(0., -200.),
            size(self.advance(font, glyph)?.width, 1000.),
        ))
    }
    fn advance(&self, font: FontId, glyph: GlyphId) -> Result<Size<f32>> {
        Ok(size(self.width(font, glyph, 1000.), 0.))
    }
    fn glyph_for_char(&self, _: FontId, c: char) -> Option<GlyphId> {
        Some(GlyphId(c as u32))
    }
    fn glyph_raster_bounds(&self, p: &RenderGlyphParams) -> Result<Bounds<DevicePixels>> {
        if p.glyph_id == CARET
            || char::from_u32(p.glyph_id.0).is_some_and(|c| c.is_whitespace() || c.is_control())
        {
            return Ok(Default::default());
        }
        let em = f32::from(p.font_size) * p.scale_factor;
        let advance = self.width(p.font_id, p.glyph_id, em);
        if advance == 0. {
            return Ok(Default::default());
        }
        // Give slanted glyphs, combining marks and descenders room beyond the advance.
        let pad = (em * 0.2).ceil() as i32;
        Ok(Bounds::new(
            point(
                DevicePixels(-pad),
                DevicePixels(-(em * 1.15).round() as i32),
            ),
            size(
                DevicePixels(advance.ceil() as i32 + 2 * pad),
                DevicePixels((em * 1.55).ceil() as i32),
            ),
        ))
    }
    fn rasterize_glyph(
        &self,
        _: &RenderGlyphParams,
        b: Bounds<DevicePixels>,
    ) -> Result<(Size<DevicePixels>, Vec<u8>)> {
        Ok((b.size, Vec::new()))
    }

    fn layout_line(&self, text: &str, font_size: Pixels, styles: &[FontRun]) -> LineLayout {
        let mut runs = Vec::<ShapedRun>::new();
        let mut width = px(0.);
        let em = f32::from(font_size);
        let bidi = BidiInfo::new(text, None);
        let mut style = 0;
        let mut end = styles.first().map_or(text.len(), |s| s.len);
        let mut groups = Vec::new();
        for (index, s) in text.grapheme_indices(true) {
            while index >= end && style + 1 < styles.len() {
                style += 1;
                end += styles[style].len;
            }
            let font = styles.get(style).map_or(FontId(0), |r| r.font_id);
            let level = bidi.levels[index];
            let script = contextual_script(s);
            if script.is_some()
                && let Some((_, stop, f, l, previous)) = groups.last_mut()
                && *previous == script
                && *f == font
                && *l == level
            {
                *stop = index + s.len();
            } else {
                groups.push((index, index + s.len(), font, level, script));
            }
        }
        let levels = groups.iter().map(|g| g.3).collect::<Vec<_>>();
        for i in BidiInfo::reorder_visual(&levels) {
            let (index, end, font, level, script) = groups[i];
            let source = &text[index..end];
            let id = self.glyph(source);
            let advance = px(self.width(font, id, em));
            if runs.last().is_none_or(|r| r.font_id != font) {
                runs.push(ShapedRun {
                    font_id: font,
                    glyphs: ShapedGlyphs::default(),
                });
            }
            let glyphs = &mut runs.last_mut().unwrap().glyphs;
            if script.is_some() {
                // Additional caret stops do not paint the connected word twice.
                let mut stops = source
                    .grapheme_indices(true)
                    .map(|(i, g)| (index + i, self.width(font, self.glyph(g), em)))
                    .collect::<Vec<_>>();
                if level.is_rtl() {
                    stops.reverse();
                }
                let total = stops.iter().map(|stop| stop.1).sum::<f32>().max(0.001);
                let mut offset = 0.;
                for (n, (index, w)) in stops.into_iter().enumerate() {
                    glyphs.push(ShapedGlyph {
                        id: if n == 0 { id } else { CARET },
                        position: point(width + advance * (offset / total), px(0.)),
                        index,
                        is_emoji: false,
                    });
                    offset += w;
                }
            } else {
                glyphs.push(ShapedGlyph {
                    id,
                    position: point(width, px(0.)),
                    index,
                    is_emoji: false,
                });
            }
            width += advance;
        }
        let (ascent, descent) = styles
            .iter()
            .map(|style| self.vertical_metrics(style.font_id))
            .reduce(|(a, b), (x, y)| (a.max(x), b.max(y)))
            .unwrap_or((800., 200.));
        LineLayout {
            font_size,
            width,
            ascent: font_size * (ascent / 1000.),
            descent: font_size * (descent / 1000.),
            runs,
            len: text.len(),
        }
    }
    fn recommended_rendering_mode(&self, _: FontId, _: Pixels) -> TextRenderingMode {
        TextRenderingMode::Grayscale
    }
}
#[cfg(test)]
mod tests {
    use super::{CanvasText, Font, FontRun, FontWeight, PlatformTextSystem, px};

    #[test]
    fn loading_a_font_invalidates_window_metrics_even_when_the_id_is_reused() {
        use maui::{TextSystem, WindowTextSystem};
        use std::sync::Arc;

        for resolve_first in [false, true] {
            let canvas = Arc::new(CanvasText::default());
            let shared = Arc::new(TextSystem::new(canvas.clone()));
            let window = WindowTextSystem::new(shared.clone());
            let font = Font::default();
            let id = window.resolve_font(&font);
            canvas.vertical.lock().unwrap().insert(id, (740., 260.));
            let before = window.ascent(id, px(1000.));

            canvas.fonts_changed();
            shared.fonts_changed();
            canvas.vertical.lock().unwrap().insert(id, (880., 120.));
            if resolve_first {
                assert_eq!(window.resolve_font(&font), id);
            }
            let after = shared.ascent(id, px(1000.));
            assert_ne!(before, after);
            assert_eq!(window.ascent(id, px(1000.)), after);
        }
    }

    #[test]
    fn contextual_shaping_stops_at_a_script_boundary() {
        let text = CanvasText::default();
        let line = text.layout_line("कखকখ", px(16.), &[]);
        let glyphs = &line.runs[0].glyphs;
        let visible = glyphs
            .iter()
            .filter(|g| g.id != super::CARET)
            .map(|g| g.index)
            .collect::<Vec<_>>();
        assert_eq!(visible, [0, "कख".len()]);
        assert_eq!(glyphs.len(), 4);
    }

    #[test]
    fn graphemes_and_directional_runs_keep_source_offsets_and_fonts() {
        let text = CanvasText::default();
        let normal = text.font_id(&Font::default()).unwrap();
        let bold = text
            .font_id(&Font {
                weight: FontWeight::BOLD,
                ..Font::default()
            })
            .unwrap();
        let first = "e\u{301}👨‍👩‍👧‍👧";
        let line = text.layout_line(
            &format!("{first}אב"),
            px(16.),
            &[
                FontRun {
                    len: first.len(),
                    font_id: normal,
                },
                FontRun {
                    len: 4,
                    font_id: bold,
                },
            ],
        );
        assert_eq!(line.runs.len(), 2);
        assert_ne!(normal, bold);
        assert_eq!(line.runs[0].font_id, normal);
        assert_eq!(line.runs[1].font_id, bold);
        let offsets = line
            .runs
            .iter()
            .flat_map(|run| run.glyphs.iter().map(|g| g.index))
            .collect::<Vec<_>>();
        assert_eq!(offsets, [0, 3, first.len() + 2, first.len()]);
    }
}
