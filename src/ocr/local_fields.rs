//! Geometry-directed second reads for cropped tokens. No reference boxes,
//! source names or expected values are used to locate the fields.
use super::*;
use crate::model::ReviewChoice;
use image::Rgb;

fn bounds(img: &RgbImage, (x, y, r, b): context::Bounds) -> BoxN {
    let (w, h) = img.dimensions();
    BoxN {
        x: x as f32 / w as f32,
        y: y as f32 / h as f32,
        w: (r - x) as f32 / w as f32,
        h: (b - y) as f32 / h as f32,
    }
}

fn valve_tag(r: &Region) -> bool {
    r.kind == Kind::Tag
        && !r.manual
        && r.confidence.unwrap_or_default() >= 0.9
        && ["SDV-", "ESDV-", "BDV-", "XV-"]
            .iter()
            .any(|s| r.text.replace(' ', "").starts_with(s))
}

/// Read a plaque without including the black sides as brackets.
/// Both grayscale passes must agree. No seal identified here is removable.
fn plaque(
    rgb: &RgbImage,
    seed: BoxN,
    models: &Path,
    cancel: &AtomicBool,
) -> Result<Option<(BoxN, String, f32)>> {
    let Some((x, y, r, b)) = context::enclosure(rgb, seed, 0, true) else {
        return Ok(None);
    };
    let (w, h) = (r - x, b - y);
    if !(20..=80).contains(&h) || w * 2 < h * 3 || w > h * 3 {
        return Ok(None);
    }
    let black = |i, j| rgb.get_pixel(i, j).0 == [0; 3];
    let side = |i| (y..b).all(|j| black(i, j));
    let line = |j| (x..r).all(|i| black(i, j));
    let l = (x..x + h / 4).take_while(|&i| side(i)).last().unwrap_or(x) + 1;
    let t = (y..y + h / 4).take_while(|&j| line(j)).last().unwrap_or(y) + 1;
    let u = (r - h / 4..r)
        .rev()
        .take_while(|&i| side(i))
        .last()
        .unwrap_or(r - 1);
    let d = (b - h / 4..b)
        .rev()
        .take_while(|&j| line(j))
        .last()
        .unwrap_or(b - 1);
    let mut patch = image::imageops::crop_imm(rgb, l, t, u - l, d - t).to_image();
    let fill = processing::dominant(&patch);
    let paper = processing::luma(fill);
    // A stacked controller can have white ink on dark gray. Reject
    // mixed polarity and colored symbols before attempting an inverse read.
    let inverse = (112..=152).contains(&paper)
        && patch.pixels().all(|p| {
            processing::px_sat(p.0) <= 12 && processing::luma(p.0) >= paper.saturating_sub(6)
        })
        && patch.pixels().any(|p| processing::luma(p.0) >= 244);
    if processing::px_sat(fill) > 12 || !(inverse || (170..=224).contains(&paper)) {
        return Ok(None);
    }
    for p in patch.pixels_mut() {
        let gray = processing::luma(p.0);
        *p = Rgb([if inverse { 255 - gray } else { gray }; 3]);
    }
    let read = |img: &RgbImage| paddle::lines_cancellable(models, img, &[BoxN::default()], cancel);
    let raw = read(&patch)?;
    let high = patch.pixels().map(|p| p[0]).max().unwrap_or(255).max(1);
    for p in patch.pixels_mut() {
        *p = Rgb([(255 * u32::from(p[0]) / u32::from(high)) as u8; 3]);
    }
    let norm = read(&patch)?;
    let ([first], [second]) = (raw.as_slice(), norm.as_slice()) else {
        return Ok(None);
    };
    let score = first.confidence.min(second.confidence);
    let s = first.text.trim();
    if s != second.text.trim()
        || !matches!(s, "PSD" | "ESD" | "UCP" | "LCP")
        || (inverse && !matches!(s, "UCP" | "LCP"))
        || score < 0.9
    {
        return Ok(None);
    }
    Ok(Some((bounds(rgb, (x, y, r, b)), s.to_string(), score)))
}

fn seals(rgb: &RgbImage, rows: &mut Vec<Region>, models: &Path, cancel: &AtomicBool) -> Result<()> {
    let mut budget = 20;
    let mut extra = vec![];
    let mut superseded = std::collections::HashSet::new();
    for v in rows.iter().filter(|r| {
        !r.manual
            && r.review_choice.is_none()
            && r.kind == Kind::Interlock
            && r.confidence.unwrap_or_default() >= 0.75
    }) {
        if budget == 0 {
            break;
        }
        let mut seed = v.rect;
        let stacked =
            matches!(v.text.trim(), "PSD" | "ESD") && v.confidence.unwrap_or_default() >= 0.9;
        if stacked {
            seed.y -= seed.h * 1.1;
        }
        if !seed.valid()
            || !rows.iter().any(|r| {
                valve_tag(r)
                    && r.rect.y < seed.y
                    && seed.y - r.rect.y < seed.h * 3.
                    && (r.rect.x + r.rect.w * 0.5 - seed.x - seed.w * 0.5).abs() < seed.w * 0.65
            })
        {
            continue;
        }
        if rows.iter().any(|r| {
            r.rect.iou(seed) > 0.45
                && (r.manual
                    || r.review_choice.is_some()
                    || r.kind == Kind::Status && crate::safety::preserved_badge(r))
        }) {
            continue;
        }
        budget -= 1;
        let Some((rect, text, score)) = plaque(rgb, seed, models, cancel)? else {
            continue;
        };
        let kind = match (stacked, text.as_str()) {
            (true, "UCP" | "LCP") => Kind::Status,
            (false, "PSD" | "ESD") if v.text.trim_matches(['[', ']', '(', ')']) == text => {
                Kind::Interlock
            }
            _ => continue,
        };
        if seed.iou(rect) < 0.55 || extra.iter().any(|r: &Region| r.rect.iou(rect) > 0.5) {
            continue;
        }
        for r in rows.iter().filter(|r| {
            !r.manual
                && !r.remove
                && r.review_choice.is_none()
                && r.rect.iou(rect) > 0.6
                && matches!(r.kind, Kind::Interlock | Kind::Label)
                && r.confidence.unwrap_or_default() < 0.9
                && r.text.contains(['[', ']'])
        }) {
            superseded.insert(r.uid);
        }
        extra.push(Region {
            uid: crate::model::new_region_id(),
            text,
            kind,
            rect,
            remove: false,
            removal_requested: false,
            confidence: Some(score),
            independently_confirmed: true,
            number_bbox: None,
            numeric_only: false,
            manual: false,
            review_choice: Some(ReviewChoice::Keep),
        });
    }
    rows.retain(|v| !superseded.contains(&v.uid));
    rows.append(&mut extra);
    Ok(())
}

// A terminal D adjacent to the magenta outline of a controller may be a
// clipped quality flag. Read the whole word between the rim and the gap.
fn quality_flag(rgb: &RgbImage, b: BoxN, rows: &[Region]) -> Option<BoxN> {
    let (w, h) = rgb.dimensions();
    let (x, y, r, d) = b.to_pixel_rect(w, h);
    let g = d - y;
    if !(18..=72).contains(&g) || r - x > g * 2 || y < g / 3 || d + g / 3 >= h {
        return None;
    }
    let rail = (x.saturating_sub(g * 3)..x)
        .rev()
        .find(|&i| (y..d).all(|j| rgb.get_pixel(i, j).0 == [255, 0, 255]))?;
    if !(2 * g..=4 * g).contains(&(r - rail))
        || !rows.iter().any(|t| {
            !t.manual
                && t.kind == Kind::Tag
                && t.text.contains("IC-")
                && t.confidence.unwrap_or_default() >= 0.9
                && t.rect.y < b.y
                && b.y - t.rect.y < 4. * b.h
                && (t.rect.x + t.rect.w - rail as f32 / w as f32).abs() < b.w
        })
    {
        return None;
    }
    Some(bounds(
        rgb,
        (rail + 3, y - g / 4, (r + g / 4).min(w), d + g / 4),
    ))
}

// A controller mode shares its row with the SP value; a separate OP row,
// the controller tag and a verified process reading must also be present.
fn mode(rgb: &RgbImage, b: BoxN, rows: &[Region]) -> Option<BoxN> {
    let (w, h) = rgb.dimensions();
    let (x, y, r, d) = b.to_pixel_rect(w, h);
    let g = d - y;
    if !(18..=80).contains(&g) || r - x > g {
        return None;
    }
    let dx = |v: &Region| (v.rect.x - b.x) * w as f32 / g as f32;
    let dy = |v: &Region| (v.rect.y - b.y) / b.h;
    let near = || {
        rows.iter().filter(|v| {
            !v.manual
                && v.confidence.unwrap_or_default() >= 0.90
                && v.review_choice != Some(ReviewChoice::Pending)
        })
    };
    if !near().any(|v| {
        v.kind == Kind::Tag
            && v.text.contains("IC-")
            && (-2.0..-0.5).contains(&dy(v))
            && (-4.0..0.).contains(&dx(v))
    }) || !near().any(|v| v.text == "SP" && (-8.0..-3.).contains(&dx(v)) && dy(v).abs() < 0.4)
        || !near()
            .any(|v| v.text == "OP" && (-8.0..-3.).contains(&dx(v)) && (1.5..3.5).contains(&dy(v)))
        || !near()
            .any(|v| v.kind == Kind::Value && (-4.0..-1.).contains(&dx(v)) && dy(v).abs() < 0.3)
        || !near().any(|v| {
            v.kind == Kind::Unit
                && v.independently_confirmed
                && dx(v).abs() < 1.
                && (0.5..1.5).contains(&dy(v))
        })
    {
        return None;
    }
    Some(bounds(
        rgb,
        (x.saturating_sub(g / 8), y, (r + g / 8).min(w), d),
    ))
}

pub(super) fn apply(
    rgb: &RgbImage,
    rows: &mut Vec<Region>,
    models: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    seals(rgb, rows, models, cancel)?;
    positions(rgb, rows, models, cancel)?;
    timers(rgb, rows, models, cancel)?;
    compact(rows, rgb, models, cancel)?;
    let mut budget = 24;
    for i in 0..rows.len() {
        let v = &rows[i];
        if budget == 0 {
            break;
        }
        if v.manual
            || v.kind != Kind::Label
            || v.remove
            || v.removal_requested
            || v.confidence.unwrap_or_default() < 0.9
        {
            continue;
        }
        let (area, word) = match (v.text.trim(), v.review_choice) {
            ("D", None) => (quality_flag(rgb, v.rect, rows), "BAD"),
            ("M", Some(ReviewChoice::Pending)) => (mode(rgb, v.rect, rows), "M"),
            _ => continue,
        };
        let Some(area) = area else {
            continue;
        };
        if rows.iter().any(|r| {
            r.uid != v.uid
                && (r.manual
                    || matches!(
                        r.kind,
                        Kind::Protect | Kind::Unit | Kind::Tag | Kind::Interlock
                    ))
                && area.contains_center(r.rect)
        }) {
            continue;
        }
        budget -= 1;
        let Some((s, score)) = field_checks::reread(models, rgb, area, cancel)? else {
            continue;
        };
        if s != word {
            continue;
        }
        let r = &mut rows[i];
        r.kind = Kind::Status;
        r.text = s;
        r.rect = area;
        r.confidence = Some(score);
        r.review_choice = None;
        r.independently_confirmed = true;
        r.remove = true;
    }
    Ok(())
}

/// Retry a missed valve position in the bottom-right of a cyan valve
/// enclosure. A clipped tag must share its loop with an intact valve tag.
fn position_box(rgb: &RgbImage, tag: &Region) -> Option<BoxN> {
    let (w, h) = rgb.dimensions();
    let (x, t, r, y) = tag.rect.to_pixel_rect(w, h);
    let g = y - t;
    if !(23..=70).contains(&g) || r - x < g * 3 || r - x > g * 8 {
        return None;
    }
    let mid = (x + r) / 2;
    let on = |i, j| rgb.get_pixel(i, j).0 == [0, 191, 191];
    let top = (y.saturating_sub(g / 3)..(y + g).min(h)).find(|&j| on(mid, j))?;
    let bottom = (top + 3 * g..(top + 7 * g).min(h)).find(|&j| on(mid, j))?;
    let side = bottom - top;
    let cy = (top + bottom) / 2;
    let left = (mid.saturating_sub(side)..mid).rev().find(|&i| on(i, cy))?;
    let right = (mid..(mid + side).min(w)).find(|&i| on(i, cy))?;
    if (right - left).abs_diff(side) > side / 8
        || !(left + side / 8..right - side / 8).all(|i| on(i, top) && on(i, bottom))
        || !(top + side / 8..bottom - side / 8).all(|j| on(left, j) && on(right, j))
    {
        return None;
    }
    let mut l = right;
    let mut u = left;
    let mut a = bottom;
    let mut b = top;
    for j in bottom - side / 3..bottom - side / 16 {
        for i in right - side / 2..right - side / 16 {
            let p = rgb.get_pixel(i, j).0;
            if processing::px_sat(p) > 18 {
                return None;
            }
            if p[0] < 128 {
                l = l.min(i);
                u = u.max(i);
                a = a.min(j);
                b = b.max(j);
            }
        }
    }
    let pad = side / 30;
    if b <= a
        || u <= l
        || !(side / 9..=side / 5).contains(&(b - a))
        || u - l < b - a
        || u - l > 3 * (b - a)
        || a < bottom - side / 3 + pad
    {
        return None;
    }
    Some(bounds(rgb, (l - pad, a - pad, u + pad + 1, b + pad + 1)))
}
// On a vertical FV, the tag ends above the left half of a wide cyan
// enclosure. The position may touch the top of a triangular marker.
// Identify the marker first. Never include its black edge in the OCR crop.
fn vertical_position(rgb: &RgbImage, tag: &Region) -> Option<BoxN> {
    if tag.kind != Kind::Tag || !tag.text.starts_with("FV-") || normalize_tag(&tag.text).is_none() {
        return None;
    }
    let (w, h) = rgb.dimensions();
    let (x, t, r, y) = tag.rect.to_pixel_rect(w, h);
    let g = y - t;
    if !(24..=65).contains(&g) || !(4 * g..=9 * g).contains(&(r - x)) || r == w {
        return None;
    }
    let cyan = |i, j| rgb.get_pixel(i, j).0 == [0, 191, 191];
    let top = (y.saturating_sub(g / 4)..(y + g).min(h)).find(|&j| cyan(r, j))?;
    let bottom = (top + 3 * g..(top + 5 * g).min(h)).find(|&j| cyan(r, j))?;
    let height = bottom - top;
    let cy = (top + bottom) / 2;
    let side = |i| (top + height / 6..bottom - height / 6).all(|j| cyan(i, j));
    let left = (r.saturating_sub(height)..r).rev().find(|&i| side(i))?;
    let right = (r..(r + height * 2).min(w)).find(|&i| side(i))?;
    if !(height * 4 / 3..=height * 5 / 3).contains(&(right - left))
        || !(left + height / 8..right - height / 8).all(|i| cyan(i, top) && cyan(i, bottom))
    {
        return None;
    }
    // The vertical process line enters and leaves at the same column.
    let pipe = |i, j| rgb.get_pixel(i, j).0 == [95; 3];
    if !(left + height / 2..left + height)
        .any(|i| (height / 12..height / 7).all(|v| pipe(i, top + v) && pipe(i, bottom - v)))
    {
        return None;
    }
    let l = right - height / 2;
    let end = right - height / 48;
    let black = |i, j| rgb.get_pixel(i, j).0 == [0; 3];
    let cap = (cy..cy + height / 5)
        .find(|&j| (l..end).filter(|&i| black(i, j)).count() >= height as usize / 4)?;
    if !(l..end).any(|i| {
        (cap + height / 16..cap + height / 10).all(|j| rgb.get_pixel(i, j).0 == [0, 171, 171])
    }) {
        return None;
    }
    let mut a = end;
    let mut b = l;
    let mut upper = cap;
    for j in cap - height / 3..cap {
        for i in l..end {
            let p = rgb.get_pixel(i, j).0;
            if p == [192; 3] {
                continue;
            }
            if processing::px_sat(p) != 0 || p[0] > 185 {
                return None;
            }
            a = a.min(i);
            b = b.max(i + 1);
            upper = upper.min(j);
        }
    }
    let pad = height / 24;
    if !(height / 7..=height / 4).contains(&(cap - upper))
        || b <= a
        || !(height / 4..=height / 2).contains(&(b - a))
        || a < l + pad
        || b + pad > end
    {
        return None;
    }
    // Inset the continuous rectangle slightly so floor/ceil conversion
    // cannot bring the adjacent marker into the recognizer through rounding.
    Some(BoxN {
        x: (a as f32 - pad as f32 + 0.25) / w as f32,
        y: (upper as f32 - pad as f32 + 0.25) / h as f32,
        w: ((b - a + 2 * pad) as f32 - 0.5) / w as f32,
        h: ((cap - upper + pad) as f32 - 0.5) / h as f32,
    })
}

fn positions(
    rgb: &RgbImage,
    rows: &mut Vec<Region>,
    models: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    let mut extra = vec![];
    let mut retries = 0;
    let mut corrected = vec![];
    for v in rows.iter().filter(|r| {
        !r.manual
            && r.confidence.unwrap_or_default() >= 0.9
            && r.review_choice.is_none()
            && (r.kind == Kind::Tag && r.text.starts_with("FV-")
                || r.kind == Kind::Label && r.text.starts_with('-'))
    }) {
        if retries >= 16 {
            break;
        }
        if v.kind == Kind::Label {
            let Some((area, number)) = v.text[1..].split_once('-') else {
                continue;
            };
            if area.len() != 4
                || number.len() != 2
                || !area
                    .bytes()
                    .chain(number.bytes())
                    .all(|b| b.is_ascii_digit())
            {
                continue;
            }
            let prefix = format!("FV-{area}-");
            if !rows.iter().any(|r| {
                r.kind == Kind::Tag
                    && r.text.starts_with(&prefix)
                    && r.confidence.unwrap_or_default() >= 0.9
                    && (r.rect.x - v.rect.x).abs() < v.rect.w * 0.5
            }) {
                continue;
            }
        }
        let Some(rect) = position_box(rgb, v).or_else(|| vertical_position(rgb, v)) else {
            continue;
        };
        if rows
            .iter()
            .chain(extra.iter())
            .any(|r| r.rect.contains_center(rect) || rect.contains_center(r.rect))
        {
            continue;
        }
        retries += 1;
        let Some((text, score)) = field_checks::reread(models, rgb, rect, cancel)? else {
            continue;
        };
        if !matches!(text.as_str(), "0%" | "100%") {
            continue;
        }
        if v.kind == Kind::Label {
            let (w, h) = rgb.dimensions();
            let (l, y, r, b) = v.rect.to_pixel_rect(w, h);
            let g = b - y;
            let field = bounds(
                rgb,
                (
                    l.saturating_sub(3 * g / 2),
                    y.saturating_sub(g / 8),
                    (r + g / 6).min(w),
                    (b + g / 8).min(h),
                ),
            );
            let Some((full, score)) = field_checks::reread(models, rgb, field, cancel)? else {
                continue;
            };
            if full != format!("FV{}", v.text)
                || rows
                    .iter()
                    .any(|p| p.kind == Kind::Tag && p.rect.contains_center(field))
            {
                continue;
            }
            corrected.push((v.uid, full, field, score));
        }
        extra.push(Region {
            uid: crate::model::new_region_id(),
            text,
            kind: Kind::Status,
            rect,
            manual: false,
            remove: true,
            removal_requested: false,
            number_bbox: None,
            independently_confirmed: true,
            numeric_only: false,
            confidence: Some(score),
            review_choice: None,
        });
    }
    for (uid, full, field, score) in corrected {
        if let Some(v) = rows.iter_mut().find(|v| v.uid == uid) {
            v.text = full;
            v.rect = field;
            v.confidence = Some(score);
            v.kind = Kind::Tag;
            v.independently_confirmed = true;
        }
    }
    rows.append(&mut extra);
    Ok(())
}

fn timers(
    rgb: &RgbImage,
    rows: &mut Vec<Region>,
    models: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    let (w, h) = rgb.dimensions();
    let mut nested = std::collections::HashSet::new();
    let mut budget = 32;
    for i in 0..rows.len() {
        let r = &rows[i];
        if budget == 0 {
            break;
        }
        if r.manual
            || !r.remove
            || r.kind != Kind::Status
            || r.review_choice.is_some()
            || r.confidence.unwrap_or_default() < 0.95
            || !matches!(r.text.len(), 5 | 8)
            || !matches!(r.text.split(':').count(), 2 | 3)
            || !r
                .text
                .split(':')
                .all(|v| v.len() == 2 && v.bytes().all(|n| n.is_ascii_digit()))
        {
            continue;
        }
        let rect = r.rect;
        let (x, y, u, d) = rect.to_pixel_rect(w, h);
        let g = d - y;
        if !(20..=84).contains(&g) || !(2 * g..=6 * g).contains(&(u - x)) {
            continue;
        }
        budget -= 1;
        if !field_checks::reread(models, rgb, rect, cancel)?.is_some_and(|(s, _)| s == r.text) {
            continue;
        }
        // A narrow dashed signal just inside a loose left OCR margin
        // belongs outside the removal area. Locate the first numeral.
        let mut target = rect;
        let strong = |i| {
            (y..d)
                .filter(|&j| rgb.get_pixel(i, j).0.into_iter().all(|c| c < 90))
                .count()
                > g as usize / 8
        };
        if let Some(a) = (x..x + g).find(|&i| strong(i)) {
            if a - x > g / 2
                && (x..a).any(|i| {
                    (y..d).filter(|&j| rgb.get_pixel(i, j).0 == [95; 3]).count() > g as usize / 3
                })
            {
                target = bounds(rgb, (a - g / 10, y, u, d));
            }
        }
        for part in rows.iter().filter(|v| {
            !v.manual
                && !v.remove
                && v.review_choice.is_none()
                && !v.independently_confirmed
                && v.kind == Kind::Value
                && v.text.len() == 1
                && r.text.ends_with(&v.text)
                && v.rect.x > rect.x + rect.w * 0.6
                && v.rect.x + v.rect.w <= rect.x + rect.w
                && v.rect.y >= rect.y
                && v.rect.y + v.rect.h <= rect.y + rect.h
        }) {
            nested.insert(part.uid);
        }
        rows[i].rect = target;
        rows[i].independently_confirmed = true;
    }
    rows.retain(|v| !nested.contains(&v.uid));
    Ok(())
}

// Compact or downsampled faceplates can be missing a clean closed rim.
// Require both the horizontally paired indicator and the vertical instrument
// layout in addition to two new readings of the proposed word.
fn compact(rows: &mut [Region], rgb: &RgbImage, models: &Path, cancel: &AtomicBool) -> Result<()> {
    let mut budget = 12;
    let (w, h) = rgb.dimensions();
    for i in 0..rows.len() {
        let v = &rows[i];
        if budget == 0 {
            break;
        }
        if v.manual || v.remove || v.removal_requested || v.confidence.unwrap_or_default() < 0.95 {
            continue;
        }
        let badge = v.kind == Kind::Label
            && matches!(v.text.as_str(), "MSUO" | "ASUO")
            && v.review_choice == Some(ReviewChoice::Pending);
        let range = v.kind == Kind::Value
            && v.numeric_only
            && !v.independently_confirmed
            && v.review_choice.is_none()
            && v.text.contains('.')
            && numeric::is_standalone_numeric(&v.text);
        if !badge && !range {
            continue;
        }
        let b = v.rect;
        let (x, y, r, d) = b.to_pixel_rect(w, h);
        let g = d - y;
        if !(22..=64).contains(&g) || r - x < g * 2 || r - x > g * 4 {
            continue;
        }
        let dy = |t: &Region| (t.rect.y - b.y) / b.h;
        let dx = |t: &Region| (t.rect.x - b.x) / b.w;
        let near = || {
            rows.iter().filter(|t| {
                !t.manual
                    && t.review_choice != Some(ReviewChoice::Pending)
                    && t.confidence.unwrap_or_default() >= 0.85
                    && dy(t).abs() < 5.
            })
        };
        if badge {
            if !near().any(|t| {
                t.kind == Kind::Value
                    && dy(t).abs() < 0.35
                    && dx(t) < 0.
                    && (t.rect.x + t.rect.w - b.x).abs() < b.w * 0.15
            }) || !near().any(|t| {
                (1.1..3.0).contains(&dx(t))
                    && dy(t).abs() < 0.35
                    && (t.text == "MOS" || t.text.contains(':'))
            }) || !near().any(|t| {
                (-2.5..-0.8).contains(&dy(t))
                    && dx(t).abs() < 1.5
                    && ((t.kind == Kind::Unit && numeric::is_known_unit(&t.text))
                        || t.text.ends_with(" State"))
            }) {
                continue;
            }
            budget -= 1;
            let mut body = image::imageops::crop_imm(rgb, x, y, r - x, d - y).to_image();
            let mut low = u8::MAX;
            let mut high = 0;
            for p in body.pixels_mut() {
                let value = processing::luma(p.0);
                low = low.min(value);
                high = high.max(value);
                *p = Rgb([value; 3]);
            }
            if high - low < 24 {
                continue;
            }
            let agrees = |img: &RgbImage| -> Result<bool> {
                let read = paddle::lines_cancellable(models, img, &[BoxN::default()], cancel)?;
                Ok(matches!(read.as_slice(),[s] if s.confidence>=0.95 && s.text.trim()==v.text))
            };
            if !agrees(&body)? {
                continue;
            }
            for p in body.pixels_mut() {
                *p = Rgb([(255 * u32::from(p[0] - low) / u32::from(high - low)) as u8; 3]);
            }
            if !agrees(&body)? {
                continue;
            }
            rows[i].kind = Kind::Status;
        } else {
            if !near().any(|t| {
                t.kind == Kind::Tag
                    && t.text.starts_with("PI")
                    && (1.5..3.5).contains(&dx(t))
                    && dy(t).abs() < 0.4
            }) || !near()
                .any(|t| t.text == "MOS" && (3.5..6.0).contains(&dx(t)) && dy(t).abs() < 0.4)
                || !near().any(|t| {
                    t.kind == Kind::Unit
                        && numeric::is_known_unit(&t.text)
                        && (2.0..4.0).contains(&dx(t))
                        && (1.3..3.0).contains(&dy(t))
                })
                || !near().any(|t| {
                    t.kind == Kind::Value
                        && t.independently_confirmed
                        && t.remove
                        && dx(t).abs() < 0.6
                        && (3.0..4.7).contains(&dy(t))
                })
                || !near().any(|t| {
                    t.kind == Kind::Status
                        && t.independently_confirmed
                        && matches!(t.text.as_str(), "ASUO" | "MSUO")
                        && (0.6..1.8).contains(&dx(t))
                        && (3.0..4.7).contains(&dy(t))
                })
            {
                continue;
            }
            budget -= 1;
            let area = bounds(
                rgb,
                (
                    x.saturating_sub(g / 10),
                    y.saturating_sub(g / 10),
                    (r + g / 10).min(w),
                    (d + g / 10).min(h),
                ),
            );
            if !field_checks::reread(models, rgb, area, cancel)?.is_some_and(|(s, _)| s == v.text) {
                continue;
            }
        }
        rows[i].independently_confirmed = true;
        rows[i].review_choice = None;
        rows[i].remove = !badge;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Requires native valve plate samples and verified local OCR models"]
    fn native_stacked_plates_preserve_the_original_letter_polarity() {
        let dir = std::path::PathBuf::from(std::env::var_os("HMI_STACKED_SAMPLE").unwrap());
        let qa: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("quality.json")).unwrap()).unwrap();
        let mut rows: Vec<Region> = serde_json::from_value(qa["regions"].clone()).unwrap();
        let [sw, sh]: [u32; 2] =
            serde_json::from_value(qa["geometry"]["source_size"].clone()).unwrap();
        let [x, y, _, _]: [u32; 4] =
            serde_json::from_value(qa["geometry"]["crop"].clone()).unwrap();
        let mut src = RgbImage::from_pixel(sw, sh, Rgb([192; 3]));
        let crop = image::open(dir.join("stage-captured-audit.png"))
            .unwrap()
            .into_rgb8();
        image::imageops::replace(&mut src, &crop, x.into(), y.into());
        seals(
            &src,
            &mut rows,
            &models_dir().unwrap(),
            &AtomicBool::new(false),
        )
        .unwrap();
        let mut page = crate::model::Page::new(
            0,
            "stacked".into(),
            crate::model::Source::Image("fixture.png".into()),
        );
        page.regions = rows.into_iter().filter(|r| r.text == "UCP").collect();
        let snapshots = crate::safety::capture(&src, &page);
        let mut output = src.clone();
        crate::safety::restore(&mut output, &snapshots, &crate::model::Settings::default());
        for plate in &page.regions {
            let (l, t, r, d) = context::enclosure(&src, plate.rect, 0, true).unwrap();
            let mut paper = 0;
            let mut ink = 0;
            let mut lost = 0;
            let inverse = (t..d).any(|y| (l..r).any(|x| src.get_pixel(x, y)[0] > 245));
            for y in t + 5..d - 5 {
                for x in l + 5..r - 5 {
                    let a = src.get_pixel(x, y)[0];
                    let b = output.get_pixel(x, y)[0];
                    if a == if inverse { 128 } else { 192 } {
                        paper += 1;
                        lost += u32::from(b < 210);
                    } else if a == if inverse { 255 } else { 0 } {
                        ink += 1;
                        lost += u32::from(b > 24);
                    }
                }
            }
            eprintln!("plate at {l},{t} inverse {inverse} paper {paper} ink {ink} lost {lost}");
            assert!(paper > 100 && ink > 40 && lost == 0);
        }
        assert_eq!(page.regions.len(), 4);
    }

    #[test]
    fn vertical_valve_needs_a_closed_frame_riser_and_marker_below_the_position() {
        let mut src = RgbImage::from_pixel(512, 512, Rgb([192; 3]));
        let mut tag: Region = serde_json::from_value(serde_json::json!({
            "text":"FV-1203-05A","kind":"Tag","confidence":0.99,"remove":false,
            "rect":{"x":60./512.,"y":80./512.,"w":240./512.,"h":40./512.}
        }))
        .unwrap();
        for x in 210..=435 {
            for y in [130, 280] {
                src.put_pixel(x, y, Rgb([0, 191, 191]));
            }
        }
        for y in 130..=280 {
            for x in [210, 435] {
                src.put_pixel(x, y, Rgb([0, 191, 191]));
            }
        }
        for y in 131..280 {
            src.put_pixel(300, y, Rgb([95; 3]));
        }
        for x in 370..425 {
            for y in 190..220 {
                if x % 6 == 0 || y == 191 {
                    src.put_pixel(x, y, Rgb([70; 3]));
                }
            }
        }
        assert!(vertical_position(&src, &tag).is_none());
        for i in 373..416 {
            src.put_pixel(i, 220, Rgb([0; 3]));
        }
        assert!(vertical_position(&src, &tag).is_none());
        for j in 225..240 {
            for i in 380..410 {
                src.put_pixel(i, j, Rgb([0, 171, 171]));
            }
        }
        assert_eq!(
            vertical_position(&src, &tag)
                .unwrap()
                .to_pixel_rect(512, 512),
            (364, 184, 431, 220)
        );
        for (x, y) in [(300, 143), (300, 263), (250, 130), (435, 200)] {
            let mut broken = src.clone();
            broken.put_pixel(x, y, Rgb([192; 3]));
            assert!(vertical_position(&broken, &tag).is_none());
        }
        tag.text = "FI-1203-05A".into();
        assert!(vertical_position(&src, &tag).is_none());
    }
}
