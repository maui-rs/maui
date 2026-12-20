//! Verify the default UI font and system fallbacks before any application fonts are loaded.
//! These targets ship system fonts for the scripts exercised below.
#![cfg(any(target_vendor = "apple", target_os = "android", target_env = "ohos"))]

use anyhow::Result;
use maui::{FontRun, RenderGlyphParams, font, px};

#[test]
fn default_font_rasterizes_mixed_scripts() -> Result<()> {
    let system = maui_platform::current_text_system();
    let primary = system.font_id(&font(".SystemUIFont"))?;
    for text in ["MAUI中文か한😀", "مرحبا"] {
        let layout = system.layout_line(
            text,
            px(24.),
            &[FontRun {
                len: text.len(),
                font_id: primary,
            }],
        );
        assert!(layout.width > px(0.));
        let mut indices = Vec::new();
        for run in &layout.runs {
            for glyph in &run.glyphs {
                assert_ne!(
                    glyph.id.0, 0,
                    "missing glyph at byte {} in {text}",
                    glyph.index
                );
                indices.push(glyph.index);
                let params = RenderGlyphParams {
                    font_id: run.font_id,
                    glyph_id: glyph.id,
                    font_size: layout.font_size,
                    subpixel_variant: Default::default(),
                    scale_factor: 1.,
                    is_emoji: glyph.is_emoji,
                    subpixel_rendering: false,
                    dilation: 0,
                };
                let bounds = system.glyph_raster_bounds(&params)?;
                let (_, pixels) = system.rasterize_glyph(&params, bounds)?;
                assert!(
                    pixels.iter().any(|&v| v != 0),
                    "empty glyph at byte {} in {text}",
                    glyph.index
                );
            }
        }
        for (index, ch) in text.char_indices() {
            assert!(indices.contains(&index), "missing {ch} in {text}");
        }
    }
    Ok(())
}
