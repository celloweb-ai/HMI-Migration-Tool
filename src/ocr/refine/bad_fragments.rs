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

/// Require the tag and a separate independently recognized value/unit pair
/// immediately to the left. A standalone electrical reading is insufficient.
fn instrument(rows: &[Region], size: (u32, u32), (x, y, _, b): Bounds) -> bool {
    let g = b - y;
    let rect = |r: &Region| r.rect.to_pixel_rect(size.0, size.1);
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
                && x - c <= 2 * g
                && (t + d).abs_diff(y + b) <= g / 2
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
                                && is_measurement_tag(&tag.text)
                                && (a..=c).contains(&((prefix + end) / 2))
                                && bottom <= t
                                && t - bottom <= 2 * g
                        })
                })
        })
}

pub(super) fn retire(rgb: &RgbImage, rows: &mut Vec<Region>) {
    let mut retired = HashSet::new();
    let (w, h) = rgb.dimensions();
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
            || !instrument(rows, (w, h), area)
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
}
