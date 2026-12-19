//! Remove the filled state of paired level-selector boxes, never their frames or labels.
use super::*;

pub(super) fn neutralize(image: &mut RgbImage, page: &Page) {
    let (w, h) = image.dimensions();
    let background = dominant(image);
    let lum = luma(background);
    if lum < 140 {
        return;
    }
    let mut headers = Vec::new();
    for region in &page.regions {
        let text = region.text.to_ascii_uppercase();
        if text.contains("LEVEL") && text.contains("CONTROL") && text.contains("SELECT") {
            if let Some(rect) = region.rect.clipped_local(page.crop) {
                headers.push(rect);
            }
        }
    }
    for header in headers {
        let (_, hy, _, hy1) = header.to_pixel_rect(w, h);
        let height = (hy1 - hy).max(5);
        let x0 = ((header.x - header.w * 0.5).max(0.) * w as f32) as u32;
        let x1 = ((header.x + header.w * 1.5).min(1.) * w as f32) as u32;
        let y0 = hy1;
        let y1 = (hy1 + height * 9).min(h);
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let cw = (x1 - x0) as usize;
        let ch = (y1 - y0) as usize;
        let mut visited = vec![false; cw * ch];
        let mut flood = crate::cv::components::FloodFill::default();
        let mut boxes = Vec::new();
        let ink = |x: usize, y: usize| {
            let p = image.get_pixel(x0 + x as u32, y0 + y as u32).0;
            px_sat(p) < 20 && luma(p) >= 65 && luma(p).saturating_add(18) < lum
        };
        for y in 0..ch {
            for x in 0..cw {
                if visited[y * cw + x] || !ink(x, y) {
                    continue;
                }
                let component = flood.take((cw, ch), (x, y), &mut visited, 1, |nx, ny, _, _| {
                    ink(nx, ny)
                });
                let (bx, by, ex, ey) = component.bounds;
                let bw = ex - bx + 1;
                let bh = ey - by + 1;
                if bw < height as usize * 3 / 4
                    || bh < height as usize * 3 / 4
                    || bw > height as usize * 3
                    || bh > height as usize * 3
                    || bw.max(bh) * 4 > bw.min(bh) * 5
                    || bw < 5
                    || bh < 5
                {
                    continue;
                }
                let rect = BoxN {
                    x: (x0 + bx as u32) as f32 / w as f32,
                    y: (y0 + by as u32) as f32 / h as f32,
                    w: bw as f32 / w as f32,
                    h: bh as f32 / h as f32,
                };
                if page.regions.iter().any(|r| {
                    r.rect
                        .clipped_local(page.crop)
                        .is_some_and(|rbox| rbox.iou(rect) > 0.)
                        && (r.kind == Kind::Protect
                            || (r.manual && !r.remove)
                            || r.text.chars().any(char::is_alphanumeric))
                }) {
                    continue;
                }
                let edge = |horizontal: bool, fixed: usize, start: usize, end: usize| {
                    (start..=end)
                        .filter(|&n| {
                            if horizontal {
                                ink(n, fixed)
                            } else {
                                ink(fixed, n)
                            }
                        })
                        .count()
                        * 5
                        >= (end - start + 1) * 4
                };
                if !edge(true, by, bx, ex)
                    || !edge(true, ey, bx, ex)
                    || !edge(false, bx, by, ey)
                    || !edge(false, ex, by, ey)
                {
                    continue;
                }
                let filled = component.points.len() * 4 >= bw * bh * 3;
                boxes.push((bx, by, ex, ey, filled));
            }
        }
        for &(bx, by, ex, ey, filled) in &boxes {
            if !filled {
                continue;
            }
            let matched_empty = boxes.iter().find(|&&(ox, oy, oe, of, other_filled)| {
                !other_filled
                    && bx.abs_diff(ox) <= (ex - bx + 1) / 4
                    && (ex - bx).abs_diff(oe - ox) <= (ex - bx + 1) / 4
                    && (ey - by).abs_diff(of - oy) <= (ey - by + 1) / 4
                    && by.abs_diff(oy) <= (ey - by + 1) * 6
            });
            let Some(&(ox, oy, oe, of, _)) = matched_empty else {
                continue;
            };
            let mut surface = Vec::new();
            for y in oy + 1..of {
                for x in ox + 1..oe {
                    surface.push(image.get_pixel(x0 + x as u32, y0 + y as u32).0);
                }
            }
            if surface.is_empty() {
                continue;
            }
            let surface: [u8; 3] = std::array::from_fn(|c| {
                surface.sort_unstable_by_key(|p| p[c]);
                surface[surface.len() / 2][c]
            });
            if px_sat(surface) > 18 || luma(surface) < 140 {
                continue;
            }
            let surface = if luma(surface) >= 180 {
                surface
            } else {
                [192; 3]
            };
            // Interior only; the original one-pixel outline and all neighboring ink remain.
            for y in by + 1..ey {
                for x in bx + 1..ex {
                    image.put_pixel(x0 + x as u32, y0 + y as u32, Rgb(surface));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selected_level_indication_is_cleared_only_with_panel_context_and_a_matching_empty_box() {
        let mut original = RgbImage::from_pixel(400, 240, Rgb([192; 3]));
        for y in 70..86 {
            for x in 180..196 {
                original.put_pixel(x, y, Rgb([128; 3]));
            }
        }
        for y in 100..116 {
            for x in 180..196 {
                if x == 180 || x == 195 || y == 100 || y == 115 {
                    original.put_pixel(x, y, Rgb([128; 3]));
                }
            }
        }
        for x in 30..350 {
            original.put_pixel(x, 55, Rgb([70; 3]));
        }
        let mut page = Page::new(
            0,
            "selector".into(),
            crate::model::Source::Image("unused.png".into()),
        );
        page.regions.push(crate::model::Region {
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: false,
            text: "LEVEL CONTROL SELECTOR".into(),
            kind: Kind::Label,
            rect: BoxN {
                x: 0.2,
                y: 0.16,
                w: 0.5,
                h: 0.05,
            },
        });
        let mut out = original.clone();
        neutralize(&mut out, &page);
        assert_eq!(out.get_pixel(187, 77).0, [192; 3]);
        assert_eq!(out.get_pixel(180, 77), original.get_pixel(180, 77));
        for (x, y, p) in original.enumerate_pixels() {
            if !(181..195).contains(&x) || !(71..85).contains(&y) {
                assert_eq!(out.get_pixel(x, y), p);
            }
        }
        page.regions.clear();
        let mut no_context = original.clone();
        neutralize(&mut no_context, &page);
        assert_eq!(no_context, original);
    }
}
