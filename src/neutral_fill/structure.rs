//! Reject non-fill structures before applying the v12 size limit. Only
//! recognize source topology retained by the preceding cleanup.
use super::*;
use crate::processing::{luma, px_sat};

/// The first segments of a horizontal line can meet a rasterized arrow tip.
/// Require complementary solid half-rows, a white diagonal step and an
/// uninterrupted, single-colour shaft over the rest of the entire length.
pub(super) fn arrow(source: &RgbImage, current: &RgbImage, [x, y, w, h]: [u32; 4]) -> bool {
    if !(6..=10).contains(&h) || h % 2 != 0 || w < h * 16 {
        return false;
    }
    let p = source.get_pixel(x + w - 1, y).0;
    if px_sat(p) > 4 || !(75..=110).contains(&luma(p)) {
        return false;
    }
    for j in y..y + h {
        for i in x..x + w {
            if source.get_pixel(i, j) != current.get_pixel(i, j) {
                return false;
            }
        }
    }
    (h / 2..=h).any(|step| {
        (y..y + h).all(|j| {
            (0..w).all(|i| {
                let c = source.get_pixel(x + i, j).0;
                if j - y < h / 2 && (step..step + h / 2).contains(&i) {
                    c == [255; 3]
                } else if j - y >= h / 2 && i < step {
                    luma(c) >= 180 && px_sat(c) <= 18
                } else {
                    c == p
                }
            })
        })
    })
}

/// G18 10.3.6–10.3.10. Two vertical bases, four diagonals meeting at
/// the stem, and a centered actuator. A plate above the body can join it
/// through JPEG noise. Never feed this composite to the surface model.
fn valve(source: &RgbImage, current: &RgbImage, [x, y, w, h]: [u32; 4]) -> bool {
    if !(68..=180).contains(&w) || h * 3 < 2 * w || h > 2 * w {
        return false;
    }
    let dark = |i: u32, j: u32| {
        let q = source.get_pixel(x + i, y + j).0;
        luma(q) < 138 && px_sat(q) < 38 && luma(current.get_pixel(x + i, y + j).0) < 138
    };
    let base = |i: u32| {
        let mut best = (0, 0, 0);
        let mut start = h / 4;
        for j in h / 4..h {
            if dark(i, j) {
                if j + 1 - start > best.0 {
                    best = (j + 1 - start, start, j)
                }
            } else {
                start = j + 1
            }
        }
        (best.0, i, best.1, best.2)
    };
    let (a, left, t, b) = (0..w / 4).map(base).max().unwrap();
    let (c, right, u, d) = (w - w / 4..w).map(base).max().unwrap();
    if a * 5 < w * 2
        || c * 5 < w * 2
        || t.abs_diff(u) > w / 6
        || b.abs_diff(d) > w / 6
        || (right - left) * 4 < w * 3
        || h - b > w / 4
        || h - d > w / 4
    {
        return false;
    }
    let (cx, cy) = ((left + right) / 2, (t + b + u + d) / 4);
    let radius = (w / 18).max(3);
    let nearby =
        |i: u32, j: u32| (j.saturating_sub(radius)..=(j + radius).min(h - 1)).any(|yy| dark(i, yy));
    if cy < w / 4
        || !(1..=3).all(|k| ((cx - radius)..=cx + radius).any(|i| dark(i, cy - k * w / 12)))
        // A completely dark rectangle trivially passes every positive
        // stroke probe, but has no separation between the diagonals.
        || (0..h).all(|j| (0..w).all(|i| dark(i, j)))
    {
        return false;
    }
    [(left, t), (left, b), (right, u), (right, d)]
        .iter()
        .all(|&(i, j)| {
            (1..=4)
                .filter(|&k| nearby((i * (5 - k) + cx * k) / 5, (j * (5 - k) + cy * k) / 5))
                .count()
                >= 3
        })
}

/// Long unchanged strokes may include a tee, a stepped tip or a raster
/// grid. Test the axis of the stroke, including both ends. A solid
/// medium-grey rectangle alone is never evidence of a grid.
pub(super) fn retained_rule(source: &RgbImage, current: &RgbImage, [x, y, w, h]: [u32; 4]) -> bool {
    let (len, t) = (w.max(h), w.min(h));
    if !(6..=18).contains(&t)
        || len < 10 * t
        || x == 0
        || y == 0
        || x + w >= source.width()
        || y + h >= source.height()
    {
        return false;
    }
    let xy = |u, v| {
        if w > h {
            (x + u, y + v)
        } else {
            (x + v, y + u)
        }
    };
    let mut solid = 0;
    let mut tracks = 0;
    let mut grid = true;
    let mut cross = 0;
    let mut min = 255;
    let mut max = 0;
    for u in 0..len {
        let mut depth = 0;
        let mut lo = 255;
        let mut hi = 0;
        for v in 0..t {
            let (a, b) = xy(u, v);
            let p = source.get_pixel(a, b);
            if p != current.get_pixel(a, b) {
                return false;
            }
            let l = luma(p.0);
            if px_sat(p.0) > 4 {
                grid = false;
            }
            if !(128..=194).contains(&l) {
                grid = false;
            }
            if (75..=110).contains(&l) && px_sat(p.0) <= 4 {
                depth += 1;
            }
            lo = lo.min(l);
            hi = hi.max(l);
        }
        min = min.min(lo);
        max = max.max(hi);
        if hi - lo >= 8 {
            cross += 1;
        }
        if lo < 179 {
            tracks += 1;
        }
        if depth >= 3 {
            solid += 1;
        }
    }
    if grid && tracks * 10 >= len * 9 && cross * 10 >= len * 8 && max - min >= 15 {
        return true;
    }
    if t > 14 || solid * 100 < len * 96 {
        return false;
    }
    // The shaft has one constant tone in a run of at least three
    // adjacent rows. Permit rasterization only near junctions.
    let mut run = 0;
    let mut last = 0;
    for v in 0..t {
        let (a, b) = xy(len / 2, v);
        let ink = source.get_pixel(a, b).0;
        if px_sat(ink) <= 4
            && (75..=110).contains(&ink[0])
            && (0..len)
                .filter(|&u| {
                    let (i, j) = xy(u, v);
                    source.get_pixel(i, j).0 == ink
                })
                .count()
                * 100
                >= len as usize * 96
        {
            run = if ink[0] == last { run + 1 } else { 1 };
            last = ink[0];
            if run >= 3 {
                // A raster step or junction has area on both axes. An
                // isolated missing pixel in a shaft or tick is damage.
                let same = |i, j| {
                    let (a, b) = xy(i, j);
                    source.get_pixel(a, b).0 == ink
                };
                return (0..len).all(|i| {
                    (0..t).all(|j| {
                        let expected = same(i, j);
                        (i.saturating_sub(1)..=i.min(len - 2)).any(|u| {
                            (j.saturating_sub(1)..=j.min(t - 2)).any(|v| {
                                [
                                    same(u, v),
                                    same(u + 1, v),
                                    same(u, v + 1),
                                    same(u + 1, v + 1),
                                ]
                                .into_iter()
                                .all(|tone| tone == expected)
                            })
                        })
                    })
                });
            }
        } else {
            run = 0;
        }
    }
    false
}

/// Earlier processing may already have converted a complete equipment
/// interior to its backing colour. Check every source pixel, including
/// the lettering and bevel. Partial or mixed replacement must fail.
fn finished_surface(source: &RgbImage, current: &RgbImage, [x, y, w, h]: [u32; 4]) -> bool {
    if !(101..=260).contains(&w) || !(36..=140).contains(&h) || w > 4 * h {
        return false;
    }
    let mut fill = None;
    let mut n = 0;
    for j in y..y + h {
        for i in x..x + w {
            let p = source.get_pixel(i, j).0;
            let c = current.get_pixel(i, j).0;
            if p == [128; 3] {
                if !matches!(c, [192, 192, 192] | [210, 210, 210] | [221, 221, 221])
                    || *fill.get_or_insert(c) != c
                {
                    return false;
                }
                n += 1;
            } else if p != c || px_sat(p) > 4 {
                return false;
            }
        }
    }
    n * 2 >= w * h
}

/// The eight-connected proposal can join all three blades to the hub
/// diagonally. Only accept four separately outlined surfaces when the
/// earlier cleanup finished every blade and the hub in their entirety.
fn finished_fan(source: &RgbImage, current: &RgbImage, [x, y, w, h]: [u32; 4]) -> bool {
    if !(101..=160).contains(&w)
        || w.abs_diff(h) > w / 12
        || x == 0
        || y == 0
        || x + w >= source.width()
        || y + h >= source.height()
    {
        return false;
    }
    // Include the immediate rim. Even a single changed contour, open
    // edge, extra colour or unprocessed pixel invalidates this proof.
    for j in y - 1..=y + h {
        for i in x - 1..=x + w {
            let p = source.get_pixel(i, j).0;
            let c = current.get_pixel(i, j).0;
            if p == [128; 3] {
                if i < x
                    || j < y
                    || i >= x + w
                    || j >= y + h
                    || !matches!(c, [192, 192, 192] | [210, 210, 210])
                    || ![(i - 1, j), (i + 1, j), (i, j - 1), (i, j + 1)]
                        .into_iter()
                        .all(|(a, b)| {
                            matches!(source.get_pixel(a, b).0, [0, 0, 0] | [128, 128, 128])
                        })
                {
                    return false;
                }
            } else if p != c || !matches!(p, [0, 0, 0] | [210, 210, 210]) {
                return false;
            }
        }
    }
    let (sw, sh) = (w as usize, h as usize);
    let mut flood = crate::cv::components::FloodFill::default();
    let mut seen = vec![false; sw * sh];
    let fill = |i: usize, j: usize| source.get_pixel(x + i as u32, y + j as u32).0 == [128; 3];
    let mut found = [false; 4];
    for j in 0..sh {
        for i in 0..sw {
            if seen[j * sw + i] || !fill(i, j) {
                continue;
            }
            let cc = flood.take((sw, sh), (i, j), &mut seen, 1, |a, b, dx, dy| {
                dx.abs() + dy.abs() == 1 && fill(a, b)
            });
            let (a, b, c, d) = cc.bounds;
            let (cw, ch) = (c - a + 1, d - b + 1);
            let (cx, cy) = ((a + c + 1) * 50 / sw, (b + d + 1) * 50 / sh);
            let area = cc.points.len() * 100 / (sw * sh);
            let role = match (cx, cy, area) {
                (42..=58, 38..=55, 1..=4) if cw * 4 <= sw && ch * 4 <= sh => 0,
                (15..=32, 12..=30, 9..=17) => 1,
                (68..=85, 12..=30, 9..=17) => 2,
                (40..=63, 69..=86, 9..=17) => 3,
                _ => return false,
            };
            if found[role]
                || (role != 0 && !(55..=90).contains(&(cc.points.len() * 100 / (cw * ch))))
            {
                return false;
            }
            found[role] = true;
            let mut touches_hub = false;
            for (a, b) in cc.points {
                let (u, v) = (x + a as u32, y + b as u32);
                let tone = if role == 0 { 192 } else { 210 };
                if current.get_pixel(u, v).0 != [tone; 3] {
                    return false;
                }
                touches_hub |= [
                    (u - 1, v - 1),
                    (u + 1, v - 1),
                    (u - 1, v + 1),
                    (u + 1, v + 1),
                ]
                .into_iter()
                .any(|(a, b)| current.get_pixel(a, b).0 == [192; 3]);
            }
            if role != 0 && !touches_hub {
                return false;
            }
        }
    }
    found.into_iter().all(|part| part)
}

pub(super) fn composite(source: &RgbImage, current: &RgbImage, bounds: [u32; 4]) -> bool {
    let [x, y, w, h] = bounds;
    if valve(source, current, bounds)
        || finished_surface(source, current, bounds)
        || finished_fan(source, current, bounds)
    {
        return true;
    }
    if w > 300 || h > 64 || w < 2 * h {
        return false;
    }
    let pixel = |i, j| source.get_pixel(x + i, y + j).0;
    if !(0..h).all(|j| (0..w).all(|i| current.get_pixel(x + i, y + j).0 == pixel(i, j))) {
        return false;
    }
    // Low-amplitude bands in a compressed light canvas have no ink.
    if h <= 12
        && w >= 10 * h
        && (0..h).all(|j| {
            (0..w).all(|i| {
                let c = pixel(i, j);
                px_sat(c) <= 4 && (184..=196).contains(&luma(c))
            })
        })
    {
        return true;
    }
    // Faint, closed override badge below an alarm field. Preserve the
    // neutral lettering and the rule, including their anti-aliased edges.
    if h < 20 || w > 4 * h || y < 8 {
        return false;
    }
    let ink = |i, j| luma(pixel(i, j)) < 174;
    (1..=8).any(|pad| {
        (0..w)
            .filter(|&i| px_sat(source.get_pixel(x + i, y - pad).0) > 50)
            .count()
            * 4
            >= w as usize * 3
    }) && (h * 3 / 4..h).any(|j| (0..w).filter(|&i| ink(i, j)).count() * 3 >= w as usize * 2)
        && (0..h).all(|j| (0..w).all(|i| luma(pixel(i, j)) >= 148 && px_sat(pixel(i, j)) <= 32))
        && (0..w / 5).any(|i| (0..h).filter(|&j| ink(i, j)).count() * 2 >= h as usize)
        && (w - w / 5..w).any(|i| (0..h).filter(|&j| ink(i, j)).count() * 2 >= h as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn arrow_needs_complementary_steps_unchanged_ink_and_white_tip() {
        let mut source = RgbImage::from_pixel(200, 40, Rgb([192; 3]));
        for y in 10..16 {
            for x in 20..180 {
                let tone = if y < 13 && (24..27).contains(&x) {
                    255
                } else if y >= 13 && x < 24 {
                    192
                } else {
                    95
                };
                source.put_pixel(x, y, Rgb([tone; 3]));
            }
        }
        let area = [20, 10, 160, 6];
        assert!(arrow(&source, &source, area));
        let mut changed = source.clone();
        changed.put_pixel(94, 10, Rgb([192; 3]));
        assert!(!arrow(&source, &changed, area));
        assert!(!arrow(&changed, &changed, area));
        source.put_pixel(25, 11, Rgb([192; 3]));
        assert!(!arrow(&source, &source, area));
    }

    #[test]
    fn a_plain_panel_or_unconnected_wings_do_not_prove_a_valve() {
        use imageproc::drawing::draw_line_segment_mut;
        let mut image = RgbImage::from_pixel(150, 150, Rgb([192; 3]));
        let area = [10, 10, 110, 125];
        let ink = Rgb([70; 3]);
        for x in [18., 112.] {
            draw_line_segment_mut(&mut image, (x, 66.), (x, 126.), ink);
        }
        assert!(!composite(&image, &image, area));
        for x in [18., 112.] {
            for y in [66., 126.] {
                draw_line_segment_mut(&mut image, (x, y), (65., 96.), ink);
            }
        }
        assert!(!composite(&image, &image, area));
        draw_line_segment_mut(&mut image, (65., 32.), (65., 96.), ink);
        assert!(composite(&image, &image, area));
        let empty = RgbImage::from_pixel(150, 150, Rgb([192; 3]));
        assert!(!composite(&image, &empty, area));
    }
}

#[cfg(test)]
mod retained_tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn three_blades_need_a_distinct_hub_and_complete_unchanged_outlines() {
        let mut src = RgbImage::from_pixel(140, 140, Rgb([210; 3]));
        let mut dst = src.clone();
        let bounds = [10, 10, 120, 120];
        // Three clipped lobes touch the hub only by diagonal corners.
        for j in 0..120u32 {
            for i in 0..120u32 {
                let u = i.min(119 - i);
                let upper = u < 50 && j < 46 && u + j >= 20 && u <= j + 30 && j <= u + 32;
                let lower = j >= 66 && (38..88).contains(&i) && i + j >= 136;
                let hub = (50..70).contains(&i) && (46..66).contains(&j);
                if !(upper || lower || hub) {
                    continue;
                }
                let (x, y) = (i + 10, j + 10);
                for (a, b) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
                    if src.get_pixel(a, b).0 != [128; 3] {
                        src.put_pixel(a, b, Rgb([0; 3]));
                        dst.put_pixel(a, b, Rgb([0; 3]));
                    }
                }
                src.put_pixel(x, y, Rgb([128; 3]));
                dst.put_pixel(x, y, Rgb([if hub { 192 } else { 210 }; 3]));
            }
        }
        assert!(finished_fan(&src, &dst, bounds));
        let mask = GrayImage::new(140, 140);
        let report = super::super::controller::visit_page(&src, &dst, &mask, false, |_| {
            panic!("Fan reached the model")
        })
        .unwrap();
        assert_eq!(report.static_symbols, vec![bounds]);
        for (x, y, tone) in [(35, 35, 128), (35, 35, 192), (70, 65, 210), (9, 35, 210)] {
            let mut damaged = dst.clone();
            damaged.put_pixel(x, y, Rgb([tone; 3]));
            assert!(!finished_fan(&src, &damaged, bounds));
            assert!(
                super::super::controller::visit_page(&src, &damaged, &mask, false, |_| Ok(()))
                    .is_err()
            );
        }
        let mut open = src.clone();
        open.put_pixel(9, 35, Rgb([210; 3]));
        dst.put_pixel(9, 35, Rgb([210; 3]));
        assert!(!finished_fan(&open, &dst, bounds));
    }

    #[test]
    fn solid_circles_and_rectangles_remain_oversized_fills() {
        for circle in [false, true] {
            let mut src = RgbImage::from_pixel(150, 150, Rgb([210; 3]));
            let mut dst = src.clone();
            for y in 0..150u32 {
                for x in 0..150u32 {
                    let (dx, dy) = (x.abs_diff(75), y.abs_diff(75));
                    let dist = if circle {
                        dx * dx + dy * dy
                    } else {
                        dx.max(dy).pow(2)
                    };
                    if dist <= 60 * 60 {
                        src.put_pixel(x, y, Rgb([128; 3]));
                        dst.put_pixel(x, y, Rgb([if dist <= 10 * 10 { 192 } else { 210 }; 3]));
                    } else if dist <= 63 * 63 {
                        src.put_pixel(x, y, Rgb([0; 3]));
                        dst.put_pixel(x, y, Rgb([0; 3]));
                    }
                }
            }
            let mask = GrayImage::new(150, 150);
            for current in [&src, &dst] {
                assert!(!finished_fan(&src, current, [15, 15, 121, 121]));
                assert!(
                    super::super::controller::visit_page(&src, current, &mask, false, |_| Ok(()))
                        .is_err()
                );
            }
        }
    }

    #[test]
    fn every_pixel_of_a_previous_surface_must_be_accounted_for() {
        let mut src = RgbImage::from_pixel(180, 120, Rgb([221; 3]));
        let mut dst = src.clone();
        let area = [20, 30, 110, 55];
        for y in 30..85 {
            for x in 20..130 {
                src.put_pixel(x, y, Rgb([128; 3]));
                dst.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        assert!(!finished_surface(&src, &src, area));
        assert!(finished_surface(&src, &dst, area));
        dst.put_pixel(80, 48, Rgb([128; 3]));
        assert!(!finished_surface(&src, &dst, area));
        src.put_pixel(80, 48, Rgb([0; 3]));
        assert!(!finished_surface(&src, &dst, area));
        dst.put_pixel(80, 48, Rgb([0; 3]));
        assert!(finished_surface(&src, &dst, area));
    }
    #[test]
    fn grid_requires_distinct_bands_and_unchanged_ink() {
        let mut src = RgbImage::from_pixel(180, 80, Rgb([160; 3]));
        let area = [20, 30, 130, 8];
        assert!(!retained_rule(&src, &src, area));
        for y in 30..34 {
            for x in 20..150 {
                src.put_pixel(x, y, Rgb([134; 3]));
            }
        }
        assert!(retained_rule(&src, &src, area));
        let mut dst = src.clone();
        dst.put_pixel(70, 36, Rgb([192; 3]));
        assert!(!retained_rule(&src, &dst, area));
    }
}
