//! A rasterized red annunciator can produce a false zero. Prove the badge
//! independently of that OCR proposal so that cleanup and QA see exactly
//! the same icon after refinement. Never touch the actual reading or unit.
use super::valve_alarms::Icon;
use crate::{
    model::{BoxN, Kind, Region, ReviewChoice},
    pixel_ops::{luma, px_sat},
};
use image::RgbImage;

fn shadow(r: &Region, b: BoxN, crop: BoxN) -> bool {
    r.kind == Kind::Value
        && r.text.trim() == "0"
        && !r.manual
        && r.confidence.is_some_and(|c| c < 0.90)
        && matches!(r.review_choice, None | Some(ReviewChoice::Remove))
        && r.rect.clipped_local(crop).is_some_and(|p| {
            b.iou(p) > 0.55
                && p.x >= b.x - 0.025 * b.w
                && p.y >= b.y - 0.025 * b.h
                && p.x + p.w <= b.x + 1.025 * b.w
                && p.y + p.h <= b.y + 1.025 * b.h
        })
}

type Rect = (u32, u32, u32, u32);
fn badge(img: &RgbImage, bad: Rect, number: Rect, unit: Rect) -> Option<Icon> {
    let (w, h) = img.dimensions();
    let (bx, by, _, bb) = bad;
    let (nx, _, nr, _) = number;
    let g = bb - by;
    let cy = (bb + by) / 2;
    let cx = (nx + nr) / 2;
    let magenta = |x, y| {
        let [r, g, b] = img.get_pixel(x, y).0;
        r.min(b) > 155 && r.min(b) > g.saturating_add(105)
    };
    if cy < g || cy + g >= h {
        return None;
    }
    let left = (nx.saturating_sub(5 * g)..nx)
        .rev()
        .find(|&x| magenta(x, cy))?;
    let right = (unit.2..(bx + g / 3).min(w)).find(|&x| magenta(x, cy))?;
    let top = (cy - g..cy).rev().find(|&y| magenta(cx, y))?;
    let bottom = (cy..=cy + g).find(|&y| magenta(cx, y))?;
    if !(5 * g..=9 * g).contains(&(right - left))
        || !(g..=2 * g).contains(&(bottom - top))
        || !(2 * g..=4 * g).contains(&(nx - left))
        || right >= bx
        || left < 3
        || top < 3
        || bottom + 3 >= h
        || right + 3 >= w
    {
        return None;
    }
    for y in [top, bottom] {
        if !(left + g / 3..right - g / 3).all(|i| (y - 2..=y + 2).any(|j| magenta(i, j))) {
            return None;
        }
    }
    for x in [left, right] {
        if !(top + g / 3..bottom - g / 3).all(|j| (x - 2..=x + 2).any(|i| magenta(i, j))) {
            return None;
        }
    }

    // Red-channel contrast survives the blended black/red pixels of the
    // compressed icon better than a test for an exact neutral black.
    let (a, t) = (left + 4, top + 4);
    let size = ((nx - g / 4 - a) as usize, (bottom - 4 - t) as usize);
    let dark = |x: usize, y: usize| img.get_pixel(a + x as u32, t + y as u32)[0] < 155;
    let mut visited = vec![false; size.0 * size.1];
    let mut flood = crate::cv::components::FloodFill::default();
    let mut cc = Vec::new();
    for y in 0..size.1 {
        for x in 0..size.0 {
            if visited[y * size.0 + x] || !dark(x, y) {
                continue;
            }
            let part = flood.take(size, (x, y), &mut visited, 1, |i, j, _, _| dark(i, j));
            if part.points.len() >= 3 {
                cc.push(part);
            }
            if cc.len() > 2 {
                return None;
            }
        }
    }
    let [rim, mark] = cc.as_slice() else {
        return None;
    };
    let (l, u, r, d) = rim.bounds;
    let side = r - l + 1;
    let (x, y, s, v) = mark.bounds;
    if side.abs_diff(d - u + 1) > 4
        || !(g as usize * 2 / 3..=g as usize * 6 / 5).contains(&side)
        || l < 4
        || u < 4
        || r + 4 >= size.0
        || d + 4 >= size.1
        || x <= l + side / 4
        || s >= r - side / 4
        || y < u + side / 8
        || v > d - side / 7
        || (x + s).abs_diff(l + r) > side / 5
        || (s - x + 1) * 3 > side
        || !(side * 2 / 5..=side * 2 / 3).contains(&(v - y + 1))
        || mark.points.len() * 2 < (v - y + 1) * (s - x + 1)
    {
        return None;
    }
    if !(u + side / 4..d - side / 4)
        .all(|j| (0..4).any(|n| dark(l + n, j)) && (0..4).any(|n| dark(r - n, j)))
        || !(l + side / 4..r - side / 4)
            .all(|i| (0..4).any(|n| dark(i, u + n)) && (0..4).any(|n| dark(i, d - n)))
    {
        return None;
    }
    let (x0, y0, x1, y1) = (
        a + l as u32 - 3,
        t + u as u32 - 3,
        a + r as u32 + 4,
        t + d as u32 + 4,
    );
    let mut red = 0usize;
    let mut pixels = Vec::new();
    for j in y0 - 1..=y1 {
        for i in x0 - 1..=x1 {
            let p = img.get_pixel(i, j).0;
            if i < x0 || i == x1 || j < y0 || j == y1 {
                if p[0] < 170 || p[1].min(p[2]) < 145 {
                    return None;
                }
            } else {
                if p[2] > p[1].saturating_add(50) || p[1] > p[0].saturating_add(45) {
                    return None;
                }
                red += usize::from(crate::cv::is_red(p));
                pixels.push((i, j));
            }
        }
    }
    if red * 5 < side * (d - u + 1) * 2 || x1 + g / 2 >= nx {
        return None;
    }
    let mut samples = Vec::new();
    for j in y0 + 4..y1 - 4 {
        for i in x1 + 4..nx - 4 {
            let p = img.get_pixel(i, j).0;
            if px_sat(p) > 30 || !(185..=240).contains(&luma(p)) {
                return None;
            }
            samples.push(luma(p));
        }
    }
    let mid = samples.len() / 2;
    let background = [*samples.select_nth_unstable(mid).1; 3];
    let bounds = BoxN {
        x: x0 as f32 / w as f32,
        y: y0 as f32 / h as f32,
        w: (x1 - x0) as f32 / w as f32,
        h: (y1 - y0) as f32 / h as f32,
    };
    Some(Icon {
        pixels,
        bounds,
        background,
    })
}

pub(super) fn detect(img: &RgbImage, rows: &[Region], crop: BoxN) -> Vec<Icon> {
    let (w, h) = img.dimensions();
    let mut icons = Vec::new();
    let local = |r: &Region| r.rect.clipped_local(crop).map(|b| b.to_pixel_rect(w, h));
    for r in rows.iter().filter(|r| {
        r.kind == Kind::Status
            && !r.manual
            && r.text.trim() == "BAD"
            && r.confidence.is_some_and(|c| c >= 0.95)
            && !matches!(
                r.review_choice,
                Some(ReviewChoice::Keep | ReviewChoice::Pending)
            )
    }) {
        let Some(bad) = local(r) else { continue };
        let g = bad.3 - bad.1;
        if !(32..=82).contains(&g) {
            continue;
        }
        let aligned = |rect: Rect| (rect.1 + rect.3).abs_diff(bad.1 + bad.3) < g / 2;
        let mut units = rows
            .iter()
            .filter(|r| {
                r.kind == Kind::Unit && !r.manual && r.confidence.is_some_and(|c| c >= 0.95)
            })
            .filter_map(local)
            .filter(|&u| aligned(u) && u.2 < bad.0 && bad.0 - u.2 <= g * 2);
        let Some(unit) = units.next() else { continue };
        if units.next().is_some() {
            continue;
        }
        let mut values = rows
            .iter()
            .filter(|v| {
                v.kind == Kind::Value
                    && !v.manual
                    && v.independently_confirmed
                    && v.confidence.is_some_and(|c| c >= 0.98)
                    && crate::numeric::parse_numeric_reading(&v.text).is_some()
            })
            .filter_map(local)
            .filter(|&n| aligned(n) && n.2 <= unit.0 + 2 && n.2 + g / 2 >= unit.0 && n.2 < unit.2);
        let Some(number) = values.next() else {
            continue;
        };
        if values.next().is_some() {
            continue;
        }
        let Some(icon) = badge(img, bad, number, unit) else {
            continue;
        };
        if rows.iter().any(|r| {
            r.rect
                .clipped_local(crop)
                .is_some_and(|p| p.iou(icon.bounds) > 0.)
                && !shadow(r, icon.bounds, crop)
        }) {
            continue;
        }
        icons.push(icon);
    }
    icons
}

// A compressed warning can also be embedded at the left end of a PV.
// The low-confidence OCR proposal alone is never proof of an icon. Require
// a separate numeric value and unit, the same wall/gap/mark as rendering,
// and no competing OCR evidence or explicit decision over the icon.
fn inset_shadow(img: &RgbImage, rows: &[Region], zero: &Region) -> bool {
    if zero.kind != Kind::Value
        || zero.text.trim() != "0"
        || zero.manual
        || zero.review_choice.is_some()
        || zero.independently_confirmed
        || !zero.confidence.is_some_and(|c| c < 0.90)
    {
        return false;
    }
    let (w, h) = img.dimensions();
    let (x, y, r, b) = zero.rect.to_pixel_rect(w, h);
    let g = b - y;
    if !(24..=80).contains(&g) || (r - x).abs_diff(g) > g / 5 {
        return false;
    }
    let aligned = |r: &Region| {
        let p = r.rect.to_pixel_rect(w, h);
        (!r.manual
            && r.confidence.is_some_and(|c| c >= 0.95)
            && (p.1 + p.3).abs_diff(y + b) <= g / 2)
            .then_some(p)
    };
    let mut values = rows
        .iter()
        .filter(|v| {
            v.kind == Kind::Value
                && v.independently_confirmed
                && !matches!(
                    v.review_choice,
                    Some(ReviewChoice::Keep | ReviewChoice::Pending)
                )
                && crate::numeric::parse_numeric_reading(&v.text).is_some()
        })
        .filter_map(aligned)
        .filter(|v| (r + g / 2..=r + 4 * g).contains(&v.0));
    let Some(number) = values.next() else {
        return false;
    };
    if values.next().is_some()
        || rows
            .iter()
            .filter(|u| u.kind == Kind::Unit)
            .filter_map(aligned)
            .filter(|u| u.0 + 2 >= number.2 && u.0 <= number.2 + g / 2)
            .count()
            != 1
    {
        return false;
    }
    let field = [x.saturating_sub(g / 2), y, number.0, b].map(|n| n as usize);
    let Some([l, t, right, bottom]) = super::valve_alarms::compressed_inset(img, field) else {
        return false;
    };
    let bounds = BoxN {
        x: (l - 2) as f32 / w as f32,
        y: (t - 1) as f32 / h as f32,
        w: (right + 4 - l) as f32 / w as f32,
        h: (bottom + 3 - t) as f32 / h as f32,
    };
    shadow(zero, bounds, BoxN::default())
        && !rows
            .iter()
            .any(|other| !std::ptr::eq(other, zero) && other.rect.iou(bounds) > 0.)
}

pub(crate) fn retire_icon_zeros(img: &RgbImage, rows: &mut Vec<Region>) {
    if !rows.iter().any(|r| {
        r.kind == Kind::Value && r.text.trim() == "0" && r.confidence.is_some_and(|c| c < 0.90)
    }) {
        return;
    }
    let crop = BoxN::default();
    let icons = detect(img, rows, crop);
    let retired: Vec<_> = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| inset_shadow(img, rows, r))
        .map(|(i, _)| i)
        .collect();
    for index in retired.into_iter().rev() {
        rows.remove(index);
    }
    rows.retain(|r| !icons.iter().any(|i| shadow(r, i.bounds, crop)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;
    fn fixture() -> (RgbImage, Vec<Region>) {
        let mut img = RgbImage::from_pixel(512, 256, Rgb([192; 3]));
        for y in 50..140 {
            for x in 60..430 {
                let p = if !(70..420).contains(&x) || !(60..130).contains(&y) {
                    [220, 48, 222]
                } else if (78..124).contains(&x) && (72..118).contains(&y) {
                    if !(81..121).contains(&x)
                        || !(75..115).contains(&y)
                        || (95..108).contains(&x) && (81..106).contains(&y)
                    {
                        [64; 3]
                    } else {
                        [221, 35, 25]
                    }
                } else {
                    [221; 3]
                };
                img.put_pixel(x, y, Rgb(p));
            }
        }
        let make = |kind: Kind, text: &str, (l, t, r, b): Rect, conf: f32| Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect: BoxN {
                x: l as f32 / 512.,
                y: t as f32 / 256.,
                w: (r - l) as f32 / 512.,
                h: (b - t) as f32 / 256.,
            },
            manual: false,
            remove: kind == Kind::Value,
            numeric_only: kind == Kind::Value,
            number_bbox: None,
            confidence: Some(conf),
            independently_confirmed: kind == Kind::Value,
            removal_requested: false,
            review_choice: None,
        };
        let rows = vec![
            make(Kind::Value, "0", (86, 69, 126, 114), 0.82),
            make(Kind::Value, "432", (210, 61, 280, 129), 0.99),
            make(Kind::Unit, "m3/hr", (288, 66, 380, 124), 0.99),
            make(Kind::Status, "BAD", (432, 68, 507, 122), 0.99),
        ];
        (img, rows)
    }
    #[test]
    fn compressed_inset_retires_only_an_unconfirmed_zero_inside_the_mark() {
        let (_, mut rows) = fixture();
        let mut img = RgbImage::from_pixel(512, 256, Rgb([221; 3]));
        rows.truncate(3);
        rows[0].rect = BoxN {
            x: 102. / 512.,
            y: 82. / 256.,
            w: 36. / 512.,
            h: 36. / 256.,
        };
        rows[0].independently_confirmed = false;
        rows[0].remove = false;
        for y in 68..132 {
            for x in 87..91 {
                img.put_pixel(x, y, Rgb([175, 104, 104]));
            }
        }
        for y in 80..120 {
            for x in 100..140 {
                let p = if (118..122).contains(&x) && (88..112).contains(&y) {
                    [78, 11, 10]
                } else {
                    [202, 33, 34]
                };
                img.put_pixel(x, y, Rgb(p));
            }
        }
        let mut cleaned = rows.clone();
        retire_icon_zeros(&img, &mut cleaned);
        assert_eq!(cleaned, rows[1..]);
        for scenario in 0..10 {
            let mut test = rows.clone();
            let mut image = img.clone();
            match scenario {
                0 => test[0].manual = true,
                1 => test[0].review_choice = Some(ReviewChoice::Keep),
                2 => test[0].review_choice = Some(ReviewChoice::Pending),
                3 => test[0].independently_confirmed = true,
                4 => test[0].confidence = Some(0.99),
                5 => test[1].independently_confirmed = false,
                6 => test[2].kind = Kind::Label,
                7 => {
                    let mut alarm = test[0].clone();
                    alarm.kind = Kind::Alarm;
                    alarm.text = "HH".into();
                    test.push(alarm);
                }
                8 => {
                    for y in 80..120 {
                        for x in 87..91 {
                            image.put_pixel(x, y, Rgb([221; 3]));
                        }
                    }
                }
                _ => {
                    for y in 88..112 {
                        for x in 118..122 {
                            image.put_pixel(x, y, Rgb([202, 33, 34]));
                        }
                    }
                }
            }
            let before = test.clone();
            retire_icon_zeros(&image, &mut test);
            assert_eq!(test, before, "scenario {scenario}");
        }
    }

    #[test]
    fn last_good_icon_requires_a_separate_value_and_intact_proofs() {
        let (image, raw) = fixture();
        let mut rows = raw.clone();
        retire_icon_zeros(&image, &mut rows);
        assert_eq!(rows, raw[1..]);
        let icons = detect(&image, &rows, BoxN::default());
        assert_eq!(icons.len(), 1);
        assert!(icons[0].remains(&image));
        let mut after = image.clone();
        icons[0].erase(&mut after);
        assert!(!icons[0].remains(&after));
        assert_eq!(after.get_pixel(90, 90).0, [221; 3]);
        assert_eq!(image.get_pixel(65, 90), after.get_pixel(65, 90));
        for scenario in 0..8 {
            let mut img = image.clone();
            let mut test = raw.clone();
            match scenario {
                0 => test[0].manual = true,
                1 => test[0].review_choice = Some(ReviewChoice::Keep),
                2 => test[0].confidence = Some(0.99),
                3 => test[1].independently_confirmed = false,
                4 => test[2].kind = Kind::Label,
                5 => test[3].text = "BAG".into(),
                6 => {
                    for x in 55..74 {
                        for y in 90..100 {
                            img.put_pixel(x, y, Rgb([221; 3]));
                        }
                    }
                }
                _ => {
                    for x in 95..108 {
                        for y in 81..106 {
                            img.put_pixel(x, y, Rgb([221, 35, 25]));
                        }
                    }
                }
            }
            let before = test.clone();
            retire_icon_zeros(&img, &mut test);
            assert_eq!(before, test);
            assert!(
                detect(&img, &test, BoxN::default()).is_empty(),
                "scenario {scenario}"
            );
        }
    }
    #[test]
    #[ignore = "Requires private matching native crop and OCR trace"]
    fn native_last_good_badge() {
        let path = std::path::PathBuf::from(std::env::var("HMI_BADGE_QA_CASE").unwrap());
        let raw: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path.join("quality.json")).unwrap()).unwrap();
        let mut rows: Vec<Region> = serde_json::from_value(raw["regions"].clone()).unwrap();
        let source = &raw["geometry"]["source_size"];
        let view = &raw["geometry"]["crop"];
        let dim = |s: &serde_json::Value, i: usize| s[i].as_u64().unwrap() as f32;
        let crop = BoxN {
            x: dim(view, 0) / dim(source, 0),
            y: dim(view, 1) / dim(source, 1),
            w: dim(view, 2) / dim(source, 0),
            h: dim(view, 3) / dim(source, 1),
        };
        let rgb = image::open(path.join("stage-captured-audit.png"))
            .unwrap()
            .into_rgb8();
        let before = detect(&rgb, &rows, crop);
        assert!(!before.is_empty());
        for r in &mut rows {
            r.rect = r.rect.local(crop);
        }
        let count = rows.len();
        retire_icon_zeros(&rgb, &mut rows);
        assert_eq!(count, rows.len() + 1);
        let after = detect(&rgb, &rows, BoxN::default());
        assert_eq!(before.len(), after.len());
        for (a, b) in before.iter().zip(&after) {
            assert_eq!(a.pixels, b.pixels);
            eprintln!(
                "verified last-good icon {:?} pixels={}",
                a.bounds.to_pixel_rect(rgb.width(), rgb.height()),
                a.pixels.len()
            );
        }
    }
}
