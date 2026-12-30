//! Resolve already corroborated compounds only inside a measurement field.
//! No expected reading, screen identifier or external reference enters here.
use super::*;
use crate::model::ReviewChoice;
mod separated;

fn compound(text: &str) -> Option<(String, String)> {
    let text = text.trim();
    for (index, _) in text.char_indices().skip(1) {
        let (number, suffix) = text.split_at(index);
        let suffix = suffix.trim();
        if !(numeric::is_known_unit(suffix) || matches!(suffix, "m" | "lp")) {
            continue;
        }
        let parsed = numeric::parse_numeric_reading(number.trim())?;
        if !parsed.has_unit_suffix {
            return Some((number.trim().to_owned(), suffix.to_owned()));
        }
    }
    None
}

fn zero_suffix(text: &str) -> Option<String> {
    let suffix = text.trim().strip_prefix(['O', 'o'])?.trim();
    (numeric::is_known_unit(suffix) || suffix == "m").then(|| suffix.to_owned())
}

// O/0 cannot be settled by vocabulary alone. Only a numeric field may use
// this source-pixel proof: one isolated, centered counter, a complete oval
// stroke and no second component. Six, nine, eight, A and an alert icon fail.
fn zero_glyph(rgb: &RgbImage, rect: BoxN) -> bool {
    let (x, y, r, b) = rect.to_pixel_rect(rgb.width(), rgb.height());
    let (w, h) = ((r - x) as usize, (b - y) as usize);
    #[cfg(test)]
    if std::env::var_os("HMI_DEBUG_ZERO").is_some() {
        eprintln!("zero box {w}x{h} at{x},{y}");
    }
    if !(12..=128).contains(&h) || w * 3 < h || w > h * 3 / 2 {
        return false;
    }
    let ink = (0..h)
        .flat_map(|j| {
            (0..w).map(move |i| {
                let p = rgb.get_pixel(x + i as u32, y + j as u32).0;
                crate::pixel_ops::px_sat(p) <= 24 && crate::pixel_ops::luma(p) < 128
            })
        })
        .collect::<Vec<_>>();
    let mut seen = vec![false; w * h];
    let mut components = Vec::new();
    let mut flood = crate::cv::components::FloodFill::default();
    for j in 0..h {
        for i in 0..w {
            if !seen[j * w + i] && ink[j * w + i] {
                let component =
                    flood.take((w, h), (i, j), &mut seen, 1, |a, c, _, _| ink[c * w + a]);
                if component.points.len() >= 5 {
                    components.push(component);
                }
            }
        }
    }
    let [component] = components.as_slice() else {
        #[cfg(test)]
        if std::env::var_os("HMI_DEBUG_ZERO").is_some() {
            eprintln!(
                "zero components {:?}",
                components
                    .iter()
                    .map(|c| (c.bounds, c.points.len()))
                    .collect::<Vec<_>>()
            );
        }
        return false;
    };
    let (l, t, u, d) = component.bounds;
    let (gw, gh) = (u - l + 1, d - t + 1);
    #[cfg(test)]
    if std::env::var_os("HMI_DEBUG_ZERO").is_some() {
        eprintln!("zero glyph {gw}x{gh} ink{}", component.points.len());
    }
    // OCR line boxes include the font's ascender/descender padding. The
    // closed stroke, rather than that padding, establishes the counter.
    if gh < 8
        || gh * 5 < h * 2
        || gw * 3 < gh
        || gw > gh
        || component.points.len() * 4 > gw * gh * 3
    {
        return false;
    }
    let mut outside = vec![false; gw * gh];
    let mut queue = std::collections::VecDeque::new();
    for j in 0..gh {
        for i in 0..gw {
            if (i == 0 || j == 0 || i + 1 == gw || j + 1 == gh) && !ink[(t + j) * w + l + i] {
                outside[j * gw + i] = true;
                queue.push_back((i, j));
            }
        }
    }
    while let Some((i, j)) = queue.pop_front() {
        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            let (Some(a), Some(c)) = (i.checked_add_signed(dx), j.checked_add_signed(dy)) else {
                continue;
            };
            if a < gw && c < gh && !outside[c * gw + a] && !ink[(t + c) * w + l + a] {
                outside[c * gw + a] = true;
                queue.push_back((a, c));
            }
        }
    }
    let holes = (0..gh)
        .flat_map(|j| (0..gw).map(move |i| (i, j)))
        .filter(|&(i, j)| !outside[j * gw + i] && !ink[(t + j) * w + l + i])
        .collect::<Vec<_>>();
    #[cfg(test)]
    if std::env::var_os("HMI_DEBUG_ZERO").is_some() {
        eprintln!("zero holes {}of{}", holes.len(), gw * gh);
    }
    if holes.len() * 5 < gw * gh || holes.len() * 4 > gw * gh * 3 {
        return false;
    }
    let hx0 = holes.iter().map(|p| p.0).min().unwrap();
    let hx1 = holes.iter().map(|p| p.0).max().unwrap();
    let hy0 = holes.iter().map(|p| p.1).min().unwrap();
    let hy1 = holes.iter().map(|p| p.1).max().unwrap();
    if (hx0 + hx1).abs_diff(gw - 1) > gw / 5 || (hy0 + hy1).abs_diff(gh - 1) > gh / 6 {
        return false;
    }
    let mut hole_seen = vec![false; gw * gh];
    let first = holes[0];
    let cc = flood.take((gw, gh), first, &mut hole_seen, 1, |i, j, _, _| {
        !outside[j * gw + i] && !ink[(t + j) * w + l + i]
    });
    cc.points.len() == holes.len()
}

// A low contrast second I can be read as 1. Require two unbroken rectangular
// stems with identical dimensions, followed by a gap. Keep the printed tag
// and restrict this evidence to an independently confirmed current reading.
fn twin_stems(rgb: &RgbImage, rect: BoxN) -> bool {
    let (l, t, r, b) = rect.to_pixel_rect(rgb.width(), rgb.height());
    let height = b - t;
    if !(16..=100).contains(&height) || r - l < height * 3 {
        return false;
    }
    let ink = |x, y| {
        let p = rgb.get_pixel(x, y).0;
        crate::pixel_ops::px_sat(p) < 12 && crate::pixel_ops::luma(p) < 180
    };
    let mut x = l;
    let limit = r.min(l + height);
    let mut reference = None;
    for _ in 0..2 {
        while x < limit && !(t..b).any(|y| ink(x, y)) {
            x += 1;
        }
        if x == limit {
            return false;
        }
        let start = x;
        let top = (t..b).find(|&y| ink(x, y)).unwrap();
        let bottom = (t..b).rfind(|&y| ink(x, y)).unwrap() + 1;
        while x < limit && (t..b).any(|y| ink(x, y)) {
            if !(t..b).all(|y| ink(x, y) == (top..bottom).contains(&y)) {
                return false;
            }
            x += 1;
        }
        let width = x - start;
        let shape = (width, top, bottom);
        if x == limit
            || !(2..=height / 3).contains(&width)
            || (bottom - top) * 3 < height * 2
            || *reference.get_or_insert(shape) != shape
        {
            return false;
        }
    }
    true
}

fn field(rgb: &RgbImage, r: &Region, rows: &[Region], unit: &str) -> Option<BoxN> {
    if r.manual || r.review_choice.is_some() || r.confidence.unwrap_or_default() < 0.85 {
        return None;
    }
    let (w, h) = rgb.dimensions();
    let b = r.rect;
    let frame = discrete_fields::bright_frame(rgb, b)?;
    if !frame.contains_center(b)
        || rows.iter().any(|guard| {
            guard.uid != r.uid
                && (guard.manual
                    || guard.kind == Kind::Protect
                    || guard.review_choice == Some(ReviewChoice::Pending))
                && guard.rect.iou(b) > 0.
        })
    {
        return None;
    }
    let anchored = rows.iter().any(|tag| {
        let prefix = tag.text.trim().split('-').next().unwrap_or_default();
        let above = tag.rect.y < b.y
            && b.y - tag.rect.y <= b.h.max(tag.rect.h) * 5.
            && (tag.rect.x + tag.rect.w * 0.5 - b.x - b.w * 0.5).abs() * w as f32
                <= b.h * h as f32 * 5.;
        // A diagnostics table places identifier, description and value on
        // one row. Do not borrow an identifier across another column/field.
        let glyph = b.h * h as f32;
        let same_row =
            |a: BoxN| (a.y + a.h * 0.5 - b.y - b.h * 0.5).abs() * h as f32 <= glyph * 0.6;
        let row = same_row(tag.rect)
            && tag.rect.x + tag.rect.w < b.x
            && (b.x - tag.rect.x - tag.rect.w) * w as f32 <= glyph * 32.
            && rows.iter().any(|caption| {
                caption.kind == Kind::Label
                    && !caption.manual
                    && caption.confidence.unwrap_or_default() >= 0.85
                    && caption.text.chars().filter(|c| c.is_alphabetic()).count() >= 4
                    && same_row(caption.rect)
                    && caption.rect.x >= tag.rect.x + tag.rect.w * 0.8
                    && caption.rect.x + caption.rect.w <= b.x
            })
            && !rows.iter().any(|other| {
                other.uid != tag.uid
                    && matches!(other.kind, Kind::Tag | Kind::Unit | Kind::Value)
                    && same_row(other.rect)
                    && other.rect.x > tag.rect.x + tag.rect.w
                    && other.rect.x + other.rect.w < b.x
            });
        if tag.kind != Kind::Tag || tag.manual || tag.confidence.unwrap_or_default() < 0.85 {
            return false;
        }
        if prefix == "I1" && unit == "A" {
            return above
                && r.independently_confirmed
                && r.confidence.unwrap_or_default() >= 0.95
                && r.text.contains('.')
                && tag.confidence.unwrap_or_default() >= 0.90
                && is_measurement_tag(&tag.text.replacen("I1-", "II-", 1))
                && twin_stems(rgb, tag.rect);
        }
        is_measurement_tag(&tag.text)
            && (above || row)
            && match unit {
                "m" => matches!(prefix, "LI" | "LIC" | "LIT" | "LT" | "ZI"),
                "lp" => matches!(prefix, "FI" | "FIC" | "FQI"),
                "A" | "a" => matches!(prefix, "II" | "IIC" | "IC"),
                "V" | "v" => matches!(prefix, "EI" | "EIC"),
                _ => true,
            }
    });
    anchored.then_some(frame)
}

pub(super) fn apply(rgb: &RgbImage, rows: &mut Vec<Region>) {
    let mut extra = Vec::new();
    let mut budget = 128;
    for index in 0..rows.len() {
        let r = &rows[index];
        if r.kind != Kind::Label || r.confidence.unwrap_or_default() < 0.90 {
            continue;
        }
        let reading = compound(&r.text)
            .filter(|_| r.independently_confirmed)
            .map(|(n, u)| (n, u, false))
            .or_else(|| zero_suffix(&r.text).map(|u| ("0".into(), u, true)));
        let Some((number, unit, zero)) = reading else {
            continue;
        };
        if budget == 0 {
            break;
        }
        budget -= 1;
        let Some(frame) = field(rgb, r, rows, &unit) else {
            continue;
        };
        // A compound may also be a detector's larger duplicate. Do not
        // introduce another numeric occurrence or unit identity. Only
        // retirement can release it, after the separate tokens corroborate.
        if rows.iter().any(|value| {
            value.uid != r.uid && value.kind == Kind::Value && r.rect.contains_center(value.rect)
        }) {
            continue;
        }
        let Some((numeric, suffix)) = split_number_unit_with_upscale_fallback(
            rgb,
            r.rect,
            number.chars().filter(|c| !c.is_whitespace()).count(),
            unit.chars().filter(|c| !c.is_whitespace()).count(),
        ) else {
            continue;
        };
        if numeric.x + numeric.w > suffix.x + 1. / rgb.width() as f32
            || !frame.contains_center(numeric)
            || !frame.contains_center(suffix)
        {
            continue;
        }
        if zero && !zero_glyph(rgb, numeric) {
            continue;
        }
        let mut preserved = r.clone();
        preserved.uid = crate::model::new_region_id();
        preserved.kind = Kind::Unit;
        preserved.text = unit;
        preserved.rect = suffix;
        preserved.remove = false;
        preserved.removal_requested = false;
        preserved.numeric_only = false;
        preserved.number_bbox = None;
        preserved.review_choice = Some(ReviewChoice::Keep);
        extra.push(preserved);
        let value = &mut rows[index];
        value.kind = Kind::Value;
        value.text = number;
        value.rect = numeric;
        value.number_bbox = Some(numeric);
        value.numeric_only = true;
        value.independently_confirmed = true;
        value.remove = true;
        value.removal_requested = true;
    }
    rows.extend(extra);
    retire_shadows(rgb, rows);
    promote_states(rgb, rows);
}

// An extra single-digit detection may cover just the cap of a digit. Its
// complete rectangle must lie in the final numeric footprint, with source
// strokes continuing out of that cap and into the confirmed reading.
fn clipped_digit(rgb: &RgbImage, fragment: BoxN, number: BoxN) -> bool {
    let (w, h) = rgb.dimensions();
    let (l, t, r, b) = fragment.to_pixel_rect(w, h);
    let (x, y, u, v) = number.to_pixel_rect(w, h);
    if l < x
        || t < y
        || r > u
        || b > v
        || !(8..=128).contains(&(v - y))
        || (b - t) * 2 > v - y
        || r - l > v - y
        || b - t < 2
    {
        return false;
    }
    let continuous = |row| {
        (l..r)
            .filter(|&col| {
                (row..row + 4).all(|j| {
                    let p = rgb.get_pixel(col, j).0;
                    crate::pixel_ops::px_sat(p) <= 18 && crate::pixel_ops::luma(p) < 145
                })
            })
            .take(2)
            .count()
            == 2
    };
    (b + 2 <= v && continuous(b - 2)) || (t >= y + 2 && continuous(t - 2))
}

/// Run after numeric geometry refinement, on the operational copy only.
/// Never expand an erasure mask to resolve a duplicate.
pub(crate) fn retire_value_fragments(rgb: &RgbImage, rows: &mut Vec<Region>) {
    let mut retired = std::collections::HashSet::new();
    for weak in rows
        .iter()
        .filter(|r| {
            r.kind == Kind::Value
                && !r.manual
                && !r.remove
                && !r.removal_requested
                && r.review_choice.is_none()
                && !r.independently_confirmed
                && r.numeric_only
                && r.confidence.is_some_and(|score| score < 0.85)
                && matches!(r.text.trim().as_bytes(), [b'0'..=b'9'])
        })
        .take(128)
    {
        let mut candidates = rows.iter().filter(|r| {
            r.kind == Kind::Value
                && !r.manual
                && r.independently_confirmed
                && matches!(r.review_choice, None | Some(ReviewChoice::Remove))
                && r.confidence.unwrap_or_default() >= 0.95
                && r.number_bbox.is_some()
                && r.rect.contains_center(weak.rect)
                && r.authorized_for_removal()
                && numeric::parse_numeric_reading(&r.text).is_some_and(|p| !p.has_unit_suffix)
                && clipped_digit(rgb, weak.rect, r.effective_numeric_rect())
        });
        let Some(full) = candidates.next() else {
            continue;
        };
        if candidates.next().is_some() {
            continue;
        }
        let number = full.effective_numeric_rect();
        let mut units = rows.iter().filter(|unit| {
            unit.kind == Kind::Unit
                && !unit.remove
                && !unit.manual
                && unit.confidence.unwrap_or_default() >= 0.85
                && (numeric::is_known_unit(&unit.text) || unit.text == "m")
                && unit.rect.x >= number.x + number.w - 1. / rgb.width() as f32
                && (unit.rect.x - number.x - number.w) * rgb.width() as f32
                    <= number.h * rgb.height() as f32 * 2.
                && (unit.rect.y + unit.rect.h * 0.5 - number.y - number.h * 0.5).abs()
                    <= unit.rect.h.max(number.h) * 0.5
        });
        let Some(unit) = units.next() else {
            continue;
        };
        if units.next().is_some()
            || rows
                .iter()
                .any(|r| r.uid != weak.uid && r.uid != full.uid && r.rect.iou(weak.rect) > 0.)
        {
            continue;
        }
        let mut proposal = full.clone();
        proposal.review_choice = None;
        if field(rgb, &proposal, rows, &unit.text)
            .is_some_and(|frame| frame.contains_center(unit.rect))
        {
            retired.insert(weak.uid);
        }
    }
    rows.retain(|r| !retired.contains(&r.uid));
}

/// An unconfirmed compound is only an OCR agenda. Both local source paths
/// must reproduce its complete printed number and suffix before promotion.
pub(super) fn verify(
    rgb: &RgbImage,
    rows: &mut Vec<Region>,
    models: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    check_cancel(cancel)?;
    apply(rgb, rows);
    separated::verify(rgb, rows, cancel, |image, unit| {
        if unit {
            field_checks::flow_suffix(models, image, cancel)
        } else {
            field_checks::reread(models, image, BoxN::default(), cancel)
        }
    })?;
    let candidates = rows
        .iter()
        .enumerate()
        .filter_map(|(index, r)| {
            if r.kind != Kind::Label
                || r.independently_confirmed
                || r.confidence.unwrap_or_default() < 0.90
            {
                return None;
            }
            let (number, unit) = compound(&r.text)?;
            field(rgb, r, rows, &unit)?;
            Some((index, number, unit))
        })
        .take(32)
        .collect::<Vec<_>>();
    for (index, expected_number, expected_unit) in candidates {
        check_cancel(cancel)?;
        let Some((fresh, score)) = field_checks::reread(models, rgb, rows[index].rect, cancel)?
        else {
            continue;
        };
        let Some((number, unit)) = compound(&fresh) else {
            continue;
        };
        let agreement = numeric::parse_numeric_reading(&number)
            .zip(numeric::parse_numeric_reading(&expected_number))
            .is_some_and(|(a, b)| numeric::numbers_agree(&a, &b));
        if unit == expected_unit && agreement {
            rows[index].independently_confirmed = true;
            rows[index].confidence = Some(score.min(rows[index].confidence.unwrap_or(score)));
        }
    }
    apply(rgb, rows);
    Ok(())
}

// Two OCR paths may agree on the complete word before its digital point
// caption is associated. Reclassify that occurrence only after the same
// physical field proof required for an ordinary discrete-status reading.
fn promote_states(rgb: &RgbImage, rows: &mut [Region]) {
    let mut confirmed = Vec::new();
    for (index, r) in rows.iter().enumerate() {
        if r.kind != Kind::Label
            || r.manual
            || r.review_choice.is_some()
            || !r.independently_confirmed
            || r.confidence.unwrap_or_default() < 0.90
            || numeric::discrete_state_key(&r.text).is_none()
            || rows.iter().any(|other| {
                other.uid != r.uid
                    && (other.manual
                        || matches!(other.kind, Kind::Protect | Kind::Unit)
                        || other.review_choice.is_some())
                    && other.rect.iou(r.rect) > 0.
            })
        {
            continue;
        }
        let anchors = rows.iter().filter(|tag| {
            tag.kind == Kind::Tag
                && !tag.manual
                && tag.confidence.unwrap_or_default() >= 0.90
                && is_digital_state_tag(&tag.text)
        });
        if digital_state_field(rgb, &r.text, r.rect, anchors.map(|tag| tag.rect))
            .is_some_and(|field| field.contains_center(r.rect))
        {
            confirmed.push(index);
        }
    }
    for index in confirmed {
        let r = &mut rows[index];
        r.kind = Kind::Status;
        r.remove = true;
        r.removal_requested = true;
    }
}

fn retire_shadows(rgb: &RgbImage, rows: &mut Vec<Region>) {
    let mut retired = std::collections::HashSet::new();
    for label in rows.iter().filter(|r| {
        r.kind == Kind::Label
            && !r.manual
            && r.review_choice.is_none()
            && r.confidence.unwrap_or_default() >= 0.85
    }) {
        let parsed = compound(&label.text).or_else(|| {
            let suffix = label.text.trim().strip_prefix(['O', 'o'])?.trim();
            numeric::is_known_unit(suffix).then(|| ("0".to_string(), suffix.to_string()))
        });
        let Some((number, suffix)) = parsed else {
            continue;
        };
        let Some(expected) = numeric::parse_numeric_reading(&number) else {
            continue;
        };
        let Some(frame) = field(rgb, label, rows, &suffix) else {
            continue;
        };
        let inside = |r: &Region| {
            r.uid != label.uid
                && !r.manual
                && frame.contains_center(r.rect)
                && label.rect.contains_center(r.rect)
                && (label.rect.y + label.rect.h * 0.5 - r.rect.y - r.rect.h * 0.5).abs()
                    <= label.rect.h.max(r.rect.h) * 0.5
        };
        let numbers: Vec<_> = rows
            .iter()
            .filter(|r| {
                inside(r)
                    && r.kind == Kind::Value
                    && r.remove
                    && r.numeric_only
                    && r.independently_confirmed
                    && r.review_choice != Some(ReviewChoice::Keep)
                    && r.number_bbox.is_some()
                    && numeric::parse_numeric_reading(&r.text).is_some_and(|p| {
                        !p.has_unit_suffix
                            && (numeric::numbers_agree(&p, &expected)
                                || !label.independently_confirmed
                                    && number.starts_with(['.', ','])
                                    && r.text.trim().ends_with(&number)
                                    && label.rect.x > r.rect.x + r.rect.w * 0.15
                                    && split_number_unit_with_upscale_fallback(
                                        rgb,
                                        label.rect,
                                        number.chars().count(),
                                        suffix.chars().filter(|c| !c.is_whitespace()).count(),
                                    )
                                    .is_some_and(
                                        |(part, _)| {
                                            let (a, b, c, d) = r
                                                .effective_numeric_rect()
                                                .to_pixel_rect(rgb.width(), rgb.height());
                                            let (l, t, u, v) =
                                                part.to_pixel_rect(rgb.width(), rgb.height());
                                            l + 1 >= a && t + 1 >= b && u <= c + 1 && v <= d + 1
                                        },
                                    ))
                    })
            })
            .collect();
        let units: Vec<_> = rows
            .iter()
            .filter(|r| {
                inside(r)
                    && r.kind == Kind::Unit
                    && !r.remove
                    && r.text.trim().eq_ignore_ascii_case(&suffix)
                    && r.confidence.unwrap_or_default() >= 0.85
            })
            .collect();
        if let ([value], [unit]) = (numbers.as_slice(), units.as_slice()) {
            if value.rect.x + value.rect.w <= unit.rect.x + 1. / rgb.width() as f32
                && union_boxes(&[value.rect, unit.rect])
                    .is_some_and(|b| b.iou(label.rect) >= 0.5 && b.contains_center(label.rect))
            {
                retired.insert(label.uid);
            }
        }
    }
    rows.retain(|r| !retired.contains(&r.uid));
}

#[cfg(test)]
mod tests {
    use super::*;
    use ab_glyph::FontRef;
    use image::Rgb;
    use imageproc::drawing::{draw_text_mut, text_size};

    fn region(text: &str, kind: Kind, rect: BoxN) -> Region {
        Region {
            text: text.into(),
            kind,
            rect,
            uid: crate::model::new_region_id(),
            confidence: Some(0.99),
            independently_confirmed: kind == Kind::Label,
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            removal_requested: false,
            review_choice: None,
        }
    }
    fn fixture(number: &str, unit: &str, tag: &str, row: bool) -> (RgbImage, Vec<Region>) {
        let font =
            FontRef::try_from_slice(include_bytes!("../../runtime/models/NotoSans-Regular.ttf"))
                .unwrap();
        let mut image = RgbImage::from_pixel(800, 240, Rgb([192; 3]));
        for y in 105..161 {
            for x in 365..775 {
                image.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        let (nw, nh) = text_size(32., &font, number);
        let (uw, uh) = text_size(32., &font, unit);
        let unit_x = 410 + nw + 16;
        draw_text_mut(&mut image, Rgb([20; 3]), 410, 115, 32., &font, number);
        draw_text_mut(
            &mut image,
            Rgb([20; 3]),
            unit_x as i32,
            115,
            32.,
            &font,
            unit,
        );
        let mut rows = vec![region(
            &format!("{number}{unit}"),
            Kind::Label,
            BoxN {
                x: 408. / 800.,
                y: 113. / 240.,
                w: (nw + uw + 20) as f32 / 800.,
                h: (nh.max(uh) + 4) as f32 / 240.,
            },
        )];
        rows.push(region(
            tag,
            Kind::Tag,
            if row {
                BoxN {
                    x: 40. / 800.,
                    y: 118. / 240.,
                    w: 120. / 800.,
                    h: 24. / 240.,
                }
            } else {
                BoxN {
                    x: 420. / 800.,
                    y: 76. / 240.,
                    w: 160. / 800.,
                    h: 24. / 240.,
                }
            },
        ));
        if row {
            rows.push(region(
                "FLOW MEASUREMENT",
                Kind::Label,
                BoxN {
                    x: 180. / 800.,
                    y: 118. / 240.,
                    w: 170. / 800.,
                    h: 24. / 240.,
                },
            ));
        }
        (image, rows)
    }
    #[test]
    fn compact_amperes_need_two_straight_stems_for_an_ambiguous_instrument() {
        let (mut source, mut rows) = fixture("-0.03", "A", "I1-5678B-05", false);
        for y in 79..98 {
            for x in (422..426).chain(430..434) {
                source.put_pixel(x, y, Rgb([128; 3]));
            }
        }
        let mut hooked = source.clone();
        hooked.put_pixel(429, 80, Rgb([128; 3]));
        let mut blocked = rows.clone();
        apply(&hooked, &mut blocked);
        assert_eq!(blocked, rows);
        let tag = rows[1].clone();
        apply(&source, &mut rows);
        assert!(rows[0].authorized_for_removal());
        assert_eq!(rows[0].text, "-0.03");
        assert_eq!(rows[1], tag);
        assert_eq!(rows[2].kind, Kind::Unit);
        assert_eq!(rows[2].text, "A");
        assert!(!rows[2].remove);
    }

    #[test]
    fn confirmed_compounds_need_a_real_field_and_above_or_same_row_instrument() {
        for row in [false, true] {
            for (number, unit, tag) in [
                ("0.58", "μmpp", "VI-1234-01"),
                ("-0.01", "m/s", "FI-2345-02"),
                ("24.52", "g", "FI-3456-03"),
                ("1.04", "kg/Sm3", "FI-4567-04"),
                ("0.00", "A", "II-5678-05"),
                ("13.87", "m", "LI-6789-06"),
            ] {
                let (source, mut rows) = fixture(number, unit, tag, row);
                let old_uid = rows[0].uid;
                apply(&source, &mut rows);
                let value = rows.iter().find(|r| r.uid == old_uid).unwrap();
                assert_eq!(value.kind, Kind::Value, "{number}{unit}, row={row}");
                assert_eq!(value.text, number);
                assert!(value.remove && value.numeric_only && value.independently_confirmed);
                let preserved = rows.iter().find(|r| r.kind == Kind::Unit).unwrap();
                assert_eq!(preserved.text, unit);
                assert_eq!(preserved.review_choice, Some(ReviewChoice::Keep));
                assert!(!preserved.remove);
                assert!(value.rect.x + value.rect.w <= preserved.rect.x + 1. / 800.);
                let once = rows.clone();
                apply(&source, &mut rows);
                assert_eq!(rows, once);
            }
        }
    }
    #[test]
    fn promoted_numbers_clear_the_source_digits_and_preserve_every_unit_pixel() {
        for (number, unit, tag) in [
            ("0.58", "μmpp", "VI-1234-01"),
            ("-0.01", "m/s", "FI-2345-02"),
            ("13.87", "m", "LI-3456-03"),
        ] {
            let (source, mut rows) = fixture(number, unit, tag, false);
            apply(&source, &mut rows);
            let value = rows.iter().find(|r| r.kind == Kind::Value).unwrap();
            let (a, b, c, d) = value.rect.to_pixel_rect(source.width(), source.height());
            let unit = rows.iter().find(|r| r.kind == Kind::Unit).unwrap();
            let (l, t, r, bottom) = unit.rect.to_pixel_rect(source.width(), source.height());
            let mut page = crate::model::Page::new(
                0,
                "compound proof".into(),
                crate::model::Source::Image("unused.png".into()),
            );
            page.regions = rows;
            let settings = crate::model::Settings {
                trim_system_chrome: false,
                deskew: false,
                remove_dynamic_status: false,
                remove_colored_borders: false,
                clean_experion_controls: false,
                ..Default::default()
            };
            let after =
                processing::clean(&DynamicImage::ImageRgb8(source.clone()), &page, &settings);
            assert!(
                (b..d)
                    .flat_map(|y| (a..c).map(move |x| (x, y)))
                    .all(|(x, y)| crate::pixel_ops::luma(after.get_pixel(x, y).0) >= 180),
                "{number}"
            );
            for y in t..bottom {
                for x in l..r {
                    assert_eq!(
                        after.get_pixel(x, y),
                        source.get_pixel(x, y),
                        "unit at{x},{y}"
                    );
                }
            }
            for y in [104, 161] {
                for x in 365..775 {
                    assert_eq!(
                        after.get_pixel(x, y),
                        source.get_pixel(x, y),
                        "field contour at{x},{y}"
                    );
                }
            }
        }
    }
    #[test]
    fn compounds_do_not_override_unconfirmed_static_manual_or_other_column_text() {
        for variant in 0..6 {
            let (mut image, mut rows) = fixture("0.00", "A", "II-5678-05", false);
            match variant {
                0 => rows[0].independently_confirmed = false,
                1 => rows[0].review_choice = Some(ReviewChoice::Keep),
                2 => rows[0].manual = true,
                3 => {
                    rows.pop();
                }
                4 => {
                    rows[1].text = "PI-5678-05".into();
                }
                _ => {
                    image = RgbImage::from_pixel(800, 240, Rgb([192; 3]));
                }
            }
            let before = rows.clone();
            apply(&image, &mut rows);
            assert_eq!(rows, before, "variant{variant}");
        }
        let (image, mut rows) = fixture("1.04", "kg/Sm3", "FI-4567-04", true);
        rows.push(region(
            "FI-9999-09",
            Kind::Tag,
            BoxN {
                x: 360. / 800.,
                y: 118. / 240.,
                w: 30. / 800.,
                h: 24. / 240.,
            },
        ));
        let before = rows.clone();
        apply(&image, &mut rows);
        assert_eq!(rows, before);
        for text in ["NLL 588mm", "LIMIT 0.58 μmpp", "20PUMP"] {
            assert!(compound(text).is_none(), "{text}");
        }
    }
    #[test]
    fn weak_compound_shadow_retires_only_over_existing_confirmed_number_and_preserved_unit() {
        let (image, mut rows) = fixture("0", "Barg", "PIC-1234-01", false);
        rows[0].text = "O Barg".into();
        rows[0].independently_confirmed = false;
        let shadow = rows[0].uid;
        let (number, unit) =
            split_number_unit_with_upscale_fallback(&image, rows[0].rect, 1, 4).unwrap();
        let mut value = region("0", Kind::Value, number);
        value.remove = true;
        value.numeric_only = true;
        value.number_bbox = Some(number);
        value.independently_confirmed = true;
        let mut suffix = region("Barg", Kind::Unit, unit);
        suffix.review_choice = Some(ReviewChoice::Keep);
        rows.extend([value.clone(), suffix.clone()]);
        for choice in [ReviewChoice::Keep, ReviewChoice::Pending] {
            let mut guarded = rows.clone();
            guarded[0].review_choice = Some(choice);
            let expected = guarded.clone();
            apply(&image, &mut guarded);
            assert_eq!(guarded, expected);
        }
        let mut unconfirmed = rows.clone();
        unconfirmed[2].independently_confirmed = false;
        let before = unconfirmed.clone();
        apply(&image, &mut unconfirmed);
        assert_eq!(unconfirmed, before);
        apply(&image, &mut rows);
        assert!(!rows.iter().any(|r| r.uid == shadow));
        assert_eq!(rows.iter().find(|r| r.uid == value.uid), Some(&value));
        assert_eq!(rows.iter().find(|r| r.uid == suffix.uid), Some(&suffix));
    }
    #[test]
    fn a_digit_cap_requires_continuing_ink_inside_one_confirmed_field() {
        let (mut image, mut rows) = fixture("25.49", "DegC", "TI-1234-01", false);
        // Both the compound and the split number must see the complete
        // right wall inside the bounded eight-glyph field search.
        for y in 105..161 {
            for x in 720..775 {
                image.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        apply(&image, &mut rows);
        assert_eq!(rows[0].kind, Kind::Value);
        rows[0].review_choice = Some(ReviewChoice::Remove);
        let expected = rows.clone();
        let (l, t, r, b) = rows[0].rect.to_pixel_rect(800, 240);
        let x = r - 10;
        let y = t + 2;
        assert!(x > l && y + 9 < b);
        for j in y..y + 9 {
            for i in x..x + 5 {
                image.put_pixel(i, j, Rgb([45; 3]));
            }
        }
        let cap = BoxN {
            x: x as f32 / 800.,
            y: y as f32 / 240.,
            w: 5. / 800.,
            h: 6. / 240.,
        };
        let mut weak = region("1", Kind::Value, cap);
        weak.numeric_only = true;
        weak.confidence = Some(0.78);
        rows.push(weak);
        for variant in 0..11 {
            let mut source = image.clone();
            let mut guarded = rows.clone();
            match variant {
                0 => guarded[3].review_choice = Some(ReviewChoice::Keep),
                1 => guarded[3].review_choice = Some(ReviewChoice::Pending),
                2 => guarded[3].manual = true,
                3 => guarded[3].independently_confirmed = true,
                4 => guarded[0].independently_confirmed = false,
                5 => guarded[0].review_choice = Some(ReviewChoice::Keep),
                6 => {
                    guarded.remove(2);
                }
                7 => {
                    guarded.remove(1);
                }
                8 => guarded.push(region("guard", Kind::Protect, cap)),
                9 => guarded[3].rect.x = 0.01,
                _ => {
                    for j in t..b {
                        for i in l..r {
                            source.put_pixel(i, j, Rgb([221; 3]));
                        }
                    }
                }
            }
            let before = guarded.clone();
            retire_value_fragments(&source, &mut guarded);
            assert_eq!(guarded, before, "unexpected retirement on guard{variant}");
        }
        retire_value_fragments(&image, &mut rows);
        assert_eq!(rows, expected);
        retire_value_fragments(&image, &mut rows);
        assert_eq!(rows, expected);
    }
    #[test]
    fn a_weak_fraction_shadow_cannot_protect_part_of_a_corroborated_whole_reading() {
        let (source, mut rows) = fixture("1.04", "kg/Sm3", "FI-1234-01", true);
        let mut part = rows[0].clone();
        part.uid = crate::model::new_region_id();
        part.text = ".04kg/Sm3".into();
        part.independently_confirmed = false;
        part.rect.x += 16. / 800.;
        part.rect.w -= 16. / 800.;
        rows.push(part);
        let uid = rows.last().unwrap().uid;
        for variant in 0..4 {
            let mut guarded = rows.clone();
            let last = guarded.last_mut().unwrap();
            match variant {
                0 => last.review_choice = Some(ReviewChoice::Keep),
                1 => last.review_choice = Some(ReviewChoice::Pending),
                2 => last.independently_confirmed = true,
                _ => last.text = "2.04kg/Sm3".into(),
            }
            apply(&source, &mut guarded);
            assert!(guarded.iter().any(|r| r.uid == uid), "guard{variant}");
        }
        apply(&source, &mut rows);
        assert!(!rows.iter().any(|r| r.uid == uid));
        assert_eq!(rows.iter().filter(|r| r.kind == Kind::Value).count(), 1);
        assert_eq!(rows.iter().filter(|r| r.kind == Kind::Unit).count(), 1);
    }
    #[test]
    fn an_ocr_o_needs_a_single_centered_zero_counter_inside_a_numeric_field() {
        for source in ["0", "6", "8", "9", "A"] {
            let (image, mut rows) = fixture(source, "Barg", "PIC-1234-01", false);
            rows[0].text = "O Barg".into();
            rows[0].independently_confirmed = false;
            let before = rows.clone();
            apply(&image, &mut rows);
            if source == "0" {
                assert_eq!(rows[0].kind, Kind::Value);
                assert_eq!(rows[0].text, "0");
            } else {
                assert_eq!(rows, before, "{source} is not proved zero");
            }
        }
        let (image, mut rows) = fixture("0", "Barg", "PIC-1234-01", false);
        rows[0].text = "O Barg".into();
        rows[0].independently_confirmed = false;
        rows.pop();
        let before = rows.clone();
        apply(&image, &mut rows);
        assert_eq!(rows, before);
    }
    #[test]
    fn a_corroborated_state_label_still_needs_its_digital_point_and_real_field() {
        for (word, tag) in [
            ("NORMAL", "XS-1234-01"),
            ("ACTVTD", "LALL-1234-02"),
            ("STOP", "HS-1234-03"),
        ] {
            let (source, mut rows) = fixture(word, "", tag, false);
            apply(&source, &mut rows);
            assert_eq!(rows[0].kind, Kind::Status, "{word}");
            assert!(rows[0].remove && rows[0].independently_confirmed);
        }
        for variant in 0..6 {
            let (mut image, mut rows) = fixture("NORMAL", "", "XS-1234-01", false);
            match variant {
                0 => rows[0].independently_confirmed = false,
                1 => rows[0].review_choice = Some(ReviewChoice::Keep),
                2 => rows[0].manual = true,
                3 => rows[1].text = "PI-1234-01".into(),
                4 => rows[1].rect.x = 0.01,
                _ => image = RgbImage::from_pixel(800, 240, Rgb([192; 3])),
            }
            let before = rows.clone();
            apply(&image, &mut rows);
            assert_eq!(rows, before, "variant{variant}");
        }
    }
    // Exercise the physical split without loading OCR models in public tests.
    // Each bar stands for a separate glyph. The injected recognizer must still
    // return the complete numeric text at the normal two-path confidence.
    #[test]
    fn separated_readings_need_a_tag_a_closed_field_and_a_matching_digit_only_reread() {
        let bounds = |x: u32, y: u32, w: u32, h: u32| BoxN {
            x: x as f32 / 800.,
            y: y as f32 / 300.,
            w: w as f32 / 800.,
            h: h as f32 / 300.,
        };
        for (number, suffix, tag) in [
            ("34", "scth", "FI-1234-05"),
            ("-1", "scth", "FIC-1234-05"),
            ("0", "s cth", "FI-1234-05"),
            ("0", "s cfh", "FI-1234-05"),
            ("4", "lp", "FQI-1234-05"),
            ("32", "DegC", "TI-1234-05"),
            ("0.0", "%", "FIC-1234-05"),
        ] {
            let decimal = number == "0.0";
            let totalizer = suffix == "lp";
            let mut rgb = RgbImage::from_pixel(800, 300, Rgb([192; 3]));
            let mut paint = |x, y, u, b, tone| {
                for j in y..b {
                    for i in x..u {
                        rgb.put_pixel(i, j, Rgb([tone; 3]));
                    }
                }
            };
            paint(184, 115, 568, if totalizer { 219 } else { 175 }, 221);
            if number.starts_with('-') {
                paint(350, 147, 363, 151, 19);
            } else {
                paint(350, 126, 372, 162, 19);
            }
            let end = if decimal {
                paint(378, 157, 384, 162, 19);
                paint(391, 126, 413, 162, 19);
                413
            } else if totalizer || number == "0" {
                372
            } else {
                paint(378, 126, 400, 162, 19);
                400
            };
            paint(end + 12, 132, end + 23, 162, 20);
            paint(end + 29, 132, end + 47, 162, 20);
            let mut rows = vec![region(tag, Kind::Tag, bounds(310, 62, 146, 35))];
            if totalizer || matches!(suffix, "scth" | "s cth" | "s cfh") {
                let mut word = region(
                    &format!("{number} {suffix}"),
                    Kind::Label,
                    bounds(341, 116, end + 53 - 341, 55),
                );
                word.independently_confirmed = false;
                if suffix.contains(' ') {
                    word.confidence = Some(0.94);
                }
                rows.push(word);
                if totalizer {
                    let mut alias = rows[1].clone();
                    alias.uid = crate::model::new_region_id();
                    alias.text = format!("{number}{suffix}");
                    rows.push(alias);
                    rows.push(region("DAY", Kind::Label, bounds(200, 120, 72, 42)));
                    rows.push(region("CUM", Kind::Label, bounds(200, 171, 72, 42)));
                }
            } else {
                let mut v = if decimal {
                    region("0", Kind::Value, bounds(389, 121, 26, 48))
                } else {
                    region(number, Kind::Value, bounds(346, 106, 57, 78))
                };
                v.numeric_only = true;
                v.number_bbox = Some(v.rect);
                v.independently_confirmed = true;
                v.remove = decimal;
                rows.push(v);
                let mut unit = region(suffix, Kind::Unit, bounds(end + 9, 121, 48, 48));
                unit.independently_confirmed = true;
                unit.review_choice = Some(ReviewChoice::Keep);
                rows.push(unit);
                if decimal {
                    rows.push(region("0.", Kind::Label, bounds(346, 123, 42, 45)));
                    let mut weak = region("1.0", Kind::Value, bounds(368, 126, 53, 36));
                    weak.numeric_only = true;
                    weak.confidence = Some(0.86);
                    rows.push(weak);
                }
            }
            let verify = |img: &RgbImage, rows: &mut Vec<Region>, fresh: &str, score| {
                separated::verify(img, rows, &AtomicBool::new(false), |crop, unit| {
                    assert!(crop.width() < 100);
                    let spelling = if suffix == "s cfh" { "scfh" } else { "scth" };
                    Ok(Some((
                        if unit { spelling } else { fresh }.to_owned(),
                        score,
                    )))
                })
                .unwrap()
            };
            for variant in 0..8 {
                let mut proposed = rows.clone();
                let mut image = rgb.clone();
                match variant {
                    0 => proposed[0].text = "PUMP-1234-05".into(),
                    1 => proposed[1].manual = true,
                    2 => proposed[1].review_choice = Some(ReviewChoice::Keep),
                    3 => proposed[1].review_choice = Some(ReviewChoice::Pending),
                    4 => image = RgbImage::from_pixel(800, 300, Rgb([221; 3])),
                    5 if totalizer => {
                        proposed.pop();
                    }
                    5 => proposed.push(region("keep", Kind::Protect, bounds(353, 130, 8, 27))),
                    _ => {}
                }
                let before = proposed.clone();
                verify(
                    &image,
                    &mut proposed,
                    if variant == 6 { "87" } else { number },
                    if variant == 7 { 0.94 } else { 0.99 },
                );
                assert_eq!(proposed, before, "{number} {suffix} variant {variant}");
            }
            let tag_before = rows[0].clone();
            if suffix.starts_with('s') {
                let mut other = rows.clone();
                other[0].text = "TI-1234-05".into();
                let original = other.clone();
                verify(&rgb, &mut other, number, 0.99);
                assert_eq!(other, original);
            }
            if number.starts_with('-') {
                let mut copy = rows.clone();
                verify(&rgb, &mut copy, "1", 0.99);
                assert_eq!(copy, rows);
                let mut wire = rgb.clone();
                for x in 350..378 {
                    wire.put_pixel(x, 148, Rgb([19; 3]));
                    wire.put_pixel(x, 149, Rgb([19; 3]));
                }
                verify(&wire, &mut copy, number, 0.99);
                assert_eq!(copy, rows);
            }
            if suffix.contains(' ') {
                for (word, score) in [("sch", 0.99), ("scth", 0.94)] {
                    let mut copy = rows.clone();
                    separated::verify(&rgb, &mut copy, &AtomicBool::new(false), |_, unit| {
                        Ok(Some(if unit {
                            (word.to_owned(), score)
                        } else {
                            (number.to_owned(), 0.99)
                        }))
                    })
                    .unwrap();
                    assert_eq!(copy, rows);
                }
            }
            verify(&rgb, &mut rows, number, 0.99);
            assert_eq!(rows[0], tag_before);
            assert_eq!(rows.len(), if totalizer { 5 } else { 3 }, "{suffix}");
            let value = &rows[1];
            assert_eq!(value.text, number);
            assert!(value.authorized_for_removal() && value.independently_confirmed);
            let unit = rows.iter().find(|r| r.kind == Kind::Unit).unwrap();
            let expected = if suffix.starts_with('s') {
                "scfh"
            } else {
                suffix
            };
            assert_eq!(unit.text, expected);
            assert_eq!(unit.review_choice, Some(ReviewChoice::Keep));
            assert!(unit.rect.x > value.rect.x + value.rect.w);
            let before = rows.clone();
            verify(&rgb, &mut rows, number, 0.99);
            assert_eq!(before, rows);
        }
    }

    #[test]
    #[ignore = "Requires a private native flow sample and verified local OCR models"]
    fn native_signed_flow_keeps_the_original_unit_and_verifies_the_minus() {
        let dir = std::path::PathBuf::from(std::env::var_os("HMI_SIGNED_FLOW_SAMPLE").unwrap());
        let q: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("quality.json")).unwrap()).unwrap();
        let mut rows: Vec<Region> = serde_json::from_value(q["regions"].clone()).unwrap();
        let (w, h) = serde_json::from_value(q["source_dimensions"].clone()).unwrap();
        let crop: BoxN = serde_json::from_value(q["source_crop"].clone()).unwrap();
        let (x, y, _, _) = crop.to_pixel_rect(w, h);
        let mut image = RgbImage::from_pixel(w, h, Rgb([192; 3]));
        let native = image::open(dir.join("original-crop.png"))
            .unwrap()
            .into_rgb8();
        image::imageops::replace(&mut image, &native, x.into(), y.into());
        let target = rows.iter().find(|v| v.text == "-1 scth").unwrap().clone();
        let cancel = AtomicBool::new(false);
        let models = models_dir().unwrap();
        separated::verify(&image, &mut rows, &cancel, |sample, unit| {
            if unit {
                field_checks::flow_suffix(&models, sample, &cancel)
            } else {
                field_checks::reread(&models, sample, BoxN::default(), &cancel)
            }
        })
        .unwrap();
        let value = rows.iter().find(|v| v.uid == target.uid).unwrap();
        assert_eq!(value.text, "-1");
        assert!(value.authorized_for_removal() && value.independently_confirmed);
        let suffix = rows
            .iter()
            .find(|v| v.kind == Kind::Unit && target.rect.contains_center(v.rect))
            .unwrap();
        assert_eq!(suffix.text, "scfh");
        assert_eq!(suffix.review_choice, Some(ReviewChoice::Keep));
        assert!(value.rect.x + value.rect.w < suffix.rect.x);
    }

    #[test]
    fn temperature_zero_needs_both_a_trusted_unit_and_a_numeric_reread() {
        let bounds = |x: u32, y: u32, w: u32, h: u32| BoxN {
            x: x as f32 / 800.,
            y: y as f32 / 300.,
            w: w as f32 / 800.,
            h: h as f32 / 300.,
        };
        let mut rgb = RgbImage::from_pixel(800, 300, Rgb([192; 3]));
        for y in 115..175 {
            for x in 184..568 {
                let dark =
                    (126..162).contains(&y) && ((350..372).contains(&x) || (390..450).contains(&x));
                rgb.put_pixel(x, y, Rgb([if dark { 19 } else { 221 }; 3]));
            }
        }
        let mut original = vec![
            region("TI-1234-05", Kind::Tag, bounds(310, 62, 146, 35)),
            region("O DegC", Kind::Label, bounds(346, 121, 110, 48)),
            region("DegC", Kind::Unit, bounds(383, 122, 73, 46)),
        ];
        original[1].independently_confirmed = false;
        original[2].independently_confirmed = true;
        original[2].review_choice = Some(ReviewChoice::Keep);
        // The two sides of this glyph are entirely colored antialiasing.
        // With one side missing, the two caps do not prove a number.
        let mut ring = rgb.clone();
        for y in 131..157 {
            for x in 350..372 {
                let px = match x {
                    350..=353 => [189, 122, 45],
                    368..=371 => [45, 122, 189],
                    _ => [221; 3],
                };
                ring.put_pixel(x, y, Rgb(px));
            }
        }
        for valid in [true, false] {
            let mut rows = original.clone();
            if !valid {
                for y in 131..157 {
                    for x in 368..372 {
                        ring.put_pixel(x, y, Rgb([221; 3]));
                    }
                }
            }
            separated::verify(&ring, &mut rows, &AtomicBool::new(false), |_, _| {
                Ok(Some(("0".into(), 0.99)))
            })
            .unwrap();
            if valid {
                assert!(rows[1].authorized_for_removal());
                assert_eq!(rows[2], original[2]);
            } else {
                assert_eq!(rows, original);
            }
        }
        let mut previous = None;
        for offset in [-0.4_f32, 0., 0.4] {
            let mut rows = original.clone();
            rows[1].rect.y += offset / rgb.height() as f32;
            separated::verify(&rgb, &mut rows, &AtomicBool::new(false), |patch, _| {
                assert_eq!(previous.get_or_insert_with(|| patch.clone()), patch);
                Ok(Some(("0".into(), 0.99)))
            })
            .unwrap();
            assert!(rows[1].authorized_for_removal());
            assert_eq!(rows[2], original[2]);
        }
        for variant in 0..7 {
            let mut rows = original.clone();
            match variant {
                1 => rows[0].text = "FI-1234-05".into(),
                2 => rows[2].independently_confirmed = false,
                3 => rows[1].manual = true,
                4 => rows.push(region("guard", Kind::Protect, bounds(350, 125, 7, 7))),
                _ => {}
            }
            let before = rows.clone();
            separated::verify(&rgb, &mut rows, &AtomicBool::new(false), |_, unit| {
                assert!(!unit);
                Ok(Some((
                    if variant == 5 { "O" } else { "0" }.into(),
                    if variant == 6 { 0.94 } else { 0.99 },
                )))
            })
            .unwrap();
            if variant == 0 {
                assert_eq!(rows[1].text, "0");
                assert!(rows[1].authorized_for_removal());
                assert_eq!(rows[0], original[0]);
                assert_eq!(rows[2], original[2]);
                assert!(rows[1].rect.x + rows[1].rect.w < rows[2].rect.x);
            } else {
                assert_eq!(rows, before, "variant {variant}");
            }
        }
    }

    #[test]
    #[ignore = "Requires the private native QA corpus; replays automatic rows, not external reference positions"]
    fn private_native_compound_replay() {
        replay(false);
    }
    #[test]
    #[ignore = "Private native source pixels and verified OCR models; anchored two-path rechecks"]
    fn private_native_compound_verification() {
        replay(true);
    }
    fn replay(with_ocr: bool) {
        let root = std::path::PathBuf::from(
            std::env::var_os("HMI_NUMERIC_REPLAY_ROOT").expect("private corpus"),
        );
        let report = std::path::PathBuf::from(
            std::env::var_os("HMI_NUMERIC_REPLAY_REPORT").expect("new report path"),
        );
        assert!(!report.exists());
        let mut cases = Vec::new();
        let mut changed = 0;
        let mut paths = std::fs::read_dir(root)
            .unwrap()
            .map(|p| p.unwrap().path())
            .filter(|p| p.join("quality.json").is_file())
            .collect::<Vec<_>>();
        paths.sort();
        if let Ok(selected) = std::env::var("HMI_NUMERIC_REPLAY_CASES") {
            paths.retain(|p| {
                selected
                    .split(',')
                    .any(|name| p.file_name().unwrap() == name.trim())
            });
        }
        for folder in paths {
            let q: serde_json::Value =
                serde_json::from_slice(&std::fs::read(folder.join("quality.json")).unwrap())
                    .unwrap();
            let mut rows: Vec<Region> = serde_json::from_value(q["regions"].clone()).unwrap();
            let before = rows.clone();
            let size = (
                q["source_dimensions"][0].as_u64().unwrap() as u32,
                q["source_dimensions"][1].as_u64().unwrap() as u32,
            );
            let crop: BoxN = serde_json::from_value(q["source_crop"].clone()).unwrap();
            let mut source = RgbImage::from_pixel(size.0, size.1, Rgb([192; 3]));
            let original = image::open(folder.join("original-crop.png"))
                .unwrap()
                .into_rgb8();
            let (x, y, _, _) = crop.to_pixel_rect(size.0, size.1);
            image::imageops::replace(&mut source, &original, i64::from(x), i64::from(y));
            if with_ocr {
                verify(
                    &source,
                    &mut rows,
                    &models_dir().expect("verified OCR models"),
                    &AtomicBool::new(false),
                )
                .unwrap();
            } else {
                apply(&source, &mut rows);
            }
            retire_value_fragments(&source, &mut rows);
            let mut changes = Vec::new();
            for old in &before {
                let after = rows.iter().find(|r| r.uid == old.uid);
                if old.manual || old.review_choice == Some(ReviewChoice::Keep) {
                    assert_eq!(
                        after,
                        Some(old),
                        "Explicit/static selection changed in {}",
                        folder.display()
                    );
                }
                if after != Some(old) {
                    changed += 1;
                    changes.push(serde_json::json!({"uid":old.uid,"before":old,"after":after}));
                }
            }
            cases.push(serde_json::json!({"case":folder.file_name().unwrap().to_string_lossy(),"before":before.len(),"after":rows.len(),"changes":changes}));
        }
        assert!(changed > 0, "The replay did not resolve any compound");
        let scope = if with_ocr {
            "bounded two-path OCR on previously automatic native rows; no full pipeline image QA claimed"
        } else {
            "post-cache replay of previously automatic native rows; no new OCR or image QA claimed"
        };
        std::fs::write(
            report,
            serde_json::to_vec_pretty(
                &serde_json::json!({"scope":scope,"changed":changed,"cases":cases}),
            )
            .unwrap(),
        )
        .unwrap();
    }
}
