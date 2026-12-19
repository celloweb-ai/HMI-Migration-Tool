//! Red, filled state cells beside recognized pumps are active indications.
//! Neutralize their fill and invert white lettering; preserve all raster geometry.
use super::*;

pub(super) fn neutralize(img: &mut RgbImage, page: &Page) {
    outline_ruto(img, page);
    neutralize_other_cells(img, page);
}

#[derive(Clone, Copy)]
struct ModeBlock {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    pitch_x: u32,
    pitch_y: u32,
}

fn ruto_blocks(img: &RgbImage, page: &Page) -> Vec<ModeBlock> {
    let (w, h) = img.dimensions();
    let protected: Vec<_> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Protect || (r.manual && !r.remove))
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .collect();
    let red = |p: [u8; 3]| {
        p[0] >= 150 && p[0] > p[1].saturating_add(70) && p[0] > p[2].saturating_add(70)
    };
    let mut blocks = Vec::new();
    let mut flood = crate::cv::components::FloodFill::default();
    for tag in page.regions.iter().filter(|r| {
        r.kind == Kind::Tag
            && r.confidence.unwrap_or(0.) >= 0.85
            && ["PBA-", "PBE-", "PAT-", "PBT-", "PBP-", "PBC-"]
                .iter()
                .any(|p| r.text.starts_with(p))
    }) {
        let Some(local) = tag.rect.clipped_local(page.crop) else {
            continue;
        };
        let (tx, ty, ex, ey) = local.to_pixel_rect(w, h);
        let glyph = (ey - ty).max(5);
        let (x0, x1, y0, y1) = (
            tx.saturating_sub(glyph * 3),
            (ex + glyph).min(w),
            ey,
            (ey + glyph * 6).min(h),
        );
        let (cw, ch) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let mut visited = vec![false; cw * ch];
        let mut seeds = Vec::new();
        for y in 0..ch {
            for x in 0..cw {
                if visited[y * cw + x] || !red(img.get_pixel(x0 + x as u32, y0 + y as u32).0) {
                    continue;
                }
                let cc = flood.take((cw, ch), (x, y), &mut visited, 1, |xx, yy, dx, dy| {
                    dx.abs() + dy.abs() == 1 && red(img.get_pixel(x0 + xx as u32, y0 + yy as u32).0)
                });
                let (a, b, c, d) = cc.bounds;
                let (sw, sh) = ((c - a + 1) as u32, (d - b + 1) as u32);
                if sw >= 5
                    && sh >= 5
                    && sw.max(sh) <= glyph * 2
                    && sw * 2 >= sh
                    && sh * 2 >= sw
                    && cc.points.len() * 100 >= (sw * sh) as usize * 60
                {
                    seeds.push((x0 + a as u32, y0 + b as u32, sw, sh));
                }
            }
        }
        'grid: for &(sx, sy, sw, sh) in &seeds {
            let pitches =
                std::iter::once((sw, sh)).chain(seeds.iter().filter_map(|&(x, y, ww, hh)| {
                    let (dx, dy) = (x.abs_diff(sx), y.abs_diff(sy));
                    (ww.abs_diff(sw) <= 2
                        && hh.abs_diff(sh) <= 2
                        && (sw.saturating_sub(2)..=sw + glyph / 3).contains(&dx)
                        && (sh.saturating_sub(2)..=sh + glyph / 3).contains(&dy))
                    .then_some((dx, dy))
                }));
            for (pitch_x, pitch_y) in pitches {
                for row in 0..2 {
                    for col in 0..2 {
                        let (Some(a), Some(b)) =
                            (sx.checked_sub(col * pitch_x), sy.checked_sub(row * pitch_y))
                        else {
                            continue;
                        };
                        if a + pitch_x + sw > w || b + pitch_y + sh > h {
                            continue;
                        }
                        let bounds = BoxN {
                            x: a as f32 / w as f32,
                            y: b as f32 / h as f32,
                            w: (pitch_x + sw) as f32 / w as f32,
                            h: (pitch_y + sh) as f32 / h as f32,
                        };
                        if protected.iter().any(|r| r.iou(bounds) > 0.) {
                            continue;
                        }
                        let aligned = seeds
                            .iter()
                            .filter(|&&(x, y, ww, hh)| {
                                ww.abs_diff(sw) <= 2
                                    && hh.abs_diff(sh) <= 2
                                    && [a, a + pitch_x].iter().any(|&xx| x.abs_diff(xx) <= 2)
                                    && [b, b + pitch_y].iter().any(|&yy| y.abs_diff(yy) <= 2)
                            })
                            .count();
                        if aligned < 2 {
                            continue;
                        }
                        let letter_proof = page.regions.iter().any(|r| {
                            matches!(r.kind, Kind::Label | Kind::Status)
                                && matches!(
                                    r.text.trim(),
                                    "R" | "U" | "T" | "O" | "RU" | "TO" | "R U" | "T O"
                                )
                                && r.confidence.unwrap_or(0.) >= 0.4
                                && r.rect
                                    .clipped_local(page.crop)
                                    .is_some_and(|r| bounds.contains_center(r))
                        });
                        if !letter_proof {
                            continue;
                        }
                        let mut valid = true;
                        for rr in 0..2 {
                            for cc in 0..2 {
                                let (cx, cy) = (a + cc * pitch_x, b + rr * pitch_y);
                                let base = img.get_pixel(cx + 1, cy + 1).0;
                                let light = red(base) || luma(base) < 165;
                                let mut ink = 0;
                                for yy in cy + sh / 6..cy + sh - sh / 6 {
                                    for xx in cx + sw / 6..cx + sw - sw / 6 {
                                        let p = img.get_pixel(xx, yy).0;
                                        let glyph_pixel = if red(base) {
                                            p[1] > base[1].saturating_add(90)
                                                && p[2] > base[2].saturating_add(90)
                                        } else {
                                            px_sat(p) < 25
                                                && if light {
                                                    luma(p) > 205
                                                } else {
                                                    luma(p).saturating_add(35) < luma(base)
                                                }
                                        };
                                        if glyph_pixel {
                                            ink += 1;
                                        }
                                    }
                                }
                                valid &= ink >= 3 && ink * 100 < (sw * sh) as usize * 50;
                            }
                        }
                        if !valid {
                            continue;
                        }
                        if sw.min(sh) < 7 {
                            continue;
                        }
                        blocks.push(ModeBlock {
                            x: a,
                            y: b,
                            width: sw,
                            height: sh,
                            pitch_x,
                            pitch_y,
                        });
                        break 'grid;
                    }
                }
            }
        }
    }
    blocks
}

pub(crate) fn normalize_mode_labels(regions: &mut [crate::model::Region], img: &RgbImage) {
    let mut page = Page::new(
        0,
        "mode context".into(),
        crate::model::Source::Image("unused.png".into()),
    );
    page.regions = regions.to_vec();
    let (w, h) = img.dimensions();
    for block in ruto_blocks(img, &page) {
        for r in regions.iter_mut().filter(|r| {
            !r.manual
                && matches!(
                    r.kind,
                    Kind::Label | Kind::Value | Kind::Status | Kind::Alarm
                )
        }) {
            let text = r.text.trim();
            if text.len() > 3 || !text.chars().all(|c| "RUTOLI01 ".contains(c)) {
                continue;
            }
            let (x, y) = (
                (r.rect.x + r.rect.w * 0.5) * w as f32,
                (r.rect.y + r.rect.h * 0.5) * h as f32,
            );
            if x < block.x as f32
                || y < block.y as f32
                || x >= (block.x + block.pitch_x + block.width) as f32
                || y >= (block.y + block.pitch_y + block.height) as f32
            {
                continue;
            }
            let col = usize::from(x >= (block.x + block.pitch_x) as f32);
            let row = usize::from(y >= (block.y + block.pitch_y) as f32);
            if x >= (block.x + col as u32 * block.pitch_x + block.width) as f32
                || y >= (block.y + row as u32 * block.pitch_y + block.height) as f32
            {
                continue;
            }
            r.kind = Kind::Label;
            r.text = ["R", "U", "T", "O"][row * 2 + col].into();
            r.remove = false;
            r.numeric_only = false;
            r.number_bbox = None;
        }
    }
}

fn outline_ruto(img: &mut RgbImage, page: &Page) {
    use ab_glyph::FontRef;
    use imageproc::drawing::{draw_text_mut, text_size};
    let blocks = ruto_blocks(img, page);
    if blocks.is_empty() {
        return;
    }
    let canvas = dominant(img);
    let font = FontRef::try_from_slice(include_bytes!("../../runtime/models/NotoSans-Regular.ttf"))
        .unwrap();
    for ModeBlock {
        x: a,
        y: b,
        width: sw,
        height: sh,
        pitch_x,
        pitch_y,
    } in blocks
    {
        let canvas = fills::light_surface(img, (a, b, a + pitch_x + sw, b + pitch_y + sh), canvas);
        let inset = (sw / 14).max(1);
        let edge = sw.min(sh).saturating_sub(inset * 2);
        if edge < 5 {
            continue;
        }
        let width = (edge / 18).max(1);
        let gray = Rgb([160; 3]);
        for (i, label) in ["R", "U", "T", "O"].iter().enumerate() {
            let (cx, cy) = (
                a + (i as u32 % 2) * pitch_x + sw / 2,
                b + (i as u32 / 2) * pitch_y + sh / 2,
            );
            for yy in cy - sh / 2..cy - sh / 2 + sh {
                for xx in cx - sw / 2..cx - sw / 2 + sw {
                    img.put_pixel(xx, yy, Rgb(canvas));
                }
            }
            let (left, top) = (cx - edge / 2, cy - edge / 2);
            for yy in top..top + edge {
                for xx in left..left + edge {
                    if xx < left + width
                        || xx >= left + edge - width
                        || yy < top + width
                        || yy >= top + edge - width
                    {
                        img.put_pixel(xx, yy, gray);
                    }
                }
            }
            let size = edge as f32 * 0.9;
            let (tw, th) = text_size(size, &font, label);
            draw_text_mut(
                img,
                gray,
                (cx - tw / 2) as i32,
                (cy - th / 2) as i32,
                size,
                &font,
                label,
            );
        }
    }
}

fn neutralize_other_cells(img: &mut RgbImage, page: &Page) {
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
                let surface = if luma(surface) >= 180 {
                    surface
                } else {
                    [192; 3]
                };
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
    fn ruto_has_four_hollow_gray_squares_and_ocr_zero_or_limit_alias_is_a_mode_letter() {
        use ab_glyph::FontRef;
        use imageproc::drawing::draw_text_mut;
        for (gap_x, gap_y, letter_confidence) in [(0, 0, 0.99), (2, 4, 0.47)] {
            let mut image = RgbImage::from_pixel(480, 240, Rgb([192; 3]));
            let font = FontRef::try_from_slice(include_bytes!(
                "../../runtime/models/NotoSans-Regular.ttf"
            ))
            .unwrap();
            for (i, text) in ["R", "U", "T", "O"].iter().enumerate() {
                let (x, y) = (
                    242 + (i as u32 % 2) * (24 + gap_x),
                    82 + (i as u32 / 2) * (30 + gap_y),
                );
                let fill = match i {
                    0 => [128; 3],
                    1 | 2 => [255, 0, 0],
                    _ => [192; 3],
                };
                for yy in y..y + 30 {
                    for xx in x..x + 24 {
                        image.put_pixel(xx, yy, Rgb(fill));
                    }
                }
                draw_text_mut(
                    &mut image,
                    Rgb(if i == 3 { [20; 3] } else { [255; 3] }),
                    x as i32 + 3,
                    y as i32 + 2,
                    24.,
                    &font,
                    text,
                );
            }
            let original = image.clone();
            let region = |kind, text: &str, rect| crate::model::Region {
                uid: crate::model::new_region_id(),
                kind,
                text: text.into(),
                rect,
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.99),
                independently_confirmed: true,
                removal_requested: false,
                review_choice: None,
            };
            let mut page = Page::new(
                0,
                "modes".into(),
                crate::model::Source::Image("unused.png".into()),
            );
            page.regions.push(region(
                Kind::Tag,
                "PBA-1001",
                BoxN {
                    x: 300. / 480.,
                    y: 45. / 240.,
                    w: 80. / 480.,
                    h: 20. / 240.,
                },
            ));
            page.regions.push(region(
                Kind::Label,
                "U",
                BoxN {
                    x: (269 + gap_x) as f32 / 480.,
                    y: 86. / 240.,
                    w: 15. / 480.,
                    h: 20. / 240.,
                },
            ));
            page.regions.push(region(
                Kind::Alarm,
                "L",
                BoxN {
                    x: (269 + gap_x) as f32 / 480.,
                    y: (116 + gap_y) as f32 / 240.,
                    w: 15. / 480.,
                    h: 20. / 240.,
                },
            ));
            page.regions[1].confidence = Some(letter_confidence);
            normalize_mode_labels(&mut page.regions, &image);
            assert_eq!(page.regions[2].kind, Kind::Label);
            assert_eq!(page.regions[2].text, "O");
            neutralize(&mut image, &page);
            for i in 0..4 {
                let (x, y) = (242 + (i % 2) * (24 + gap_x), 82 + (i / 2) * (30 + gap_y));
                assert_eq!(image.get_pixel(x + 1, y + 4).0, [160; 3]);
                assert_eq!(image.get_pixel(x + 3, y + 6).0, [192; 3]);
                let count = (y..y + 30)
                    .flat_map(|yy| (x..x + 24).map(move |xx| (xx, yy)))
                    .filter(|&(x, y)| image.get_pixel(x, y).0 != [192; 3])
                    .count();
                assert!(
                    count > 30 && count < 24 * 30 / 2,
                    "hollow square, not a filled cell: {count}"
                );
            }
            assert!(!image.pixels().any(|p| crate::cv::is_red(p.0)));
            for y in 0..240 {
                for x in 0..480 {
                    if !(242..290 + gap_x).contains(&x) || !(82..142 + gap_y).contains(&y) {
                        assert_eq!(image.get_pixel(x, y), original.get_pixel(x, y));
                    }
                }
            }
            let mut keep = page.regions[1].clone();
            keep.kind = Kind::Protect;
            keep.rect = BoxN {
                x: 240. / 480.,
                y: 80. / 240.,
                w: 52. / 480.,
                h: 64. / 240.,
            };
            page.regions.push(keep);
            let mut protected = original.clone();
            neutralize(&mut protected, &page);
            assert_eq!(protected, original);
        }
    }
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
