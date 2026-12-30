//! Multirow instrument readouts. The field limits, an aligned engineering
//! unit and two fresh readings distinguish a controller caption from a
//! clipped value. Never use a caption as a guessed numeric prefix.
use super::*;

fn rect((w, h): (u32, u32), x: u32, y: u32, r: u32, b: u32) -> BoxN {
    BoxN {
        x: x as f32 / w as f32,
        y: y as f32 / h as f32,
        w: (r - x) as f32 / w as f32,
        h: (b - y) as f32 / h as f32,
    }
}

pub(super) fn reread(
    models: &Path,
    img: &RgbImage,
    area: BoxN,
    cancel: &AtomicBool,
) -> Result<Option<(String, f32)>> {
    let (x, y, r, b) = area.to_pixel_rect(img.width(), img.height());
    if !(12..=176).contains(&(b - y)) || !(8..=640).contains(&(r - x)) {
        return Ok(None);
    }
    let source = image::imageops::crop_imm(img, x, y, r - x, b - y).to_image();
    reread_crop(models, &source, cancel)
}

/// A caller with an already bounded native crop can use the same verification
/// for long headings without changing field geometry or confidence limits.
pub(super) fn reread_crop(
    models: &Path,
    source: &RgbImage,
    cancel: &AtomicBool,
) -> Result<Option<(String, f32)>> {
    let mut contrast = source.clone();
    for p in contrast.pixels_mut() {
        let value = i32::from(crate::pixel_ops::luma(p.0));
        p.0 = [((value - 180) * 5 + 127).clamp(0, 255) as u8; 3];
    }
    agreeing_lines(models, source, &contrast, cancel)
}

/// The crossbars of adjacent flow-unit letters can merge at the usual
/// fivefold contrast. Two distinct, less aggressive curves must preserve
/// the same complete spelling and meet the usual confidence threshold.
pub(super) fn flow_suffix(
    models: &Path,
    image: &RgbImage,
    cancel: &AtomicBool,
) -> Result<Option<(String, f32)>> {
    let enhance = |center: i32, scale: i32| {
        let mut out = image.clone();
        for p in out.pixels_mut() {
            let v = i32::from(crate::pixel_ops::luma(p.0));
            p.0 = [((v - center) * scale + 127).clamp(0, 255) as u8; 3];
        }
        out
    };
    agreeing_lines(models, &enhance(150, 2), &enhance(175, 3), cancel)
}

fn agreeing_lines(
    models: &Path,
    source: &RgbImage,
    contrast: &RgbImage,
    cancel: &AtomicBool,
) -> Result<Option<(String, f32)>> {
    let whole = [BoxN::default()];
    let raw = paddle::lines_cancellable(models, source, &whole, cancel)?;
    let second = paddle::lines_cancellable(models, contrast, &whole, cancel)?;
    let ([a], [b]) = (raw.as_slice(), second.as_slice()) else {
        return Ok(None);
    };
    let score = a.confidence.min(b.confidence);
    Ok(
        (score >= 0.95 && a.text.trim() == b.text.trim())
            .then(|| (a.text.trim().to_owned(), score)),
    )
}

fn aligned(a: BoxN, b: BoxN) -> bool {
    (a.y + a.h * 0.5 - b.y - b.h * 0.5).abs() <= a.h.min(b.h) * 0.48
}

fn automatic(r: &Region) -> bool {
    !r.manual && r.review_choice.is_none()
}

/// A colored alarm field can show an integer and unit without a tag above
/// them. Require two matching full-width rails, individual digit runs and
/// a clean number/unit gap before asking for two exact, number-only reads.
fn outlined_integer(rgb: &RgbImage, number: BoxN, unit: BoxN, digits: usize) -> bool {
    let (w, h) = rgb.dimensions();
    let (x, y, r, b) = number.to_pixel_rect(w, h);
    let (u, t, end, base) = unit.to_pixel_rect(w, h);
    let g = b - y;
    if !(2..=4).contains(&digits)
        || !(18..=128).contains(&g)
        || y.abs_diff(t) > 2
        || b.abs_diff(base) > 2
        || u < r + 3
        || u - r > g / 3
        || end - x > g * 8
        || x < g / 5
    {
        return false;
    }
    let pixel = |xx, yy| rgb.get_pixel(xx, yy).0;
    let rail = |yy| {
        let color = pixel(x, yy);
        crate::pixel_ops::px_sat(color) >= 50
            && (x..end).all(|xx| {
                pixel(xx, yy)
                    .iter()
                    .zip(color)
                    .all(|(a, b)| a.abs_diff(b) <= 18)
            })
    };
    let pair = (y.saturating_sub(g / 2)..y).filter(|&i| rail(i)).any(|i| {
        (b..(b + g / 2).min(h)).any(|j| {
            pixel(x, i)
                .iter()
                .zip(pixel(x, j))
                .all(|(a, b)| a.abs_diff(b) <= 15)
                && rail(j)
        })
    });
    if !pair {
        return false;
    }
    let ink = |xx| {
        (y + g / 6..b - g / 6)
            .filter(|&yy| crate::pixel_ops::luma(pixel(xx, yy)) < 130)
            .count()
            >= 2
    };
    if (x - g / 5..x).any(ink) || (r..u).any(ink) || !(u..end).any(ink) {
        return false;
    }
    let mut runs = 0;
    let mut width = 0;
    for column in x..=r {
        if ink(column) {
            width += 1;
        } else if width > 0 {
            if width < g / 6 || width > g * 3 / 4 {
                return false;
            }
            runs += 1;
            width = 0;
        }
    }
    runs == digits
}

// Locate the digit run, including a leading digit split by the text detector.
// Do not cross a field boundary, a protected unit or an empty character cell.
fn number_line(rgb: &RgbImage, target: BoxN, unit: BoxN) -> Option<BoxN> {
    let (w, h) = rgb.dimensions();
    let (x, y, r, b) = target.to_pixel_rect(w, h);
    let glyph = b - y;
    if !(16..=110).contains(&glyph) || r - x > glyph * 8 {
        return None;
    }
    let (unit_x, _, _, _) = unit.to_pixel_rect(w, h);
    let mid = (y + b) / 2;
    let top = mid.saturating_sub((glyph * 2 / 5).max(18));
    let bottom = (mid + (glyph * 2 / 5).max(18)).min(h);
    let a = x.saturating_sub(glyph);
    let end = (r + glyph * 2).min(unit_x).min(w);
    if end <= a || end <= x {
        return None;
    }
    let dark = |i, j| crate::pixel_ops::luma(rgb.get_pixel(i, j).0) < 150;
    let cols: Vec<_> = (a..end)
        .filter(|&i| (top..bottom).filter(|&j| dark(i, j)).count() >= 2)
        .collect();
    let mut group = &[][..];
    for chunk in cols.chunk_by(|a, b| b - a <= (glyph / 3).max(8)) {
        if chunk.iter().any(|&i| (x..r).contains(&i)) {
            group = chunk;
            break;
        }
    }
    let l = *group.first()?;
    let last = *group.last()? + 1;
    if l >= r || last <= x || last - l < glyph / 3 || last - l > glyph * 9 {
        return None;
    }
    let mut lines = (top..bottom).filter(|&j| (l..last).any(|i| dark(i, j)));
    let t = lines.next()?;
    let bot = lines.next_back()? + 1;
    if bot - t < glyph / 3 || bot - t > glyph * 6 / 5 {
        return None;
    }
    let pad = ((bot - t) / 6).max(3);
    let area = rect(
        (w, h),
        l.saturating_sub(pad),
        t.saturating_sub(pad),
        (last + pad).min(unit_x),
        (bot + pad).min(h),
    );
    let bg = (t..bot)
        .filter(|&j| {
            let p = rgb.get_pixel(l.saturating_sub(2), j).0;
            crate::pixel_ops::px_sat(p) < 25 && crate::pixel_ops::luma(p) >= 200
        })
        .count();
    (bg * 3 >= (bot - t) as usize * 2).then_some(area)
}

fn caption_box(rgb: &RgbImage, num: BoxN, unit: BoxN) -> Option<BoxN> {
    let (w, h) = rgb.dimensions();
    let (x, y, _, b) = num.to_pixel_rect(w, h);
    // The unit can span the entire row, including both separator
    // rules. Restrict the caption search to the central text band.
    let glyph = (b - y) * 2 / 3;
    if !(16..=110).contains(&glyph) {
        return None;
    }
    let mid = (y + b) / 2;
    // Locate the actual source wall, not the first stem of a gray caption.
    let field = discrete_fields::bright_frame(rgb, unit)?;
    if !field.contains_center(num) {
        return None;
    }
    let (left, _, _, _) = field.to_pixel_rect(w, h);
    if x <= left + glyph * 2 || unit.x < num.x {
        return None;
    }
    let t = mid.saturating_sub(glyph / 2);
    let bot = (mid + glyph / 2).min(h);
    let ink = |i, j| {
        let p = rgb.get_pixel(i, j).0;
        crate::pixel_ops::px_sat(p) <= 18 && (90..=178).contains(&crate::pixel_ops::luma(p))
    };
    let mut cols = (left + 2..(left + glyph * 2 + 8).min(x)).filter(|&i| {
        let depth = (t..bot).filter(|&j| ink(i, j)).count() as u32;
        depth >= 2 && depth + 2 < bot - t
    });
    let first = cols.next()?;
    let last = cols.next_back()? + 1;
    if first - left > glyph / 2 || last - first < glyph / 2 || last - first > glyph * 2 {
        return None;
    }
    let mut rows = (t..bot).filter(|&j| (first..last).any(|i| ink(i, j)));
    let top = rows.next()?;
    let bottom = rows.next_back()? + 1;
    if bottom - top < glyph / 3 || bottom - top > glyph {
        return None;
    }
    Some(rect(
        (w, h),
        first.saturating_sub(5).max(left.saturating_sub(3)),
        top.saturating_sub(7),
        (last + 5).min(x),
        (bottom + 7).min(h),
    ))
}

// Separate a central decimal reading from the top/bottom rules of a
// bright field. Require clear space and a balanced band of digit strokes.
fn digit_band(rgb: &RgbImage, row: &Region) -> Option<BoxN> {
    if !automatic(row)
        || !row.independently_confirmed
        || !row.authorized_for_removal()
        || !row.text.contains(['.', ','])
    {
        return None;
    }
    let (w, h) = rgb.dimensions();
    let (l, t, r, b) = row.effective_numeric_rect().to_pixel_rect(w, h);
    let g = b - t;
    if !(24..=150).contains(&g) || r - l < g / 2 || r - l > g * 10 {
        return None;
    }
    let ink = |y| {
        let count = (l..r)
            .filter(|&x| crate::pixel_ops::luma(rgb.get_pixel(x, y).0) < 148)
            .count();
        count >= 2 && count * 10 < (r - l) as usize * 9
    };
    let mid = (t + b) / 2;
    let mut top = mid;
    let mut bottom = mid;
    while top > t && ink(top - 1) {
        top -= 1
    }
    while bottom < b && ink(bottom) {
        bottom += 1
    }
    if (bottom - top) * 3 < g
        || (bottom - top) * 5 > g * 4
        || (mid - top).abs_diff(bottom - mid) > g / 4
    {
        return None;
    }
    let gap = |y| {
        (l..r)
            .filter(|&x| {
                let p = rgb.get_pixel(x, y).0;
                crate::pixel_ops::px_sat(p) < 20 && crate::pixel_ops::luma(p) >= 180
            })
            .count()
            * 10
            >= (r - l) as usize * 9
    };
    if top <= t || bottom >= b || !gap(top - 1) || !gap(bottom) {
        return None;
    }
    Some(rect((w, h), l, top - 1, r, bottom + 1))
}

pub(super) fn verify(
    models: &Path,
    rgb: &RgbImage,
    regions: &mut Vec<Region>,
    cancel: &AtomicBool,
) -> Result<()> {
    crate::cv::nan_geometry::recover(rgb, regions, |area| {
        let lines = paddle::lines_cancellable(models, rgb, &[area], cancel)?;
        Ok(match lines.as_slice() {
            [line] if line.text == "NaN" => Some(line.confidence),
            _ => None,
        })
    })?;
    let original = regions.clone();
    let (w, h) = rgb.dimensions();
    let mut retired = std::collections::HashSet::new();
    let mut captions = vec![];
    let mut attempts = 0;
    for row in regions
        .iter_mut()
        .filter(|r| automatic(r) && r.kind == Kind::Value && r.numeric_only)
    {
        check_cancel(cancel)?;
        let num = row.effective_numeric_rect();
        let height = num.h * h as f32;
        let unit = original
            .iter()
            .filter(|u| {
                u.kind == Kind::Unit
                    && u.confidence.unwrap_or_default() >= 0.85
                    && numeric::is_known_unit(&u.text)
                    && aligned(num, u.rect)
                    && u.rect.x >= num.x + num.w * 0.8
                    && (u.rect.x - num.x - num.w) * w as f32 <= height * 3.
            })
            .min_by(|a, b| a.rect.x.total_cmp(&b.rect.x));
        let Some(unit) = unit else { continue };
        if !row.independently_confirmed
            && !row.remove
            && !row.removal_requested
            && automatic(unit)
            && !unit.remove
            && [row.confidence, unit.confidence]
                .into_iter()
                .all(|c| c.is_some_and(|v| (0.95..=1.).contains(&v)))
            && row.text.bytes().all(|c| c.is_ascii_digit())
            && outlined_integer(rgb, num, unit.rect, row.text.len())
            && !original
                .iter()
                .any(|r| r.uid != row.uid && r.uid != unit.uid && r.rect.iou(num) > 0.)
        {
            attempts += 1;
            ensure!(
                attempts <= 128,
                "Limite da releitura de controladores atingido"
            );
            if let Some((word, score)) = reread(models, rgb, num, cancel)? {
                if word == row.text {
                    row.independently_confirmed = true;
                    row.confidence = Some(row.confidence.unwrap_or(0.).min(score));
                    row.remove = true;
                    continue;
                }
            }
        }
        let context = original.iter().any(|t| {
            t.kind == Kind::Tag
                && t.confidence.unwrap_or_default() >= 0.9
                && normalize_tag(&t.text).is_some()
                && t.rect.y < num.y
                && (num.y - t.rect.y) * (h as f32) < height * 7.
                && (t.rect.x + t.rect.w * 0.5 - unit.rect.x).abs() * w as f32 <= height * 8.
        });
        if !context {
            continue;
        }
        if !row.remove && !row.independently_confirmed {
            if let Some(area) = number_line(rgb, num, unit.rect) {
                let overlap = original.iter().any(|other| {
                    other.uid != row.uid
                        && area.contains_center(other.rect)
                        && (!automatic(other)
                            || other.kind != Kind::Value
                            || (other.independently_confirmed
                                && !(other.text.len() == 1
                                    && row.text.len() == 1
                                    && aligned(other.rect, row.rect)
                                    && other.rect.iou(row.rect) > 0.05)))
                });
                if !overlap {
                    attempts += 1;
                    ensure!(
                        attempts <= 128,
                        "Limite da releitura de controladores atingido"
                    );
                    if let Some((word, score)) = reread(models, rgb, area, cancel)? {
                        if numeric::is_standalone_numeric(&word)
                            && (word == row.text.trim()
                                || score > row.confidence.unwrap_or(0.) + 0.07
                                || word.starts_with(row.text.trim())
                                    && word.contains('.')
                                    && area.w > row.rect.w * 1.45)
                        {
                            for other in original.iter().filter(|u| {
                                u.uid != row.uid
                                    && automatic(u)
                                    && u.kind == Kind::Value
                                    && u.text.len() == 1
                                    && word.contains(&u.text)
                                    && word.contains('.')
                                    && area.contains_center(u.rect)
                                    && aligned(area, u.rect)
                                    && u.rect.w * 1.6 < area.w
                            }) {
                                retired.insert(other.uid);
                            }
                            row.text = word;
                            row.rect = area;
                            row.number_bbox = Some(area);
                            row.independently_confirmed = true;
                            row.confidence = Some(score);
                            row.remove = true;
                        }
                    }
                }
            }
        }
        if !row.remove || !row.independently_confirmed {
            continue;
        }
        let cap = caption_box(rgb, num, unit.rect);
        let Some(area) = cap else {
            continue;
        };
        if !original.iter().any(|v| area.contains_center(v.rect))
            && !captions
                .iter()
                .any(|v: &Region| area.contains_center(v.rect))
        {
            attempts += 1;
            ensure!(
                attempts <= 128,
                "Limite da releitura de controladores atingido"
            );
            if let Some((word, score)) = reread(models, rgb, area, cancel)? {
                if matches!(word.as_str(), "PV" | "OP" | "SP") {
                    let mut label = row.clone();
                    label.uid = crate::model::new_region_id();
                    label.kind = Kind::Label;
                    label.text = word;
                    label.rect = area;
                    label.confidence = Some(score);
                    label.remove = false;
                    label.number_bbox = None;
                    label.numeric_only = false;
                    label.removal_requested = false;
                    captions.push(label);
                }
            }
        }
    }
    // An OCR fragment can straddle an already verified number and its
    // suffix. Use the real start of the unit to protect it, not the spurious
    // leading parenthesis produced from the right half of a zero.
    for label in regions
        .iter_mut()
        .filter(|v| automatic(v) && v.kind == Kind::Label)
    {
        let raw = label.text.trim();
        let suffix = raw.trim_start_matches(')').trim();
        let preceding = original.iter().find(|v| {
            v.kind == Kind::Value
                && v.independently_confirmed
                && v.remove
                && aligned(v.rect, label.rect)
                && v.rect.x < label.rect.x
                && v.rect.x + v.rect.w > label.rect.x - 0.003
                && v.rect.x + v.rect.w < label.rect.x + label.rect.w * 0.4
        });
        if let Some(number) = preceding {
            let primary = original.iter().find(|u| {
                u.kind == Kind::Unit && u.independently_confirmed && u.rect.iou(label.rect) > 0.55
            });
            if let Some(unit) = primary {
                let compact = |s: &str| s.replace(' ', "").to_ascii_uppercase();
                let a = compact(suffix);
                let b = compact(&unit.text);
                if a == b
                    || (a.len() >= 5
                        && a.len() == b.len()
                        && a.chars().zip(b.chars()).filter(|(x, y)| x != y).count() == 1)
                {
                    retired.insert(label.uid);
                }
            } else if raw.starts_with(')') && numeric::is_known_unit(suffix) {
                let (a, t, r, b) = label.rect.to_pixel_rect(w, h);
                let (_, _, end, _) = number.rect.to_pixel_rect(w, h);
                let l = (end + 2).max(a);
                if r > l + 10 {
                    let area = rect((w, h), l, t, r, b);
                    if let Some((actual, score)) = reread(models, rgb, area, cancel)? {
                        if actual == suffix {
                            label.text = actual;
                            label.kind = Kind::Unit;
                            label.independently_confirmed = true;
                            label.rect = area;
                            label.confidence = Some(score);
                        }
                    }
                }
            }
        }
        if label.text.len() <= 4
            && label.text.ends_with("00")
            && !label.independently_confirmed
            && !crate::safety::is_safety(label)
            && original.iter().any(|v| {
                v.kind == Kind::Value
                    && v.text == "0"
                    && v.independently_confirmed
                    && v.remove
                    && (label.rect.contains_center(v.rect) || label.rect.iou(v.rect) > 0.13)
                    && aligned(v.rect, label.rect)
                    && original.iter().any(|u| {
                        u.kind == Kind::Unit
                            && u.text == "%"
                            && u.independently_confirmed
                            && (label.rect.contains_center(u.rect) || label.rect.iou(u.rect) > 0.13)
                            && aligned(u.rect, v.rect)
                    })
            })
        {
            retired.insert(label.uid);
        }
    }
    // The secondary pass can subsume a separately recognized fragment.
    for row in regions
        .iter()
        .filter(|r| automatic(r) && r.remove && r.independently_confirmed)
    {
        for part in &original {
            if !automatic(part)
                || part.independently_confirmed
                || part.uid == row.uid
                || !aligned(row.rect, part.rect)
            {
                continue;
            }
            if (row.kind == Kind::Status && numeric::is_dynamic_timer_text(&row.text)
                || row.kind == Kind::Value && row.text.contains('.'))
                && part.kind == Kind::Value
                && row.rect.contains_center(part.rect)
                && row.text.contains(part.text.trim())
                && part.rect.w < row.rect.w * 0.58
            {
                retired.insert(part.uid);
            }
        }
    }
    regions.retain(|v| !retired.contains(&v.uid));
    for row in regions.iter_mut() {
        if let Some(area) = digit_band(rgb, row) {
            row.number_bbox = Some(area);
        }
    }
    regions.extend(captions);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_retry_needs_two_matching_rails_digit_runs_and_a_clear_unit_gap() {
        let mut img = RgbImage::from_pixel(256, 128, image::Rgb([220; 3]));
        let num = rect(img.dimensions(), 64, 32, 116, 96);
        let unit = rect(img.dimensions(), 124, 32, 167, 96);
        for x in (66..87).chain(92..114).chain(126..157) {
            for y in 43..82 {
                img.put_pixel(x, y, image::Rgb([30; 3]));
            }
        }
        let rail = |img: &mut RgbImage, y, color| {
            for x in 60..175 {
                img.put_pixel(x, y, image::Rgb(color));
            }
        };
        rail(&mut img, 25, [80, 162, 154]);
        assert!(!outlined_integer(&img, num, unit, 2));
        rail(&mut img, 102, [220, 194, 122]);
        assert!(!outlined_integer(&img, num, unit, 2));
        rail(&mut img, 102, [80, 162, 154]);
        assert!(outlined_integer(&img, num, unit, 2));
        assert!(!outlined_integer(&img, num, unit, 3));
        for y in 43..82 {
            img.put_pixel(120, y, image::Rgb([30; 3]));
        }
        assert!(!outlined_integer(&img, num, unit, 2));
    }

    #[test]
    fn joined_fragment_stops_at_unit_and_never_consumes_the_next_cell() {
        let mut img = RgbImage::from_pixel(240, 80, image::Rgb([221; 3]));
        for y in 28..54 {
            for x in [64, 77, 90, 103, 116, 129, 146, 162, 190] {
                for i in x..x + 5 {
                    img.put_pixel(i, y, image::Rgb([0; 3]));
                }
            }
        }
        let unit = rect(img.dimensions(), 143, 20, 180, 60);
        let target = rect(img.dimensions(), 84, 20, 110, 60);
        let (a, _, b, _) = number_line(&img, target, unit)
            .unwrap()
            .to_pixel_rect(240, 80);
        assert!(a <= 64 && (134..=143).contains(&b));
        let empty = RgbImage::from_pixel(240, 80, image::Rgb([221; 3]));
        assert!(number_line(&empty, target, unit).is_none());
    }
}
