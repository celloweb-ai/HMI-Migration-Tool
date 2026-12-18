//! Red, filled state cells beside recognized pumps are active indications.
//! Neutralize their fill and invert white lettering; preserve all raster geometry.
use super::*;

pub(super) fn neutralize(img: &mut RgbImage, page: &Page) {
    let (w, h) = img.dimensions();
    let protected: Vec<_> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Protect || (r.manual && !r.remove))
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .collect();
    for tag in page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Tag && r.confidence.unwrap_or(0.) >= 0.85)
    {
        let prefix = tag
            .text
            .split('-')
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        if !["PBA", "PBE", "PAT", "PBT", "PBP", "PBC"].contains(&prefix.as_str()) {
            continue;
        }
        let Some(r) = tag.rect.clipped_local(page.crop) else {
            continue;
        };
        let glyph = (r.h * h as f32).ceil().max(5.) as u32;
        let (tx, ty, ex, ey) = r.to_pixel_rect(w, h);
        let x0 = tx.saturating_sub(glyph * 3);
        let x1 = (ex + glyph).min(w);
        let y0 = ey.min(h);
        let y1 = (ty + glyph * 7).min(h);
        let (cw, ch) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let mut visited = vec![false; cw * ch];
        let mut flood = crate::cv::components::FloodFill::default();
        let red = |p: [u8; 3]| {
            p[0] >= 150 && p[0] > p[1].saturating_add(70) && p[0] > p[2].saturating_add(70)
        };
        for y in 0..ch {
            for x in 0..cw {
                if visited[y * cw + x] || !red(img.get_pixel(x0 + x as u32, y0 + y as u32).0) {
                    continue;
                }
                let cc = flood.take((cw, ch), (x, y), &mut visited, 1, |xx, yy, dx, dy| {
                    dx.abs() + dy.abs() == 1 && red(img.get_pixel(x0 + xx as u32, y0 + yy as u32).0)
                });
                let (a, b, c, d) = cc.bounds;
                let (bw, bh) = (c - a + 1, d - b + 1);
                if bw < 4
                    || bh < 4
                    || bw.max(bh) > glyph as usize * 2
                    || bw * 2 < bh
                    || bh * 2 < bw
                    || cc.points.len() * 3 < bw * bh
                {
                    continue;
                }
                let bounds = BoxN {
                    x: (x0 + a as u32) as f32 / w as f32,
                    y: (y0 + b as u32) as f32 / h as f32,
                    w: bw as f32 / w as f32,
                    h: bh as f32 / h as f32,
                };
                if protected.iter().any(|r| r.iou(bounds) > 0.) {
                    continue;
                }
                let white = (b..=d)
                    .flat_map(|yy| (a..=c).map(move |xx| (xx, yy)))
                    .filter(|&(xx, yy)| {
                        let p = img.get_pixel(x0 + xx as u32, y0 + yy as u32).0;
                        px_sat(p) < 20 && luma(p) > 225
                    })
                    .count();
                if white < 2 || white * 40 < bw * bh {
                    continue;
                }
                let mut samples = Vec::new();
                for yy in b.saturating_sub(2)..=(d + 2).min(ch - 1) {
                    for xx in a.saturating_sub(2)..=(c + 2).min(cw - 1) {
                        if xx >= a && xx <= c && yy >= b && yy <= d {
                            continue;
                        }
                        let p = img.get_pixel(x0 + xx as u32, y0 + yy as u32).0;
                        if px_sat(p) < 15 && luma(p) >= 160 {
                            samples.push(p);
                        }
                    }
                }
                if samples.is_empty() {
                    continue;
                }
                let surface = median_rgb_of(&samples, [192; 3]);
                // The low red-fill channels encode the coverage of the white glyph.
                let fill = img
                    .get_pixel(x0 + cc.points[0].0 as u32, y0 + cc.points[0].1 as u32)
                    .0;
                for yy in b..=d {
                    for xx in a..=c {
                        let p = img.get_pixel(x0 + xx as u32, y0 + yy as u32).0;
                        if !red(p) && !(px_sat(p) < 25 && luma(p) > 180) {
                            continue;
                        }
                        let alpha = ((p[1].saturating_sub(fill[1]) as f32
                            / (255 - fill[1]).max(1) as f32
                            + p[2].saturating_sub(fill[2]) as f32 / (255 - fill[2]).max(1) as f32)
                            * 0.5)
                            .clamp(0., 1.);
                        img.put_pixel(
                            x0 + xx as u32,
                            y0 + yy as u32,
                            Rgb(surface
                                .map(|v| (v as f32 + (32. - v as f32) * alpha).round() as u8)),
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pump_states_lose_their_red_fill_but_keep_letters_and_manual_protection() {
        let mut img = RgbImage::from_pixel(400, 240, Rgb([192; 3]));
        for (a, b) in [(160, 110), (145, 125)] {
            for y in b..b + 14 {
                for x in a..a + 14 {
                    img.put_pixel(x, y, Rgb([255, 0, 0]));
                }
            }
            for y in b + 3..b + 10 {
                img.put_pixel(a + 5, y, Rgb([255; 3]));
            }
        }
        let mut page = Page::new(
            0,
            "pump".into(),
            crate::model::Source::Image("unused".into()),
        );
        page.regions.push(crate::model::Region {
            text: "PBA-1001A".into(),
            kind: Kind::Tag,
            rect: BoxN {
                x: 0.45,
                y: 0.35,
                w: 0.15,
                h: 0.06,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(1.),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        });
        let original = img.clone();
        neutralize(&mut img, &page);
        assert_eq!(img.get_pixel(160, 110).0, [192; 3]);
        assert_eq!(img.get_pixel(165, 115).0, [32; 3]);
        assert!(!img.pixels().any(|p| crate::cv::is_red(p.0)));
        let mut keep = page.regions[0].clone();
        keep.kind = Kind::Protect;
        keep.rect = BoxN {
            x: 0.35,
            y: 0.44,
            w: 0.1,
            h: 0.15,
        };
        page.regions.push(keep);
        let mut kept = original.clone();
        neutralize(&mut kept, &page);
        assert_eq!(kept, original);
    }
}
