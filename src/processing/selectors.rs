//! Remove the filled state of paired level-selector boxes, never their frames or labels.
use super::*;

pub(super) fn neutralize(image: &mut RgbImage, page: &Page) {
    neutralize_mode_buttons(image, page);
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

fn neutralize_mode_buttons(image: &mut RgbImage, page: &Page) {
    let (w, h) = image.dimensions();
    let mut candidates = page
        .regions
        .iter()
        .filter(|r| {
            r.confidence.unwrap_or(0.) >= 0.85
                && matches!(
                    r.text.trim().to_ascii_uppercase().as_str(),
                    "AUTO" | "MANUAL"
                )
        })
        .filter_map(|r| Some((r, r.rect.clipped_local(page.crop)?)))
        .peekable();
    if candidates.peek().is_none() {
        return;
    }
    let background = dominant(image);
    let modes: Vec<_> = candidates
        .filter_map(|(r, rect)| {
            let (a, b, c, d) = rect.to_pixel_rect(w, h);
            crate::experion_theme::control_frame(
                image,
                (a as usize, b as usize, c as usize, d as usize),
                background,
            )
            .map(|frame| {
                (
                    r.text.trim().to_ascii_uppercase(),
                    frame,
                    (a as usize, b as usize, c as usize, d as usize),
                )
            })
        })
        .collect();
    if modes.len() < 2 {
        return;
    }
    let source = candidate_snapshot(image);
    for (text, (a, b, c, d), letters) in &modes {
        let height = d - b;
        if height < 8
            || c - a > height * 8
            || !modes.iter().any(|(other, (x, y, z, e), _)| {
                text != other
                    && b.abs_diff(*y) <= height / 3
                    && height.abs_diff(e - y) <= height / 3
                    && ((*x >= *c && x - c <= height * 2) || (*a >= *z && a - z <= height * 2))
            })
        {
            continue;
        }
        let rect = BoxN {
            x: *a as f32 / w as f32,
            y: *b as f32 / h as f32,
            w: (c - a) as f32 / w as f32,
            h: height as f32 / h as f32,
        };
        if page.regions.iter().any(|r| {
            (r.kind == Kind::Protect || r.manual && !r.remove)
                && r.rect
                    .clipped_local(page.crop)
                    .is_some_and(|r| r.iou(rect) > 0.)
        }) {
            continue;
        }
        // Native Experion bevels can be six pixels wide. Sampling their edge
        // mistakes the bevel shade for the button surface and only changes a
        // small plaque behind the letters. Sample beyond that bevel instead.
        let inset = (height / 6).clamp(2, 24);
        let samples: Vec<_> = (*b + inset..*d - inset)
            .flat_map(|y| [*a + inset, *c - inset - 1].map(move |x| (x, y)))
            .map(|(x, y)| source.get_pixel(x as u32, y as u32).0)
            .filter(|p| px_sat(*p) < 16)
            .collect();
        let fill = median_rgb_of(&samples, background);
        let lum = luma(fill);
        if !(45..160).contains(&lum) {
            continue;
        }
        let light = fills::light_surface(
            &source,
            (*a as u32, *b as u32, *c as u32, *d as u32),
            background,
        );
        let letter_pad = ((letters.3 - letters.1) / 6).max(1);
        for y in *b + 1..*d - 1 {
            for x in *a + 1..*c - 1 {
                let p = source.get_pixel(x as u32, y as u32).0;
                if px_sat(p) > 18 {
                    continue;
                }
                let value = luma(p);
                if value.abs_diff(lum) <= 14 {
                    image.put_pixel(x as u32, y as u32, Rgb(light));
                } else if value > lum + 14
                    && x >= letters.0.saturating_sub(letter_pad)
                    && x < letters.2 + letter_pad
                    && y >= letters.1.saturating_sub(letter_pad)
                    && y < letters.3 + letter_pad
                {
                    let alpha = f32::from(value.saturating_sub(lum)) / f32::from(255 - lum);
                    image.put_pixel(
                        x as u32,
                        y as u32,
                        Rgb(light.map(|c| (f32::from(c) * (1. - alpha)).round() as u8)),
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_thick_bevel_is_not_mistaken_for_the_manual_button_fill() {
        let mut image = RgbImage::from_pixel(1000, 300, Rgb([192; 3]));
        for (a, c, fill) in [(20, 376, 173), (389, 748, 105)] {
            for y in 50..140 {
                for x in a..c {
                    let value = if x == a || x == c - 1 || y == 50 || y == 139 {
                        26
                    } else if x < a + 7 || x >= c - 7 || !(57..133).contains(&y) {
                        78
                    } else {
                        fill
                    };
                    image.put_pixel(x, y, Rgb([value; 3]));
                }
            }
        }
        for y in 85..111 {
            for x in 500..505 {
                image.put_pixel(x, y, Rgb([255; 3]));
            }
        }
        let original = image.clone();
        let mut page = Page::new(
            0,
            "beveled selectors".into(),
            crate::model::Source::Image("unused".into()),
        );
        for (text, a, b, width, height) in [
            ("AUTO", 128., 73., 125., 48.),
            ("MANUAL", 472., 79., 173., 36.),
        ] {
            page.regions.push(crate::model::Region {
                uid: crate::model::new_region_id(),
                kind: Kind::Label,
                text: text.into(),
                rect: BoxN {
                    x: a / 1000.,
                    y: b / 300.,
                    w: width / 1000.,
                    h: height / 300.,
                },
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.99),
                independently_confirmed: false,
                removal_requested: false,
                review_choice: None,
            });
        }
        CANDIDATE_SNAPSHOTS.set(0);
        neutralize_mode_buttons(&mut image, &page);
        assert_eq!(CANDIDATE_SNAPSHOTS.get(), 1);
        for (x, y) in [(400, 90), (737, 90), (450, 60), (450, 130)] {
            assert_eq!(
                image.get_pixel(x, y).0,
                [192; 3],
                "Active fill remains at {x},{y}"
            );
        }
        assert!(luma(image.get_pixel(502, 95).0) < 40);
        for x in 389..748 {
            assert_eq!(image.get_pixel(x, 50), original.get_pixel(x, 50));
        }
        let mut guarded = original.clone();
        page.regions[1].manual = true;
        neutralize_mode_buttons(&mut guarded, &page);
        assert_eq!(guarded, original, "An explicit legacy keep still wins");
    }

    #[test]
    fn paired_auto_manual_buttons_have_light_fill_dark_letters_and_original_frames() {
        let mut image = RgbImage::from_pixel(500, 220, Rgb([192; 3]));
        for (a, fill) in [(70, 192), (230, 102)] {
            for y in 80..122 {
                for x in a..a + 145 {
                    let rim = x == a || x == a + 144 || y == 80 || y == 121;
                    image.put_pixel(x, y, Rgb([if rim { 45 } else { fill }; 3]));
                }
            }
        }
        for y in 92..110 {
            for x in 270..275 {
                image.put_pixel(x, y, Rgb([255; 3]));
            }
        }
        let original = image.clone();
        let mut page = Page::new(
            0,
            "mode selector".into(),
            crate::model::Source::Image("unused".into()),
        );
        for (text, x, width) in [("AUTO", 105., 70.), ("MANUAL", 265., 80.)] {
            page.regions.push(crate::model::Region {
                uid: crate::model::new_region_id(),
                kind: Kind::Label,
                text: text.into(),
                rect: BoxN {
                    x: x / 500.,
                    y: 90. / 220.,
                    w: width / 500.,
                    h: 22. / 220.,
                },
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.99),
                independently_confirmed: false,
                removal_requested: false,
                review_choice: None,
            });
        }
        neutralize_mode_buttons(&mut image, &page);
        assert_eq!(image.get_pixel(250, 100).0, [192; 3]);
        assert_eq!(
            image.get_pixel(232, 82).0,
            [192; 3],
            "No active fill strip remains inside the frame"
        );
        assert!(luma(image.get_pixel(272, 100).0) < 40);
        for x in 230..375 {
            assert_eq!(image.get_pixel(x, 80), original.get_pixel(x, 80));
        }
        let mut unpaired = original.clone();
        page.regions.remove(0);
        neutralize_mode_buttons(&mut unpaired, &page);
        assert_eq!(unpaired, original);
    }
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
