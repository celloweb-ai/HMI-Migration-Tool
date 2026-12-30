//! Contrast normalization of closed, instrument-anchored numeric readouts.
//! A black pipe, caption or unbounded dark canvas is never a readout surface.
use super::*;
mod sealed_units;

// An inverted field may hide part of the instrument's top bevel. The
// two ends and the adjacent empty face determine its extent and colour.
fn restore_bevel(src: &RgbImage, patch: &mut RgbImage, x: u32, y: u32) {
    let (w, h) = patch.dimensions();
    if w < 2 * h || h < 16 || x < 2 || x + w + 2 > src.width() || y + h >= src.height() {
        return;
    }
    let rail = [150; 3];
    let face = [221; 3];
    let sides = |j, colour| {
        [x - 2, x - 1, x + w, x + w + 1]
            .into_iter()
            .all(|i| src.get_pixel(i, y + j).0 == colour)
    };
    let n = (0..h).take_while(|&j| sides(j, rail)).count() as u32;
    if !(1..=h / 8).contains(&n) || !sides(n, face) || !sides(n + 1, face) {
        return;
    }
    // Only bridge a fully blank strip over the original black rectangle.
    if (0..n).any(|j| {
        (0..w).any(|i| {
            let old = src.get_pixel(x + i, y + j).0;
            let new = patch.get_pixel(i, j).0;
            !(old == rail && new == rail || old == [0; 3] && new == face)
        })
    }) {
        return;
    }
    for j in 0..n {
        for i in 0..w {
            patch.put_pixel(i, j, image::Rgb(rail));
        }
    }
}

#[test]
fn inverse_bevel_is_restored_only_between_matching_shoulders() {
    let mut src = RgbImage::from_pixel(144, 64, image::Rgb([221; 3]));
    for y in 8..11 {
        for x in 0..144 {
            src.put_pixel(
                x,
                y,
                image::Rgb(if (12..124).contains(&x) {
                    [0; 3]
                } else {
                    [150; 3]
                }),
            );
        }
    }
    let mut out = RgbImage::from_pixel(112, 48, image::Rgb([221; 3]));
    restore_bevel(&src, &mut out, 12, 8);
    assert!(out.rows().take(3).flatten().all(|p| p.0 == [150; 3]));
    assert!(out.rows().skip(3).flatten().all(|p| p.0 == [221; 3]));
    src.put_pixel(124, 8, image::Rgb([0; 3]));
    out.fill(221);
    restore_bevel(&src, &mut out, 12, 8);
    assert!(out.pixels().all(|p| p.0 == [221; 3]));
}

#[derive(Default)]
pub(crate) struct Plan {
    pub(crate) limited: bool,
    fields: Vec<(u32, u32, RgbImage)>,
}

type Bounds = (u32, u32, u32, u32);

// Locate the same isolated black cell even when the text box includes some
// bevel, or misses the blank margin before the first digit. A pair of rails,
// dark sides and separation from any adjacent black line are all required.
pub(crate) fn sealed_bounds(src: &RgbImage, rect: BoxN) -> Option<Bounds> {
    let (w, h) = src.dimensions();
    let (x, y, r, b) = rect.to_pixel_rect(w, h);
    let glyph = b - y;
    if !(24..=112).contains(&glyph) || !(glyph..=6 * glyph).contains(&(r - x)) {
        return None;
    }
    let black = |xx, yy| src.get_pixel(xx, yy).0 == [0; 3];
    let mid = (x + r) / 2;
    let span = |yy| {
        if !black(mid, yy) {
            return None;
        }
        let mut l = mid;
        let mut u = mid + 1;
        while l > 0 && mid - l < glyph * 7 && black(l - 1, yy) {
            l -= 1;
        }
        while u < w && u - mid < glyph * 7 && black(u, yy) {
            u += 1;
        }
        (l > 0
            && u < w
            && (2 * glyph..=7 * glyph).contains(&(u - l))
            && r.min(u).saturating_sub(x.max(l)) * 5 >= (r - x) * 4)
            .then_some((l, u))
    };
    let top = (y.saturating_sub(glyph / 3)..(y + glyph / 3).min(h))
        .find_map(|yy| span(yy).map(|range| (yy, range)))?;
    let bottom = (b.saturating_sub(glyph / 3)..(b + glyph / 3).min(h))
        .rev()
        .find_map(|yy| span(yy).map(|range| (yy, range)))?;
    let (l, u) = top.1;
    let (t, d) = (top.0, bottom.0 + 1);
    if bottom.1 != top.1
        || t == 0
        || d >= h
        || d - t < glyph * 2 / 3
        // The two projected edges can enclose an odd glyph height. A
        // half-pixel at the outer rail still requires the complete seal.
        || d - t > (glyph * 3).div_ceil(2)
        || (u - l) * (d - t) > 65536
        || span(t + 1) != Some((l, u))
        || span(d - 2) != Some((l, u))
        || !(t..d).all(|yy| black(l, yy) && black(u - 1, yy))
        || (l..u).any(|xx| black(xx, t - 1) || black(xx, d))
    {
        return None;
    }
    Some((l, t, u, d))
}

// A yellow alarm symbol occupies the leading cell. Its base is wider than
// its apex and a fully black separator must precede the numeric run.
pub(crate) fn alarm_end(src: &RgbImage, (l, t, u, d): Bounds) -> Option<u32> {
    let g = d - t;
    let mut first = d;
    let mut last = t;
    let mut edge = l;
    let mut left = u;
    let mut apex = 0;
    let mut base = 0;
    for y in t..d {
        let mut count = 0;
        for x in l..u {
            let p @ [red, green, blue] = src.get_pixel(x, y).0;
            if crate::pixel_ops::px_sat(p) <= 15 {
                continue;
            }
            if red < 180 || !(125..=215).contains(&green) || green >= red || blue > 75 || x >= l + g
            {
                return None;
            }
            left = left.min(x);
            edge = edge.max(x + 1);
            count += 1;
        }
        if count > 0 {
            if first == d {
                first = y;
                apex = count;
            }
            last = y + 1;
            base = count;
        }
    }
    if first >= last
        || last - first < g / 2
        || edge - left < g / 2
        || edge - left > g
        || apex * 3 > base
        || base < g / 2
        || edge + 2 >= u
        || !(t..d).all(|y| (edge..edge + 2).all(|x| src.get_pixel(x, y).0 == [0; 3]))
        || !(edge + 2..u).any(|x| {
            (t..d)
                .filter(|&y| crate::pixel_ops::luma(src.get_pixel(x, y).0) >= 96)
                .count()
                >= (g / 4) as usize
        })
    {
        return None;
    }
    Some(edge)
}

fn rect(src: &RgbImage, (x, y, r, b): Bounds) -> BoxN {
    BoxN {
        x: x as f32 / src.width() as f32,
        y: y as f32 / src.height() as f32,
        w: (r - x) as f32 / src.width() as f32,
        h: (b - y) as f32 / src.height() as f32,
    }
}

// A split of a compound "number%" token can give the first digit to the
// background and the last digit to the protected unit. Only reassign these
// pixels if the number and decimal point have exactly the expected columns.
fn percent_bounds(src: &RgbImage, bounds: Bounds, text: &str) -> Option<Bounds> {
    let (l, t, u, d) = bounds;
    let g = d - t;
    let mut cols = Vec::new();
    for x in l..u {
        let mut top = d;
        let mut bottom = t;
        for y in t..d {
            let p = src.get_pixel(x, y).0;
            if crate::pixel_ops::px_sat(p) > 15 {
                return None;
            }
            if crate::pixel_ops::luma(p) > 12 {
                top = top.min(y);
                bottom = bottom.max(y + 1);
            }
        }
        if top < bottom {
            cols.push((x, top, bottom));
        }
    }
    let mut chunks = cols.chunk_by(|a, b| a.0 + 1 == b.0);
    for c in text.chars() {
        let span = chunks.next()?;
        let height = span.iter().map(|p| p.2).max()? - span.iter().map(|p| p.1).min()?;
        if !match c {
            '.' | ',' => height < g / 3 && span.len() < (g / 3) as usize && span[0].1 > t + g / 2,
            '0'..='9' => height >= g / 2 && span.len() <= (g * 2 / 3) as usize,
            _ => false,
        } {
            return None;
        }
    }
    if chunks.next().is_some() {
        return None;
    }
    Some((cols.first()?.0, t, cols.last()?.0 + 1, d))
}

pub(super) fn refine_numeric_plates(
    rgb: &RgbImage,
    rows: &mut Vec<Region>,
    models: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    let (w, h) = rgb.dimensions();
    let mut retries = 8;
    let reliable = |r: &Region| {
        !r.manual
            && r.confidence.unwrap_or_default() >= 0.95
            && r.review_choice != Some(crate::model::ReviewChoice::Pending)
            && r.rect.valid()
    };
    for i in 0..rows.len() {
        let value = &rows[i];
        if !reliable(value)
            || !value.independently_confirmed
            || !value.authorized_for_removal()
            || !numeric::is_standalone_numeric(&value.text)
        {
            continue;
        }
        let exact = value.effective_numeric_rect();
        let Some(bounds @ (l, t, u, d)) = sealed_bounds(rgb, exact) else {
            continue;
        };
        let g = d - t;
        let (x, _, r, _) = exact.to_pixel_rect(w, h);
        if !rows.iter().any(|a| {
            let (left, top, right, bottom) = a.rect.to_pixel_rect(w, h);
            a.kind == Kind::Tag
                && reliable(a)
                && is_measurement_tag(&a.text)
                && bottom <= t
                && t - top <= 4 * g
                && (left + right).abs_diff(l + u) <= 6 * g
        }) {
            continue;
        }
        let mut neighbors = rows.iter().enumerate().filter(|(j, other)| {
            *j != i && {
                let (a, b, c, e) = other.rect.to_pixel_rect(w, h);
                a < u && c > l && b < d && e > t
            }
        });
        if let Some((j, unit)) = neighbors.next() {
            if neighbors.next().is_some()
                || unit.kind != Kind::Unit
                || unit.text.trim() != "%"
                || !reliable(unit)
                || unit.remove
            {
                continue;
            }
            let (a, b, c, e) = unit.rect.to_pixel_rect(w, h);
            if u - a > g / 4
                || c <= u + g / 3
                || (b + e).abs_diff(t + d) > g / 2
                || r.abs_diff(a) > g / 4
                || !(t..d).all(|y| crate::pixel_ops::luma(rgb.get_pixel(u, y).0) >= 128)
                || !(t + g / 5..d - g / 5)
                    .all(|y| crate::pixel_ops::luma(rgb.get_pixel(u, y).0) >= 180)
                || !(u + 1..c)
                    .any(|xx| (t..d).any(|yy| crate::pixel_ops::luma(rgb.get_pixel(xx, yy).0) < 80))
            {
                continue;
            }
            let Some(digits @ (start, _, end, _)) = percent_bounds(rgb, bounds, &value.text) else {
                continue;
            };
            if start.abs_diff(x) > g / 2 || end.abs_diff(r) > g / 4 || end <= a {
                continue;
            }
            let number = rect(rgb, digits);
            rows[j].rect = rect(rgb, (u + 1, b, c, e));
            rows[i].rect = number;
            rows[i].number_bbox = Some(number);
        } else if retries > 0 && value.text.starts_with('0') {
            let Some(start) = alarm_end(rgb, bounds) else {
                continue;
            };
            if start <= x || u.abs_diff(r) > g / 3 {
                continue;
            }
            retries -= 1;
            // The detector can read the alarm as an extra leading zero.
            // Never edit a value based solely on the icon's shape.
            let mut patch = image::imageops::crop_imm(rgb, start, t, u - start, d - t).to_image();
            for p in patch.pixels_mut() {
                p.0 = [255u8.saturating_sub(crate::pixel_ops::luma(p.0)); 3];
            }
            let Some((word, score)) =
                field_checks::reread(models, &patch, BoxN::default(), cancel)?
            else {
                continue;
            };
            if value.text.strip_prefix('0') == Some(word.as_str())
                && numeric::is_standalone_numeric(&word)
            {
                // Correct the transcription only. The original authorized
                // footprint includes the associated live alarm and must not
                // shrink to the digit run or grow into the static bezel.
                let v = &mut rows[i];
                v.text = word;
                v.confidence = Some(score);
            }
        }
    }
    sealed_units::apply(rgb, rows, models, cancel)?;
    confirm_normal(rgb, rows, |patch| {
        field_checks::reread(models, patch, BoxN::default(), cancel)
    })?;
    recover_cards(rgb, rows, |image, area| {
        field_checks::reread(models, image, area, cancel)
    })
}

// Repeated density/level cards sometimes lose a whole numeric row. A
// neighboring percentage provides the layout only, never the reading.
// Search under a tag for the sealed cell and separate light unit surface.
fn card_bounds(rgb: &RgbImage, tag: BoxN) -> Option<Bounds> {
    let (w, h) = rgb.dimensions();
    let (a, b, c, e) = tag.to_pixel_rect(w, h);
    let g = e - b;
    if !(18..=68).contains(&g) || !(5 * g..=10 * g).contains(&(c - a)) {
        return None;
    }
    let cx = (a + c) / 2;
    if cx < 4 * g || b + 3 * g >= h {
        return None;
    }
    let area = rect(rgb, (cx - 4 * g, b + g * 3 / 2, cx, b + 3 * g));
    let bounds @ (l, t, u, d) = sealed_bounds(rgb, area)?;
    let height = d - t;
    if !(3 * height..=5 * height).contains(&(u - l))
        || u.abs_diff(cx) > height / 2
        || t < e
        || t - e > g
        || u + height >= w
    {
        return None;
    }
    Some(bounds)
}

fn recover_cards(
    rgb: &RgbImage,
    rows: &mut Vec<Region>,
    mut read: impl FnMut(&RgbImage, BoxN) -> Result<Option<(String, f32)>>,
) -> Result<()> {
    let mut budget = 10;
    let mut cards = Vec::new();
    for tag in rows
        .iter()
        .filter(|r| {
            r.kind == Kind::Tag
                && !r.manual
                && r.rect.valid()
                && r.confidence.unwrap_or_default() >= 0.95
                && r.review_choice.is_none()
                && is_measurement_tag(&r.text)
        })
        .take(512)
    {
        let Some(bounds) = card_bounds(rgb, tag.rect) else {
            continue;
        };
        if !cards.contains(&bounds) {
            cards.push(bounds);
        }
    }
    let (w, h) = rgb.dimensions();
    let attached = |r: &Region, (l, t, u, d): Bounds| {
        let (a, b, c, e) = r.rect.to_pixel_rect(w, h);
        a < u + d - t && c > l && b < d && e > t
    };
    let known: Vec<_> = cards
        .iter()
        .copied()
        .filter(|&bounds| {
            let anchored = |r: &Region| {
                !r.manual
                    && r.independently_confirmed
                    && r.confidence.unwrap_or_default() >= 0.95
                    && attached(r, bounds)
            };
            rows.iter()
                .any(|r| anchored(r) && r.kind == Kind::Unit && r.text.trim() == "%")
                && rows
                    .iter()
                    .any(|r| anchored(r) && r.authorized_for_removal())
        })
        .collect();
    for bounds @ (l, t, u, d) in cards {
        if budget == 0 {
            break;
        }
        let height = d - t;
        if !known.iter().any(|&(x, y, r, b)| {
            (r - x).abs_diff(u - l) <= height / 8
                && (b - y).abs_diff(height) <= height / 8
                && (r.abs_diff(u) <= height / 4 || y.abs_diff(t) <= height / 4)
        }) {
            continue;
        }
        // A percent sign can be split into two weak OCR hits, one on
        // each circle. Only consolidate an unreviewed pair entirely on
        // the suffix side and keep the existing number's identity.
        let occupied: Vec<_> = rows.iter().filter(|r| attached(r, bounds)).collect();
        let fragments = if occupied.is_empty() {
            None
        } else {
            if occupied.len() != 3
                || occupied
                    .iter()
                    .any(|r| r.manual || r.review_choice.is_some())
            {
                continue;
            }
            let Some(existing) = occupied.iter().find(|r| {
                r.authorized_for_removal()
                    && r.independently_confirmed
                    && r.confidence.unwrap_or_default() >= 0.95
                    && r.rect.to_pixel_rect(w, h).2 <= u
            }) else {
                continue;
            };
            let pair: Vec<_> = occupied
                .iter()
                .filter(|r| {
                    let (a, b, c, e) = r.rect.to_pixel_rect(w, h);
                    a > u
                        && c <= u + height
                        && b >= t
                        && e <= d
                        && 2 * (e - b) < height
                        && matches!(r.kind, Kind::Label | Kind::Value)
                        && !r.remove
                        && !r.independently_confirmed
                        && !r.removal_requested
                        && r.confidence.is_some_and(|v| v < 0.90)
                        && r.text.len() <= 2
                })
                .collect();
            if pair.len() != 2 {
                continue;
            }
            let (a, b, c, e) = pair[0].rect.to_pixel_rect(w, h);
            let (x, y, r, z) = pair[1].rect.to_pixel_rect(w, h);
            if a >= r
                || c <= x
                || b.min(y) >= t + height / 2
                || e.max(z) <= t + height / 2
                || b.abs_diff(y) < height / 6
            {
                continue;
            }
            Some((existing.text.clone(), pair[0].uid, pair[1].uid))
        };
        budget -= 1;
        let suffix = rect(rgb, (u + 1, t, u + height, d));
        let Some((unit, unit_score)) = read(rgb, suffix)? else {
            continue;
        };
        if unit != "%" {
            continue;
        }
        let mut patch = image::imageops::crop_imm(rgb, l, t, u - l, d - t).to_image();
        for p in patch.pixels_mut() {
            p.0 = [255u8.saturating_sub(crate::pixel_ops::luma(p.0)); 3];
        }
        let Some((word, score)) = read(&patch, BoxN::default())? else {
            continue;
        };
        if !numeric::is_standalone_numeric(&word)
            || !word.contains('.')
            || !word
                .parse::<f64>()
                .is_ok_and(|v| (0.0..=100.0).contains(&v))
        {
            continue;
        }
        let Some(digits) = percent_bounds(rgb, bounds, &word) else {
            continue;
        };
        if let Some((existing, keep, drop)) = fragments {
            if word == existing {
                rows.retain(|r| r.uid != drop);
                if let Some(r) = rows.iter_mut().find(|r| r.uid == keep) {
                    r.rect = suffix;
                    r.kind = Kind::Unit;
                    r.text = unit;
                    r.confidence = Some(unit_score);
                    r.numeric_only = false;
                    r.independently_confirmed = true;
                    r.number_bbox = None;
                }
            }
            continue;
        }
        let number = rect(rgb, digits);
        for (text, kind, area, confidence) in [
            (word, Kind::Value, number, score),
            (unit, Kind::Unit, suffix, unit_score),
        ] {
            let value = kind == Kind::Value;
            rows.push(Region {
                uid: crate::model::new_region_id(),
                text,
                kind,
                rect: area,
                confidence: Some(confidence),
                independently_confirmed: true,
                manual: false,
                remove: value,
                numeric_only: value,
                number_bbox: value.then_some(number),
                review_choice: None,
                removal_requested: false,
            });
        }
    }
    Ok(())
}

// G18 p.314 treats NORMAL as a discrete state. A source plate and a
// matching failure description distinguish this readback from captions.
pub(crate) fn normal_cell(rgb: &RgbImage, area: BoxN) -> Option<Bounds> {
    let bounds @ (l, t, u, d) = sealed_bounds(rgb, area)?;
    let (a, b, c, e) = area.to_pixel_rect(rgb.width(), rgb.height());
    let g = d - t;
    let mut count = 0;
    for y in t..d {
        for x in l..u {
            let p = rgb.get_pixel(x, y).0;
            if crate::pixel_ops::px_sat(p) > 15 {
                return None;
            }
            if crate::pixel_ops::luma(p) > 12 {
                // A right-aligned final letter can extend a few pixels past
                // the detector box. Both rails and the reread of the entire
                // interior must still prove the same single word.
                if x + g / 10 < a || x >= c + g / 10 || y < b || y >= e {
                    return None;
                }
                count += 1;
            }
        }
    }
    let size = (u - l) * g;
    ((4 * g..=7 * g).contains(&(u - l)) && count * 10 > size && count * 3 < size).then_some(bounds)
}

fn confirm_normal(
    rgb: &RgbImage,
    rows: &mut [Region],
    mut read: impl FnMut(&RgbImage) -> Result<Option<(String, f32)>>,
) -> Result<()> {
    let reliable = |r: &Region| {
        !r.manual
            && r.review_choice.is_none()
            && r.rect.valid()
            && r.confidence.unwrap_or_default() >= 0.95
    };
    let mut budget = 8;
    for i in 0..rows.len() {
        let seed = &rows[i];
        if !reliable(seed) || seed.kind != Kind::Label || seed.text != "NORMAL" || budget == 0 {
            continue;
        }
        let Some((l, t, u, d)) = normal_cell(rgb, seed.rect) else {
            continue;
        };
        let g = d - t;
        let mut caption = false;
        let mut tag = false;
        let mut occupied = false;
        for (_, r) in rows.iter().enumerate().filter(|(j, _)| *j != i) {
            let (x, y, a, b) = r.rect.to_pixel_rect(rgb.width(), rgb.height());
            if x < u && a > l && y < d && b > t {
                occupied = true;
                break;
            }
            if !reliable(r) {
                continue;
            }
            tag |= r.kind == Kind::Tag
                && is_measurement_tag(&r.text)
                && b <= t
                && t - y <= 2 * g
                && (x + a).abs_diff(l + u) <= 2 * g;
            caption |= r.kind == Kind::Label
                && r.text.split_whitespace().next_back().is_some_and(|word| {
                    matches!(
                        word.to_ascii_uppercase().as_str(),
                        "FAILURE" | "FAULT" | "STATUS" | "FALHA" | "ESTADO"
                    )
                })
                && a < l
                && l - a <= 6 * g
                && (y + b).abs_diff(t + d) <= g;
        }
        if !tag || !caption || occupied {
            continue;
        }
        budget -= 1;
        let mut patch = image::imageops::crop_imm(rgb, l, t, u - l, d - t).to_image();
        for p in patch.pixels_mut() {
            p.0 = [255u8.saturating_sub(crate::pixel_ops::luma(p.0)); 3];
        }
        if read(&patch)?.is_some_and(|(word, _)| word == "NORMAL") {
            rows[i].kind = Kind::Status;
            rows[i].remove = true;
            rows[i].independently_confirmed = true;
        }
    }
    Ok(())
}

fn unit_hint(text: &str) -> Option<String> {
    numeric::parse_numeric_reading(text)
        .and_then(|p| p.unit_suffix)
        .or_else(|| {
            text.char_indices().skip(1).find_map(|(i, _)| {
                let (number, unit) = text.split_at(i);
                (numeric::is_standalone_numeric(number) && numeric::is_known_unit(unit))
                    .then(|| unit.to_owned())
            })
        })
}

impl Plan {
    pub(super) fn from_detections(source: &RgbImage, detections: &[Detection]) -> Self {
        let mut page = Page::new(
            0,
            "readout contrast".into(),
            crate::model::Source::Image(PathBuf::new()),
        );
        page.regions = detections
            .iter()
            .map(|d| Region {
                uid: crate::model::new_region_id(),
                text: d.text.clone(),
                rect: d.rect,
                kind: classify(&d.text),
                confidence: Some(d.confidence),
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                independently_confirmed: false,
                removal_requested: false,
                review_choice: None,
            })
            .collect();
        Self::capture(source, &page)
    }

    pub(crate) fn capture(source: &RgbImage, page: &Page) -> Self {
        macro_rules! trace {
            ($($arg:tt)*) => { #[cfg(test)] if std::env::var_os("HMI_DEBUG_INVERSE_FIELDS").is_some() { eprintln!($($arg)*); } };
        }
        let (w, h) = source.dimensions();
        let canvas = crate::pixel_ops::dominant(source);
        let mut result = Self::default();
        let mut bounds_seen = std::collections::HashSet::new();
        let mut pixels = 0usize;
        for reading in page.regions.iter().filter(|r| {
            !r.manual
                && r.confidence.unwrap_or(0.) >= 0.85
                && matches!(r.kind, Kind::Value | Kind::Label)
                && (unit_hint(&r.text).is_some()
                    || r.kind == Kind::Value && numeric::is_standalone_numeric(&r.text))
        }) {
            let Some(rect) = reading.rect.clipped_local(page.crop) else {
                continue;
            };
            let (a, b, c, d) = rect.to_pixel_rect(w, h);
            let glyph = d - b;
            if !(8..=128).contains(&glyph) {
                continue;
            }
            if !page.regions.iter().any(|tag| {
                tag.kind == Kind::Tag
                    && tag.confidence.unwrap_or(0.) >= 0.9
                    && is_measurement_tag(&tag.text)
                    && tag.rect.clipped_local(page.crop).is_some_and(|t| {
                        t.y < rect.y
                            && rect.y - t.y <= rect.h.max(t.h) * 5.
                            && (t.x + t.w * 0.5 - rect.x - rect.w * 0.5).abs() * w as f32
                                <= glyph as f32 * 6.
                    })
            }) {
                continue;
            }
            let frame = discrete_fields::bright_frame(source, rect)
                .map(|r| {
                    let (a, b, c, d) = r.to_pixel_rect(w, h);
                    (a as usize, b as usize, c as usize, d as usize)
                })
                .or_else(|| {
                    crate::experion_theme::control_frame(
                        source,
                        (a as usize, b as usize, c as usize, d as usize),
                        canvas,
                    )
                });
            let Some((left, top, right, bottom)) = frame else {
                trace!("INVERSE no frame {} {:?}", reading.text, rect);
                continue;
            };
            trace!(
                "INVERSE field {} {:?} frame {:?}",
                reading.text,
                rect,
                (left, top, right, bottom)
            );
            let (sw, sh) = (right - left, bottom - top);
            if sw < sh * 2 || sw > sh * 24 || sh > glyph as usize * 3 || sw * sh > 65_536 {
                continue;
            }
            let black = |x: usize, y: usize| {
                let p = source.get_pixel((left + x) as u32, (top + y) as u32).0;
                crate::pixel_ops::px_sat(p) <= 24 && crate::pixel_ops::luma(p) <= 60
            };
            let surface = |x: usize, y: usize| {
                black(x, y)
                    || crate::pixel_ops::px_sat(
                        source.get_pixel((left + x) as u32, (top + y) as u32).0,
                    ) > 24
            };
            let mut seen = vec![false; sw * sh];
            let mut flood = crate::cv::components::FloodFill::default();
            for y in 0..sh {
                for x in 0..sw {
                    if seen[y * sw + x] || !black(x, y) {
                        continue;
                    }
                    let cc =
                        flood.take((sw, sh), (x, y), &mut seen, 1, |xx, yy, _, _| black(xx, yy));
                    let (oa, ob, oc, od) = cc.bounds;
                    // A black unit glyph can touch the inverted number's
                    // background. Recover the dense surface core, rather
                    // than inverting that adjacent unit with the component.
                    // A component on the enclosing frame remains protected.
                    if oa == 0 || ob == 0 || oc + 1 == sw || od + 1 == sh {
                        continue;
                    }
                    let columns: Vec<_> = (oa..=oc)
                        .filter(|&x| {
                            (ob..=od).filter(|&y| surface(x, y)).count() * 5 >= (od - ob + 1) * 4
                        })
                        .collect();
                    let (Some(&a), Some(&c)) = (columns.first(), columns.last()) else {
                        continue;
                    };
                    let rows: Vec<_> = (ob..=od)
                        .filter(|&y| {
                            (a..=c).filter(|&x| surface(x, y)).count() * 5 >= (c - a + 1) * 4
                        })
                        .collect();
                    let (Some(&b), Some(&d)) = (rows.first(), rows.last()) else {
                        continue;
                    };
                    let (bw, bh) = (c - a + 1, d - b + 1);
                    let band = (bh / 8).clamp(1, 6);
                    if bh < 8
                        || bh > glyph as usize * 2
                        || bw < bh * 2
                        || bw > bh * 20
                        || cc.points.len() * 100 < bw * bh * 60
                        || ![b, d].into_iter().all(|yy| {
                            (a..=c)
                                .filter(|&xx| {
                                    (0..band).any(|k| {
                                        surface(
                                            xx,
                                            if yy == b {
                                                (b + k).min(d)
                                            } else {
                                                d.saturating_sub(k).max(b)
                                            },
                                        )
                                    })
                                })
                                .count()
                                * 10
                                >= bw * 9
                        })
                        || ![a, c].into_iter().all(|xx| {
                            (b..=d)
                                .filter(|&yy| {
                                    (0..band).any(|k| {
                                        surface(
                                            if xx == a {
                                                (a + k).min(c)
                                            } else {
                                                c.saturating_sub(k).max(a)
                                            },
                                            yy,
                                        )
                                    })
                                })
                                .count()
                                * 10
                                >= bh * 9
                        })
                    {
                        continue;
                    }
                    let core = (a - oa, b - ob, c - oa, d - ob);
                    let (bw, bh) = (c - oa + 1, od - ob + 1);
                    let (gx, gy) = ((left + oa) as u32, (top + ob) as u32);
                    let bounds = BoxN {
                        x: gx as f32 / w as f32,
                        y: gy as f32 / h as f32,
                        w: bw as f32 / w as f32,
                        h: bh as f32 / h as f32,
                    };
                    if bounds.iou(rect) == 0. || !bounds_seen.insert((gx, gy, bw, bh)) {
                        continue;
                    }
                    if page.regions.iter().any(|r| {
                        (r.kind == Kind::Protect
                            || r.manual
                            || r.review_choice == Some(crate::model::ReviewChoice::Keep)
                                && r.kind != Kind::Unit)
                            && r.rect
                                .clipped_local(page.crop)
                                .is_some_and(|r| r.iou(bounds) > 0.)
                    }) {
                        continue;
                    }
                    let patch =
                        image::imageops::crop_imm(source, gx, gy, bw as u32, bh as u32).to_image();
                    let bright = patch
                        .pixels()
                        .filter(|p| {
                            crate::pixel_ops::px_sat(p.0) <= 24
                                && crate::pixel_ops::luma(p.0) >= 180
                        })
                        .count();
                    if bright < 8 || bright * 2 > bw * bh {
                        continue;
                    }
                    if result.fields.len() >= 256 || pixels + bw * bh > 262_144 {
                        result.limited = true;
                        continue;
                    }
                    // Color encloses real alert glyphs. Preserve their complete
                    // source footprints for the independent alert classifiers.
                    let mut color_seen = vec![false; bw * bh];
                    let mut colored = Vec::new();
                    for yy in 0..bh {
                        for xx in 0..bw {
                            if color_seen[yy * bw + xx]
                                || crate::pixel_ops::px_sat(patch.get_pixel(xx as u32, yy as u32).0)
                                    <= 24
                            {
                                continue;
                            }
                            let cc = flood.take(
                                (bw, bh),
                                (xx, yy),
                                &mut color_seen,
                                1,
                                |xx, yy, _, _| {
                                    crate::pixel_ops::px_sat(
                                        patch.get_pixel(xx as u32, yy as u32).0,
                                    ) > 24
                                },
                            );
                            if cc.points.len() >= 3 {
                                let (a, b, c, d) = cc.bounds;
                                colored.push((
                                    a.saturating_sub(1),
                                    b.saturating_sub(1),
                                    (c + 2).min(bw),
                                    (d + 2).min(bh),
                                ));
                            }
                        }
                    }
                    let mut normalized = RgbImage::from_fn(bw as u32, bh as u32, |x, y| {
                        let p = patch.get_pixel(x, y).0;
                        if colored.iter().any(|&(a, b, c, d)| {
                            x as usize >= a
                                && (x as usize) < c
                                && y as usize >= b
                                && (y as usize) < d
                        }) {
                            image::Rgb(p)
                        } else if (x as usize) < core.0
                            || (y as usize) < core.1
                            || (y as usize) > core.3
                        {
                            if crate::pixel_ops::px_sat(p) <= 24 && crate::pixel_ops::luma(p) <= 60
                            {
                                image::Rgb([221; 3])
                            } else {
                                image::Rgb(p)
                            }
                        } else {
                            image::Rgb(
                                [((255. - f32::from(crate::pixel_ops::luma(p))) / 255. * 221.)
                                    .round() as u8; 3],
                            )
                        }
                    });
                    restore_bevel(source, &mut normalized, gx, gy);
                    result.fields.push((gx, gy, normalized));
                    trace!("INVERSE accepted {} {:?}", reading.text, (gx, gy, bw, bh));
                    pixels += bw * bh;
                }
            }
        }
        result
    }

    pub(crate) fn apply(&self, image: &mut RgbImage) {
        for (x, y, patch) in &self.fields {
            image::imageops::replace(image, patch, i64::from(*x), i64::from(*y));
        }
    }

    pub(crate) fn protect(&self, mask: &mut image::GrayImage) {
        for (x, y, patch) in &self.fields {
            for yy in *y..*y + patch.height() {
                for xx in *x..*x + patch.width() {
                    mask.put_pixel(xx, yy, image::Luma([255]));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_numeric_candidates_do_not_exhaust_the_inverse_plate_budget() {
        let source = RgbImage::from_pixel(600, 300, image::Rgb([221; 3]));
        let mut page = Page::new(
            0,
            "normal fields".into(),
            crate::model::Source::Image(PathBuf::new()),
        );
        for count in [256, 257, 600] {
            page.regions = (0..count)
                .map(|_| {
                    serde_json::from_value(serde_json::json!({
                        "kind":"Value", "text":"1", "rect":{"x":0.2,"y":0.3,"w":0.1,"h":0.1},
                        "confidence":0.99, "remove":true, "numeric_only":true,
                    }))
                    .unwrap()
                })
                .collect();
            let plan = Plan::capture(&source, &page);
            assert!(
                !plan.limited,
                "{count} ordinary candidates without an inverted plate"
            );
            assert!(plan.fields.is_empty());
            let mut result = source.clone();
            plan.apply(&mut result);
            assert_eq!(result, source);
        }
    }

    #[test]
    fn confirmed_percentage_split_follows_black_rails_and_digit_columns() {
        let mut img = RgbImage::from_pixel(512, 256, image::Rgb([221; 3]));
        for y in 120..180 {
            for x in 130..360 {
                img.put_pixel(x, y, image::Rgb([0; 3]));
            }
        }
        for (x, start) in [
            (205, 132),
            (229, 132),
            (254, 132),
            (279, 161),
            (297, 132),
            (335, 132),
        ] {
            for y in start..169 {
                for i in x..x + if start == 132 { 20 } else { 7 } {
                    img.put_pixel(i, y, image::Rgb([192; 3]));
                }
            }
        }
        for y in 135..164 {
            img.put_pixel(375, y, image::Rgb([0; 3]));
        }
        fn reg(kind: Kind, text: &str, b: BoxN) -> Region {
            let numeric = kind == Kind::Value;
            serde_json::from_value(serde_json::json!({
                "kind":kind,"text":text,"rect":b,"confidence":0.99,
                "independently_confirmed":true,"remove":numeric,"numeric_only":numeric,
            }))
            .unwrap()
        }
        let original = vec![
            reg(Kind::Tag, "LI-1010-02", rect(&img, (188, 60, 378, 99))),
            reg(Kind::Value, "100.00", rect(&img, (219, 115, 345, 188))),
            reg(Kind::Unit, "%", rect(&img, (349, 115, 399, 188))),
        ];
        let refine = |rgb: &RgbImage, rows: &mut Vec<Region>| {
            refine_numeric_plates(rgb, rows, Path::new(""), &AtomicBool::new(false)).unwrap();
        };
        let mut fixed = original.clone();
        refine(&img, &mut fixed);
        assert_eq!(fixed[1].rect.to_pixel_rect(512, 256), (205, 120, 355, 180));
        assert_eq!(fixed[2].rect.to_pixel_rect(512, 256), (361, 115, 399, 188));
        assert!(!fixed[2].remove);
        for change in 0..6 {
            let mut test = original.clone();
            let mut source = img.clone();
            match change {
                0 => test[1].text = "10.00".into(),
                1 => test[2].manual = true,
                2 => test[0].text = "PUMP".into(),
                3 => test[1].independently_confirmed = false,
                4 => source.put_pixel(190, 120, image::Rgb([192; 3])),
                _ => test.push(reg(Kind::Protect, "", rect(&img, (259, 120, 272, 134)))),
            }
            refine(&source, &mut test);
            assert_eq!(test[1].rect, original[1].rect, "{change}");
            assert_eq!(test[2].rect, original[2].rect, "{change}");
        }
    }
    #[test]
    fn missing_percentages_require_a_compatible_card_and_their_own_readings() {
        let mut img = RgbImage::from_pixel(1024, 512, image::Rgb([221; 3]));
        let mut base = Vec::new();
        for dx in [0, 448] {
            for y in 160..220 {
                for x in 120..352 {
                    img.put_pixel(x + dx, y, image::Rgb([0; 3]));
                }
            }
            for (x, start) in [(210, 172), (240, 172), (270, 201), (283, 172), (313, 172)] {
                for y in start..210 {
                    for i in x..x + if start == 172 { 20 } else { 7 } {
                        img.put_pixel(i + dx, y, image::Rgb([192; 3]));
                    }
                }
            }
            let tag = rect(&img, (222 + dx, 100, 502 + dx, 140));
            assert_eq!(card_bounds(&img, tag), Some((120 + dx, 160, 352 + dx, 220)));
            base.push(
                serde_json::from_value(serde_json::json!({
                    "kind":"Tag","text":format!("LI-9900-{}",dx+10),"rect":tag,
                    "confidence":0.99,"remove":false,
                }))
                .unwrap(),
            );
        }
        for (kind, text, b) in [
            (Kind::Value, "89.24", (210, 160, 333, 220)),
            (Kind::Unit, "%", (353, 160, 409, 220)),
        ] {
            base.push(serde_json::from_value(serde_json::json!({
                "kind":kind,"text":text,"rect":rect(&img,b),"confidence":0.99,
                "independently_confirmed":true,"remove":kind==Kind::Value,"numeric_only":kind==Kind::Value,
            })).unwrap());
        }
        for change in 0..10 {
            let mut rows: Vec<Region> = base.clone();
            let mut source = img.clone();
            match change {
                1 => rows[3].text = "degC".into(),
                2 => rows.push(
                    serde_json::from_value(serde_json::json!({
                        "kind": "Protect", "text":"", "manual":true,
                        "rect": rect(&img, (765,165,771,191)),
                    }))
                    .unwrap(),
                ),
                3 => source.put_pixel(760, 187, image::Rgb([255, 42, 0])),
                7..=9 => {
                    let mut value = rows[2].clone();
                    value.uid = crate::model::new_region_id();
                    value.text = if change == 8 { "11.11" } else { "37.66" }.to_owned();
                    value.rect = rect(&img, (658, 160, 781, 220));
                    rows.push(value);
                    for (kind, text, area) in [
                        (Kind::Label, "O", (806, 172, 830, 188)),
                        (Kind::Value, "70", (811, 189, 841, 209)),
                    ] {
                        rows.push(
                            serde_json::from_value(serde_json::json!({
                                "kind":kind, "text":text, "rect": rect(&img,area),
                                "confidence":0.75, "manual":change == 9, "remove":false,
                            }))
                            .unwrap(),
                        );
                    }
                }
                _ => (),
            }
            let n = rows.len();
            recover_cards(&source, &mut rows, |view, _| {
                let response = match (change, view.width() == img.width()) {
                    (4, true) => "Hz",
                    (_, true) => "%",
                    (5, false) => "100.00",
                    (6, false) => return Ok(None),
                    _ => "37.66",
                };
                Ok(Some((response.to_string(), 0.99)))
            })
            .unwrap();
            if change == 0 {
                assert_eq!(rows.len(), n + 2);
                assert_eq!(rows[n].text, "37.66");
                assert!(rows[n].authorized_for_removal());
                assert_eq!(rows[n + 1].text, "%");
                assert!(!rows[n + 1].remove);
            } else if change == 7 {
                assert_eq!(rows.len(), n - 1);
                assert_eq!(rows[n - 2].text, "%");
                assert_eq!(rows[n - 2].kind, Kind::Unit);
                assert!(!rows[n - 2].remove);
            } else {
                assert_eq!(rows.len(), n, "{change}");
            }
        }
    }
    #[test]
    fn normal_requires_alarm_caption_tag_closed_neutral_plate_and_independent_agreement() {
        let mut img = RgbImage::from_pixel(1024, 512, image::Rgb([221; 3]));
        for y in 170..230 {
            for x in 530..850 {
                img.put_pixel(x, y, image::Rgb([0; 3]));
            }
        }
        for x in 645..840 {
            for y in 183..219 {
                if x % 8 < 4 {
                    img.put_pixel(x, y, image::Rgb([192; 3]));
                }
            }
        }
        let mut base: Vec<Region> = Vec::new();
        for (kind, text, area) in [
            (Kind::Tag, "LI-9001-44", (570, 108, 798, 146)),
            (Kind::Label, "CHANNEL COMMS FAILURE", (50, 168, 409, 203)),
            (Kind::Label, "NORMAL", (640, 171, 845, 230)),
        ] {
            base.push(
                serde_json::from_value(serde_json::json!({
                    "kind":kind,"text":text,"rect":rect(&img,area),"confidence":0.99,"remove":false,
                }))
                .unwrap(),
            );
        }
        for change in 0..7 {
            let mut test = base.clone();
            let mut source = img.clone();
            match change {
                1 => test[1].text = "NORMAL RANGE".into(),
                2 => test[0].text = "PUMP".into(),
                3 => test[2].manual = true,
                4 => source.put_pixel(700, 180, image::Rgb([220, 35, 15])),
                5 => source.put_pixel(734, 170, image::Rgb([221; 3])),
                _ => (),
            }
            confirm_normal(&source, &mut test, |_| {
                Ok((change != 6).then(|| ("NORMAL".to_string(), 0.99)))
            })
            .unwrap();
            assert_eq!(test[2].remove, change == 0, "{change}");
            assert_eq!(test[2].independently_confirmed, change == 0, "{change}");
        }
    }

    #[test]
    fn inverted_numeric_prefix_keeps_unit_frame_and_pipe_and_can_be_cleared() {
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        let mut source = RgbImage::from_pixel(600, 260, image::Rgb([192; 3]));
        for y in 110..161 {
            for x in 80..460 {
                source.put_pixel(
                    x,
                    y,
                    image::Rgb(
                        [if x == 80 || x == 459 || y == 110 || y == 160 {
                            128
                        } else {
                            221
                        }; 3],
                    ),
                );
            }
        }
        for y in 113..158 {
            for x in 83..300 {
                source.put_pixel(x, y, image::Rgb([0; 3]));
            }
        }
        imageproc::drawing::draw_text_mut(
            &mut source,
            image::Rgb([235; 3]),
            105,
            118,
            30.,
            &font,
            "6553.50",
        );
        imageproc::drawing::draw_text_mut(
            &mut source,
            image::Rgb([0; 3]),
            310,
            118,
            30.,
            &font,
            "barg",
        );
        for y in 200..230 {
            source.put_pixel(250, y, image::Rgb([30; 3]));
        }
        let rect = |x: f32, y: f32, w: f32, h: f32| BoxN {
            x: x / 600.,
            y: y / 260.,
            w: w / 600.,
            h: h / 260.,
        };
        let region = |kind, text: &str, bounds| Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect: bounds,
            manual: false,
            remove: kind == Kind::Value,
            numeric_only: kind == Kind::Value,
            number_bbox: (kind == Kind::Value).then(|| rect(100., 114., 195., 42.)),
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: kind == Kind::Value,
            review_choice: None,
        };
        let mut page = Page::new(
            0,
            "inverse field".into(),
            crate::model::Source::Image(PathBuf::new()),
        );
        page.regions = vec![
            region(Kind::Tag, "PI-1001-01", rect(240., 70., 110., 25.)),
            region(Kind::Value, "6553.50 barg", rect(100., 114., 290., 42.)),
            region(Kind::Unit, "barg", rect(308., 114., 80., 42.)),
        ];
        let plan = Plan::capture(&source, &page);
        assert_eq!(plan.fields.len(), 1);
        let mut normalized = source.clone();
        plan.apply(&mut normalized);
        assert_eq!(normalized.get_pixel(90, 120).0, [221; 3]);
        for y in 0..260 {
            for x in 0..600 {
                if !(83..300).contains(&x) || !(113..158).contains(&y) {
                    assert_eq!(normalized.get_pixel(x, y), source.get_pixel(x, y));
                }
            }
        }
        let glyphs: Vec<_> = (120..150)
            .flat_map(|y| (105..285).map(move |x| (x, y)))
            .filter(|&(x, y)| source.get_pixel(x, y)[0] >= 220)
            .collect();
        assert!(glyphs.len() > 100);
        assert!(glyphs
            .iter()
            .all(|&(x, y)| normalized.get_pixel(x, y)[0] < 32));
        let frame = processing::render_final(
            &DynamicImage::ImageRgb8(source.clone()),
            &page,
            &crate::model::Settings {
                trim_system_chrome: false,
                deskew: false,
                ..Default::default()
            },
        );
        assert!(frame.qa.passed, "{:?}", frame.qa.reasons);
        for (x, y) in glyphs {
            let (a, b) = frame.geometry.map_point((x as f32 / 600., y as f32 / 260.));
            assert!(
                frame.image.get_pixel(
                    (a * frame.image.width() as f32) as u32,
                    (b * frame.image.height() as f32) as u32
                )[0] >= 180
            );
        }
        let mut connected = source.clone();
        for y in 113..158 {
            for x in 300..458 {
                connected.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        imageproc::drawing::draw_text_mut(
            &mut connected,
            image::Rgb([0; 3]),
            299,
            118,
            30.,
            &font,
            "V",
        );
        let mut electric = page.clone();
        electric.regions[0].text = "EI-1001-01".into();
        electric.regions[1].text = "6553.50 V".into();
        electric.regions[2].text = "V".into();
        electric.regions[2].rect = rect(300., 114., 80., 42.);
        let mut fixed = connected.clone();
        let connected_plan = Plan::capture(&connected, &electric);
        assert_eq!(
            connected_plan.fields.len(),
            1,
            "The touching unit is not part of the inverse background"
        );
        connected_plan.apply(&mut fixed);
        assert_eq!(fixed.get_pixel(90, 120).0, [221; 3]);
        for y in 110..161 {
            for x in 300..460 {
                assert_eq!(
                    fixed.get_pixel(x, y),
                    connected.get_pixel(x, y),
                    "Unit or frame at {x},{y}"
                );
            }
        }
        let mut alert = source.clone();
        for y in 120..151 {
            for x in 83..102 {
                alert.put_pixel(x, y, image::Rgb([255, 0, 0]));
            }
        }
        for y in 126..142 {
            alert.put_pixel(92, y, image::Rgb([0; 3]));
        }
        let mut retained = alert.clone();
        let alerts = Plan::capture(&alert, &page);
        assert_eq!(alerts.fields.len(), 1);
        alerts.apply(&mut retained);
        for y in 120..151 {
            for x in 83..102 {
                assert_eq!(retained.get_pixel(x, y), alert.get_pixel(x, y));
            }
        }
        let mut joined_frame = source.clone();
        for y in 110..161 {
            for x in [80, 459] {
                joined_frame.put_pixel(x, y, image::Rgb([0; 3]));
            }
        }
        for x in 80..460 {
            for y in [110, 160] {
                joined_frame.put_pixel(x, y, image::Rgb([0; 3]));
            }
        }
        for x in 80..85 {
            joined_frame.put_pixel(x, 120, image::Rgb([0; 3]));
        }
        assert!(
            Plan::capture(&joined_frame, &page).fields.is_empty(),
            "A connected structural frame must not be inverted"
        );
        let mut missing = page.clone();
        missing.regions.retain(|r| r.kind != Kind::Tag);
        assert!(Plan::capture(&source, &missing).fields.is_empty());
        let mut guard = page.regions[1].clone();
        guard.kind = Kind::Protect;
        guard.manual = true;
        page.regions.push(guard);
        assert!(Plan::capture(&source, &page).fields.is_empty());
    }
}

#[cfg(test)]
mod corpus;
