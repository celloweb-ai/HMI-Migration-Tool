//! A second OCR pass can interpret the middle of BAD as amperes and
//! the right half of B as a digit. Resolve only untouched automatic hits
//! before they become protected units. A genuine measurement stays intact.
use super::*;

type Bounds = (u32, u32, u32, u32);

/// Three distinct, aligned glyphs on clear canvas. Reject intersecting
/// lines, coloured strokes, and characters cut off by the OCR box.
fn glyphs(rgb: &RgbImage, (x, y, r, b): Bounds) -> Option<[(u32, u32); 3]> {
    let g = b - y;
    if !(16..=96).contains(&g) || !(3 * g / 2..=3 * g).contains(&(r - x)) {
        return None;
    }
    let mut bands = Vec::new();
    let mut start = None;
    for i in x..r {
        let mut ink = false;
        for j in y..b {
            let [s, m, n] = rgb.get_pixel(i, j).0;
            if s != m
                || s != n
                || s > 192
                || ((i == x || i + 1 == r || j == y || j + 1 == b) && s != 192)
            {
                return None;
            }
            ink |= s < 110;
        }
        if ink {
            start.get_or_insert(i);
        } else if let Some(a) = start.take() {
            if !(g / 3..=g).contains(&(i - a)) {
                return None;
            }
            let occupied = |j| (a..i).any(|k| rgb.get_pixel(k, j)[0] < 110);
            if !(y + g / 3..b - g / 3).all(occupied) {
                return None;
            }
            bands.push((a, i));
        }
    }
    bands.try_into().ok()
}

/// Wide readouts can have several glyphs of empty space after their unit.
/// Require a continuous pale chamber ending at a coloured vertical rim just
/// before the flag. A whitespace gap on the canvas is not a readout.
fn wide_chamber(rgb: &RgbImage, end: u32, x: u32, y: u32, b: u32) -> bool {
    let g = b - y;
    if x - end <= 3 * g || x - end > 4 * g {
        return false;
    }
    let band = y + g / 4..b - g / 4;
    // Allow for the recessed 3-D edge just inside the alarm frame. Require
    // the entire intervening area to be clear of text and crossing wires.
    let pale = (end..x - 2 * g / 3).all(|i| {
        band.clone().all(|j| {
            let p = rgb.get_pixel(i, j).0;
            crate::pixel_ops::px_sat(p) <= 12 && (205..=240).contains(&crate::pixel_ops::luma(p))
        })
    });
    pale && (x - g / 2..x)
        .any(|i| (y..b).all(|j| crate::pixel_ops::px_sat(rgb.get_pixel(i, j).0) >= 100))
        && (x - 2 * g / 3..x - g / 2).all(|i| {
            band.clone().all(|j| {
                let p = rgb.get_pixel(i, j).0;
                crate::pixel_ops::px_sat(p) <= 12
                    && (145..=240).contains(&crate::pixel_ops::luma(p))
            })
        })
}

/// Require the tag and a separate independently recognized value/unit pair
/// immediately to the left. A standalone electrical reading is insufficient.
fn instrument(rows: &[Region], rgb: &RgbImage, (x, y, _, b): Bounds, wide: bool) -> bool {
    let g = b - y;
    let rect = |r: &Region| r.rect.to_pixel_rect(rgb.width(), rgb.height());
    rows.iter()
        .filter(|r| {
            reliable(r)
                && r.kind == Kind::Unit
                && !r.remove
                && r.independently_confirmed
                && numeric::is_known_unit(&r.text)
        })
        .any(|unit| {
            let (l, t, c, d) = rect(unit);
            c <= x
                && (t + d).abs_diff(y + b) <= g / 2
                && (if wide {
                    wide_chamber(rgb, c, x, y, b)
                } else {
                    x - c <= 2 * g
                })
                && rows.iter().any(|v| {
                    let (a, u, r, s) = rect(v);
                    reliable(v)
                        && v.independently_confirmed
                        && v.authorized_for_removal()
                        && r <= l
                        && l - r <= g / 2
                        && (u + s).abs_diff(t + d) <= g / 2
                        && rows.iter().any(|tag| {
                            let (prefix, _, end, bottom) = rect(tag);
                            reliable(tag)
                                && tag.kind == Kind::Tag
                                && (is_measurement_tag(&tag.text)
                                    || (wide
                                        && unit.text.trim() == "%"
                                        && tag.text.starts_with("SF-")
                                        && normalize_tag(&tag.text).is_some()))
                                && (a..=c + if wide { g / 4 } else { 0 })
                                    .contains(&((prefix + end) / 2))
                                && bottom <= t
                                && t - bottom <= 2 * g
                        })
                })
        })
}

/// Resolve an isolated BAD outside a wide chamber only after both the
/// numeric reading and its engineering unit have independent OCR evidence.
/// A weak second reading of the final D can otherwise protect that stroke.
fn confirm_wide_flags(rgb: &RgbImage, rows: &mut [Region], retired: &mut HashSet<u64>) {
    for i in 0..rows.len() {
        let status = &rows[i];
        if status.kind != Kind::Status
            || status.text != "BAD"
            || status.remove
            || status.removal_requested
            || status.review_choice.is_some()
            || !reliable(status)
            || status.confidence.unwrap_or_default() < 0.99
        {
            continue;
        }
        let rect = |r: &Region| r.rect.to_pixel_rect(rgb.width(), rgb.height());
        let area @ (x, y, r, b) = rect(status);
        let Some([_, _, (left, right)]) = glyphs(rgb, area) else {
            continue;
        };
        if !instrument(rows, rgb, area, true) {
            continue;
        }
        let mut duplicate = None;
        let conflict = rows.iter().any(|other| {
            if other.uid == status.uid {
                return false;
            }
            let (a, t, c, d) = rect(other);
            let g = b - y;
            if d <= y || t >= b || c <= x || a >= r + g {
                return false;
            }
            if other.kind == Kind::Label
                && other.text == "D"
                && !other.manual
                && !other.independently_confirmed
                && !other.remove
                && !other.removal_requested
                && other.review_choice.is_none()
                && other.confidence.is_some_and(|s| s < 0.9)
                && a >= x
                && c <= r
                && t >= y
                && d <= b
                && (left..right).contains(&((a + c) / 2))
                && (c - a) * 2 <= r - x
                && (d - t) * 2 >= g
                && duplicate.is_none()
            {
                duplicate = Some(other.uid);
                return false;
            }
            true
        });
        if !conflict {
            rows[i].remove = true;
            rows[i].removal_requested = true;
            retired.extend(duplicate);
        }
    }
}

pub(super) fn retire(rgb: &RgbImage, rows: &mut Vec<Region>) {
    let mut retired = HashSet::new();
    let (w, h) = rgb.dimensions();
    confirm_wide_flags(rgb, rows, &mut retired);
    for status in rows.iter().filter(|r| {
        reliable(r)
            && r.kind == Kind::Status
            && r.remove
            && r.text == "BAD"
            && r.review_choice.is_none()
            && r.confidence.is_some_and(|s| s >= 0.99)
    }) {
        let parts: Vec<_> = rows
            .iter()
            .filter(|r| r.uid != status.uid && r.rect.iou(status.rect) > 0.)
            .collect();
        if parts.is_empty()
            || parts.len() > 2
            || parts.iter().any(|r| {
                r.manual
                    || r.review_choice.is_some()
                    || r.remove
                    || r.removal_requested
                    || r.independently_confirmed
                    || !matches!(
                        (r.kind, r.text.trim()),
                        (Kind::Unit, "A") | (Kind::Value, "3")
                    )
            })
        {
            continue;
        }
        let area @ (x, y, r, b) = status.rect.to_pixel_rect(w, h);
        let Some([first, middle, _]) = glyphs(rgb, area) else {
            continue;
        };
        let inside = |p: &Region, (l, u): (u32, u32)| {
            let (a, t, c, d) = p.rect.to_pixel_rect(w, h);
            a >= x
                && c <= r
                && t >= y
                && d <= b
                && (a + c) / 2 >= l
                && (a + c) / 2 < u
                && (c - a) * 2 <= r - x
                && (d - t) * 3 >= b - y
        };
        let is_letter = |p: &Region| {
            p.kind == Kind::Unit
                && p.confidence.is_some_and(|s| s < 0.5)
                && inside(p, middle)
                && p.rect.h >= status.rect.h * 0.6
        };
        if parts.iter().filter(|r| is_letter(r)).count() != 1
            || !parts.iter().all(|p| {
                is_letter(p)
                    || (p.kind == Kind::Value
                        && p.numeric_only
                        && p.confidence.is_some_and(|s| s < 0.65)
                        && inside(p, first))
            })
            || !instrument(rows, rgb, area, false)
        {
            continue;
        }
        retired.extend(parts.iter().map(|p| p.uid));
    }
    rows.retain(|r| !retired.contains(&r.uid));
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn example() -> (RgbImage, Vec<Region>) {
        let mut source = RgbImage::from_pixel(512, 256, Rgb([192; 3]));
        // A separated B, A and D. The two second-pass boxes are slightly
        // wider than each letter and partially overlap one another.
        for (left, shape) in [
            (342, [30, 17, 17, 30, 17, 17, 30]),
            (371, [14, 17, 17, 31, 17, 17, 17]),
            (400, [30, 17, 17, 17, 17, 17, 30]),
        ] {
            for (line, mask) in shape.into_iter().enumerate() {
                for i in 0..20 {
                    if mask & (16 >> (i / 4)) != 0 {
                        for k in 0..4 {
                            source.put_pixel(left + i, 136 + 4 * line as u32 + k, Rgb([0; 3]));
                        }
                    }
                }
            }
        }
        let mut rows = vec![];
        for (kind, text, x, y, w, h, confidence, proof, remove) in [
            (
                Kind::Tag,
                "VI-3300-19",
                100,
                56,
                206,
                38,
                0.99,
                false,
                false,
            ),
            (Kind::Value, "0.00", 70, 111, 97, 68, 0.999, true, true),
            (Kind::Unit, "mm/s", 173, 111, 100, 68, 0.999, true, false),
            (Kind::Status, "BAD", 336, 128, 92, 44, 0.999, false, true),
            (Kind::Unit, "A", 365, 131, 39, 35, 0.27, false, false),
            (Kind::Value, "3", 349, 139, 17, 23, 0.55, false, false),
        ] {
            let rect = BoxN {
                x: x as f32 / 512.,
                y: y as f32 / 256.,
                w: w as f32 / 512.,
                h: h as f32 / 256.,
            };
            rows.push(Region {
                uid: crate::model::new_region_id(),
                kind,
                text: text.into(),
                rect,
                confidence: Some(confidence),
                independently_confirmed: proof,
                numeric_only: kind == Kind::Value,
                number_bbox: (kind == Kind::Value).then_some(rect),
                remove,
                manual: false,
                removal_requested: false,
                review_choice: None,
            });
        }
        (source, rows)
    }

    #[test]
    fn remove_only_weak_bad_fragments_and_retain_the_real_measurement() {
        let (image, original) = example();
        for (tag, unit) in [("VI-3300-19", "mm/s"), ("II-3300-19", "A")] {
            let mut rows = original.clone();
            rows[0].text = tag.into();
            rows[2].text = unit.into();
            let expected = rows[..4].to_vec();
            retire(&image, &mut rows);
            assert_eq!(rows, expected);
            retire(&image, &mut rows);
            assert_eq!(rows, expected);
        }
    }

    #[test]
    fn no_retirement_with_a_guard_stronger_evidence_or_broken_geometry() {
        for variant in 0..12 {
            let (mut image, mut rows) = example();
            match variant {
                0 => rows[0].text = "PBA-3300A".into(),
                1 => rows[1].independently_confirmed = false,
                2 => rows[2].independently_confirmed = false,
                3 => rows[3].remove = false,
                4 => rows[3].confidence = Some(0.93),
                5 => rows[4].manual = true,
                6 => rows[4].review_choice = Some(ReviewChoice::Keep),
                7 => rows[4].independently_confirmed = true,
                8 => rows[4].confidence = Some(0.9),
                9 => rows[5].kind = Kind::Protect,
                10 => rows[4].rect.x += 0.07,
                _ => image.put_pixel(350, 128, Rgb([95; 3])),
            }
            let before = rows.clone();
            retire(&image, &mut rows);
            assert_eq!(rows, before, "case {variant}");
        }
    }

    fn wide_example(unit: &str) -> (RgbImage, Vec<Region>) {
        let (mut image, mut rows) = example();
        rows.truncate(4);
        rows[0].text = if unit == "V" {
            "EI-3300A-11"
        } else {
            "II-3300A-12"
        }
        .into();
        rows[0].rect.x = 84. / 512.;
        rows[1].rect.w = 73. / 512.;
        rows[1].number_bbox = Some(rows[1].rect);
        rows[2].text = unit.into();
        rows[2].rect.x = 149. / 512.;
        rows[2].rect.w = 36. / 512.;
        rows[3].remove = false;
        for y in 110..180 {
            for x in 36..322 {
                image.put_pixel(x, y, Rgb([221; 3]));
            }
            for x in 325..332 {
                image.put_pixel(x, y, Rgb([255, 0, 255]));
            }
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        for (x, text) in [(70, "0.00"), (150, unit)] {
            imageproc::drawing::draw_text_mut(&mut image, Rgb([20; 3]), x, 125, 32., &font, text);
        }
        let mut fragment = rows[3].clone();
        fragment.uid = crate::model::new_region_id();
        fragment.kind = Kind::Label;
        fragment.confidence = Some(0.84);
        fragment.text = "D".into();
        fragment.rect = BoxN {
            x: 391. / 512.,
            y: 134. / 256.,
            w: 34. / 512.,
            h: 29. / 256.,
        };
        rows.push(fragment);
        (image, rows)
    }

    #[test]
    fn recessed_percent_fields_remove_the_external_flag_only_with_a_clear_rim() {
        for prefix in ["SI", "SF"] {
            let (mut image, mut rows) = wide_example("%");
            rows[0].text = format!("{prefix}-4400-01");
            for j in 110..180 {
                for i in 311..316 {
                    image.put_pixel(i, j, Rgb([150; 3]));
                }
            }
            let mut crossed = image.clone();
            crossed.put_pixel(310, 150, Rgb([20; 3]));
            let mut blocked = rows.clone();
            retire(&crossed, &mut blocked);
            assert_eq!(blocked, rows);
            let keep = rows[..3].to_vec();
            retire(&image, &mut rows);
            assert!(rows[3].remove);
            assert_eq!(rows[..3], keep);
        }
    }

    #[test]
    fn wide_readout_clears_bad_and_keeps_electrical_units() {
        for unit in ["V", "A"] {
            let (image, mut rows) = wide_example(unit);
            if unit == "A" {
                rows.pop();
            }
            let expected = rows[..3].to_vec();
            retire(&image, &mut rows);
            assert_eq!(&rows[..3], expected.as_slice());
            assert_eq!(rows.len(), 4);
            assert!(rows[3].remove && rows[3].removal_requested);
            let mut page = crate::model::Page::new(
                0,
                "Electrical readout".into(),
                crate::model::Source::Image("unused".into()),
            );
            page.regions = rows;
            let output = processing::clean(
                &image::DynamicImage::ImageRgb8(image.clone()),
                &page,
                &crate::model::Settings {
                    trim_system_chrome: false,
                    deskew: false,
                    ..Default::default()
                },
            );
            for y in 128..172 {
                for x in 336..428 {
                    assert!(output.get_pixel(x, y)[0] >= 175, "BAD at {x}, {y}");
                }
                for x in 149..185 {
                    assert_eq!(output.get_pixel(x, y), image.get_pixel(x, y), "{unit}");
                }
            }
        }
    }

    #[test]
    fn wide_bad_needs_a_chamber_and_must_not_override_captions_or_decisions() {
        for variant in 0..9 {
            let (mut image, mut rows) = wide_example("V");
            match variant {
                0 => rows[0].text = "PBA-3300A".into(),
                1 => rows[1].independently_confirmed = false,
                2 => rows[2].independently_confirmed = false,
                3 => rows[3].review_choice = Some(ReviewChoice::Keep),
                4 => rows[4].manual = true,
                5 => rows[4].confidence = Some(0.95),
                6 => rows[4].text = "ACTOR".into(),
                7 => image.put_pixel(240, 150, Rgb([20; 3])),
                _ => {
                    for x in 325..332 {
                        image.put_pixel(x, 142, Rgb([192; 3]));
                    }
                }
            }
            let before = rows.clone();
            retire(&image, &mut rows);
            assert_eq!(rows, before, "case {variant}");
        }
    }
}
