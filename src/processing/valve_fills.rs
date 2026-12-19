//! Empty gray valve bodies/actuators only after finding their paired triangles.
use super::*;

struct Surface {
    bounds: (usize, usize, usize, usize),
    points: Vec<(usize, usize)>,
    color: [u8; 3],
}

fn triangle_surface(surface: &Surface, glyph: usize, points_right: bool) -> bool {
    let (a, b, c, d) = surface.bounds;
    let (width, height) = (c - a + 1, d - b + 1);
    if width * 3 < glyph
        || height * 3 < glyph
        || width > glyph * 2
        || height > glyph * 2
        || surface.points.len() * 100 < width * height * 25
        || surface.points.len() * 100 > width * height * 80
    {
        return false;
    }
    let mut rows = vec![(usize::MAX, 0usize); height];
    for &(x, y) in &surface.points {
        rows[y - b].0 = rows[y - b].0.min(x);
        rows[y - b].1 = rows[y - b].1.max(x);
    }
    let occupied: Vec<_> = rows
        .iter()
        .enumerate()
        .filter(|(_, (left, _))| *left != usize::MAX)
        .collect();
    // Bow-tie triangles have a straight vertical base facing away from their
    // common tip. A disc has similar area and symmetry, but no such base.
    let base_rows = occupied
        .iter()
        .filter(|(_, (left, right))| {
            if points_right {
                *left <= a + 1
            } else {
                *right + 1 >= c
            }
        })
        .count();
    if base_rows * 100 < occupied.len() * 70 {
        return false;
    }
    let edge = (height / 5).max(1);
    let mut middle = (0usize, 0usize);
    let mut ends = (0usize, 0usize);
    for &(row, &(left, right)) in &occupied {
        let count = right - left + 1;
        if row >= height / 3 && row < height - height / 3 {
            middle.0 += count;
            middle.1 += 1;
        } else if row < edge || row + edge >= height {
            ends.0 += count;
            ends.1 += 1;
        }
    }
    middle.1 > 0 && ends.1 > 0 && middle.0 * ends.1 * 10 >= ends.0 * middle.1 * 14
}

// A valve can have one filled half and one already empty half. Require the
// mirrored diagonal and vertical outline, plus a canvas-colored interior, so
// a lone triangle beside a tag is never enough evidence to modify pixels.
fn hollow_partner(
    source: &RgbImage,
    surface: &Surface,
    origin: (u32, u32),
    glyph: usize,
    center: u32,
    points_right: bool,
    canvas: [u8; 3],
) -> bool {
    let (a, b, c, d) = surface.bounds;
    let mut rows = vec![(usize::MAX, 0); d - b + 1];
    for &(x, y) in &surface.points {
        rows[y - b].0 = rows[y - b].0.min(x);
        rows[y - b].1 = rows[y - b].1.max(x);
    }
    let outline = |x: i64, y: i64| {
        (-1..=1).any(|dy| {
            (-1..=1).any(|dx| {
                let (x, y) = (x + dx + i64::from(origin.0), y + dy + i64::from(origin.1));
                if x < 0
                    || y < 0
                    || x >= i64::from(source.width())
                    || y >= i64::from(source.height())
                {
                    return false;
                }
                let p = source.get_pixel(x as u32, y as u32).0;
                px_sat(p) <= 20 && luma(p).saturating_add(16) < luma(surface.color)
            })
        })
    };
    (0..=glyph / 2 + 2).any(|delta| {
        let axis = if points_right {
            (c + delta) as i64
        } else {
            a as i64 - delta as i64
        };
        if (axis + i64::from(origin.0) - i64::from(center)).abs() > glyph as i64 {
            return false;
        }
        let base = 2 * axis
            - if points_right {
                a as i64 - 1
            } else {
                c as i64 + 1
            };
        let (mut count, mut borders, mut empty, mut own_borders, mut filled) = (0, 0, 0, 0, 0);
        for (row, &(left, right)) in rows.iter().enumerate() {
            if left == usize::MAX || right - left < 4 {
                continue;
            }
            let y = (b + row) as i64;
            let diagonal = 2 * axis
                - if points_right {
                    right as i64 + 1
                } else {
                    left as i64 - 1
                };
            let x = (base + diagonal) / 2 + i64::from(origin.0);
            let gy = y + i64::from(origin.1);
            if x < 0 || x >= i64::from(source.width()) || gy < 0 || gy >= i64::from(source.height())
            {
                continue;
            }
            count += 1;
            let own_base = if points_right {
                a as i64 - 1
            } else {
                c as i64 + 1
            };
            let own_diagonal = if points_right {
                right as i64 + 1
            } else {
                left as i64 - 1
            };
            if outline(own_base, y) && outline(own_diagonal, y) {
                own_borders += 1;
            }
            let middle = origin.0 + ((left + right) / 2) as u32;
            if color_dist(source.get_pixel(middle, gy as u32).0, surface.color) <= 8. {
                filled += 1;
            }
            if outline(base, y) && outline(diagonal, y) {
                borders += 1;
            }
            if color_dist(source.get_pixel(x as u32, gy as u32).0, canvas) <= 8. {
                empty += 1;
            }
        }
        count >= (d - b).div_ceil(2)
            && count >= 4
            && borders * 100 >= count * 75
            && own_borders * 100 >= count * 75
            && filled * 100 >= count * 80
            && empty * 100 >= count * 70
    })
}

pub(super) fn neutralize(img: &mut RgbImage, page: &Page) {
    let (w, h) = img.dimensions();
    let source = img.clone();
    let canvas = dominant(&source);
    let keep: Vec<_> = page
        .regions
        .iter()
        .filter(|r| {
            r.kind == Kind::Protect || (r.manual && !r.remove) || crate::safety::is_safety(r)
        })
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .collect();
    let mut flood = crate::cv::components::FloodFill::default();
    for tag in page.regions.iter().filter(|r| {
        r.kind == Kind::Tag
            && r.confidence.unwrap_or(0.) >= 0.9
            && crate::model::is_valve_tag(&r.text.to_ascii_uppercase())
    }) {
        let Some(r) = tag.rect.clipped_local(page.crop) else {
            continue;
        };
        let (tx, ty, ex, ey) = r.to_pixel_rect(w, h);
        let glyph = (ey - ty).max(5);
        let center = (tx + ex) / 2;
        let (x0, x1, y0, y1) = (
            center.saturating_sub(glyph * 3),
            (center + glyph * 3).min(w),
            ey,
            (ey + glyph * 5).min(h),
        );
        let (sw, sh) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let mut seen = vec![false; sw * sh];
        let mut surfaces = Vec::new();
        for y in 0..sh {
            for x in 0..sw {
                if seen[y * sw + x] {
                    continue;
                }
                let color = source.get_pixel(x0 + x as u32, y0 + y as u32).0;
                if px_sat(color) > 14 || !(75..=175).contains(&luma(color)) {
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
                let rect = BoxN {
                    x: (x0 + a as u32) as f32 / w as f32,
                    y: (y0 + b as u32) as f32 / h as f32,
                    w: (c - a + 1) as f32 / w as f32,
                    h: (d - b + 1) as f32 / h as f32,
                };
                if keep.iter().any(|r| r.iou(rect) > 0.) {
                    continue;
                }
                surfaces.push(Surface {
                    bounds: cc.bounds,
                    points: cc.points,
                    color,
                });
            }
        }
        let g = glyph as usize;
        let pair = surfaces.iter().enumerate().find_map(|(i, left)| {
            if !triangle_surface(left, g, true) {
                return None;
            }
            let (a, b, c, d) = left.bounds;
            surfaces
                .iter()
                .enumerate()
                .find(|(j, right)| {
                    let (l, t, rr, bb) = right.bounds;
                    *j != i
                        && triangle_surface(right, g, false)
                        && l > c
                        && (l - c) <= g
                        && ((b + d) / 2).abs_diff((t + bb) / 2) <= g / 3 + 1
                        && (d - b).abs_diff(bb - t) <= g / 3 + 1
                        && (x0 as usize + (a + c + l + rr) / 4).abs_diff(center as usize) <= g
                        && color_dist(left.color, right.color) < 12.
                })
                .map(|(j, _)| (i, j))
        });
        let Some((i, j)) = pair else {
            for surface in &surfaces {
                if [true, false].into_iter().any(|right| {
                    triangle_surface(surface, g, right)
                        && hollow_partner(&source, surface, (x0, y0), g, center, right, canvas)
                }) {
                    let (a, b, c, d) = surface.bounds;
                    let light = fills::light_surface(
                        &source,
                        (
                            x0 + a as u32,
                            y0 + b as u32,
                            x0 + c as u32 + 1,
                            y0 + d as u32 + 1,
                        ),
                        canvas,
                    );
                    for &(x, y) in &surface.points {
                        img.put_pixel(x0 + x as u32, y0 + y as u32, Rgb(light));
                    }
                }
            }
            continue;
        };
        let (left, right) = (&surfaces[i], &surfaces[j]);
        let a = left.bounds.0.min(right.bounds.0);
        let c = left.bounds.2.max(right.bounds.2);
        let top = left.bounds.1.min(right.bounds.1);
        let bottom = left.bounds.3.max(right.bounds.3);
        for surface in &surfaces {
            let (l, t, rr, bb) = surface.bounds;
            if l < a.saturating_sub(g / 2)
                || rr > c + g / 2
                || t < top.saturating_sub(g * 2)
                || bb > bottom + g / 2
                || color_dist(surface.color, left.color) > 12.
            {
                continue;
            }
            // Only enclosed, sufficiently filled shapes; a thin gray contour
            // is structural ink and must not be treated as an interior surface.
            let area = (rr - l + 1) * (bb - t + 1);
            if surface.points.len() * 100 < area * 25 {
                continue;
            }
            let mut edge = 0;
            for &(x, y) in &surface.points {
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    let (xx, yy) = (x as i32 + dx, y as i32 + dy);
                    if xx < 0 || yy < 0 || xx >= sw as i32 || yy >= sh as i32 {
                        continue;
                    }
                    let p = source.get_pixel(x0 + xx as u32, y0 + yy as u32).0;
                    if px_sat(p) < 20 && luma(p).saturating_add(12) < luma(surface.color) {
                        edge += 1;
                    }
                }
            }
            if edge < 4 {
                continue;
            }
            let light = fills::light_surface(
                &source,
                (
                    x0 + l as u32,
                    y0 + t as u32,
                    x0 + rr as u32 + 1,
                    y0 + bb as u32 + 1,
                ),
                canvas,
            );
            for &(x, y) in &surface.points {
                img.put_pixel(x0 + x as u32, y0 + y as u32, Rgb(light));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn half_valve_page_for_audit() -> Page {
        let mut page = Page::new(
            0,
            "half valve".into(),
            crate::model::Source::Image("unused.png".into()),
        );
        page.regions.push(crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Tag,
            text: "SDV-100-01".into(),
            rect: BoxN {
                x: 210. / 480.,
                y: 50. / 240.,
                w: 60. / 480.,
                h: 20. / 240.,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        });
        page
    }

    #[test]
    fn hollow_gray_three_pixel_contour_is_not_a_filled_valve_half() {
        let mut original = RgbImage::from_pixel(480, 240, Rgb([192; 3]));
        for y in 101u32..140 {
            let tip = 239 - y.abs_diff(120);
            for x in 220..=tip {
                let contour = x < 223 || x + 3 > tip;
                original.put_pixel(x, y, Rgb([if contour { 128 } else { 192 }; 3]));
                original.put_pixel(480 - x, y, Rgb([if contour { 40 } else { 192 }; 3]));
            }
        }
        let gray_outline = original.pixels().filter(|p| p.0 == [128; 3]).count();
        assert_eq!(
            gray_outline, 204,
            "The thick structural contour must exercise the old density gate"
        );
        let mut cleaned = original.clone();
        neutralize(&mut cleaned, &half_valve_page_for_audit());
        assert_eq!(
            cleaned, original,
            "Both hollow halves and every contour pixel are static"
        );
    }

    #[test]
    fn a_filled_right_half_is_emptied_without_changing_either_outline_or_pipes() {
        let mut original = RgbImage::from_pixel(480, 240, Rgb([192; 3]));
        for y in 100u32..=140 {
            let tip = 240 - y.abs_diff(120);
            for x in 220..=tip {
                let contour = x == 220 || x == tip;
                original.put_pixel(x, y, Rgb([if contour { 40 } else { 192 }; 3]));
                original.put_pixel(480 - x, y, Rgb([if contour { 40 } else { 128 }; 3]));
            }
        }
        for x in 0..220 {
            original.put_pixel(x, 120, Rgb([40; 3]));
        }
        for x in 261..480 {
            original.put_pixel(x, 120, Rgb([40; 3]));
        }
        let page = half_valve_page_for_audit();
        let mut cleaned = original.clone();
        neutralize(&mut cleaned, &page);
        assert!(original.pixels().filter(|p| p.0 == [128; 3]).count() > 100);
        for (x, y, source) in original.enumerate_pixels() {
            let expected = if source.0 == [128; 3] {
                Rgb([192; 3])
            } else {
                *source
            };
            assert_eq!(
                *cleaned.get_pixel(x, y),
                expected,
                "right half or static contour at {x},{y}"
            );
        }
        for protect in [false, true] {
            let mut guarded = page.clone();
            let mut keep = page.regions[0].clone();
            keep.rect = BoxN {
                x: 239. / 480.,
                y: 95. / 240.,
                w: 24. / 480.,
                h: 50. / 240.,
            };
            if protect {
                keep.kind = Kind::Protect;
            } else {
                keep.kind = Kind::Label;
                keep.choose(crate::model::ReviewChoice::Keep);
            }
            guarded.regions.push(keep);
            let mut kept = original.clone();
            neutralize(&mut kept, &guarded);
            assert_eq!(kept, original, "Keep/Protect wins over the right-half fill");
        }
    }

    #[test]
    fn a_single_filled_half_requires_an_intact_mirrored_valve_and_respects_protection() {
        let mut original = RgbImage::from_pixel(480, 240, Rgb([192; 3]));
        for y in 100u32..=140 {
            let tip = 240 - y.abs_diff(120);
            for x in 220..=tip {
                original.put_pixel(
                    x,
                    y,
                    Rgb(if x == 220 || x == tip {
                        [40; 3]
                    } else {
                        [128; 3]
                    }),
                );
                original.put_pixel(
                    480 - x,
                    y,
                    Rgb(if x == 220 || x == tip {
                        [40; 3]
                    } else {
                        [192; 3]
                    }),
                );
            }
        }
        for x in 0..220 {
            original.put_pixel(x, 120, Rgb([40; 3]));
        }
        for x in 261..480 {
            original.put_pixel(x, 120, Rgb([40; 3]));
        }
        let mut page = Page::new(
            0,
            "one-half".into(),
            crate::model::Source::Image("unused.png".into()),
        );
        page.regions.push(crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Tag,
            text: "SDV-100-01".into(),
            rect: BoxN {
                x: 210. / 480.,
                y: 50. / 240.,
                w: 60. / 480.,
                h: 20. / 240.,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        });
        let mut cleaned = original.clone();
        neutralize(&mut cleaned, &page);
        assert!(original.pixels().any(|p| p.0 == [128; 3]));
        for (a, b) in original.pixels().zip(cleaned.pixels()) {
            assert_eq!(b.0, if a.0 == [128; 3] { [192; 3] } else { a.0 });
        }
        let mut isolated = original.clone();
        for y in 100..=140 {
            for x in 241..=261 {
                isolated.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        let before = isolated.clone();
        neutralize(&mut isolated, &page);
        assert_eq!(isolated, before, "A lone triangle is insufficient evidence");
        let mut protect = page.regions[0].clone();
        protect.kind = Kind::Protect;
        protect.rect = BoxN {
            x: 0.44,
            y: 0.4,
            w: 0.15,
            h: 0.2,
        };
        page.regions.push(protect);
        let mut kept = original.clone();
        neutralize(&mut kept, &page);
        assert_eq!(kept, original);
    }
    #[test]
    fn only_enclosed_valve_fills_are_emptied_while_gray_contours_and_pipes_survive() {
        let mut image = RgbImage::from_pixel(480, 240, Rgb([192; 3]));
        for x in 0..480 {
            image.put_pixel(x, 120, Rgb([80; 3]));
        }
        for y in 100u32..=140 {
            let right = 240 - y.abs_diff(120);
            for x in 220..=right {
                let p = Rgb(if x == 220 || x == right {
                    [80; 3]
                } else {
                    [128; 3]
                });
                image.put_pixel(x, y, p);
                image.put_pixel(480 - x, y, p);
            }
        }
        for y in 81u32..=96 {
            for x in 225u32..=255 {
                let radius = (x.abs_diff(240)).pow(2) + (y.abs_diff(96)).pow(2);
                if radius <= 225 {
                    image.put_pixel(
                        x,
                        y,
                        Rgb(if radius >= 190 || y == 96 {
                            [80; 3]
                        } else {
                            [128; 3]
                        }),
                    );
                }
            }
        }
        let original = image.clone();
        let mut page = Page::new(
            0,
            "valve".into(),
            crate::model::Source::Image("unused.png".into()),
        );
        let tag = crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Tag,
            text: "TV-1001".into(),
            rect: BoxN {
                x: 210. / 480.,
                y: 50. / 240.,
                w: 60. / 480.,
                h: 20. / 240.,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        };
        page.regions.push(tag.clone());
        neutralize(&mut image, &page);
        for (before, after) in original.pixels().zip(image.pixels()) {
            assert_eq!(
                after.0,
                if before.0 == [128; 3] {
                    [192; 3]
                } else {
                    before.0
                }
            );
        }
        let mut keep = tag;
        keep.kind = Kind::Protect;
        keep.rect = BoxN {
            x: 0.44,
            y: 0.3,
            w: 0.15,
            h: 0.35,
        };
        page.regions.push(keep);
        let mut protected = original.clone();
        neutralize(&mut protected, &page);
        assert_eq!(protected, original);
    }

    #[test]
    fn neighboring_discs_do_not_prove_a_valve_triangle_pair() {
        use imageproc::drawing::draw_filled_circle_mut;
        let mut image = RgbImage::from_pixel(480, 240, Rgb([192; 3]));
        for center in [225, 255] {
            draw_filled_circle_mut(&mut image, (center, 120), 10, Rgb([0; 3]));
            draw_filled_circle_mut(&mut image, (center, 120), 9, Rgb([128; 3]));
        }
        let original = image.clone();
        let mut page = Page::new(
            0,
            "discs".into(),
            crate::model::Source::Image("unused.png".into()),
        );
        page.regions.push(crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Tag,
            text: "TV-1001".into(),
            rect: BoxN {
                x: 210. / 480.,
                y: 50. / 240.,
                w: 60. / 480.,
                h: 20. / 240.,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        });
        neutralize(&mut image, &page);
        assert_eq!(image, original);
    }
}
