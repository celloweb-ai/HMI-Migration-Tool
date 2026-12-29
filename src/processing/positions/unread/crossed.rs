//! Crossed valves can hide the readout from both OCR passes. Require a
//! matching, confirmed opening above and below in the same source column.
use super::*;

type Rect = (u32, u32, u32, u32);

// A percentage is a separate component. Never infer its left edge from
// character count, or let one of the disabled actuator's arms join the digit.
fn components(src: &RgbImage, (l, t, r, b): Rect) -> Vec<Rect> {
    let size = ((r - l) as usize, (b - t) as usize);
    let mut seen = vec![false; size.0 * size.1];
    let mut flood = crate::cv::components::FloodFill::default();
    let mut glyphs = Vec::new();
    let ink = |x, y| luma(src.get_pixel(l + x as u32, t + y as u32).0) < 128;
    for y in 0..size.1 {
        for x in 0..size.0 {
            if seen[y * size.0 + x] || !ink(x, y) {
                continue;
            }
            let (a, j, c, k) = flood.bounds(size, (x, y), &mut seen, 1, |i, j, _, _| ink(i, j));
            if a > 0 && j > 0 && c + 1 < size.0 && k + 1 < size.1 && k - j >= 15 {
                if glyphs.len() >= 128 {
                    return Vec::new();
                }
                glyphs.push((
                    l + a as u32,
                    t + j as u32,
                    l + c as u32 + 1,
                    t + k as u32 + 1,
                ));
            }
        }
    }
    glyphs
}

// Compare both letters independently on the same sampling grid. Different
// subpixel alignment changes the stroke intensity even within one column.
fn agrees(src: &RgbImage, a: Rect, b: Rect) -> bool {
    let (mut x, mut y, mut xx, mut yy, mut xy) = (0., 0., 0., 0., 0.);
    for j in 0..24 {
        for i in 0..16 {
            let sample = |(l, t, r, d): Rect| {
                let u = l + (2 * i + 1) * (r - l) / 32;
                let v = t + (2 * j + 1) * (d - t) / 48;
                f64::from(luma(src.get_pixel(u, v).0))
            };
            let (p, q) = (sample(a), sample(b));
            x += p;
            y += q;
            xx += p * p;
            yy += q * q;
            xy += p * q;
        }
    }
    let n = 16. * 24.;
    let den = ((n * xx - x * x) * (n * yy - y * y)).sqrt();
    den > 0. && n * xy - x * y >= 0.88 * den
}

fn crossed_valve(src: &RgbImage, (l, t, r, b): Rect) -> bool {
    let h = b - t;
    let x = (l + r) / 2;
    if t < h * 3 || x < h * 2 || x + h * 2 >= src.width() {
        return false;
    }
    let ink = |x, y| luma(src.get_pixel(x, y).0);
    let rows = t - 2 * h..t - h / 2;
    let middle = t - h * 7 / 5;
    // Continuous cap, two valve ends and both diagonals of the cross.
    (t - 3 * h..t - 5 * h / 2).any(|y| (x - h..x + h).all(|i| ink(i, y) < 100))
        && [false, true].into_iter().all(|right| {
            (h * 4 / 3..=h * 7 / 4).any(|d| {
                let side = if right { x + d } else { x - d };
                rows.clone().all(|j| ink(side, j) < 110)
            }) && rows.clone().all(|j| {
                let dx = j.abs_diff(middle);
                let cx = if (j >= middle) == right {
                    x + dx
                } else {
                    x - dx
                };
                (cx - h / 3..cx + h / 3).any(|i| ink(i, j) < 70)
            })
        })
}

fn sign(src: &RgbImage, glyphs: &[Rect], (l, t, r, b): Rect) -> Option<Rect> {
    let h = b - t;
    if !(16..=80).contains(&h) || !(h * 2 / 5..=h * 2 / 3).contains(&(r - l)) {
        return None;
    }
    let &(x, y, end, base) = glyphs.iter().find(|&&(x, y, _, base)| {
        (r + 3..=r + h / 4).contains(&x) && t.abs_diff(y) <= 2 && b.abs_diff(base) <= 2
    })?;
    crate::experion_theme::triangle_text::percent_shape(
        src,
        x as usize,
        y as usize,
        (end - x) as usize,
        (base - y) as usize,
    )?;
    Some((x, y, end, base))
}

pub(super) fn erase(
    src: &RgbImage,
    out: &mut RgbImage,
    page: &Page,
    canvas: [u8; 3],
    edges: &[(u32, u32)],
) {
    let (w, h) = src.dimensions();
    let local = |b: BoxN| b.clipped_local(page.crop).map(|v| v.to_pixel_rect(w, h));
    let confirmed = |r: &crate::model::Region| {
        !r.manual && r.independently_confirmed && r.confidence.is_some_and(|v| v >= 0.95)
    };
    let mut witnesses = Vec::new();
    for r in &page.regions {
        if !confirmed(r) || r.text.trim() != "5" || !r.authorized_for_removal() {
            continue;
        }
        let Some(rect @ (l, t, end, b)) = local(r.effective_numeric_rect()) else {
            continue;
        };
        let g = b - t;
        if !(16..=96).contains(&g) || end - l > g {
            continue;
        }
        if page.regions.iter().any(|u| {
            u.kind == Kind::Unit
                && u.text.trim() == "%"
                && confirmed(u)
                && !u.remove
                && local(u.rect).is_some_and(|(x, y, z, d)| {
                    x.abs_diff(end) <= g / 4 && z > end && y <= t + g / 4 && d >= b - g / 4
                })
        }) {
            witnesses.push(rect);
            if witnesses.len() > 16 {
                return;
            }
        }
    }
    witnesses.sort_unstable_by_key(|p| p.1);
    let mut budget = 1_000_000;
    for (i, &(x, t, r, b)) in witnesses.iter().enumerate() {
        let g = b - t;
        for &(u, y, v, d) in &witnesses[i + 1..] {
            if x.abs_diff(u) > g || (d - y).abs_diff(g) > g / 4 || y <= b + 6 * g {
                continue;
            }
            let band = (
                x.min(u).saturating_sub(g),
                t.saturating_sub(g),
                (r.max(v) + 2 * g).min(w),
                (d + g).min(h),
            );
            let area = (band.2 - band.0).saturating_mul(band.3 - band.1);
            if area > budget {
                return;
            }
            budget -= area;
            let glyphs = components(src, band);
            let witness = |l: u32, t: u32, r: u32, b: u32| {
                let &digit = glyphs.iter().find(|&&(a, j, c, k)| {
                    a.abs_diff(l) <= g / 5
                        && c.abs_diff(r) <= g / 5
                        && j.abs_diff(t) <= g / 5
                        && k.abs_diff(b) <= g / 5
                })?;
                Some((digit, sign(src, &glyphs, digit)?))
            };
            let (Some(above), Some(below)) = (witness(x, t, r, b), witness(u, y, v, d)) else {
                continue;
            };
            for &digit in &glyphs {
                let (a, j, c, k) = digit;
                if j <= b + g || k + g >= y || a.abs_diff(x) > g || a.abs_diff(u) > g {
                    continue;
                }
                let Some(percent) = sign(src, &glyphs, digit) else {
                    continue;
                };
                if !crossed_valve(src, digit)
                    || ![above, below].into_iter().all(|(num, unit)| {
                        (num.3 - num.1).abs_diff(k - j) <= g / 5
                            && agrees(src, num, digit)
                            && agrees(src, unit, percent)
                    })
                {
                    continue;
                }
                let pad = (k - j) / 6;
                let (left, top, stop, bottom) = (a - pad, j - pad, (c + percent.0) / 2, k + pad);
                if bottom >= h
                    || page
                        .regions
                        .iter()
                        .filter_map(|r| local(r.rect))
                        .any(|(l, t, r, b)| l < percent.2 && r > left && t < bottom && b > top)
                {
                    continue;
                }
                // Do not erase an extra sign, shared stroke, or a unit fringe.
                let clear = |x, y| luma(src.get_pixel(x, y).0) >= 160;
                if !(left..stop).all(|i| clear(i, top) && clear(i, bottom))
                    || !(top..bottom).all(|j| clear(left, j) && clear(stop, j))
                    || (a - (k - j) / 2..left).any(|i| (j..k).any(|y| !clear(i, y)))
                {
                    continue;
                }
                let points = (top..bottom).flat_map(|j| (left..stop).map(move |i| (i, j)));
                if points.clone().any(|(x, y)| {
                    px_sat(src.get_pixel(x, y).0) > 16 || edges.binary_search(&(x, y)).is_ok()
                }) {
                    continue;
                }
                for (i, j) in points {
                    if luma(src.get_pixel(i, j).0) < luma(canvas)
                        && luma(out.get_pixel(i, j).0) < luma(canvas)
                    {
                        out.put_pixel(i, j, Rgb(canvas));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{new_region_id, Region, Source};

    const BLACK: Rgb<u8> = Rgb([0; 3]);
    const BG: [u8; 3] = [192; 3];

    fn region(y: u32, unit: bool) -> Region {
        Region {
            uid: new_region_id(),
            kind: if unit { Kind::Unit } else { Kind::Value },
            text: if unit { "%" } else { "5" }.into(),
            rect: BoxN {
                x: if unit { 228. } else { 208. } / 512.,
                y: y as f32 / 1024.,
                w: if unit { 32. } else { 16. } / 512.,
                h: 32. / 1024.,
            },
            number_bbox: None,
            manual: false,
            remove: !unit,
            removal_requested: !unit,
            numeric_only: !unit,
            confidence: Some(0.999),
            independently_confirmed: true,
            review_choice: None,
        }
    }

    fn drawing() -> (Page, RgbImage, RgbImage) {
        let mut page = Page::new(0, "valves".into(), Source::Image("unused".into()));
        let mut source = RgbImage::from_pixel(512, 1024, Rgb(BG));
        for y in [128, 448, 800] {
            if y != 448 {
                page.regions.extend([region(y, false), region(y, true)]);
            }
            for j in 0..32 {
                for i in 0..16 {
                    if matches!(j, 0..=3 | 14..=17 | 28..=31)
                        || (j < 16 && i < 4)
                        || (j >= 16 && i >= 12)
                    {
                        source.put_pixel(208 + i, y + j, BLACK);
                    }
                }
                for i in 0..4 {
                    source.put_pixel(252 + i - j * 2 / 3, y + j, BLACK);
                }
            }
            for (x0, y0) in [(228, y), (248, y + 18)] {
                for i in 0..12 {
                    for j in 0..14 {
                        if !(3..9).contains(&i) || !(3..11).contains(&j) {
                            source.put_pixel(x0 + i, y0 + j, BLACK);
                        }
                    }
                }
            }
            for i in 238..250 {
                source.put_pixel(i, y + 13, BLACK);
                source.put_pixel(i, y + 18, BLACK);
            }
        }
        for x in 180..252 {
            source.put_pixel(x, 360, BLACK);
        }
        for y in 384..432 {
            for x in [168, 264, 216 + y - 404, 216 + 404 - y] {
                source.put_pixel(x, y, BLACK);
            }
        }
        let mut expected = source.clone();
        for x in 208..224 {
            for y in 448..480 {
                expected.put_pixel(x, y, Rgb(BG));
            }
        }
        (page, source, expected)
    }

    #[test]
    fn crossed_opening_requires_two_witnesses_and_only_clears_the_five() {
        let (page, source, expected) = drawing();
        let mut out = source.clone();
        erase(&source, &mut out, &page, BG, &[]);
        assert!(out == expected);
    }

    #[test]
    fn crossed_opening_rejects_a_different_digit_broken_cross_unit_or_guard() {
        for case in 0..7 {
            let (mut page, mut source, _) = drawing();
            let mut edges = vec![];
            match case {
                0 => page.regions[0].independently_confirmed = false,
                1 => page.regions[2].remove = false,
                2 => source.put_pixel(196, 384, Rgb(BG)),
                3 => {
                    for x in 231..237 {
                        source.put_pixel(x, 456, BLACK);
                    }
                }
                4 => {
                    let mut guard = region(448, false);
                    guard.kind = Kind::Protect;
                    guard.manual = true;
                    page.regions.push(guard);
                }
                5 => edges.push((210, 455)),
                _ => {
                    for x in 220..224 {
                        for y in 452..462 {
                            source.put_pixel(x, y, BLACK);
                        }
                    }
                }
            }
            let mut out = source.clone();
            erase(&source, &mut out, &page, BG, &edges);
            assert!(out == source, "case {case}");
        }
    }
}
