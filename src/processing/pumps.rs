//! Neutralize proven pump fill regions; retain their original raster outlines.
use super::*;
use crate::cv::components::FloodFill;

struct Surface {
    bounds: (usize, usize, usize, usize),
    color: [u8; 3],
    points: Vec<(usize, usize)>,
}

fn inside_ellipse(s: &Surface) -> bool {
    let (a, b, c, d) = s.bounds;
    let (w, h) = ((c - a + 1) as f64, (d - b + 1) as f64);
    s.points.iter().all(|&(x, y)| {
        let dx = (2 * x).abs_diff(a + c) as f64 / w;
        let dy = (2 * y).abs_diff(b + d) as f64 / h;
        dx * dx + dy * dy <= 1.20
    })
}

// Some rasters stretch both rings horizontally. For these pumps require
// two co-centred, similarly stretched ellipses with a hollow outer shell.
// An elongated rectangle, a status cell and an oval next to a circle fail
// the additional proof even if the two bounding boxes are concentric.
fn matching_ovals(outer: &Surface, inner: &Surface) -> bool {
    let (a, b, c, d) = outer.bounds;
    let (l, t, r, bottom) = inner.bounds;
    let (w, h) = (c - a + 1, d - b + 1);
    let (iw, ih) = (r - l + 1, bottom - t + 1);
    w > h
        && iw > ih
        && iw * 3 <= ih * 4
        && (w * ih).abs_diff(h * iw) * 20 <= w * ih
        && (a + c).abs_diff(l + r) <= 4
        && (b + d).abs_diff(t + bottom) <= 4
        && outer.points.len() * 100 <= w * h * 65
        && (65 * iw * ih..=87 * iw * ih).contains(&(inner.points.len() * 100))
}

pub(super) fn neutralize(img: &mut RgbImage, page: &Page, hard: &[BoxN], canvas: [u8; 3]) -> usize {
    let (w, h) = img.dimensions();
    let source = img.clone();
    let mut changed = 0;
    let keep: Vec<_> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Protect || (r.manual && !r.remove))
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .collect();
    for tag in page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Tag && r.confidence.unwrap_or(0.) >= 0.9)
    {
        let prefix = tag
            .text
            .split('-')
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        if crate::model::is_valve_tag(&tag.text.to_ascii_uppercase())
            || !prefix.starts_with('P')
            || [
                "PV", "PI", "PIC", "PDI", "PDIC", "PDIT", "PS", "PSI", "PT", "PIT",
            ]
            .contains(&prefix.as_str())
        {
            continue;
        }
        let Some(r) = tag.rect.clipped_local(page.crop) else {
            continue;
        };
        let glyph = (r.h * h as f32).round().max(6.) as u32;
        let cx = ((r.x + r.w * 0.5) * w as f32) as u32;
        let top = ((r.y + r.h) * h as f32) as u32;
        let x0 = cx.saturating_sub(glyph * 3);
        let x1 = (cx + glyph * 3).min(w);
        let y0 = top;
        let y1 = (top + glyph * 7).min(h);
        let (sw, sh) = ((x1 - x0) as usize, (y1 - y0) as usize);
        if sw < 12 || sh < 12 {
            continue;
        }
        let mut seen = vec![false; sw * sh];
        let mut flood = FloodFill::default();
        let mut surfaces = Vec::new();
        for y in 0..sh {
            for x in 0..sw {
                if seen[y * sw + x] {
                    continue;
                }
                let color = source.get_pixel(x0 + x as u32, y0 + y as u32).0;
                if luma(color) < 75 {
                    continue;
                }
                let cc = flood.take((sw, sh), (x, y), &mut seen, 1, |xx, yy, dx, dy| {
                    dx.abs() + dy.abs() == 1
                        && source
                            .get_pixel(x0 + xx as u32, y0 + yy as u32)
                            .0
                            .iter()
                            .zip(color)
                            .all(|(a, b)| a.abs_diff(b) <= 4)
                });
                let (a, b, c, d) = cc.bounds;
                if a == 0 || b == 0 || c + 1 == sw || d + 1 == sh || cc.points.len() < 8 {
                    continue;
                }
                surfaces.push(Surface {
                    bounds: (a, b, c, d),
                    color,
                    points: cc.points,
                });
            }
        }
        let pair = surfaces.iter().enumerate().find_map(|(i, outer)| {
            let (a, b, c, d) = outer.bounds;
            let (bw, bh) = ((c - a + 1) as u32, (d - b + 1) as u32);
            if bw < glyph * 17 / 10
                || bw > glyph * 55 / 10
                || bw * 100 < bh * 80
                || bw * 3 > bh * 4
                || outer.points.len() * 100 < bw as usize * bh as usize * 35
                || !inside_ellipse(outer)
            {
                return None;
            }
            let center = ((a + c) as f32 * 0.5, (b + d) as f32 * 0.5);
            let inner = surfaces
                .iter()
                .enumerate()
                .find(|(j, v)| {
                    let (l, t, rr, bb) = v.bounds;
                    let (iw, ih) = ((rr - l + 1) as u32, (bb - t + 1) as u32);
                    *j != i
                        && l > a
                        && rr < c
                        && t > b
                        && bb < d
                        && iw * 100 >= bw * 30
                        && iw * 100 <= bw * 65
                        && iw * 100 >= ih * 80
                        && (bw * 100 <= bh * 125 && iw * 100 <= ih * 125
                            || (prefix == "PBE" && matching_ovals(outer, v)))
                        && v.points.len() * 100 >= iw as usize * ih as usize * 35
                        && symbol_catalog::pump_rings(
                            (bw as usize, bh as usize),
                            (iw as usize, ih as usize),
                        )
                        && inside_ellipse(v)
                        && (((l + rr) as f32 * 0.5 - center.0).abs()
                            + ((t + bb) as f32 * 0.5 - center.1).abs())
                            < glyph as f32 * 0.45
                })?
                .0;
            // A pump has a foot below its circular casing. Concentric instrument
            // bubbles alone do not authorize modifying a symbol's fill.
            let foot = (d + 1..(d + glyph as usize).min(sh)).find(|&yy| {
                let contour_limit = luma(outer.color)
                    .min(luma(surfaces[inner].color))
                    .saturating_sub(12);
                let dark = (a.saturating_sub(4)..(c + 5).min(sw))
                    .filter(|&xx| {
                        let p = source.get_pixel(x0 + xx as u32, y0 + yy as u32).0;
                        px_sat(p) <= 24 && luma(p) <= contour_limit
                    })
                    .count();
                dark * 100 >= bw as usize * 75
            })?;
            Some((i, inner, foot))
        });
        let Some((outer, inner, foot)) = pair else {
            continue;
        };
        let (a, b, c, d) = surfaces[outer].bounds;
        let pad = glyph as usize / 3;
        let bounds = (
            a.saturating_sub(pad),
            b.saturating_sub(pad),
            (c + pad).min(sw - 1),
            (foot + 1).min(sh - 1),
        );
        let symbol = BoxN {
            x: (x0 + bounds.0 as u32) as f32 / w as f32,
            y: (y0 + bounds.1 as u32) as f32 / h as f32,
            w: (bounds.2 - bounds.0 + 1) as f32 / w as f32,
            h: (bounds.3 - bounds.1 + 1) as f32 / h as f32,
        };
        if keep.iter().any(|r| r.iou(symbol) > 0.) {
            continue;
        }
        let canvas = fills::light_surface(
            &source,
            (
                x0 + bounds.0 as u32,
                y0 + bounds.1 as u32,
                x0 + bounds.2 as u32 + 1,
                y0 + bounds.3 as u32 + 1,
            ),
            canvas,
        );
        let mut mask = vec![false; sw * sh];
        let mut seeds = std::collections::VecDeque::new();
        let colors = [surfaces[outer].color, surfaces[inner].color];
        // Measure the casing's raster tone at the fill boundary. Gray contours
        // are structural ink too; treating every tone above black as AA erases
        // them when the source is a PDF raster or a scanned drawing.
        let mut edge_tones = [0usize; 256];
        let darkest_fill = colors.iter().map(|c| luma(*c)).min().unwrap();
        for surface in [&surfaces[outer], &surfaces[inner]] {
            for &(x, y) in &surface.points {
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    let (xx, yy) = (x as i32 + dx, y as i32 + dy);
                    if xx < 0 || yy < 0 || xx >= sw as i32 || yy >= sh as i32 {
                        continue;
                    }
                    let p = source.get_pixel(x0 + xx as u32, y0 + yy as u32).0;
                    let tone = luma(p);
                    if px_sat(p) <= 20 && tone.saturating_add(8) < darkest_fill {
                        edge_tones[tone as usize] += 1;
                    }
                }
            }
        }
        let edge = edge_tones
            .iter()
            .enumerate()
            .max_by_key(|(_, count)| **count)
            .filter(|(_, count)| **count > 0)
            .map_or(0, |(tone, _)| tone as u8);
        for surface in &surfaces {
            let (l, t, rr, bb) = surface.bounds;
            if l < bounds.0
                || t < bounds.1
                || rr > bounds.2
                || bb > bounds.3
                || !colors.iter().any(|color| {
                    surface
                        .color
                        .iter()
                        .zip(color)
                        .all(|(a, b)| a.abs_diff(*b) <= 6)
                })
            {
                continue;
            }
            for &(x, y) in &surface.points {
                mask[y * sw + x] = true;
                seeds.push_back((x, y));
            }
        }
        // Expand only toward the interior AA of the selected fill. A black
        // contour separates this flood from the external canvas and pipe AA.
        while let Some((x, y)) = seeds.pop_front() {
            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                let nx = x as i32 + dx;
                let ny = y as i32 + dy;
                if nx < bounds.0 as i32
                    || ny < bounds.1 as i32
                    || nx > bounds.2 as i32
                    || ny > bounds.3 as i32
                {
                    continue;
                }
                let (xx, yy) = (nx as usize, ny as usize);
                if mask[yy * sw + xx] {
                    continue;
                }
                let p = source.get_pixel(x0 + xx as u32, y0 + yy as u32).0;
                if luma(p) > edge.saturating_add(4)
                    && colors
                        .iter()
                        .any(|c| p.iter().zip(c).all(|(a, b)| *a <= b.saturating_add(4)))
                {
                    mask[yy * sw + xx] = true;
                    seeds.push_back((xx, yy));
                }
            }
        }
        for y in bounds.1..=bounds.3 {
            for x in bounds.0..=bounds.2 {
                if !mask[y * sw + x] {
                    continue;
                }
                let (gx, gy) = (x0 + x as u32, y0 + y as u32);
                if px_protected(gx as usize, gy as usize, w as usize, h as usize, hard, &[]) {
                    continue;
                }
                let p = source.get_pixel(gx, gy).0;
                let color = *colors
                    .iter()
                    .min_by_key(|c| {
                        p.iter()
                            .zip(c.iter())
                            .map(|(a, b)| a.abs_diff(*b) as u32)
                            .sum::<u32>()
                    })
                    .unwrap();
                if color.iter().zip(canvas).all(|(a, b)| a.abs_diff(b) <= 4) {
                    continue;
                }
                let next = std::array::from_fn(|i| {
                    let coverage = (p[i].saturating_sub(edge) as f32
                        / color[i].saturating_sub(edge).max(1) as f32)
                        .clamp(0., 1.);
                    (edge as f32 + canvas[i].saturating_sub(edge) as f32 * coverage).round() as u8
                });
                if next != p {
                    img.put_pixel(gx, gy, Rgb(next));
                    changed += 1;
                }
            }
        }
        let _ = d;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stretched_pump_requires_matching_ellipses_and_a_foot() {
        use imageproc::drawing::{draw_filled_ellipse_mut, draw_line_segment_mut};
        let mut page = Page::new(
            0,
            "pumps".into(),
            crate::model::Source::Image("test.png".into()),
        );
        page.regions.push(crate::model::Region {
            text: "PBE-203A".into(),
            rect: BoxN {
                x: 0.3,
                y: 0.04,
                w: 0.4,
                h: 0.12,
            },
            kind: Kind::Tag,
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        });
        for (iw, dx, foot, accept) in [
            (24, 0, true, true),
            (19, 0, true, false),
            (24, 5, true, false),
            (24, 0, false, false),
        ] {
            let mut image = RgbImage::from_pixel(250, 250, Rgb([192; 3]));
            for (x, w, h, ink) in [
                (125, 51, 41, 0),
                (125, 48, 37, 128),
                (125 + dx, iw + 3, 22, 0),
                (125 + dx, iw, 19, 128),
            ] {
                draw_filled_ellipse_mut(&mut image, (x, 110), w, h, Rgb([ink; 3]));
            }
            if foot {
                draw_line_segment_mut(&mut image, (77., 160.), (173., 160.), Rgb([0; 3]));
            }
            let source = image.clone();
            let count = neutralize(&mut image, &page, &[], [192; 3]);
            assert_eq!(count > 0, accept);
            for (x, y, p) in source.enumerate_pixels() {
                let want = if accept && p.0 == [128; 3] {
                    [192; 3]
                } else {
                    p.0
                };
                assert_eq!(image.get_pixel(x, y).0, want);
            }
        }
    }

    #[test]
    fn concentric_squares_over_a_grid_line_are_not_a_pump() {
        let mut image = RgbImage::from_pixel(240, 200, Rgb([192; 3]));
        for y in 50u32..=128 {
            for x in 81u32..=159 {
                let radius = x.abs_diff(120u32).max(y.abs_diff(89u32));
                image.put_pixel(
                    x,
                    y,
                    Rgb([if matches!(radius, 15..=17 | 38..=39) {
                        0
                    } else {
                        128
                    }; 3]),
                );
            }
        }
        for x in 0..240 {
            image.put_pixel(x, 138, Rgb([0; 3]));
        }
        let original = image.clone();
        let mut page = Page::new(
            0,
            "panel".into(),
            crate::model::Source::Image("unused.png".into()),
        );
        page.regions.push(
            serde_json::from_value(serde_json::json!({
                "kind":"Tag","text":"PBE-1234A","confidence":0.99,
                "rect":{"x":0.3,"y":0.05,"w":0.4,"h":0.1}
            }))
            .unwrap(),
        );
        assert_eq!(neutralize(&mut image, &page, &[], [192; 3]), 0);
        assert_eq!(image, original);
    }

    #[test]
    fn concentric_pump_fills_change_without_redrawing_black_contours() {
        for edge in [0, 100] {
            use imageproc::drawing::{draw_filled_circle_mut, draw_polygon_mut};
            use imageproc::point::Point;
            let mut img = RgbImage::from_pixel(400, 250, Rgb([192; 3]));
            for (cx, color) in [(100, 128), (280, 192)] {
                draw_polygon_mut(
                    &mut img,
                    &[
                        Point::new(cx - 40, 148),
                        Point::new(cx + 40, 148),
                        Point::new(cx + 25, 124),
                        Point::new(cx - 25, 124),
                    ],
                    Rgb([edge; 3]),
                );
                draw_polygon_mut(
                    &mut img,
                    &[
                        Point::new(cx - 35, 145),
                        Point::new(cx + 35, 145),
                        Point::new(cx + 22, 127),
                        Point::new(cx - 22, 127),
                    ],
                    Rgb([color; 3]),
                );
                for (radius, v) in [(40, edge), (37, color), (18, edge), (15, color)] {
                    draw_filled_circle_mut(&mut img, (cx, 100), radius, Rgb([v; 3]));
                }
            }
            let source = img.clone();
            let mut page = Page::new(
                0,
                "pumps".into(),
                crate::model::Source::Image("synthetic.png".into()),
            );
            for (cx, name) in [(100, "PBE-101A"), (280, "PBE-101B")] {
                page.regions.push(crate::model::Region {
                    text: name.into(),
                    rect: BoxN {
                        x: (cx - 30) as f32 / 400.,
                        y: 20. / 250.,
                        w: 60. / 400.,
                        h: 20. / 250.,
                    },
                    kind: Kind::Tag,
                    manual: false,
                    remove: false,
                    numeric_only: false,
                    number_bbox: None,
                    confidence: Some(0.99),
                    independently_confirmed: true,
                    uid: crate::model::new_region_id(),
                    removal_requested: false,
                    review_choice: None,
                });
            }
            assert!(neutralize(&mut img, &page, &[], [192; 3]) > 100);
            assert_eq!(img.get_pixel(100, 100).0, [192; 3]);
            assert_eq!(img.get_pixel(125, 100).0, [192; 3]);
            // The separate, closed foot is fill too. Its gray interior cannot
            // count as the dark base and truncate the symbol's search bounds.
            for (x, y, p) in source.enumerate_pixels() {
                if x < 160 && p.0 == [128; 3] {
                    assert_eq!(img.get_pixel(x, y).0, [192; 3], "fill {x},{y}");
                }
            }
            for (x, y, p) in source.enumerate_pixels() {
                if p.0 == [edge; 3] {
                    assert_eq!(img.get_pixel(x, y), p, "outline {x},{y}");
                }
            }
            let protected = BoxN {
                x: 0.15,
                y: 0.2,
                w: 0.25,
                h: 0.45,
            };
            let mut kept = source.clone();
            neutralize(&mut kept, &page, &[protected], [192; 3]);
            assert_eq!(kept.get_pixel(100, 100), source.get_pixel(100, 100));
        }
    }
}
