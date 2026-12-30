//! A percent box can start on the right-hand stroke of the preceding zero.
//! Attribute that stroke to the value only if both glyphs can be isolated
//! in the original and the complete percent sign survives in the output.
use super::*;
use crate::experion_theme::OccurrenceEvidence;

pub(super) fn after_zero(
    before: &RgbImage,
    after: &RgbImage,
    page: &Page,
    geometry: &ImageGeometry,
    unit: &Region,
    rect: BoxN,
    erased: usize,
) -> Option<OccurrenceEvidence> {
    if unit.text.trim() != "%"
        || unit.manual
        || !unit.independently_confirmed
        || !unit.confidence.is_some_and(|p| p >= 0.95)
        || before.dimensions() != after.dimensions()
    {
        return None;
    }
    let (w, h) = before.dimensions();
    let bounds = |b: BoxN| {
        [
            b.x * w as f32,
            b.y * h as f32,
            (b.x + b.w) * w as f32,
            (b.y + b.h) * h as f32,
        ]
        .map(|v| v.round() as u32)
    };
    let [l, t, r, b] = bounds(rect);
    if r > w || b > h || !(10..=100).contains(&(r - l)) || !(12..=100).contains(&(b - t)) {
        return None;
    }
    let (dx, dy) = ((r - l) / 10, (b - t) / 8);
    let rows = t + dy..b - dy;
    let ink = |x, y| luma(before.get_pixel(x, y).0) < 128;
    let column = |x| rows.clone().any(|y| ink(x, y));
    let left = l.saturating_sub(b - t);
    let end = (l..r).rfind(|&x| column(x))? + 1;
    let sign = (l..end).rfind(|&x| !column(x))? + 1;
    let stop = (l..sign).rfind(|&x| column(x))? + 1;
    let zero = (left..stop).rfind(|&x| !column(x))? + 1;
    let top = rows.clone().find(|&y| (sign..end).any(|x| ink(x, y)))?;
    let bottom = rows.clone().rfind(|&y| (sign..end).any(|x| ink(x, y)))? + 1;
    let height = bottom - top;
    let mid = (zero + stop) / 2;
    if zero >= l
        || stop <= l + dx
        || sign - stop > height / 3
        || !(height * 2 / 5..=height * 4 / 5).contains(&(stop - zero))
        || !ink(mid, top)
        || !ink(mid, bottom - 1)
        || !(top + height / 3..top + height * 2 / 3).all(|y| {
            luma(before.get_pixel(mid, y).0) >= 170
                && (zero..mid).any(|x| ink(x, y))
                && (mid + 1..stop).any(|x| ink(x, y))
        })
    {
        return None;
    }
    // Require a confirmed, removable integer ending in zero on the same
    // baseline. A nearby status, label or manual decision is insufficient.
    let mut values = page.regions.iter().filter(|v| {
        let text = v.text.trim();
        !v.manual
            && v.independently_confirmed
            && v.confidence.is_some_and(|s| s >= 0.95)
            && text.ends_with('0')
            && text.bytes().all(|c| c.is_ascii_digit())
            && v.authorized_for_removal()
            && geometry
                .map_rect(v.effective_numeric_rect())
                .is_some_and(|value| {
                    let [x, y, right, base] = bounds(value);
                    x <= zero
                        && right.abs_diff(l) <= height / 4
                        && right >= mid.saturating_sub(1)
                        && right < sign
                        && y <= top
                        && base >= bottom
                })
    });
    // Two OCR passes can confirm the very same zero. Distinct readings or
    // competing bounds must still invalidate the attribution.
    let first = values.next()?;
    if values.any(|v| {
        v.text.trim() != first.text.trim()
            || v.effective_numeric_rect() != first.effective_numeric_rect()
    }) {
        return None;
    }
    for image in [before, after] {
        crate::experion_theme::triangle_text::percent_shape(
            image,
            sign as usize,
            top as usize,
            (end - sign) as usize,
            height as usize,
        )?;
    }
    let mut explained = 0;
    let mut samples = 0;
    for y in rows {
        for x in zero..stop {
            if ink(x, y) {
                let level = after.get_pixel(x, y)[0];
                if level < 128 || !(top..bottom).contains(&y) {
                    return None;
                }
                explained += usize::from((l + dx..r - dx).contains(&x) && level >= 170);
            }
        }
        // Check the entire sign, including its counters and diagonal.
        // A partial loss may leave both of the sampled ring rows intact.
        for x in sign..end {
            let a = luma(before.get_pixel(x, y).0);
            if a.abs_diff(after.get_pixel(x, y)[0]) > 4 {
                return None;
            }
            samples += usize::from(a < 128);
        }
    }
    (explained == erased && samples > 0).then_some(OccurrenceEvidence {
        method: "percent_after_zero",
        samples,
        matched: samples,
    })
}
