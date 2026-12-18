//! Recover bounded glyph fringes after positive erasure evidence. Confirmed
//! alarm letters also support clipped OCR boxes; crossing lines and keeps survive.
use super::*;

pub(super) struct Glyphs {
    background: [u8; 3],
    components: Vec<Vec<(u32, u32, [u8; 3])>>,
}
impl Glyphs {
    pub fn erase_confirmed(&self, img: &mut RgbImage) {
        for component in &self.components {
            for &(x, y, _) in component {
                img.put_pixel(x, y, Rgb(self.background));
            }
        }
    }
    pub fn finish(&self, img: &mut RgbImage) {
        for component in &self.components {
            let removed = component
                .iter()
                .any(|&(x, y, p)| color_dist(p, img.get_pixel(x, y).0) > 16.);
            if removed {
                for &(x, y, _) in component {
                    img.put_pixel(x, y, Rgb(self.background));
                }
            }
        }
    }
}
pub(super) fn capture(img: &RgbImage, target: BoxN, hard: &[BoxN], units: &[BoxN]) -> Glyphs {
    capture_inner(img, target, hard, units, false)
}
pub(super) fn capture_alarm(img: &RgbImage, target: BoxN, hard: &[BoxN], units: &[BoxN]) -> Glyphs {
    capture_inner(img, target, hard, units, true)
}
fn capture_inner(
    img: &RgbImage,
    target: BoxN,
    hard: &[BoxN],
    units: &[BoxN],
    alarm: bool,
) -> Glyphs {
    let empty = || Glyphs {
        background: [221; 3],
        components: vec![],
    };
    let (w, h) = img.dimensions();
    let (a, b, c, d) = target.to_pixel_rect(w, h);
    let height = d - b;
    if !(3..=512).contains(&height) || c <= a {
        return empty();
    }
    let mut samples = Vec::new();
    for y in b + height / 4..d - height / 4 {
        for x in a..c {
            let p = img.get_pixel(x, y).0;
            if px_sat(p) <= 14 && luma(p) >= 180 {
                samples.push(p);
            }
        }
    }
    if samples.len() < 16 {
        return empty();
    }
    let background = median_rgb_of(&samples, [221; 3]);
    // Bright antialias pixels are still glyph ink. Dense labels can contribute
    // up to one fifth of these samples; they must not disqualify a flat field.
    // Bounded components and positive erasure evidence below remain mandatory.
    if luma(background) < if alarm { 180 } else { 200 }
        || samples
            .iter()
            .filter(|&&p| color_dist(p, background) <= 4.)
            .count()
            * 100
            < samples.len() * 80
    {
        return empty();
    }
    let pad = if alarm {
        height * 3 / 4 + 2
    } else {
        height / 4
    }
    .clamp(2, 32);
    let (x0, y0, x1, y1) = (
        a.saturating_sub(pad),
        b.saturating_sub(pad),
        (c + pad).min(w),
        (d + pad).min(h),
    );
    let (sw, sh) = ((x1 - x0) as usize, (y1 - y0) as usize);
    if sw * sh > 256_000 {
        return empty();
    }
    let ink = |x: usize, y: usize| {
        let (gx, gy) = (x0 + x as u32, y0 + y as u32);
        color_dist(img.get_pixel(gx, gy).0, background) >= 6.
            && !px_protected(
                gx as usize,
                gy as usize,
                w as usize,
                h as usize,
                hard,
                units,
            )
    };
    let mut seen = vec![false; sw * sh];
    let mut flood = crate::cv::components::FloodFill::default();
    let mut components = Vec::new();
    for y in 0..sh {
        for x in 0..sw {
            if seen[y * sw + x] || !ink(x, y) {
                continue;
            }
            let cc = flood.take((sw, sh), (x, y), &mut seen, 1, |xx, yy, _, _| ink(xx, yy));
            let (l, t, r, bb) = cc.bounds;
            if l == 0
                || t == 0
                || r + 1 == sw
                || bb + 1 == sh
                || cc.points.len() < 2
                || bb - t + 1
                    > if alarm {
                        height as usize * 2
                    } else {
                        height as usize * 6 / 5
                    }
                || (alarm && r - l + 1 > height as usize * 2)
            {
                continue;
            }
            let core = cc
                .points
                .iter()
                .filter(|&&(x, y)| {
                    let (x, y) = (x0 + x as u32, y0 + y as u32);
                    x >= a && x < c && y >= b && y < d
                })
                .count();
            if core * 100 < cc.points.len() * 50 {
                continue;
            }
            components.push(
                cc.points
                    .into_iter()
                    .map(|(x, y)| {
                        let (x, y) = (x0 + x as u32, y0 + y as u32);
                        (x, y, img.get_pixel(x, y).0)
                    })
                    .collect(),
            );
        }
    }
    Glyphs {
        background,
        components,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn confirmed_gray_canvas_limit_is_text_while_crossing_lines_and_keeps_survive() {
        let mut image = RgbImage::from_pixel(240, 160, Rgb([192; 3]));
        for y in 55..86 {
            for x in 100..104 {
                image.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        for y in 82..86 {
            for x in 100..118 {
                image.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        for x in 0..240 {
            image.put_pixel(x, 110, Rgb([80; 3]));
        }
        let target = BoxN {
            x: 98. / 240.,
            y: 65. / 160.,
            w: 22. / 240.,
            h: 21. / 160.,
        };
        let original = image.clone();
        capture_alarm(&image, target, &[target], &[]).erase_confirmed(&mut image);
        assert!(image == original);
        capture_alarm(&image, target, &[], &[]).erase_confirmed(&mut image);
        for y in 50..90 {
            for x in 95..123 {
                assert_eq!(image.get_pixel(x, y).0, [192; 3]);
            }
        }
        for x in 0..240 {
            assert_eq!(image.get_pixel(x, 110).0, [80; 3]);
        }
        let mut crossed = original;
        for x in 0..240 {
            crossed.put_pixel(x, 75, Rgb([0; 3]));
        }
        let reference = crossed.clone();
        capture_alarm(&crossed, target, &[], &[]).erase_confirmed(&mut crossed);
        assert!(
            crossed == reference,
            "An attached process line needs manual separation"
        );
    }
    #[test]
    fn faint_connected_glyph_edges_are_removed_only_with_positive_erasure_evidence() {
        let mut image = RgbImage::from_pixel(240, 140, Rgb([221; 3]));
        for y in 50..88 {
            for x in 80..86 {
                image.put_pixel(x, y, Rgb(if x == 80 { [192; 3] } else { [20; 3] }));
            }
        }
        for x in 0..240 {
            image.put_pixel(x, 100, Rgb([120; 3]));
        }
        let target = BoxN {
            x: 78. / 240.,
            y: 45. / 140.,
            w: 35. / 240.,
            h: 48. / 140.,
        };
        let original = image.clone();
        let glyphs = capture(&image, target, &[], &[]);
        glyphs.finish(&mut image);
        assert_eq!(image, original);
        for y in 50..88 {
            for x in 81..86 {
                image.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        glyphs.finish(&mut image);
        for y in 50..88 {
            assert_eq!(image.get_pixel(80, y).0, [221; 3]);
        }
        for x in 0..240 {
            assert_eq!(image.get_pixel(x, 100).0, [120; 3]);
        }
        let kept = capture(&original, target, &[target], &[]);
        let mut protected = original.clone();
        kept.finish(&mut protected);
        assert_eq!(protected, original);
    }
}
