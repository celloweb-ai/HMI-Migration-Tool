//! Restore only the empty face of a sealed numeric overlay. The upper
//! bevel of the instrument can be covered by the overlay itself.
use super::*;
type Bounds = (u32, u32, u32, u32);

// A single right-aligned digit may be narrower than its height. Widen only
// the search for the plate, never the numeric mask. The source has to prove
// a complete pair of rails, a recessed left wall and a blank prefix.
pub(super) fn single_probe(src: &RgbImage, rect: BoxN) -> Option<BoxN> {
    let (w, h) = src.dimensions();
    let (x, y, r, b) = rect.to_pixel_rect(w, h);
    let g = b - y;
    if !(24..=72).contains(&g) || !(g / 2..=g * 5 / 4).contains(&(r - x)) || b + g / 6 >= h {
        return None;
    }
    let probe = BoxN {
        x: x.checked_sub(2 * g)? as f32 / w as f32,
        y: y.checked_sub(g / 6)? as f32 / h as f32,
        w: (r - x + 2 * g) as f32 / w as f32,
        h: (g + 2 * (g / 6)) as f32 / h as f32,
    };
    let bounds @ (l, t, u, d) = crate::ocr::inverse_fields::sealed_bounds(src, probe)?;
    let height = d - t;
    if l < height
        || r.abs_diff(u) > height / 4
        || t >= y
        || d <= b
        || !bevel_at(src, bounds, l - 2)
        || !(l - height / 6..l - 2)
            .any(|i| (t + height / 6..d).all(|j| src.get_pixel(i, j).0 == [150; 3]))
        || (t..d).any(|j| {
            (l..u).any(|i| {
                (!(x..r).contains(&i) || !(y..b).contains(&j)) && src.get_pixel(i, j).0 != [0; 3]
            })
        })
    {
        return None;
    }
    Some(probe)
}

pub(super) fn restore_empty(
    src: &RgbImage,
    dst: &mut RgbImage,
    mask: &image::GrayImage,
    page: &Page,
    rect: BoxN,
    guards: &[Bounds],
    single: bool,
) -> bool {
    let Some(bounds @ (l, t, u, d)) = crate::ocr::inverse_fields::sealed_bounds(src, rect) else {
        return false;
    };
    let h = d - t;
    if !(32..=96).contains(&h)
        || !(3 * h..=6 * h).contains(&(u - l))
        || l < h
        || u + h >= src.width()
    {
        return false;
    }
    let companion = page.regions.iter().any(|r| {
        r.kind == Kind::Unit
            && !r.remove
            && !r.manual
            && crate::numeric::is_known_unit(&r.text)
            && (r.independently_confirmed || r.confidence.unwrap_or_default() >= 0.95)
            && r.rect.clipped_local(page.crop).is_some_and(|q| {
                let (x, y, _, b) = q.to_pixel_rect(src.width(), src.height());
                x >= u && x - u <= h / 3 && (t + d).abs_diff(y + b) <= h / 3
            })
    });
    companion
        && if single {
            restore_at(src, dst, mask, bounds, guards, l - 2)
        } else {
            restore_surface(src, dst, mask, bounds, guards)
        }
}

// Rasterization rounds the two bevels independently. The bottom rail can
// differ from the top by one row. Infer its full height from the adjacent
// shoulders, never from the possibly damaged interior of the readout.
fn bottom_edge(image: &RgbImage, y: u32, left: u32, right: u32, edge: u32) -> Option<u32> {
    if edge == 0 || y + edge + 1 > image.height() {
        return None;
    }
    let depth = |x| {
        (y..(y + edge + 2).min(image.height()))
            .take_while(|&j| image.get_pixel(x, j).0 == [150; 3])
            .count() as u32
    };
    let n = depth(left);
    (n > 0 && n.abs_diff(edge) <= 1 && depth(right) == n).then_some(n)
}

/// A completed bevel must match both shoulders and the bottom rail. Check
/// every pixel, including the former digit counters and the restored seam.
pub(super) fn intact(image: &RgbImage, (l, t, u, d): Bounds) -> bool {
    let h = d.saturating_sub(t);
    if !(32..=96).contains(&h)
        || !(3 * h..=6 * h).contains(&u.saturating_sub(l))
        || l < 2
        || u + 2 >= image.width()
        || d + h / 4 >= image.height()
    {
        return false;
    }
    let row = |j, tone| (l - 2..u + 2).all(|i| image.get_pixel(i, j).0 == [tone; 3]);
    let edge = (t..d).take_while(|&j| row(j, 150)).count() as u32;
    (1..=h / 8).contains(&edge)
        && (t + edge..d + edge).all(|j| (l..u).all(|i| image.get_pixel(i, j).0 == [221; 3]))
        && bottom_edge(image, d + edge, l - 1, u, edge)
            .is_some_and(|depth| (d + edge..d + edge + depth).all(|j| row(j, 150)))
}

pub(super) fn has_bevel(src: &RgbImage, bounds @ (l, t, _, d): Bounds) -> bool {
    bevel_at(src, bounds, l.saturating_sub((d - t) / 6))
}

fn bevel_at(src: &RgbImage, (l, t, u, d): Bounds, shoulder: u32) -> bool {
    let h = d.saturating_sub(t);
    if !(32..=96).contains(&h)
        || !(3 * h..=6 * h).contains(&u.saturating_sub(l))
        || l < h / 6
        || u + 1 >= src.width()
        || d >= src.height()
    {
        return false;
    }
    // Both ends of the bevel must agree. The narrow alarm tab can
    // protrude a few pixels into the unused left side of the readout.
    let pixel = |x, y| src.get_pixel(x, y).0;
    let rail = [150; 3];
    let face = [221; 3];
    let edge = (t..d)
        .take_while(|&j| pixel(shoulder, j) == rail && pixel(u, j) == rail)
        .count() as u32;
    (1..=h / 8).contains(&edge)
        && bottom_edge(src, d + edge, shoulder, u, edge).is_some_and(|depth| {
            (d + edge..d + edge + depth).all(|j| (l..u).all(|x| pixel(x, j) == rail))
        })
        && (t + edge..d + edge).all(|j| pixel(shoulder, j) == face)
        && (l..u).all(|i| pixel(i, d) == face)
        && (t..t + edge).all(|j| pixel(shoulder + 1, j) == rail && pixel(u + 1, j) == rail)
}

fn restore_surface(
    src: &RgbImage,
    dst: &mut RgbImage,
    mask: &image::GrayImage,
    bounds @ (l, t, _, d): Bounds,
    guards: &[Bounds],
) -> bool {
    restore_at(
        src,
        dst,
        mask,
        bounds,
        guards,
        l.saturating_sub((d - t) / 6),
    )
}

fn restore_at(
    src: &RgbImage,
    dst: &mut RgbImage,
    mask: &image::GrayImage,
    bounds @ (l, t, u, d): Bounds,
    guards: &[Bounds],
    shoulder: u32,
) -> bool {
    if !bevel_at(src, bounds, shoulder) {
        return false;
    }
    let h = d - t;
    let pixel = |x, y| src.get_pixel(x, y).0;
    let mut left = l;
    let mut ink = 0;
    for j in t..d {
        for i in l..u {
            if dst.get_pixel(i, j).0 != [0; 3] {
                return false;
            }
            ink += u32::from(luma(pixel(i, j)) > 150);
        }
        let mut x = l;
        while x > shoulder && pixel(x - 1, j) != pixel(shoulder, j) {
            let [r, g, b] = pixel(x - 1, j);
            if !([r, g, b] == [0; 3]
                || r > 175 && g < 105 && b < 105
                || r < 90 && g > 110 && b > 110)
            {
                return false;
            }
            x -= 1;
        }
        if x <= shoulder + 1 || l - x > h / 7 {
            return false;
        }
        left = left.min(x);
    }
    if ink < h
        || guards
            .iter()
            .any(|&(x, y, r, b)| left < r && u > x && t < b && d > y)
        || (t..d).any(|j| (left..u).any(|i| mask.get_pixel(i, j)[0] != 0))
    {
        return false;
    }
    for j in t..d {
        for i in left..u {
            dst.put_pixel(i, j, Rgb(pixel(shoulder, j)));
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rail_depth_is_measured_at_both_shoulders() {
        let bounds = (48, 10, 248, 69);
        for (upper, lower) in [(4, 3), (3, 4), (3, 3)] {
            let mut field = RgbImage::from_pixel(320, 96, Rgb([192; 3]));
            for y in 10..69 + upper + lower {
                let tone = if (10 + upper..69 + upper).contains(&y) {
                    221
                } else {
                    150
                };
                for x in 23..286 {
                    field.put_pixel(x, y, Rgb([tone; 3]));
                }
            }
            assert!(has_bevel(&field, bounds));
            assert!(intact(&field, bounds));
            field.put_pixel(100, 69 + upper + lower - 1, Rgb([192; 3]));
            assert!(!intact(&field, bounds));
            assert!(!has_bevel(&field, bounds));
        }
    }

    #[test]
    fn short_left_shoulder_restores_only_a_proven_empty_digit_plate() {
        let mut src = RgbImage::from_pixel(512, 256, Rgb([192; 3]));
        let bounds = (80, 70, 280, 120);
        for y in 70..126 {
            let rail = !(73..123).contains(&y);
            for x in 77..360 {
                src.put_pixel(x, y, Rgb(if rail { [150; 3] } else { [221; 3] }));
            }
            if !rail {
                src.put_pixel(76, y, Rgb([150; 3]));
            }
        }
        src.put_pixel(291, 92, Rgb([11; 3]));
        let expected = src.clone();
        for y in 70..120 {
            for x in 80..280 {
                src.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        let blank = src.clone();
        for y in 81..109 {
            for x in 252..272 {
                if !(255..269).contains(&x) || !(84..106).contains(&y) {
                    src.put_pixel(x, y, Rgb([221; 3]));
                }
            }
        }
        let digit = BoxN {
            x: 249. / 512.,
            y: 79. / 256.,
            w: 26. / 512.,
            h: 32. / 256.,
        };
        let probe = single_probe(&src, digit).expect("short shoulder");
        assert_eq!(
            crate::ocr::inverse_fields::sealed_bounds(&src, probe),
            Some(bounds)
        );
        let mut page = Page::new(
            0,
            "plate".into(),
            crate::model::Source::Image("unused".into()),
        );
        page.regions.push(crate::model::Region {
            uid: crate::model::new_region_id(),
            text: "kW".into(),
            kind: Kind::Unit,
            rect: BoxN {
                x: 287. / 512.,
                y: 75. / 256.,
                w: 60. / 512.,
                h: 40. / 256.,
            },
            manual: false,
            remove: false,
            review_choice: None,
            removal_requested: false,
            independently_confirmed: true,
            numeric_only: false,
            confidence: Some(0.98),
            number_bbox: None,
        });
        for case in 0..8 {
            let mut unit = page.clone();
            let mut image = src.clone();
            let mut after = blank.clone();
            let mut mask = image::GrayImage::new(512, 256);
            let mut guards = vec![(287, 75, 347, 115)];
            match case {
                1 => image.put_pixel(78, 70, Rgb([192; 3])),
                2 => image.put_pixel(76, 90, Rgb([192; 3])),
                3 => image.put_pixel(110, 90, Rgb([255, 0, 0])),
                4 => after.put_pixel(256, 95, Rgb([65; 3])),
                5 => mask.put_pixel(260, 95, image::Luma([255])),
                6 => guards.push((100, 82, 110, 100)),
                7 => unit.regions.clear(),
                _ => {}
            }
            let prior = after.clone();
            let changed = single_probe(&image, digit).is_some_and(|rect| {
                restore_empty(&image, &mut after, &mask, &unit, rect, &guards, true)
            });
            assert_eq!(changed, case == 0, "case {case}");
            if changed {
                assert_eq!(after, expected);
                assert!(intact(&after, bounds));
            } else {
                assert_eq!(after, prior);
            }
        }
    }

    #[test]
    #[ignore = "requires native inspection of a recessed readout with an engineering unit"]
    fn native_empty_overlay_is_a_defect_until_the_bevel_is_restored() {
        let dir = std::path::PathBuf::from(std::env::var_os("HMI_EMPTY_OVERLAY").unwrap());
        let src = image::open(dir.join("stage-captured-audit.png"))
            .unwrap()
            .into_rgb8();
        let mut dst = image::open(dir.join("stage-after-neutral-fill-v12.png"))
            .unwrap()
            .into_rgb8();
        let data: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("quality.json")).unwrap()).unwrap();
        let g = &data["geometry"]["crop"];
        let size = &data["source_dimensions"];
        let crop = BoxN {
            x: g[0].as_f64().unwrap() as f32 / size[0].as_f64().unwrap() as f32,
            y: g[1].as_f64().unwrap() as f32 / size[1].as_f64().unwrap() as f32,
            w: g[2].as_f64().unwrap() as f32 / size[0].as_f64().unwrap() as f32,
            h: g[3].as_f64().unwrap() as f32 / size[1].as_f64().unwrap() as f32,
        };
        let mut page = Page::new(
            0,
            "field".into(),
            crate::model::Source::Image("unused".into()),
        );
        let rows: Vec<crate::model::Region> =
            serde_json::from_value(data["regions"].clone()).unwrap();
        page.regions = rows
            .into_iter()
            .filter_map(|mut r| {
                r.rect = r.rect.clipped_local(crop)?;
                r.number_bbox = r.number_bbox.and_then(|b| b.clipped_local(crop));
                Some(r)
            })
            .collect();
        crate::processing::numeric_geometry::refine(&src, &mut page);
        let mut mask = image::GrayImage::new(src.width(), src.height());
        for unit in page.regions.iter().filter(|r| r.kind == Kind::Unit) {
            let (x, y, u, d) = unit.rect.to_pixel_rect(src.width(), src.height());
            for j in y..d {
                for i in x..u {
                    mask.put_pixel(i, j, image::Luma([255]));
                }
            }
        }
        let capture = || Reference::capture(&src, &page, 200_000);
        let old = capture().remaining(&dst, page.crop);
        assert!(!old.is_empty(), "blank black overlay passed");
        finish_numbers(
            &src,
            &mut dst,
            &mask,
            &page,
            &Settings::default().operational(),
        );
        let new = capture().remaining(&dst, page.crop);
        assert!(new.is_empty(), "{new:?}");
    }

    #[test]
    fn odd_glyph_height_still_requires_the_complete_inverse_seal() {
        let mut src = RgbImage::from_pixel(400, 240, Rgb([221; 3]));
        let bounds = (65, 96, 298, 155);
        for j in 96..155 {
            for i in 65..298 {
                src.put_pixel(i, j, Rgb([0; 3]));
            }
        }
        let glyph = BoxN {
            x: 154.5 / 400.,
            y: 107.5 / 240.,
            w: 136. / 400.,
            h: 38. / 240.,
        };
        assert_eq!(glyph.to_pixel_rect(400, 240), (154, 107, 291, 146));
        assert_eq!(
            crate::ocr::inverse_fields::sealed_bounds(&src, glyph),
            Some(bounds)
        );
        src.put_pixel(297, 112, Rgb([221; 3]));
        assert!(crate::ocr::inverse_fields::sealed_bounds(&src, glyph).is_none());
    }

    #[test]
    fn restored_bevel_requires_complete_rails_and_every_interior_pixel() {
        let mut img = RgbImage::from_pixel(320, 120, Rgb([221; 3]));
        for y in (20..23).chain(83..86) {
            for x in 18..291 {
                img.put_pixel(x, y, Rgb([150; 3]));
            }
        }
        let b = (43, 20, 275, 80);
        assert!(intact(&img, b));
        for (x, y) in [(46, 20), (260, 63), (53, 84), (42, 22)] {
            let was = *img.get_pixel(x, y);
            img.put_pixel(x, y, Rgb([0; 3]));
            assert!(!intact(&img, b));
            img.put_pixel(x, y, was);
        }
    }
    #[test]
    fn inverse_bevel_requires_a_blank_plate_matching_rails_and_an_unclaimed_interior() {
        let mut src = RgbImage::from_pixel(320, 120, Rgb([221; 3]));
        for y in (20..23).chain(83..86) {
            for x in 18..291 {
                src.put_pixel(x, y, Rgb([150; 3]));
            }
        }
        for y in 20..80 {
            for x in 43..275 {
                src.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        for y in 34..65 {
            for x in 40..43 {
                src.put_pixel(x, y, Rgb([234, 49, 49]));
            }
        }
        let dst = src.clone();
        for y in 38..66 {
            for x in 156..171 {
                src.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        for case in 0..5 {
            let mut mask = image::GrayImage::new(320, 120);
            let mut before = src.clone();
            let mut test = dst.clone();
            let mut protected = vec![(275, 21, 306, 76)];
            match case {
                1 => test.put_pixel(159, 43, Rgb([230; 3])),
                2 => mask.put_pixel(180, 51, image::Luma([255])),
                3 => protected.push((260, 50, 266, 54)),
                4 => before.put_pixel(179, 83, Rgb([0; 3])),
                _ => {}
            }
            let original = test.clone();
            assert_eq!(
                restore_surface(&before, &mut test, &mask, (43, 20, 275, 80), &protected),
                case == 0
            );
            if case != 0 {
                assert_eq!(test, original)
            } else {
                for (x, y, p) in test.enumerate_pixels() {
                    if (40..275).contains(&x) && (20..80).contains(&y) {
                        assert_eq!(p, before.get_pixel(33, y));
                    } else {
                        assert_eq!(p, original.get_pixel(x, y));
                    }
                }
            }
        }
    }
}
