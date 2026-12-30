//! G18 table 7-8 names the C300 output-high alarm OPH. The OCR spelling
//! alone is ambiguous with zero pH. Only the paired controller slots and
//! the original pixel strokes are evidence of an active annunciation.
use super::*;

fn slot(rgb: &RgbImage, rect: BoxN) -> Option<BoxN> {
    let (w, h) = rgb.dimensions();
    let (x, y, u, v) = rect.to_pixel_rect(w, h);
    let g = v - y;
    if !(28..=80).contains(&g)
        || !(g * 3 / 2..=g * 5 / 2).contains(&(u - x))
        || x < 5 * g
        || y < g / 2
        || y + g * 3 / 2 > h
    {
        return None;
    }
    let rim = |i, j| {
        let [r, g, b] = rgb.get_pixel(i, j).0;
        r.min(b) > 135 && g.saturating_add(55) < r.min(b)
    };
    // The top and right rails must join just left of the two captions.
    let right = (x - g / 3..x).find(|&i| (y + g / 2..y + 3 * g / 2).all(|j| rim(i, j)))?;
    (y - g / 2..y + g / 2).find(|&j| {
        (x - 4 * g..=right).all(|i| rim(i, j)) && (j..y + g / 2).all(|k| rim(right, k))
    })?;

    // A vertical divider can touch the OCR rectangle. Isolate the actual
    // letters, requiring a light closed ring apart from that divider.
    let ink = |i, j| crate::pixel_ops::luma(rgb.get_pixel(i, j).0) < 125;
    let inset = (u - x) / 25;
    let columns = x + inset..u - inset;
    let column = |&i: &u32| (y..v).any(|j| ink(i, j));
    let l = columns.clone().find(column)?;
    let r = columns.rev().find(column)? + 1;
    let row = |&j: &u32| (l..r).any(|i| ink(i, j));
    let t = (y..v).find(row)?;
    let b = (y..v).rev().find(row)? + 1;
    let (width, height) = (r - l, b - t);
    if !(g / 2..=g * 4 / 5).contains(&height)
        || !(height * 2..=height * 7 / 2).contains(&width)
        || l < x + 3
        || t < y + 3
        || r + 3 > u
        || b + 3 > v
    {
        return None;
    }
    for j in t - 3..b + 3 {
        for i in l - 3..r + 3 {
            let p = rgb.get_pixel(i, j).0;
            if crate::pixel_ops::px_sat(p) > 20
                || ((i == l - 3 || j == t - 3 || i == r + 2 || j == b + 2)
                    && !(155..=215).contains(&crate::pixel_ops::luma(p)))
            {
                return None;
            }
        }
    }
    // Normalized stroke samples. O must have an open centre, P a lower
    // opening, H a bridge and two separate uprights with gaps on each side.
    let density = |(a, c, d, e): (u32, u32, u32, u32)| {
        let xs = l + a * width / 100..l + d * width / 100;
        let ys = t + c * height / 100..t + e * height / 100;
        let area = xs.len() * ys.len();
        let dark: usize = ys.map(|j| xs.clone().filter(|&i| ink(i, j)).count()).sum();
        dark * 100 / area.max(1)
    };
    if [
        (8, 0, 24, 18),
        (7, 82, 25, 100),
        (0, 24, 10, 76),
        (24, 24, 35, 76),
        (36, 0, 48, 100),
        (47, 0, 62, 18),
        (46, 43, 62, 63),
        (69, 0, 79, 100),
        (91, 0, 100, 100),
        (78, 39, 91, 62),
    ]
    .into_iter()
    .any(|a| density(a) < 25)
        || [
            (11, 32, 23, 68),
            (54, 68, 64, 95),
            (79, 10, 88, 33),
            (79, 66, 88, 93),
        ]
        .into_iter()
        .any(|a| density(a) > 6)
    {
        return None;
    }
    Some(BoxN {
        x: (l - 2) as f32 / w as f32,
        y: (t - 2) as f32 / h as f32,
        w: (width + 4) as f32 / w as f32,
        h: (height + 4) as f32 / h as f32,
    })
}

pub(super) fn apply(rgb: &RgbImage, rows: &mut Vec<Region>) {
    let mut duplicates = HashSet::new();
    for idx in 0..rows.len() {
        let current = &rows[idx];
        if current.text.trim() != "OPH"
            || current.kind != Kind::Label
            || current.manual
            || !current.rect.valid()
            || current.remove
            || current.removal_requested
            || current.review_choice.is_some()
            || current.confidence.unwrap_or_default() < 0.98
        {
            continue;
        }
        let b = current.rect;
        let g = b.h * rgb.height() as f32 / rgb.width() as f32;
        let offset = |r: &Region| (r.rect.y - b.y) / b.h;
        let right = |r: &Region| (b.x - r.rect.x - r.rect.w) / g;
        let other = || {
            rows.iter()
                .filter(|r| !r.manual && r.rect.valid() && r.review_choice.is_none())
        };
        let tag = other().any(|r| {
            r.kind == Kind::Tag
                && reliable(r)
                && is_measurement_tag(&r.text)
                && r.text
                    .split('-')
                    .next()
                    .is_some_and(|prefix| prefix.ends_with("IC"))
                && (-1.2..-0.4).contains(&offset(r))
                && (0.1..0.8).contains(&right(r))
        });
        let bad = other().any(|r| {
            r.kind == Kind::Status
                && r.text.trim() == "BAD"
                && reliable(r)
                && (0.8..1.4).contains(&offset(r))
                && (r.rect.x - b.x).abs() <= g * 0.2
                && (r.rect.w - b.w).abs() < g * 0.4
        });
        let mode = other().any(|r| {
            r.kind == Kind::Label
                && r.confidence.unwrap_or_default() >= 0.85
                && r.text.chars().filter(|c| !c.is_whitespace()).eq(['W', '*'])
                && (0.35..0.9).contains(&offset(r))
                && (0.3..1.1).contains(&right(r))
        });
        if !(tag && bad && mode) {
            continue;
        }
        let Some(area) = slot(rgb, b) else { continue };
        let mut shadow = None;
        let conflict = rows.iter().enumerate().any(|(i, r)| {
            if i == idx || r.rect.iou(area) == 0. {
                return false;
            }
            // The line detector can re-read the top half as a weak
            // three-letter fragment. Keep any conflicting full reading,
            // unit, tag, manual region or operator decision for review.
            if shadow.is_none()
                && r.kind == Kind::Label
                && !r.manual
                && !r.remove
                && !r.removal_requested
                && !r.independently_confirmed
                && r.review_choice.is_none()
                && r.confidence.is_some_and(|c| c < 0.75)
                && r.text.len() == 3
                && r.text.bytes().all(|c| c.is_ascii_uppercase())
                && r.rect.x >= b.x
                && r.rect.x + r.rect.w <= b.x + b.w
                && r.rect.w >= 0.85 * b.w
                && (0.0..0.2).contains(&offset(r))
                && r.rect.h < 0.45 * b.h
            {
                shadow = Some(i);
                false
            } else {
                true
            }
        });
        if conflict {
            continue;
        }
        duplicates.extend(shadow);
        let r = &mut rows[idx];
        r.rect = area;
        r.kind = Kind::Status;
        r.independently_confirmed = true;
        r.remove = true;
    }
    if !duplicates.is_empty() {
        let mut i = 0usize;
        rows.retain(|_| {
            i += 1;
            !duplicates.contains(&(i - 1))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;
    fn sample() -> (RgbImage, Vec<Region>) {
        let mut img = RgbImage::from_pixel(512, 512, Rgb([192; 3]));
        for i in 120..394 {
            for j in 124..130 {
                img.put_pixel(i, j, Rgb([255, 0, 255]));
            }
        }
        for i in 388..394 {
            for j in 124..225 {
                img.put_pixel(i, j, Rgb([255, 0, 255]));
            }
        }
        for i in 0..90 {
            for j in 0..30 {
                let o = i < 30 && (!(5..25).contains(&i) || !(5..25).contains(&j));
                let p = (34..60).contains(&i)
                    && (i < 40 || j < 5 || (13..18).contains(&j) || (i >= 55 && j < 16));
                let h = (64..90).contains(&i) && (!(70..84).contains(&i) || (13..18).contains(&j));
                if o || p || h {
                    img.put_pixel(406 + i, 129 + j, Rgb([0; 3]));
                }
            }
        }
        for j in 0..512 {
            img.put_pixel(501, j, Rgb([0; 3]));
        }
        let token = |text: &str, kind: Kind, x: u32, y: u32, w: u32, h: u32| -> Region {
            serde_json::from_value(serde_json::json!({"text":text,"kind":kind,"remove":false,"confidence":0.999,"rect":{"x":x as f32/512.,"y":y as f32/512.,"w":w as f32/512.,"h":h as f32/512.}})).unwrap()
        };
        let mut shadow = token("ODU", Kind::Label, 404, 126, 90, 15);
        shadow.confidence = Some(0.66);
        (
            img,
            vec![
                token("OPH", Kind::Label, 400, 120, 102, 48),
                token("FIC-1001-10A", Kind::Tag, 118, 80, 260, 42),
                token("W *", Kind::Label, 267, 146, 100, 52),
                token("BAD", Kind::Status, 400, 172, 98, 46),
                shadow,
            ],
        )
    }
    #[test]
    fn output_high_is_a_paired_alarm_not_a_ph_reading_or_a_divider() {
        let (img, rows) = sample();
        let mut recognized = rows.clone();
        apply(&img, &mut recognized);
        assert_eq!(recognized.len(), 4);
        assert_eq!(recognized[1..], rows[1..4]);
        let r = &recognized[0];
        assert!(r.remove && r.kind == Kind::Status && r.independently_confirmed);
        assert_eq!(r.rect.to_pixel_rect(512, 512), (404, 127, 498, 161));
        let first = recognized.clone();
        apply(&img, &mut recognized);
        assert_eq!(first, recognized);
        for variant in 0..10 {
            let mut test = rows.clone();
            let mut src = img.clone();
            match variant {
                0 => test[0].text = "0pH".into(),
                1 => test[1].text = "PI-1001-10A".into(),
                2 => test[2].text = "W".into(),
                3 => test[3].review_choice = Some(ReviewChoice::Keep),
                4 => test[4].kind = Kind::Unit,
                5 => test[4].confidence = Some(0.98),
                6 => test[0].manual = true,
                7 => test[0].review_choice = Some(ReviewChoice::Pending),
                8 => {
                    for x in 330..398 {
                        for y in 122..131 {
                            src.put_pixel(x, y, Rgb([192; 3]));
                        }
                    }
                }
                _ => {
                    for x in 476..490 {
                        for y in 139..150 {
                            src.put_pixel(x, y, Rgb([192; 3]));
                        }
                    }
                }
            }
            let before = test.clone();
            apply(&src, &mut test);
            assert_eq!(test, before, "Variant {variant}");
        }
    }

    #[test]
    #[ignore = "Requires a matching private native crop and OCR trace"]
    fn paired_output_alarm_on_native_crop() {
        let path = std::path::PathBuf::from(std::env::var("HMI_OPH_QA_CASE").unwrap());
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
        for r in &mut rows {
            r.rect = r.rect.local(crop);
        }
        let rgb = image::open(path.join("stage-captured-audit.png"))
            .unwrap()
            .into_rgb8();
        apply(&rgb, &mut rows);
        let mut count = 0;
        for r in rows.iter().filter(|r| {
            r.text == "OPH" && r.kind == Kind::Status && r.remove && r.independently_confirmed
        }) {
            eprintln!(
                "proved output-high alarm uid={} rect={:?}",
                r.uid,
                r.rect.to_pixel_rect(rgb.width(), rgb.height())
            );
            count += 1;
        }
        assert!(count > 0);
    }
}
