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
    pub fn new(image: &image::RgbImage) -> Self {
        let canvas = crate::processing::dominant(image);
        Self {
            canvas,
            dark: crate::processing::luma(canvas) < 96,
        }
    }
    pub fn luma(self, pixel: [u8; 3]) -> u8 {
        let value = crate::processing::luma(pixel);
        if self.dark && crate::processing::px_sat(pixel) <= 24 {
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
