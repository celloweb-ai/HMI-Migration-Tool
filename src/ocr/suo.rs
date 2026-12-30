//! G18 AB1 pp. 187–188. The SUO indicator has dynamic upper and lower
//! trip fields (D1/D5), a live value (D6) and a static tag and unit (S1–3).
//! Do not infer this role from a number, colour or instrument name alone.
use super::*;
use crate::domain_profile::is_suo;
use crate::model::ReviewChoice;
mod limits;
mod nearby;

fn bounds((w, h): (u32, u32), x: u32, y: u32, r: u32, d: u32) -> BoxN {
    BoxN {
        x: x as f32 / w as f32,
        y: y as f32 / h as f32,
        w: (r - x) as f32 / w as f32,
        h: (d - y) as f32 / h as f32,
    }
}
fn trusted(r: &Region) -> bool {
    !r.manual
        && r.rect.valid()
        && r.confidence.unwrap_or(0.) >= 0.88
        && r.review_choice != Some(ReviewChoice::Pending)
}

fn unique(mut rows: impl Iterator<Item = usize>) -> Option<usize> {
    let first = rows.next()?;
    rows.next().is_none().then_some(first)
}

fn pressure_unit(text: &str) -> bool {
    matches!(
        text.trim().to_ascii_lowercase().as_str(),
        "bar" | "barg" | "bara" | "pa" | "kpa" | "mpa" | "psi" | "psig" | "kgf/cm²"
    )
}

/// The printed @ often extends into the leading edge of an OCR value.
/// Locate its actual ink and the clear valley to the first digit. Never
/// extend a value to cover the preceding word or split through a glyph.
pub(super) fn set_prefix(rgb: &RgbImage, rows: &mut [Region]) {
    let (w, h) = rgb.dimensions();
    for i in 0..rows.len() {
        let u = &rows[i];
        if u.kind != Kind::Label || !trusted(u) || u.text.trim() != "SET" || u.remove {
            continue;
        }
        let (_, y, x, d) = u.rect.to_pixel_rect(w, h);
        let g = d - y;
        if !(16..=88).contains(&g) || x + 2 * g >= w || d + g / 3 >= h {
            continue;
        }
        let Some(j) = unique((0..rows.len()).filter(|&j| {
            let v = &rows[j];
            let (a, b, c, e) = v.rect.to_pixel_rect(w, h);
            trusted(v)
                && v.authorized_for_removal()
                && v.independently_confirmed
                && a > x + g / 2
                && a <= x + g + g / 4
                && c > a + g
                && (b + e).abs_diff(y + d) < g / 2
                && rows.iter().any(|r| {
                    let (p, q, _, s) = r.rect.to_pixel_rect(w, h);
                    trusted(r)
                        && r.kind == Kind::Unit
                        && pressure_unit(&r.text)
                        && p >= c
                        && p - c < g
                        && (q + s).abs_diff(y + d) < g / 2
                })
        })) else {
            continue;
        };
        let bottom = d + g / 3;
        let count = |i| {
            (y..bottom)
                .filter(|&j| crate::pixel_ops::luma(rgb.get_pixel(i, j).0) < 145)
                .count()
        };
        let Some(left) = (x..x + g / 3).find(|&i| count(i) > 0) else {
            continue;
        };
        let Some(end) = (left..x + g * 3 / 2).find(|&i| count(i) == 0) else {
            continue;
        };
        if !(g * 3 / 4..=g * 5 / 4).contains(&(end - left))
            || !(left..end).any(|i| count(i) > g as usize / 2)
        {
            continue;
        }
        let Some(start) = (end..end + g / 2).find(|&i| count(i) > 0) else {
            continue;
        };
        if start - end < 4 {
            continue;
        }
        let (a, b, c, e) = rows[j].effective_numeric_rect().to_pixel_rect(w, h);
        if a >= end || a < left + (end - left) / 2 || c <= start + g / 2 {
            continue;
        }
        let cut = end + (start - end) / 2;
        let caption = &mut rows[i];
        caption.text = "SET @".into();
        caption.rect.w = cut as f32 / w as f32 - caption.rect.x;
        caption.rect.h = (bottom - y) as f32 / h as f32;
        let v = &mut rows[j];
        v.number_bbox = Some(bounds((w, h), cut + 1, b, c, e));
        let right = v.rect.x + v.rect.w;
        v.rect.x = (cut + 1) as f32 / w as f32;
        v.rect.w = right - v.rect.x;
    }
}

struct Pair {
    upper: usize,
    lower: usize,
    unit: usize,
}
fn layout(rgb: &RgbImage, rows: &[Region], index: usize) -> Option<Pair> {
    let tag = &rows[index];
    if !trusted(tag) || tag.kind != Kind::Tag || !measuring_point(&tag.text) {
        return None;
    }
    let (w, h) = rgb.dimensions();
    let (x, y, c, b) = tag.rect.to_pixel_rect(w, h);
    let g = b - y;
    if !(14..=84).contains(&g) || x < 10 * g || c + 2 * g >= w || y + 7 * g >= h {
        return None;
    }
    let select = |kind: Kind, x1: u32, x2: u32, y1: u32, y2: u32| {
        unique((0..rows.len()).filter(|&i| {
            let r = &rows[i];
            if r.kind != kind || !trusted(r) {
                return false;
            }
            let (a, t, u, d) = r.rect.to_pixel_rect(w, h);
            (x1..=x2).contains(&((a + u) / 2)) && (y1..=y2).contains(&((t + d) / 2))
        }))
    };
    let upper = select(Kind::Value, x - 8 * g, x - 4 * g, y, b + 2)?;
    let lower = select(Kind::Value, x - 8 * g, x - 4 * g, y + 3 * g, y + 6 * g)?;
    let unit = select(Kind::Unit, x, c, y + g, y + 4 * g)?;
    let mode = select(Kind::Status, x - 2 * g, x + g, y + 3 * g, y + 6 * g)?;
    if !is_suo(rows[mode].text.as_str())
        || !numeric::is_known_unit(&rows[unit].text)
        || ![upper, lower].into_iter().all(|i| {
            rows[i].numeric_only
                && numeric::is_standalone_numeric(&rows[i].text)
                && rows[i].review_choice != Some(ReviewChoice::Keep)
        })
    {
        return None;
    }
    let (l, _, _, end) = rows[upper].rect.to_pixel_rect(w, h);
    let (_, t, _, _) = rows[lower].rect.to_pixel_rect(w, h);
    let (_, uy, _, ub) = rows[unit].rect.to_pixel_rect(w, h);
    if end >= uy || t <= ub || l >= c || c - l > g * 20 {
        return None;
    }
    // An active rim surrounds the beveled PV, not the printed tag.
    let line = (end..uy).find(|&j| {
        (l..c)
            .filter(|&i| crate::pixel_ops::px_sat(rgb.get_pixel(i, j).0) >= 100)
            .count()
            * 10
            >= (c - l) as usize * 9
    })?;
    let ink = rgb.get_pixel(l + g, line);
    if crate::pixel_ops::px_sat(ink.0) < 100
        || !(c..c + 2 * g).any(|i| (uy..ub).all(|j| rgb.get_pixel(i, j) == ink))
    {
        return None;
    }
    Some(Pair { upper, lower, unit })
}

pub(super) fn apply(
    rgb: &RgbImage,
    rows: &mut Vec<Region>,
    models: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    let (w, h) = rgb.dimensions();
    let mut budget = 24;
    for index in 0..rows.len() {
        let Some(pair) = layout(rgb, rows, index) else {
            continue;
        };
        if budget == 0 {
            break;
        }
        budget -= 1;
        for i in [pair.upper, pair.lower] {
            if rows[i].remove {
                continue;
            }
            let r = &rows[i];
            let (x, y, c, b) = r.rect.to_pixel_rect(w, h);
            let mut verified = false;
            for m in [0, 2, 3] {
                let area = bounds(
                    (w, h),
                    x.saturating_sub(m),
                    y.saturating_sub(m),
                    (c + m).min(w),
                    (b + m).min(h),
                );
                if field_checks::reread(models, rgb, area, cancel)?
                    .is_some_and(|(s, _)| s == r.text)
                {
                    verified = true;
                    break;
                }
            }
            if verified {
                let v = &mut rows[i];
                v.independently_confirmed = true;
                v.remove = true;
            }
        }
        // Recover a missed PV immediately left of the protected unit. Stop
        // at the quiet columns separating digits from the alarm icon.
        let (x, y, _, b) = rows[pair.unit].rect.to_pixel_rect(w, h);
        let g = b - y;
        if !(14..=84).contains(&g) || x < g * 6 || y < g || b + g >= h {
            continue;
        }
        let ink = |i| (y..b).any(|j| crate::pixel_ops::luma(rgb.get_pixel(i, j).0) < 115);
        let Some(end) = (x - g..x).rev().find(|&i| ink(i)) else {
            continue;
        };
        if end + 3 >= x {
            continue;
        }
        let mut start = end;
        for i in (x - g * 5..end).rev() {
            if start - i > g / 2 {
                break;
            }
            if ink(i) {
                start = i;
            }
        }
        if end - start < g || end - start > g * 4 {
            continue;
        }
        // The small unit may sit several pixels below the top of the
        // numerals. Reconstruct their vertical span from their own ink.
        let mut lines = (y - g / 3..b + g / 3).filter(|&j| {
            (start..=end).any(|i| crate::pixel_ops::luma(rgb.get_pixel(i, j).0) < 110)
        });
        let (Some(top), Some(bottom)) = (lines.next(), lines.next_back()) else {
            continue;
        };
        if bottom - top < g / 2 || bottom - top > g * 3 / 2 {
            continue;
        }
        let area = bounds((w, h), start - 4, top - 3, (end + 5).min(x - 1), bottom + 4);
        if rows.iter().any(|v| v.rect.iou(area) > 0.) {
            continue;
        }
        let Some((text, score)) = field_checks::reread(models, rgb, area, cancel)? else {
            continue;
        };
        if !numeric::is_standalone_numeric(&text) {
            continue;
        }
        rows.push(Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Value,
            rect: area,
            text,
            manual: false,
            independently_confirmed: true,
            remove: true,
            number_bbox: Some(area),
            numeric_only: true,
            confidence: Some(score),
            review_choice: None,
            removal_requested: true,
        });
    }
    nearby::verify(rgb, rows, models, cancel)?;
    limits::verify(rgb, rows, models, cancel)
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn row(text: &str, kind: Kind, x: u32, y: u32, w: u32) -> Region {
        let value = kind == Kind::Value;
        let rect = bounds((1000, 800), x, y, x + w, y + 40);
        Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect,
            remove: value,
            manual: false,
            confidence: Some(0.99),
            independently_confirmed: true,
            numeric_only: value,
            number_bbox: value.then_some(rect),
            review_choice: None,
            removal_requested: false,
        }
    }
    #[test]
    fn lower_trip_requires_the_complete_row_and_isolated_ink() {
        let mut rows = vec![
            row("12.50", Kind::Value, 200, 300, 96),
            row("ASUO", Kind::Status, 308, 300, 128),
            row("01:00", Kind::Status, 502, 300, 88),
            row("PI-1111-01", Kind::Tag, 408, 160, 180),
            row("Barg", Kind::Unit, 470, 225, 100),
            row("1.00", Kind::Value, 365, 225, 89),
        ];
        rows[0].remove = false;
        rows[0].independently_confirmed = false;
        let mut src = RgbImage::from_pixel(1000, 800, image::Rgb([192; 3]));
        for x in 200..296 {
            src.put_pixel(x, 296, image::Rgb([0, 191, 191]));
        }
        for x in [205, 227, 250, 278] {
            for y in 306..335 {
                src.put_pixel(x, y, image::Rgb([0; 3]));
            }
        }
        let valid = |img: &RgbImage, rs: &[Region]| nearby::candidate(img, rs, &rs[0]).is_some();
        assert!(valid(&src, &rows));
        for i in 0..rows.len() {
            let mut guarded = rows.clone();
            guarded[i].manual = true;
            assert!(!valid(&src, &guarded));
        }
        for choice in [ReviewChoice::Keep, ReviewChoice::Pending] {
            let mut kept = rows.clone();
            kept[0].review_choice = Some(choice);
            assert!(!valid(&src, &kept));
        }
        let mut blocked = rows.clone();
        blocked.push(row("", Kind::Protect, 219, 312, 11));
        assert!(!valid(&src, &blocked));
        for x in 197..298 {
            src.put_pixel(x, 318, image::Rgb([110; 3]));
        }
        assert!(!valid(&src, &rows));
    }
    #[test]
    fn baseline_note_preserves_the_setpoint_removal_and_manual_choices() {
        let src = vec![
            row("SET @", Kind::Label, 140, 200, 130),
            row("9.1", Kind::Value, 280, 200, 75),
            row("barg", Kind::Unit, 364, 200, 80),
            row("PCV-1100-13", Kind::Tag, 175, 263, 235),
            row("BASE LINE", Kind::Label, 140, 119, 215),
        ];
        let image = RgbImage::from_pixel(1000, 800, image::Rgb([192; 3]));
        for choice in [
            ReviewChoice::Remove,
            ReviewChoice::Keep,
            ReviewChoice::Pending,
        ] {
            let mut rows = src.clone();
            rows[1].manual = choice == ReviewChoice::Keep;
            rows[1].review_choice = Some(choice);
            rows[1].remove = choice == ReviewChoice::Remove;
            rows[1].removal_requested = rows[1].remove;
            let expected = rows.clone();
            apply(
                &image,
                &mut rows,
                Path::new("unused"),
                &AtomicBool::new(false),
            )
            .unwrap();
            assert_eq!(rows, expected);
            assert_eq!(rows[1].remove, choice == ReviewChoice::Remove);
            assert!(!rows[0].remove && !rows[2].remove && !rows[3].remove && !rows[4].remove);
        }
    }
    #[test]
    fn indicator_requires_both_trip_fields_a_mode_and_a_complete_active_rim() {
        let mut src = RgbImage::from_pixel(1000, 800, image::Rgb([192; 3]));
        let mut rows = vec![
            row("PI-1001-01", Kind::Tag, 540, 100, 270),
            row("9.2", Kind::Value, 244, 100, 120),
            row("0.3", Kind::Value, 244, 260, 120),
            row("barg", Kind::Unit, 640, 185, 120),
            row("MSUO", Kind::Status, 397, 260, 160),
        ];
        assert!(layout(&src, &rows, 0).is_none());
        for i in 233..830 {
            src.put_pixel(i, 155, image::Rgb([0, 191, 191]));
        }
        assert!(layout(&src, &rows, 0).is_none());
        for j in 155..245 {
            src.put_pixel(830, j, image::Rgb([0, 191, 191]));
        }
        assert!(layout(&src, &rows, 0).is_some());
        for (point, mode, unit) in [
            ("TI-9500-32", "ASUO", "°C"),
            ("LIC9012-31", "MSUO", "%"),
            ("FI-9723-42", "ASUO", "m3/h"),
        ] {
            rows[0].text = point.into();
            rows[3].text = unit.into();
            rows[4].text = mode.into();
            assert!(layout(&src, &rows, 0).is_some(), "{point} {unit}");
        }
        rows[3].text = "unknown".into();
        assert!(layout(&src, &rows, 0).is_none());
        rows[3].text = "barg".into();
        rows[1].review_choice = Some(ReviewChoice::Keep);
        assert!(layout(&src, &rows, 0).is_none());
    }
}
