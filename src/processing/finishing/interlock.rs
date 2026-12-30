//! Retain the two interlock letters beside a shutdown valve. The support
//! and its seal belong to their own classifiers and are never repainted here.
use super::*;
use crate::domain_profile::shutdown_prefix;

fn adjacent_valve(page: &Page, rect: BoxN, w: u32, h: u32) -> bool {
    let (x, y, r, b) = rect.to_pixel_rect(w, h);
    let g = b - y;
    let mut seal = false;
    let mut valve = false;
    for a in &page.regions {
        let Some(local) = a.rect.clipped_local(page.crop) else {
            continue;
        };
        if (a.manual || a.review_choice.is_some() || a.kind != Kind::Label) && local.iou(rect) > 0.
        {
            return false;
        }
        if a.manual || a.confidence.unwrap_or_default() < 0.9 {
            continue;
        }
        let (l, t, u, d) = local.to_pixel_rect(w, h);
        if a.kind == Kind::Interlock
            && crate::safety::semantic_kind(&a.text) == Some(Kind::Interlock)
            && r <= l
            && l - r <= 4 * g
            && (t + d).abs_diff(y + b) <= 2 * g
            && (g..=4 * g).contains(&(u - l))
        {
            seal = true;
        }
        if a.kind == Kind::Tag
            && d <= y
            && y - t <= 3 * g
            && x <= l
            && l <= r + g
            && u >= r + g
            && crate::ocr::normalize_tag(&a.text)
                .is_some_and(|s| s.split('-').next().is_some_and(shutdown_prefix))
        {
            valve = true;
        }
    }
    seal && valve
}

pub(super) fn neutralize(
    src: &RgbImage,
    out: &mut RgbImage,
    guard: &GrayImage,
    page: &Page,
    rect: BoxN,
) {
    let (w, h) = src.dimensions();
    let (x, y, r, b) = rect.to_pixel_rect(w, h);
    let g = b - y;
    if !(16..=80).contains(&g)
        || !(g / 2..=g * 3 / 2).contains(&(r - x))
        || x < 2
        || y < 2
        || r + 2 > w
        || b + 2 > h
        || !adjacent_valve(page, rect, w, h)
    {
        return;
    }
    let bg = src.get_pixel(x - 2, y - 2).0;
    if bg != [bg[0]; 3] || !(180..=235).contains(&bg[0]) {
        return;
    }
    let mut ink = Vec::new();
    let (mut top, mut bottom) = (b, y);
    for j in y - 2..b + 2 {
        for i in x - 2..r + 2 {
            let p @ [red, green, blue] = src.get_pixel(i, j).0;
            if p == bg {
                continue;
            }
            // A red glyph composited on a gray plane has identical green
            // and blue samples. Their value is precisely the coverage of
            // the same glyph drawn in black over that plane.
            let plane = u32::from(bg[0]);
            if !(x..r).contains(&i)
                || !(y..b).contains(&j)
                || guard.get_pixel(i, j)[0] != 0
                || out.get_pixel(i, j).0 != p
                || green != blue
                || red <= bg[0]
                || green >= bg[0]
                || ((255 - u32::from(red)) * plane).abs_diff((255 - plane) * u32::from(green))
                    > 2 * plane
            {
                return;
            }
            top = top.min(j);
            bottom = bottom.max(j + 1);
            ink.push((i, j, green));
        }
    }
    if top >= bottom || (bottom - top) * 3 < g * 2 {
        return;
    }
    // Two separated straight stems. The right stem extends to the right
    // only at its foot. A red frame, warning square or dot fails the proof.
    let stroke = |i, j| src.get_pixel(i, j).0 != bg;
    let Some(left) = (x..r).find(|&i| stroke(i, top)) else {
        return;
    };
    let Some(gap) = (left..r).find(|&i| !stroke(i, top)) else {
        return;
    };
    let Some(second) = (gap..r).find(|&i| stroke(i, top)) else {
        return;
    };
    let Some(end) = (second..r).find(|&i| !stroke(i, top)) else {
        return;
    };
    let Some(last) = (end..r).rev().find(|&i| stroke(i, bottom - 1)) else {
        return;
    };
    let Some(base) = (top..bottom).find(|&j| stroke(last, j)) else {
        return;
    };
    let height = bottom - top;
    if !(2..=height / 3).contains(&(gap - left))
        || !(2..=height / 3).contains(&(end - second))
        || second - gap > height / 3
        || last + 1 - end < height / 4
        || bottom - base > height / 4
        || !(top..bottom).all(|j| {
            (x..r).all(|i| {
                stroke(i, j)
                    == ((left..gap).contains(&i)
                        || (second..end).contains(&i)
                        || (j >= base && (end..=last).contains(&i)))
            })
        })
    {
        return;
    }
    for (i, j, v) in ink {
        out.put_pixel(i, j, Rgb([v; 3]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Region, ReviewChoice, Source};

    fn fixture() -> (RgbImage, Page, GrayImage) {
        let mut src = RgbImage::from_pixel(512, 256, Rgb([192; 3]));
        for y in 103..136 {
            for x in 136..169 {
                let p = match x {
                    136..140 => [234, 66, 66],
                    140..143 => [240, 44, 44],
                    146..149 => [255, 0, 0],
                    149..153 => [220, 108, 108],
                    _ if x >= 153 && y >= 133 => [255, 0, 0],
                    _ => continue,
                };
                src.put_pixel(x, y, Rgb(p));
            }
        }
        for x in 0..512 {
            src.put_pixel(x, 148, Rgb([95; 3]));
        }
        src.put_pixel(201, 104, Rgb([255, 0, 0]));
        let mut page = Page::new(0, "valve".into(), Source::Image("unused".into()));
        for (kind, text, x, y, w, h) in [
            (Kind::Label, "IL", 130, 96, 43, 45),
            (Kind::Tag, "SDV-101-11", 180, 30, 240, 34),
            (Kind::Interlock, "PSD", 260, 80, 88, 34),
        ] {
            page.regions.push(Region {
                uid: crate::model::new_region_id(),
                text: text.into(),
                kind,
                rect: BoxN {
                    x: x as f32 / 512.,
                    y: y as f32 / 256.,
                    w: w as f32 / 512.,
                    h: h as f32 / 256.,
                },
                remove: false,
                removal_requested: false,
                manual: false,
                confidence: Some(0.99),
                independently_confirmed: false,
                numeric_only: false,
                number_bbox: None,
                review_choice: None,
            });
        }
        (src, page, GrayImage::new(512, 256))
    }

    #[test]
    fn interlock_letters_keep_their_coverage_and_every_other_pixel() {
        let (src, page, mask) = fixture();
        let mut out = src.clone();
        let settings = Settings {
            remove_dynamic_status: true,
            remove_colored_borders: true,
            ..Default::default()
        };
        apply(&src, &mut out, &mask, &page, &settings);
        let mut count = 0;
        for (x, y, p) in src.enumerate_pixels() {
            if (136..169).contains(&x) && (103..136).contains(&y) && p.0[0] > 192 {
                assert_eq!(out.get_pixel(x, y).0, [p.0[1]; 3]);
                count += 1;
            } else {
                assert_eq!(out.get_pixel(x, y), p);
            }
        }
        assert_eq!(count, 2 * 7 * 33 + 16 * 3);
    }

    #[test]
    fn interlock_letters_reject_unproven_and_protected_marks() {
        for variant in 0..11 {
            let (mut src, mut page, mut mask) = fixture();
            let mut settings = Settings {
                remove_dynamic_status: true,
                remove_colored_borders: true,
                ..Default::default()
            };
            match variant {
                0 => page.regions.truncate(2),
                1 => page.regions[1].text = "PI-101-11".into(),
                2 => page.regions[0].choose(ReviewChoice::Keep),
                3 => page.regions[0].review_choice = Some(ReviewChoice::Pending),
                4 => page.regions[0].confidence = Some(0.92),
                5 => mask.put_pixel(136, 120, image::Luma([255])),
                6 => src.put_pixel(145, 118, Rgb([255, 0, 0])),
                7 => src.put_pixel(151, 121, Rgb([95; 3])),
                8 => src.put_pixel(167, 133, Rgb([192; 3])),
                9 => settings.remove_dynamic_status = false,
                _ => settings.remove_colored_borders = false,
            }
            let mut out = src.clone();
            apply(&src, &mut out, &mask, &page, &settings);
            assert_eq!(out, src, "negative {variant}");
        }
    }

    #[test]
    #[ignore = "Requires a private source crop, previous inspection and expected label count"]
    fn native_interlock_lettering_preserves_the_exact_source_support() {
        let root = std::path::PathBuf::from(std::env::var_os("HMI_TEST_IL_CASE").unwrap());
        let expected: usize = std::env::var("HMI_TEST_IL_COUNT").unwrap().parse().unwrap();
        let source = image::open(root.join("original-crop.png"))
            .unwrap()
            .to_rgb8();
        let session: serde_json::Value =
            serde_json::from_slice(&std::fs::read(root.join("review-session.pivision")).unwrap())
                .unwrap();
        let item = &session["pages"][0];
        let mut page = Page::new(0, "source".into(), Source::Image("unused".into()));
        page.crop = serde_json::from_value(item["crop"].clone()).unwrap();
        page.regions = serde_json::from_value(item["regions"].clone()).unwrap();
        let settings = Settings {
            remove_dynamic_status: true,
            remove_colored_borders: true,
            ..Default::default()
        };
        let mut mask = GrayImage::new(source.width(), source.height());
        crate::safety::mark_final_protection(
            &mut mask,
            &crate::safety::capture(&source, &page),
            &settings,
        );
        let mut output = source.clone();
        let mut count = 0;
        let mut red = 0;
        let mut total = 0;
        for r in page.regions.iter().filter(|r| {
            r.kind == Kind::Label
                && r.text.trim() == "IL"
                && r.confidence.is_some_and(|v| v >= 0.95)
        }) {
            let Some(rect) = r.rect.clipped_local(page.crop) else {
                continue;
            };
            neutralize(&source, &mut output, &mask, &page, rect);
            let (x, y, u, d) = rect.to_pixel_rect(source.width(), source.height());
            let mut pixels = 0;
            for j in y..d {
                for i in x..u {
                    let p = source.get_pixel(i, j).0;
                    if p[0] > p[1] {
                        assert_eq!(output.get_pixel(i, j).0, [p[1]; 3]);
                        pixels += 1;
                        red += usize::from(crate::cv::is_red(p));
                    }
                }
            }
            if pixels > 0 {
                count += 1;
                total += pixels;
            }
        }
        assert_eq!(count, expected);
        let changed = output
            .pixels()
            .zip(source.pixels())
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(changed, total);
        eprintln!(
            "confirmed labels={count}, source coverage={total}, QA red={red}, changed outside=0"
        );
    }
}
