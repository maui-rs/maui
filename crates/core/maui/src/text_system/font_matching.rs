//! Face selection shared by the platform text backends.

use super::{FontStyle, FontWeight};

/// A single face of a family, including a named instance of a variable font.
#[derive(Clone, Copy, Debug, Default)]
pub struct FontFaceProperties {
    /// Relative width within the family. Zero is normal, negative is condensed.
    pub width: f32,
    /// The face's style, before any synthetic slant.
    pub style: FontStyle,
    /// The face's weight in CSS units.
    pub weight: FontWeight,
}

impl FontFaceProperties {
    /// Rank a face within its family, using the CSS Fonts matching order.
    /// MAUI currently requests normal width. Keep source order for equal keys.
    /// https://www.w3.org/TR/css-fonts-4/#font-matching-algorithm
    pub fn match_key(self, style: FontStyle, weight: FontWeight) -> impl Ord {
        use FontStyle::*;
        let style_rank = match (style, self.style) {
            (a, b) if a == b => 0,
            (Normal | Italic, Oblique) | (Oblique, Italic) => 1,
            _ => 2,
        };

        let target = css_weight(weight);
        let candidate = css_weight(self.weight);
        let weight_rank = if target < 400.0 {
            u8::from(candidate > target)
        } else if target > 500.0 {
            u8::from(candidate < target)
        } else if candidate > 500.0 {
            2
        } else {
            // From 400 through 500, try up to 500, then lighter faces, then heavier.
            u8::from(candidate < target)
        };

        // The bit patterns of nonnegative floats sort in numeric order.
        (
            self.width > 0.0,
            self.width.abs().to_bits(),
            style_rank,
            weight_rank,
            (candidate - target).abs().to_bits(),
        )
    }
}

fn css_weight(weight: FontWeight) -> f32 {
    if weight.0.is_finite() {
        weight.0.clamp(1.0, 1000.0)
    } else {
        FontWeight::NORMAL.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use FontStyle::*;

    #[test]
    fn prefers_width_then_style_then_weight() {
        let key = |width, style, weight| {
            FontFaceProperties {
                width,
                style,
                weight: FontWeight(weight),
            }
            .match_key(Italic, FontWeight::NORMAL)
        };
        assert!(key(0., Normal, 900.) < key(-0.5, Italic, 400.));
        assert!(key(-0.5, Normal, 900.) < key(0.1, Italic, 400.));
        assert!(key(0., Italic, 900.) < key(0., Oblique, 400.));
        assert!(key(0., Oblique, 900.) < key(0., Normal, 400.));
    }

    #[test]
    fn picks_styles_in_preference_order() {
        for (a, b, c) in [
            (Normal, Oblique, Italic),
            (Italic, Oblique, Normal),
            (Oblique, Italic, Normal),
        ] {
            let key = |style| {
                FontFaceProperties {
                    style,
                    ..Default::default()
                }
                .match_key(a, FontWeight::NORMAL)
            };
            assert!(key(a) < key(b) && key(b) < key(c));
        }
    }

    #[test]
    fn weight_search_is_directional_and_preserves_fractional_weights() {
        for (target, first, second) in [
            (300., 100., 301.),
            (400., 500., 399.),
            (450., 500., 449.),
            (450., 300., 501.),
            (500., 400., 501.),
            (600., 800., 599.),
            (400.4, 400.5, 401.),
            (f32::NAN, 400., 700.),
        ] {
            let key = |weight| {
                FontFaceProperties {
                    weight: FontWeight(weight),
                    ..Default::default()
                }
                .match_key(Normal, FontWeight(target))
            };
            assert!(
                key(first) < key(second),
                "{target} should prefer {first} over {second}"
            );
        }
    }
}
