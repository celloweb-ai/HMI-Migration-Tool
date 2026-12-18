//! Empty gray valve bodies/actuators only after finding their paired triangles.
use super::*;

struct Surface {
    bounds: (usize, usize, usize, usize),
    points: Vec<(usize, usize)>,
    color: [u8; 3],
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
        let triangle = |s: &Surface| {
            let (a, b, c, d) = s.bounds;
            let (bw, bh) = (c - a + 1, d - b + 1);
            bw * 3 >= g
                && bh * 3 >= g
                && bw <= g * 2
                && bh <= g * 2
                && s.points.len() * 100 >= bw * bh * 25
                && s.points.len() * 100 <= bw * bh * 80
        };
        let pair = surfaces.iter().enumerate().find_map(|(i, left)| {
            if !triangle(left) {
                return None;
            }
            let (a, b, c, d) = left.bounds;
            surfaces
                .iter()
                .enumerate()
                .find(|(j, right)| {
                    let (l, t, rr, bb) = right.bounds;
                    *j != i
                        && triangle(right)
                        && l > c
                        && (l - c) <= g
                        && ((b + d) / 2).abs_diff((t + bb) / 2) <= g / 3 + 1
                        && (d - b).abs_diff(bb - t) <= g / 3 + 1
                        && (x0 as usize + (a + c + l + rr) / 4).abs_diff(center as usize) <= g
                        && color_dist(left.color, right.color) < 12.
                })
                .map(|(j, _)| (i, j))
        });
        let Some((i, j)) = pair else { continue };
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
            for &(x, y) in &surface.points {
                img.put_pixel(x0 + x as u32, y0 + y as u32, Rgb(canvas));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
}
