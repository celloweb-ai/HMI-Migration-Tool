//! Shared component bounds for OCR geometry, pixel cleanup and reference QA.
use crate::{
    model::BoxN,
    processing::{luma, px_sat},
};
use image::RgbImage;

pub(crate) struct Readout {
    pub origin: (u32, u32),
    pub source: RgbImage,
    pub selected: Vec<bool>,
    pub static_ink: Vec<bool>,
}

impl Readout {
    pub fn new(image: &RgbImage, rect: BoxN, canvas: [u8; 3], max_height: Option<u32>) -> Self {
        let (w, h) = image.dimensions();
        let (x0, y0, x1, y1) = rect.to_pixel_rect(w, h);
        let glyph = max_height.unwrap_or(y1 - y0).max(4);
        let pad = ((y1 - y0) / 3).max(3);
        let (sx, sy) = (x0.saturating_sub(pad), y0.saturating_sub(pad));
        let source = image::imageops::crop_imm(
            image,
            sx,
            sy,
            (x1 + pad).min(w) - sx,
            (y1 + pad).min(h) - sy,
        )
        .to_image();
        let (sw, sh) = (source.width() as usize, source.height() as usize);
        let ink = |x: usize, y: usize| {
            let p = source.get_pixel(x as u32, y as u32).0;
            let normalized = if luma(canvas) < 96 {
                255 - luma(p)
            } else {
                luma(p)
            };
            let background = if luma(canvas) < 96 {
                255 - luma(canvas)
            } else {
                luma(canvas)
            };
            px_sat(p) <= 24 && normalized <= background.saturating_sub(45)
        };
        let mut visited = vec![false; sw * sh];
        let mut selected = vec![false; sw * sh];
        let mut static_ink = vec![false; sw * sh];
        let mut fill = super::components::FloodFill::default();
        for y in 0..sh {
            for x in 0..sw {
                if visited[y * sw + x] || !ink(x, y) {
                    continue;
                }
                let component = fill.take((sw, sh), (x, y), &mut visited, 1, |xx, yy, _, _| {
                    ink(xx, yy)
                });
                let (a, b, c, d) = component.bounds;
                let (bw, bh) = ((c - a + 1) as u32, (d - b + 1) as u32);
                let text = sx + a as u32 >= x0
                    && sx + (c as u32) < x1
                    && sy + b as u32 >= y0
                    && sy + (d as u32) < y1
                    && bh >= glyph / 5
                    && bh <= glyph
                    && bw <= glyph * 2
                    && component.points.len() >= 5
                    && component.points.len() * 100 >= (bw * bh) as usize * 12;
                for (xx, yy) in component.points {
                    if text {
                        selected[yy * sw + xx] = true;
                    } else {
                        static_ink[yy * sw + xx] = true;
                    }
                }
            }
        }
        Self {
            origin: (sx, sy),
            source,
            selected,
            static_ink,
        }
    }
    pub fn points(&self) -> Vec<(u32, u32)> {
        let w = self.source.width() as usize;
        self.selected
            .iter()
            .enumerate()
            .filter(|(_, selected)| **selected)
            .map(|(i, _)| {
                (
                    self.origin.0 + (i % w) as u32,
                    self.origin.1 + (i / w) as u32,
                )
            })
            .collect()
    }
    pub fn bounds(&self, size: (u32, u32)) -> Option<BoxN> {
        let points = self.points();
        let x0 = points.iter().map(|p| p.0).min()?.saturating_sub(1);
        let y0 = points.iter().map(|p| p.1).min()?.saturating_sub(1);
        let x1 = (points.iter().map(|p| p.0).max()? + 2).min(size.0);
        let y1 = (points.iter().map(|p| p.1).max()? + 2).min(size.1);
        Some(BoxN {
            x: x0 as f32 / size.0 as f32,
            y: y0 as f32 / size.1 as f32,
            w: (x1 - x0) as f32 / size.0 as f32,
            h: (y1 - y0) as f32 / size.1 as f32,
        })
    }

    /// Group bounded glyph components into short rows. This localizes a reading
    /// before OCR sees the surrounding valve, which can resemble extra letters.
    pub fn word_boxes(&self, size: (u32, u32)) -> Vec<BoxN> {
        self.word_boxes_with_aspect(size, 45)
    }

    /// Wider words are allowed only after a field tag, known unit and bright
    /// chamber have been independently identified by the OCR recovery caller.
    pub fn field_word_boxes(&self, size: (u32, u32)) -> Vec<BoxN> {
        self.word_boxes_with_aspect(size, 100)
    }

    fn word_boxes_with_aspect(&self, size: (u32, u32), max_aspect_tenths: usize) -> Vec<BoxN> {
        let (w, h) = (self.source.width() as usize, self.source.height() as usize);
        let mut seen = vec![false; w * h];
        let mut fill = super::components::FloodFill::default();
        let mut components = Vec::new();
        for y in 0..h {
            for x in 0..w {
                if seen[y * w + x] || !self.selected[y * w + x] {
                    continue;
                }
                let c = fill.take((w, h), (x, y), &mut seen, 1, |xx, yy, _, _| {
                    self.selected[yy * w + xx]
                });
                let (a, b, cx, cy) = c.bounds;
                let colored = (b..=cy)
                    .flat_map(|yy| (a..=cx).map(move |xx| (xx, yy)))
                    .filter(|&(xx, yy)| px_sat(self.source.get_pixel(xx as u32, yy as u32).0) > 24)
                    .count();
                if colored * 100 > (cx - a + 1) * (cy - b + 1) * 8 {
                    continue;
                }
                components.push((a, b, cx, cy));
            }
        }
        components.sort_unstable_by_key(|c| c.0);
        let mut rows: Vec<(usize, usize, usize, usize)> = Vec::new();
        for (a, b, c, d) in components {
            let row = rows.iter_mut().find(|r| {
                let h1 = r.3 - r.1 + 1;
                let h2 = d - b + 1;
                let overlap = (r.3.min(d) + 1).saturating_sub(r.1.max(b));
                a.saturating_sub(r.2 + 1) * 5 <= h1.max(h2) * 4 && overlap * 2 >= h1.min(h2)
            });
            if let Some(r) = row {
                *r = (r.0.min(a), r.1.min(b), r.2.max(c), r.3.max(d));
            } else {
                rows.push((a, b, c, d));
            }
        }
        rows.into_iter()
            .filter(|&(a, b, c, d)| {
                let bw = c - a + 1;
                let bh = d - b + 1;
                bw * 10 >= bh * 11 && bw * 10 <= bh * max_aspect_tenths
            })
            .map(|(a, b, c, d)| {
                let x0 = (self.origin.0 + a as u32).saturating_sub(2);
                let y0 = (self.origin.1 + b as u32).saturating_sub(2);
                let x1 = (self.origin.0 + c as u32 + 3).min(size.0);
                let y1 = (self.origin.1 + d as u32 + 3).min(size.1);
                BoxN {
                    x: x0 as f32 / size.0 as f32,
                    y: y0 as f32 / size.1 as f32,
                    w: (x1 - x0) as f32 / size.0 as f32,
                    h: (y1 - y0) as f32 / size.1 as f32,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;
    #[test]
    fn word_bounds_group_percentage_glyphs_without_crossing_pipe() {
        let mut image = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(&mut image, Rgb([20; 3]), 40, 40, 24., &font, "0%");
        for y in 10..90 {
            image.put_pixel(85, y, Rgb([20; 3]));
        }
        let readout = Readout::new(
            &image,
            BoxN {
                x: 0.15,
                y: 0.35,
                w: 0.35,
                h: 0.35,
            },
            [192; 3],
            Some(28),
        );
        let words = readout.word_boxes(image.dimensions());
        assert_eq!(words.len(), 1);
        let (x0, _, x1, _) = words[0].to_pixel_rect(200, 100);
        let glyphs: Vec<_> = image
            .enumerate_pixels()
            .filter(|(x, _, p)| *x < 85 && luma(p.0) < 100)
            .map(|(x, _, _)| x)
            .collect();
        assert!(x0 <= *glyphs.iter().min().unwrap(), "{words:?}");
        assert!(x1 > *glyphs.iter().max().unwrap(), "{words:?}");
        assert!(x1 < 85, "{words:?}");
    }
    #[test]
    fn bounded_ink_uses_both_polarities_and_excludes_a_crossing_static_component() {
        for (background, foreground) in [(192u8, 20u8), (30, 235)] {
            let mut image = RgbImage::from_pixel(200, 100, Rgb([background; 3]));
            for y in 40..60 {
                for x in 20..35 {
                    image.put_pixel(x, y, Rgb([foreground; 3]));
                }
            }
            for y in 10..90 {
                image.put_pixel(55, y, Rgb([foreground; 3]));
            }
            let readout = Readout::new(
                &image,
                BoxN {
                    x: 18. / 200.,
                    y: 35. / 100.,
                    w: 50. / 200.,
                    h: 30. / 100.,
                },
                [background; 3],
                None,
            );
            let points = readout.points();
            assert!(!points.is_empty());
            assert!(points.iter().all(|&(x, _)| x < 40));
            assert!(readout.static_ink.iter().any(|v| *v));
        }
    }
}
