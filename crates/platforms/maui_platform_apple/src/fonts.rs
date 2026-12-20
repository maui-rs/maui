//! Core Text font discovery, selection traits and measurements in unscaled font units.

use anyhow::{Result, ensure};
use core_foundation::{
    array::CFArray, base::TCFType, dictionary::CFDictionary, number::CFNumber, set::CFSet,
    string::CFString,
};
use core_graphics::{
    base::CGGlyph,
    geometry::{CGRect, CGSize},
};
use core_text::{
    font::CTFont,
    font_descriptor::{
        self, CTFontDescriptor, CTFontDescriptorCreateMatchingFontDescriptors,
        kCTFontFamilyNameAttribute, kCTFontItalicTrait, kCTFontOrientationDefault,
        kCTFontSlantTrait, kCTFontWeightTrait, kCTFontWidthTrait,
    },
};
use maui::{
    Bounds, FontFaceProperties, FontMetrics, FontStyle, FontWeight, GlyphId, Size, point, size,
};

pub(super) fn system_family(name: &str) -> Result<CFArray<CTFontDescriptor>> {
    // Require an exact family. Otherwise Core Text can silently substitute its default
    // font, preventing the caller from trying the next family in the fallback list.
    // SAFETY: the family key is a permanent Core Text constant.
    let key = unsafe { CFString::wrap_under_get_rule(kCTFontFamilyNameAttribute) };
    let required = CFSet::from_slice(&[key.as_CFType()]);
    let query = font_descriptor::new_from_attributes(&CFDictionary::from_CFType_pairs(&[(
        key,
        CFString::new(name).as_CFType(),
    )]));
    // SAFETY: both arguments are live. The returned descriptors follow the Create Rule.
    unsafe {
        let descriptors = CTFontDescriptorCreateMatchingFontDescriptors(
            query.as_concrete_TypeRef(),
            required.as_concrete_TypeRef(),
        );
        ensure!(!descriptors.is_null(), "font family {name:?} not found");
        Ok(CFArray::wrap_under_create_rule(descriptors))
    }
}

const WEIGHT_TRAITS: [f32; 9] = [-0.7, -0.5, -0.23, 0., 0.2, 0.3, 0.4, 0.6, 0.8];

/// Request the intended weight even when only one face of the primary family is available.
pub(super) fn normalized_weight(weight: FontWeight) -> f64 {
    let position = (weight.0 / 100. - 1.).clamp(0., 8.);
    let lower = (position as usize).min(7);
    let a = WEIGHT_TRAITS[lower];
    let b = WEIGHT_TRAITS[lower + 1];
    f64::from(a + (b - a) * (position - lower as f32))
}

/// Map the Core Text trait scale to CSS weights. Some installed families
/// have non-CSS variation axes, so use their traits rather than raw coordinates.
fn css_weight(weight: f32) -> FontWeight {
    let upper = WEIGHT_TRAITS.partition_point(|t| *t < weight);
    if upper == 0 {
        return FontWeight::THIN;
    }
    if upper == WEIGHT_TRAITS.len() {
        return FontWeight::BLACK;
    }
    let lower = WEIGHT_TRAITS[upper - 1];
    let fraction = (weight - lower) / (WEIGHT_TRAITS[upper] - lower);
    FontWeight(FontWeight::ALL[upper - 1].0 + fraction * 100.)
}

pub(super) fn face_properties(font: &CTFont) -> FontFaceProperties {
    let traits = font.all_traits();
    // Not every face supplies every trait. Missing or malformed values mean normal.
    let number = |key| {
        traits
            .find(key)
            .and_then(|value| value.downcast::<CFNumber>())
            .and_then(|value| value.to_f64())
            .map(|value| value as f32)
            .filter(|value| value.is_finite())
            .unwrap_or_default()
    };
    // SAFETY: Core Text exports these immutable keys.
    let (width, weight, slant) = unsafe {
        (
            number(kCTFontWidthTrait),
            number(kCTFontWeightTrait),
            number(kCTFontSlantTrait),
        )
    };
    let style = if font.symbolic_traits() & kCTFontItalicTrait != 0 {
        FontStyle::Italic
    } else if slant != 0. {
        FontStyle::Oblique
    } else {
        FontStyle::Normal
    };
    FontFaceProperties {
        width,
        style,
        weight: css_weight(weight),
    }
}

pub(super) fn glyph_for_char(font: &CTFont, ch: char) -> Option<GlyphId> {
    let mut utf16 = [0; 2];
    let units = ch.encode_utf16(&mut utf16);
    let mut glyphs = [0; 2];
    // SAFETY: the arrays are large enough for either one code unit or a surrogate pair.
    unsafe {
        font.get_glyphs_for_characters(units.as_ptr(), glyphs.as_mut_ptr(), units.len() as _);
    }
    (glyphs[0] != 0).then_some(GlyphId(u32::from(glyphs[0])))
}

fn font_bounds(rect: CGRect, scale: f64) -> Bounds<f32> {
    Bounds {
        origin: point(
            (rect.origin.x * scale) as f32,
            (rect.origin.y * scale) as f32,
        ),
        size: size(
            (rect.size.width * scale) as f32,
            (rect.size.height * scale) as f32,
        ),
    }
}

pub(super) fn metrics(font: &CTFont) -> FontMetrics {
    let units_per_em = font.units_per_em();
    let scale = f64::from(units_per_em) / font.pt_size();
    FontMetrics {
        units_per_em,
        ascent: (font.ascent() * scale) as f32,
        descent: (-font.descent() * scale) as f32,
        line_gap: (font.leading() * scale) as f32,
        underline_position: (font.underline_position() * scale) as f32,
        underline_thickness: (font.underline_thickness() * scale) as f32,
        cap_height: (font.cap_height() * scale) as f32,
        x_height: (font.x_height() * scale) as f32,
        bounding_box: font_bounds(font.bounding_box(), scale),
    }
}

pub(super) fn checked_glyph(font: &CTFont, id: GlyphId) -> Result<CGGlyph> {
    let glyph = CGGlyph::try_from(id.0)?;
    ensure!(
        (glyph as isize) < font.glyph_count(),
        "invalid glyph {glyph}"
    );
    Ok(glyph)
}

pub(super) fn typographic_bounds(font: &CTFont, id: GlyphId) -> Result<Bounds<f32>> {
    let glyph = checked_glyph(font, id)?;
    let rect = font.get_bounding_rects_for_glyphs(kCTFontOrientationDefault, &[glyph]);
    Ok(font_bounds(
        rect,
        f64::from(font.units_per_em()) / font.pt_size(),
    ))
}

pub(super) fn advance(font: &CTFont, id: GlyphId) -> Result<Size<f32>> {
    let glyph = checked_glyph(font, id)?;
    let mut advance = CGSize::new(0., 0.);
    // SAFETY: Core Text reads a single glyph and writes one advance.
    unsafe { font.get_advances_for_glyphs(kCTFontOrientationDefault, &glyph, &mut advance, 1) };
    let scale = f64::from(font.units_per_em()) / font.pt_size();
    Ok(size(
        (advance.width * scale) as f32,
        (advance.height * scale) as f32,
    ))
}
