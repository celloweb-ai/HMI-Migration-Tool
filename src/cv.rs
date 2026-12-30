//! Shared color predicates and geometry thresholds in display-relative units.
pub(crate) mod components;
pub(crate) mod mode_cell;
pub(crate) mod readout;
pub(crate) fn is_red([r, g, b]: [u8; 3]) -> bool {
    r > 135 && g < 95 && b < 95 && r > g.saturating_add(45)
}

#[derive(Clone, Copy)]
pub(crate) struct Scale(f32);
impl Scale {
    pub fn for_viewport(width: usize, height: usize) -> Self {
        Self(Self::for_canvas(width, height).0.max(1.))
    }
    pub fn for_page(width: usize, height: usize, page: &crate::model::Page) -> Self {
        use crate::model::Kind;
        let mut glyphs: Vec<f32> = page
            .regions
            .iter()
            .filter(|r| {
                matches!(r.kind, Kind::Tag | Kind::Unit | Kind::Label)
                    && r.confidence.unwrap_or(1.) >= 0.6
            })
            .filter_map(|r| r.rect.clipped_local(page.crop))
            .filter(|r| (0.003..=0.15).contains(&r.h))
            .map(|r| r.h * height as f32)
            .collect();
        if glyphs.is_empty() {
            return Self::for_viewport(width, height);
        }
        glyphs.sort_by(f32::total_cmp);
        Self::for_glyph(glyphs[glyphs.len() / 2])
    }
    pub fn for_glyph(height: f32) -> Self {
        Self(height.clamp(3., 128.) / 14.)
    }
    pub fn for_canvas(width: usize, height: usize) -> Self {
        Self(((width as f32 * height as f32) / (1600. * 900.)).sqrt())
    }
    pub fn pixels(self, reference: f32) -> usize {
        (reference * self.0).round().max(1.) as usize
    }
    pub fn area(self, reference: f32) -> usize {
        (reference * self.0 * self.0).round().max(1.) as usize
    }
}

/// Read neutral ink/surfaces in one luminance polarity while retaining native RGB.
#[derive(Clone, Copy)]
pub(crate) struct Tone {
    canvas: [u8; 3],
    dark: bool,
}
impl Tone {
    /// Faceplates can have the opposite polarity from their surrounding canvas.
    /// Use the occurrence's surface for bounded text cleanup and its reference QA.
    pub fn for_region(image: &image::RgbImage, rect: crate::model::BoxN) -> Self {
        let (x0, y0, x1, y1) = rect.to_pixel_rect(image.width(), image.height());
        if x1 <= x0 || y1 <= y0 || u64::from(x1 - x0) * u64::from(y1 - y0) > 256_000 {
            return Self::new(image);
        }
        let pad = ((y1 - y0) / 4).clamp(2, 32);
        let surface = |ring: bool| {
            let mut bins = [[0u64; 4]; 32];
            let (a, b, c, d) = if ring {
                (
                    x0.saturating_sub(pad),
                    y0.saturating_sub(pad),
                    (x1 + pad).min(image.width()),
                    (y1 + pad).min(image.height()),
                )
            } else {
                (x0, y0, x1, y1)
            };
            for y in b..d {
                for x in a..c {
                    if ring && x >= x0 && x < x1 && y >= y0 && y < y1 {
                        continue;
                    }
                    let p = image.get_pixel(x, y).0;
                    if crate::pixel_ops::px_sat(p) > 24 {
                        continue;
                    }
                    let bin = &mut bins[(crate::pixel_ops::luma(p) / 8) as usize];
                    for (sum, value) in bin.iter_mut().zip(p) {
                        *sum += u64::from(value);
                    }
                    bin[3] += 1;
                }
            }
            let bin = bins.iter().max_by_key(|bin| bin[3])?;
            (bin[3] >= 16).then(|| [0, 1, 2].map(|i| ((bin[i] + bin[3] / 2) / bin[3]) as u8))
        };
        // Dense or saturated glyphs cannot choose the field's polarity. Prefer
        // its neutral surrounding surface, then neutral core samples.
        let canvas = surface(true).or_else(|| surface(false));
        canvas.map_or_else(
            || Self::new(image),
            |canvas| Self {
                canvas,
                dark: crate::pixel_ops::luma(canvas) < 96,
            },
        )
    }
    pub fn new(image: &image::RgbImage) -> Self {
        let canvas = crate::pixel_ops::dominant(image);
        Self {
            canvas,
            dark: crate::pixel_ops::luma(canvas) < 96,
        }
    }
    pub fn luma(self, pixel: [u8; 3]) -> u8 {
        let value = crate::pixel_ops::luma(pixel);
        if self.dark && crate::pixel_ops::px_sat(pixel) <= 24 {
            255 - value
        } else {
            value
        }
    }
    pub fn surface_min(self, light: u8) -> u8 {
        if self.dark {
            light.saturating_sub(15)
        } else {
            light
        }
    }
    pub fn native(self, neutral: [u8; 3]) -> [u8; 3] {
        if self.dark {
            neutral.map(|v| 255 - v)
        } else {
            neutral
        }
    }
    pub fn canvas(self) -> [u8; 3] {
        self.canvas
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_polarity_comes_from_the_field_instead_of_dense_or_colored_ink() {
        for (canvas, field, ink) in [
            (30, 221, [20, 40, 120]),
            (30, 221, [20; 3]),
            (217, 30, [235; 3]),
        ] {
            let mut image = image::RgbImage::from_pixel(240, 120, image::Rgb([canvas; 3]));
            for y in 25..80 {
                for x in 65..145 {
                    image.put_pixel(x, y, image::Rgb([field; 3]));
                }
            }
            for y in 40..60 {
                for x in 90..115 {
                    image.put_pixel(x, y, image::Rgb(ink));
                }
            }
            let tone = Tone::for_region(
                &image,
                crate::model::BoxN {
                    x: 84. / 240.,
                    y: 38. / 120.,
                    w: 39. / 240.,
                    h: 25. / 120.,
                },
            );
            assert_eq!(tone.canvas(), [field; 3]);
            assert!(tone.luma([field; 3]) >= 180);
        }
    }
}

pub(crate) mod ink;
pub(crate) mod nan_geometry;
