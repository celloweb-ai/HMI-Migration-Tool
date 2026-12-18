use super::components::FloodFill;
use crate::{
    model::BoxN,
    processing::{luma, px_sat},
};
use image::RgbImage;

/// Recover a filled mode cell from a clipped OCR glyph. Neighboring letter
/// strokes and long field borders cannot qualify as a compact filled square.
pub(crate) fn gray_cell(rgb: &RgbImage, rect: BoxN) -> Option<BoxN> {
    if !rect.valid() {
        return None;
    }
    let (w, h) = rgb.dimensions();
    let (a, b, c, d) = rect.to_pixel_rect(w, h);
    let glyph = (d - b).max(4);
    let x0 = a.saturating_sub(glyph);
    let y0 = b.saturating_sub(glyph / 2);
    let x1 = (c + glyph).min(w);
    let y1 = (d + glyph / 2).min(h);
    let (sw, sh) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let gray = |x: usize, y: usize| {
        let p = rgb.get_pixel(x0 + x as u32, y0 + y as u32).0;
        px_sat(p) <= 18 && (75..=145).contains(&luma(p))
    };
    let mut seen = vec![false; sw * sh];
    let mut fill = FloodFill::default();
    let mut best = None;
    for y in 0..sh {
        for x in 0..sw {
            if seen[y * sw + x] || !gray(x, y) {
                continue;
            }
            let cc = fill.take((sw, sh), (x, y), &mut seen, 1, |xx, yy, _, _| gray(xx, yy));
            let (a, b, c, d) = cc.bounds;
            let (bw, bh) = ((c - a + 1) as u32, (d - b + 1) as u32);
            if a == 0
                || b == 0
                || c + 1 == sw
                || d + 1 == sh
                || bh < glyph / 2
                || bh > glyph * 2
                || bw * 100 < bh * 45
                || bw * 100 > bh * 220
                || cc.points.len() * 100 < (bw * bh) as usize * 35
            {
                continue;
            }
            let left = x0 + a as u32;
            let top = y0 + b as u32;
            let cell = BoxN {
                x: left as f32 / w as f32,
                y: top as f32 / h as f32,
                w: bw as f32 / w as f32,
                h: bh as f32 / h as f32,
            };
            if !cell.contains_center(rect) && cell.iou(rect) < 0.15 {
                continue;
            }
            let score = (cell.x + cell.w * 0.5 - rect.x - rect.w * 0.5).abs();
            if best.is_none_or(|(s, _)| score < s) {
                best = Some((score, cell));
            }
        }
    }
    best.map(|(_, b)| b)
}

/// A compact asterisk beside a proven mode cell. This is a pixel-shape check,
/// never a global replacement of OCR characters that happen to look similar.
pub(crate) fn adjacent_star(rgb: &RgbImage, cell: BoxN) -> Option<BoxN> {
    let (w, h) = rgb.dimensions();
    let (_, top, left, bottom) = cell.to_pixel_rect(w, h);
    let glyph = bottom - top;
    let (right, bottom) = ((left + glyph * 6 / 5).min(w), bottom.min(h));
    if right <= left || bottom <= top {
        return None;
    }
    let (sw, sh) = ((right - left) as usize, (bottom - top) as usize);
    let dark = |x: usize, y: usize| {
        let p = rgb.get_pixel(left + x as u32, top + y as u32).0;
        px_sat(p) <= 20 && luma(p) <= 100
    };
    let mut seen = vec![false; sw * sh];
    let mut fill = FloodFill::default();
    for y in 0..sh {
        for x in 0..sw {
            if seen[y * sw + x] || !dark(x, y) {
                continue;
            }
            let cc = fill.take((sw, sh), (x, y), &mut seen, 1, |xx, yy, _, _| dark(xx, yy));
            let (a, b, c, d) = cc.bounds;
            let (bw, bh) = (c - a + 1, d - b + 1);
            if a == 0
                || c + 1 == sw
                || b == 0
                || d + 1 == sh
                || bh * 100 < glyph as usize * 40
                || bh * 100 > glyph as usize * 100
                || bw * 100 < bh * 65
                || bw * 100 > bh * 150
                || cc.points.len() * 100 < bw * bh * 20
                || cc.points.len() * 100 > bw * bh * 78
            {
                continue;
            }
            let (cx, cy) = ((a + c) as f32 / 2., (b + d) as f32 / 2.);
            let arm = |test: &dyn Fn(f32, f32) -> bool| {
                cc.points
                    .iter()
                    .any(|&(x, y)| test((x as f32 - cx) / bw as f32, (y as f32 - cy) / bh as f32))
            };
            let five_arms = arm(&|x, y| x.abs() < 0.16 && y < -0.32)
                && arm(&|x, y| x < -0.32 && y.abs() < 0.25)
                && arm(&|x, y| x > 0.32 && y.abs() < 0.25)
                && arm(&|x, y| x < -0.13 && y > 0.3)
                && arm(&|x, y| x > 0.13 && y > 0.3)
                && !arm(&|x, y| x.abs() < 0.08 && y > 0.42);
            if five_arms {
                return Some(BoxN {
                    x: (left + a as u32).saturating_sub(2) as f32 / w as f32,
                    y: (top + b as u32).saturating_sub(2) as f32 / h as f32,
                    w: (bw + 4) as f32 / w as f32,
                    h: (bh + 4) as f32 / h as f32,
                });
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_clipped_glyph_recovers_its_square_without_neighboring_field_borders() {
        let mut rgb = RgbImage::from_pixel(300, 120, image::Rgb([221; 3]));
        for y in 35..75 {
            for x in 170..210 {
                rgb.put_pixel(x, y, image::Rgb([128; 3]));
            }
        }
        for x in 20..280 {
            rgb.put_pixel(x, 25, image::Rgb([128; 3]));
        }
        let r = BoxN {
            x: 190. / 300.,
            y: 40. / 120.,
            w: 3. / 300.,
            h: 30. / 120.,
        };
        let b = gray_cell(&rgb, r).unwrap();
        assert_eq!(b.to_pixel_rect(300, 120), (170, 35, 210, 75));
        assert!(gray_cell(
            &rgb,
            BoxN {
                x: 50. / 300.,
                y: 22. / 120.,
                ..r
            }
        )
        .is_none());
    }
}
