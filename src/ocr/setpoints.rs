//! SET @ keeps its caption and engineering unit. Only the independently read
//! numeric span participates in the normal numeric-removal contract.
use super::*;
use crate::numeric::setpoint_pair as pair_text;

pub(super) fn expand(det: &Detection, rgb: &RgbImage) -> Option<Vec<Candidate>> {
    let (tail, parsed) = numeric::setpoint_reading(&det.text)?;
    let full = det.text.trim();
    let prefix_len = full.find('@')? + 1;
    let prefix_text = &full[..prefix_len];
    let count = full.chars().filter(|c| !c.is_whitespace()).count();
    let prefix_chars = prefix_text.chars().filter(|c| !c.is_whitespace()).count();
    let boxes: Vec<_> = if det.char_boxes.len() == count {
        det.char_boxes.clone()
    } else if det.char_boxes.len() == full.chars().count() {
        full.chars()
            .zip(&det.char_boxes)
            .filter_map(|(c, r)| (!c.is_whitespace()).then_some(*r))
            .collect()
    } else {
        Vec::new()
    };
    let (prefix, reading) = if boxes.len() == count {
        (
            union_boxes(&boxes[..prefix_chars])?,
            union_boxes(&boxes[prefix_chars..])?,
        )
    } else {
        // The source's real ink valley is required; no proportional crop can
        // safely distinguish an @ from the leading digit beside it.
        split_number_unit_with_upscale_fallback(rgb, det.rect, prefix_chars, count - prefix_chars)?
    };
    if !prefix.valid()
        || !reading.valid()
        || prefix.x + prefix.w > reading.x + 0.5 / rgb.width() as f32
    {
        return None;
    }
    let mut caption = det.clone();
    caption.text = prefix_text.to_owned();
    caption.rect = prefix;
    caption.char_boxes.clear();
    let mut value = det.clone();
    value.text = tail.to_owned();
    value.rect = reading;
    value.char_boxes = boxes.get(prefix_chars..).unwrap_or_default().to_vec();
    let mut parts = expand_detection_with_reading(&caption, rgb, None);
    parts.extend(expand_detection_with_reading(&value, rgb, Some(parsed)));
    Some(parts)
}

// A detector can assign the last digit of a decimal to the first letter of
// the unit. Correct only a witnessed split, leaving approval and IDs intact.
pub(super) fn align_unit_boundaries(rgb: &RgbImage, rows: &mut [Region]) {
    let (w, h) = rgb.dimensions();
    for i in 0..rows.len() {
        let value = &rows[i];
        let number = value.text.trim();
        if value.kind != Kind::Value
            || value.manual
            || value.confidence.unwrap_or(0.) < 0.9
            || !(3..=12).contains(&number.len())
            || !number
                .bytes()
                .all(|c| c.is_ascii_digit() || matches!(c, b'.' | b','))
            || number.replace(',', ".").parse::<f64>().is_err()
        {
            continue;
        }
        let Some(point) = number.find(['.', ',']) else {
            continue;
        };
        if point == 0 || point + 1 >= number.len() {
            continue;
        }
        let (l, t, r, b) = value.rect.to_pixel_rect(w, h);
        let size = b - t;
        if !(16..=160).contains(&size)
            || !rows.iter().any(|p| {
                if p.kind != Kind::Label
                    || p.manual
                    || !p
                        .text
                        .split_whitespace()
                        .collect::<String>()
                        .eq_ignore_ascii_case("SET@")
                {
                    return false;
                }
                let (_, y, x, d) = p.rect.to_pixel_rect(w, h);
                x.abs_diff(l) < size / 3 && (y + d).abs_diff(t + b) < size / 2
            })
        {
            continue;
        }
        let Some((j, unit)) = rows.iter().enumerate().find(|(_, u)| {
            if u.kind != Kind::Unit
                || u.manual
                || u.remove
                || !crate::numeric::is_known_unit(u.text.trim())
            {
                return false;
            }
            let (x, y, _, d) = u.rect.to_pixel_rect(w, h);
            x.abs_diff(r) <= 2 && y.abs_diff(t) <= 2 && d.abs_diff(b) <= 2
        }) else {
            continue;
        };
        let (_, _, end, _) = unit.rect.to_pixel_rect(w, h);
        if end <= r || end - l > size * 12 {
            continue;
        }
        let mut runs = Vec::new();
        let mut start = None;
        for x in l..=end {
            if x < end && (t..b).any(|y| rgb.get_pixel(x, y).0.iter().all(|&v| v < 115)) {
                start.get_or_insert(x);
            } else if let Some(a) = start.take() {
                runs.push((a, x));
            }
        }
        let n = number.len();
        if runs.len() != n + unit.text.trim().chars().count()
            || runs[point].1 - runs[point].0 > size / 5
            || runs[n - 1].0.abs_diff(r) > size / 5
            || runs[n - 1].1 <= r + 1
            || runs[n].0 < runs[n - 1].1 + 3
            || runs[..n].iter().enumerate().any(|(idx, &(a, z))| {
                idx != point && (!(size / 9..=size * 3 / 4).contains(&(z - a)))
            })
        {
            continue;
        }
        let cut = (runs[n - 1].1 + runs[n].0) as f32 / (2. * w as f32);
        let right = unit.rect.x + unit.rect.w;
        if cut <= value.rect.x || cut >= right {
            continue;
        }
        rows[i].rect.w = cut - rows[i].rect.x;
        if rows[i].numeric_only {
            rows[i].number_bbox = Some(rows[i].rect);
        }
        rows[j].rect.x = cut;
        rows[j].rect.w = right - cut;
    }
}

pub(super) fn confirmation_rect(det: &Detection, rgb: &RgbImage) -> Option<BoxN> {
    let parts = expand(det, rgb)?;
    let spans: Vec<_> = parts
        .into_iter()
        .filter(|c| matches!(c.region.kind, Kind::Value | Kind::Unit))
        .map(|c| c.region.rect)
        .collect();
    union_boxes(&spans)
}

fn pair_layout(rgb: &RgbImage, rows: &[Region], index: usize) -> Option<[BoxN; 4]> {
    let row = &rows[index];
    if row.manual
        || row.remove
        || row.removal_requested
        || row.review_choice.is_some()
        || row.kind != Kind::Label
        || row.confidence? < 0.95
        || !row.rect.valid()
    {
        return None;
    }
    let (_, a, b) = pair_text(&row.text)?;
    let (w, h) = rgb.dimensions();
    let (x, y, end, bottom) = row.rect.to_pixel_rect(w, h);
    let g = bottom - y;
    if !(18..=110).contains(&g)
        || end - x > 16 * g
        || rows
            .iter()
            .enumerate()
            .any(|(i, p)| i != index && p.rect.iou(row.rect) > 0.)
    {
        return None;
    }
    let units = rows.iter().filter(|p| {
        if p.kind != Kind::Unit
            || p.manual
            || p.remove
            || p.removal_requested
            || p.review_choice == Some(crate::model::ReviewChoice::Pending)
            || p.confidence.unwrap_or_default() < 0.95
            || !numeric::is_known_unit(&p.text)
        {
            return false;
        }
        let (l, t, r, d) = p.rect.to_pixel_rect(w, h);
        (t >= bottom && t - bottom < g / 2 && (l + r).abs_diff(x + end) <= g)
            || (l >= end && l - end < g && (t + d).abs_diff(y + bottom) <= g / 2)
    });
    if units.count() != 1 {
        return None;
    }
    // Resampling may join glyphs at their outer fringe. The dark core of
    // every character must remain separate, including the decimal points.
    let ink = |i, j| crate::pixel_ops::luma(rgb.get_pixel(i, j).0) < 90;
    let mut spans = Vec::new();
    let mut start = None;
    for i in x..=end {
        if i < end && (y..bottom).any(|j| ink(i, j)) {
            start.get_or_insert(i);
        } else if let Some(l) = start.take() {
            spans.push((l, i));
        }
    }
    if spans.len() != 5 + a.len() + b.len() {
        return None;
    }
    let slash = 4 + a.len();
    let (left, right) = spans[slash];
    let top = (left..right)
        .rev()
        .find(|&i| (y..y + g / 3).any(|j| ink(i, j)))?;
    let base = (left..right).find(|&i| (bottom - g / 3..bottom).any(|j| ink(i, j)))?;
    if top <= base + g / 8
        || right - left > g / 2
        || left - spans[slash - 1].1 < 2
        || spans[slash + 1].0 - right < 2
        || spans[4].0 - spans[3].1 < g / 5
        || !(left..right).all(|i| (y..bottom).filter(|&j| ink(i, j)).count() * 2 < g as usize)
    {
        return None;
    }
    let cut = (spans[3].1 + spans[4].0) / 2;
    let rect = |l: u32, r: u32| BoxN {
        // Subpixel inset keeps outward pixel rounding from crossing the slash.
        x: (l as f32 + 0.25) / w as f32,
        w: ((r - l) as f32 - 0.5) / w as f32,
        ..row.rect
    };
    Some([
        rect(x, cut),
        rect(cut + 1, left),
        rect(left, right),
        rect(right, end),
    ])
}

pub(super) fn confirm_pairs(
    rgb: &RgbImage,
    rows: &mut Vec<Region>,
    models: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    for i in 0..rows.len() {
        let Some(rects) = pair_layout(rgb, rows, i) else {
            continue;
        };
        let row = &rows[i];
        let Some((label, a, b)) = pair_text(&row.text) else {
            continue;
        };
        let target = format!("{a}/{b}");
        let Some(tail) = union_boxes(&rects[1..]) else {
            continue;
        };
        let centered = BoxN {
            y: tail.y + tail.h * 0.06,
            h: tail.h * 0.88,
            ..tail
        };
        let checks =
            paddle::lines_cancellable(models, rgb, &[tail, centered, rects[1], rects[3]], cancel)?;
        let agreed = |area: BoxN, expected: &str| {
            checks.iter().any(|d| {
                d.confidence >= 0.95
                    && d.rect.iou(area) > 0.55
                    && area.contains_center(d.rect)
                    && d.text.split_whitespace().collect::<String>() == expected
            })
        };
        if !agreed(tail, &target) && !(agreed(rects[1], a) && agreed(rects[3], b)) {
            continue;
        }
        let mut parts = Vec::new();
        for (k, text) in [label, a, "/", b].into_iter().enumerate() {
            let mut part = row.clone();
            if k != 0 {
                part.uid = crate::model::new_region_id();
            }
            part.rect = rects[k];
            part.text = text.into();
            if k == 1 || k == 3 {
                part.kind = Kind::Value;
                part.number_bbox = Some(part.rect);
                part.numeric_only = true;
                part.independently_confirmed = true;
                part.remove = true;
                part.removal_requested = true;
            }
            parts.push(part);
        }
        rows[i] = parts.remove(0);
        rows.extend(parts);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Settings, Source};

    fn fixture(text: &str) -> (RgbImage, Detection) {
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        let mut source = RgbImage::from_pixel(900, 220, image::Rgb([192; 3]));
        let mut boxes = Vec::new();
        for (i, c) in text.chars().enumerate() {
            let x = 60 + i as u32 * 28;
            imageproc::drawing::draw_text_mut(
                &mut source,
                image::Rgb([0; 3]),
                x as i32,
                80,
                30.,
                &font,
                &c.to_string(),
            );
            if !c.is_whitespace() {
                boxes.push(BoxN {
                    x: x as f32 / 900.,
                    y: 80. / 220.,
                    w: 28. / 900.,
                    h: 38. / 220.,
                });
            }
        }
        // Real structural neighbors outside the text row must stay exact.
        for x in 20..880 {
            source.put_pixel(x, 150, image::Rgb([60; 3]));
        }
        let rect = union_boxes(&boxes).unwrap();
        (
            source,
            Detection {
                text: text.into(),
                rect,
                char_boxes: boxes,
                confidence: 0.99,
                engine: Engine::Paddle,
            },
        )
    }

    #[test]
    fn a_decimal_must_end_before_the_unit_even_when_ocr_split_before_the_last_digit() {
        let mut src = RgbImage::from_pixel(512, 128, image::Rgb([192; 3]));
        let make = |kind: &str, text: &str, l: u32, r: u32| -> Region {
            serde_json::from_value(serde_json::json!({
                "kind":kind,"text":text,"confidence":0.99,"remove":false,
                "rect":{"x":l as f32/512.0,"y":0.25,"w":(r-l) as f32/512.0,"h":0.375}
            }))
            .unwrap()
        };
        let mut rows = vec![
            make("Label", "SET @", 30, 127),
            make("Value", "11.8", 128, 182),
            make("Unit", "barg", 182, 288),
        ];
        for (l, r) in [
            (128, 140),
            (150, 160),
            (170, 175),
            (182, 199),
            (206, 224),
            (228, 246),
            (250, 260),
            (265, 281),
        ] {
            for y in 42..74 {
                for x in l..r {
                    if l != 170 || y > 68 {
                        src.put_pixel(x, y, image::Rgb([0; 3]));
                    }
                }
            }
        }
        rows[2].manual = true;
        align_unit_boundaries(&src, &mut rows);
        assert_eq!(rows[2].rect.x * 512., 182.);
        rows[2].manual = false;
        align_unit_boundaries(&src, &mut rows);
        assert_eq!(rows[2].rect.x * 512., 202.5);
        assert_eq!(rows[1].rect.x + rows[1].rect.w, rows[2].rect.x);
        assert_eq!((rows[2].rect.x + rows[2].rect.w) * 512., 288.);
        assert!(!rows[1].remove && !rows[2].remove);
    }

    #[test]
    fn paired_setpoints_require_a_real_slash_and_protected_unit() {
        let mut rgb = RgbImage::from_pixel(512, 128, image::Rgb([192; 3]));
        let row: Region = serde_json::from_value(serde_json::json!({
            "kind":"Label","text":"SET @ -0.02/0.12","confidence":0.99,"remove":false,
            "rect":{"x":0.0,"y":0.125,"w":0.5625,"h":0.25}
        }))
        .unwrap();
        let mut unit: Region = serde_json::from_value(serde_json::json!({
            "kind":"Unit","text":"barg","confidence":0.99,"remove":false,
            "rect":{"x":0.21875,"y":0.40625,"w":0.125,"h":0.25}
        }))
        .unwrap();
        for (k, c) in "SET@-0.02/0.12".chars().enumerate() {
            let x = 4 + 20 * k as u32;
            for y in 20..44 {
                let a = if c == '/' { x + (43 - y) / 3 } else { x };
                let width = if c == '/' { 2 } else { 10 };
                for i in a..a + width {
                    rgb.put_pixel(i, y, image::Rgb([0; 3]));
                }
            }
        }
        assert_eq!(pair_text(&row.text), Some(("SET @", "-0.02", "0.12")));
        for invalid in [
            "RESET @ 0.3/0.5",
            "SET @ 0.5/m3",
            "SET @ 0.5/0.4/0.3",
            "SET @ 0.3/PV-01",
        ] {
            assert!(pair_text(invalid).is_none());
        }
        let rows = vec![row.clone(), unit.clone()];
        let parts = pair_layout(&rgb, &rows, 0).unwrap();
        assert_eq!(parts[1].to_pixel_rect(512, 128).2, 184);
        assert_eq!(parts[2].to_pixel_rect(512, 128), (184, 16, 193, 48));
        assert_eq!(parts[3].to_pixel_rect(512, 128).0, 193);
        assert!(pair_layout(&rgb, &rows[..1], 0).is_none());
        unit.manual = true;
        assert!(pair_layout(&rgb, &[row, unit], 0).is_none());
        for y in 20..44 {
            rgb.put_pixel(185, y, image::Rgb([0; 3]));
        }
        assert!(pair_layout(&rgb, &rows, 0).is_none());
    }

    #[test]
    fn set_at_numbers_are_removed_while_prefix_units_and_contours_stay_exact() {
        for text in [
            "SET @ 9 barg",
            "SET @ 42 DegC",
            "SET @2barg",
            "set @ -0.25 kPa",
        ] {
            let (source, first) = fixture(text);
            let second = Detection {
                engine: Engine::LineRecognition,
                ..first.clone()
            };
            let regions = fuse_detections_with_verifier(vec![first, second], &source, &[]);
            let number = regions.iter().find(|r| r.kind == Kind::Value).unwrap();
            assert!(
                number.remove && number.numeric_only && number.independently_confirmed,
                "{text}: {regions:?}"
            );
            let unit = regions.iter().find(|r| r.kind == Kind::Unit).unwrap();
            let prefix = regions
                .iter()
                .find(|r| r.text.trim_end().ends_with('@'))
                .unwrap();
            assert!(!unit.remove && !prefix.remove);
            let mut page = Page::new(0, "setpoint".into(), Source::Image("unused".into()));
            page.regions = regions.clone();
            let mut settings = Settings::default();
            settings.apply_preset_original();
            settings.remove_values = true;
            settings.remove_units = false;
            settings.deskew = false;
            let cleaned =
                processing::clean(&DynamicImage::ImageRgb8(source.clone()), &page, &settings);
            for kept in [prefix.rect, unit.rect] {
                let (a, b, c, d) = kept.to_pixel_rect(900, 220);
                for y in b..d {
                    for x in a..c {
                        assert_eq!(
                            cleaned.get_pixel(x, y),
                            source.get_pixel(x, y),
                            "{text} kept pixel {x},{y}"
                        );
                    }
                }
            }
            let (a, b, c, d) = number.rect.to_pixel_rect(900, 220);
            assert!(
                (b..d)
                    .flat_map(|y| (a..c).map(move |x| (x, y)))
                    .any(|(x, y)| source.get_pixel(x, y)[0] < 80),
                "Numeric ink must exist"
            );
            assert!(
                (b..d)
                    .flat_map(|y| (a..c).map(move |x| (x, y)))
                    .all(|(x, y)| cleaned.get_pixel(x, y)[0] >= 180),
                "{text} still has digits"
            );
            for x in 20..880 {
                assert_eq!(cleaned.get_pixel(x, 150), source.get_pixel(x, 150));
            }
        }
    }

    #[test]
    fn set_at_still_requires_two_numeric_readings_and_real_separation() {
        let (source, first) = fixture("SET @ 9 barg");
        let regions = fuse_detections_with_verifier(vec![first.clone()], &source, &[]);
        assert!(!regions.iter().any(|r| r.kind == Kind::Value && r.remove));
        let (_, mut other) = fixture("SET @ 8 barg");
        other.engine = Engine::LineRecognition;
        let regions = fuse_detections_with_verifier(vec![first, other], &source, &[]);
        assert!(!regions.iter().any(|r| r.kind == Kind::Value && r.remove));
        let (_, mut missing_boxes) = fixture("SET @ 9 barg");
        missing_boxes.char_boxes.clear();
        let blank = RgbImage::from_pixel(900, 220, image::Rgb([192; 3]));
        assert!(expand(&missing_boxes, &blank).is_none());
        for text in [
            "RESET @9 barg",
            "SET 9 barg",
            "SET @PCV-1562-06",
            "SET @42 unknown",
            "SET @NaN barg",
            "SET @9 barg @2",
        ] {
            assert!(numeric::setpoint_reading(text).is_none(), "{text}");
        }
    }

    #[test]
    fn qa_rejects_a_legacy_setpoint_label_instead_of_exporting_its_number() {
        let (source, detection) = fixture("SET @ 9 barg");
        let mut page = Page::new(0, "legacy setpoint".into(), Source::Image("unused".into()));
        page.regions = expand_detection_with_reading(&detection, &source, None)
            .into_iter()
            .map(|c| c.region)
            .collect();
        let frame = processing::render_final(
            &DynamicImage::ImageRgb8(source),
            &page,
            &Settings::default(),
        );
        assert!(!frame.qa.passed);
        assert_eq!(
            frame.qa.numeric_labels_for_review, 1,
            "{:?}",
            frame.qa.reasons
        );
    }
}
