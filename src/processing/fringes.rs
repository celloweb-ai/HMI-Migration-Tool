//! Recover bounded glyph fringes after positive erasure evidence. Confirmed
//! alarm letters also support clipped OCR boxes; crossing lines and keeps survive.
use super::*;

pub(super) struct Glyphs {
    background: [u8; 3],
    components: Vec<Vec<(u32, u32, [u8; 3])>>,
    height: u32,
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
            let removed = component.iter().any(|&(x, y, p)| {
                color_dist(p, img.get_pixel(x, y).0) > 6.
                    && color_dist(self.background, img.get_pixel(x, y).0) <= 8.
            });
            if removed {
                for &(x, y, _) in component {
                    img.put_pixel(x, y, Rgb(self.background));
                }
            }
        }
    }
    pub fn exclude_structural(&mut self, edges: &std::collections::HashSet<(u32, u32)>) {
        self.components
            .retain(|c| !c.iter().any(|&(x, y, _)| edges.contains(&(x, y))));
    }
    pub fn point_count(&self) -> usize {
        self.components.iter().map(Vec::len).sum()
    }
    pub fn remaining(&self, image: &RgbImage) -> bool {
        self.components.iter().any(|c| {
            coherent(
                c.iter().filter_map(|&(x, y, _)| {
                    (color_dist(image.get_pixel(x, y).0, self.background) >= 12.).then_some((x, y))
                }),
                (self.height as usize / 8).max(3),
            )
        })
    }
}
pub(super) fn coherent(points: impl Iterator<Item = (u32, u32)>, min_span: usize) -> bool {
    let mut points: std::collections::HashSet<_> = points.collect();
    let mut queue = std::collections::VecDeque::new();
    while let Some(&start) = points.iter().next() {
        points.remove(&start);
        queue.push_back(start);
        let (mut a, mut b, mut c, mut d) = (start.0, start.1, start.0, start.1);
        let mut count = 0;
        while let Some((x, y)) = queue.pop_front() {
            count += 1;
            a = a.min(x);
            b = b.min(y);
            c = c.max(x);
            d = d.max(y);
            for dy in -1i64..=1 {
                for dx in -1i64..=1 {
                    let (xx, yy) = (i64::from(x) + dx, i64::from(y) + dy);
                    if xx >= 0
                        && yy >= 0
                        && xx <= i64::from(u32::MAX)
                        && yy <= i64::from(u32::MAX)
                        && points.remove(&(xx as u32, yy as u32))
                    {
                        queue.push_back((xx as u32, yy as u32));
                    }
                }
            }
        }
        if count >= 3 && (c - a + 1).max(d - b + 1) as usize >= min_span {
            return true;
        }
    }
    false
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
        height: 0,
    };
    let (w, h) = img.dimensions();
    let (a, b, c, d) = target.to_pixel_rect(w, h);
    let height = d - b;
    if !(3..=512).contains(&height) || c <= a || u64::from(c - a) * u64::from(height) > 256_000 {
        return empty();
    }
    let tone = crate::cv::Tone::for_region(img, target);
    let mut samples = Vec::new();
    for y in b + height / 4..d - height / 4 {
        for x in a..c {
            let p = img.get_pixel(x, y).0;
            if px_sat(p) <= 14 && tone.luma(p) >= 180 {
                samples.push(p);
            }
        }
    }
    if samples.len() < 16 {
        return empty();
    }
    let mut background = median_rgb_of(&samples, tone.native([221; 3]));
    let core_flat = samples
        .iter()
        .filter(|&&p| color_dist(p, background) <= 4.)
        .count()
        * 100
        >= samples.len() * 80;
    if !core_flat {
        let pad = (height / 4).clamp(2, 32);
        let mut ring = Vec::new();
        for y in b.saturating_sub(pad)..(d + pad).min(h) {
            for x in a.saturating_sub(pad)..(c + pad).min(w) {
                if x >= a && x < c && y >= b && y < d {
                    continue;
                }
                let p = img.get_pixel(x, y).0;
                if px_sat(p) <= 14
                    && tone.luma(p) >= 160
                    && !px_protected(x as usize, y as usize, w as usize, h as usize, hard, units)
                {
                    ring.push(p);
                }
            }
        }
        if ring.len() < 16 {
            return empty();
        }
        let candidate = median_rgb_of(&ring, background);
        if color_dist(candidate, background) > 35.
            || ring
                .iter()
                .filter(|&&p| color_dist(p, candidate) <= 4.)
                .count()
                * 100
                < ring.len() * 90
        {
            return empty();
        }
        background = candidate;
    }
    // Bright antialias pixels are still glyph ink. Dense labels can contribute
    // up to one fifth of these samples; they must not disqualify a flat field.
    // Bounded components and positive erasure evidence below remain mandatory.
    if tone.luma(background) < 160 {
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
        height,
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
