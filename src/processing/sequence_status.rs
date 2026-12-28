//! A sequence banner is often returned as two overlapping equipment tags.
//! Keep both OCR records. Only clear a separated terminal word on the canvas.
use super::*;
use crate::model::Region;

fn automatic(r: &Region) -> bool {
    matches!(r.kind, Kind::Label | Kind::Tag | Kind::Status)
        && !r.manual
        && r.review_choice.is_none()
        && r.confidence.unwrap_or(0.) >= 0.92
}

fn suffix(img: &RgbImage, rect: BoxN) -> Option<(u32, u32, u32, u32, image::Rgb<u8>)> {
    let (l, t, r, b) = rect.to_pixel_rect(img.width(), img.height());
    let h = b - t;
    if !(10..=160).contains(&h)
        || r - l < 10 * h
        || t < h / 6
        || b + h / 6 >= img.height()
        || r + h / 3 >= img.width()
    {
        return None;
    }
    let top = t - h / 6;
    let bottom = b + h / 6;
    let end = r + h / 3;
    let bg = *img.get_pixel(end, top);
    if bg[0] < 208 || bg[0].abs_diff(bg[1]) > 3 || bg[0].abs_diff(bg[2]) > 3 {
        return None;
    }
    let blank = |x, y| {
        img.get_pixel(x, y)
            .0
            .iter()
            .zip(bg.0)
            .all(|(p, q)| p.abs_diff(q) <= 5)
    };
    let clear_col = |x| (top..=bottom).all(|y| blank(x, y));
    // Find the first word break from the right. A narrow gap inside a
    // word or a cut through a symbol is never an erase boundary.
    let ink_end = (r - h / 2..end).rev().find(|&x| !clear_col(x))?;
    if end - ink_end < h / 6 || r.abs_diff(ink_end) > h / 3 {
        return None;
    }
    let mut gap = 0;
    let mut runs = 1;
    for x in (r - 8 * h..ink_end).rev() {
        if clear_col(x) {
            gap += 1;
            continue;
        }
        if gap >= h.div_ceil(4) {
            let start = x + 1 + gap;
            let width = ink_end + 1 - start;
            if !(4 * h..=7 * h).contains(&width)
                || !(3..=9).contains(&runs)
                || !(start..=ink_end).all(|col| blank(col, top) && blank(col, bottom))
            {
                return None;
            }
            return Some((start, top, ink_end + 1, bottom, bg));
        }
        runs += u32::from(gap > 0);
        gap = 0;
    }
    None
}

pub(super) fn erase(img: &mut RgbImage, page: &Page) -> std::collections::HashMap<u64, BoxN> {
    let mut erased = std::collections::HashMap::new();
    let (w, h) = img.dimensions();
    for r in page
        .regions
        .iter()
        .filter(|r| automatic(r) && r.text.len() >= 18)
    {
        let text = r.text.trim().to_ascii_uppercase();
        let Some(prefix) = text.strip_suffix(" TRIPPED") else {
            continue;
        };
        let Some(id) = prefix.strip_prefix("SEQ STATUS:") else {
            continue;
        };
        if !id.contains('-') || !id.bytes().any(|c| c.is_ascii_digit()) {
            continue;
        }
        let Some((left, top, right, bottom, bg)) = r
            .rect
            .clipped_local(page.crop)
            .and_then(|rect| suffix(img, rect))
        else {
            continue;
        };
        let area = BoxN {
            x: left as f32 / w as f32,
            y: top as f32 / h as f32,
            w: (right - left) as f32 / w as f32,
            h: (bottom - top) as f32 / h as f32,
        }
        .global(page.crop);
        if page.regions.iter().any(|other| {
            if other.uid == r.uid || other.rect.iou(area) == 0. {
                return false;
            }
            let reading = other.text.trim().to_ascii_uppercase();
            !automatic(other)
                || !reading.ends_with("TRIPPED")
                || !text.ends_with(&reading)
                || coverage_mismatch(area, other.rect)
        }) {
            continue;
        }
        erased.insert(r.uid, area);
        for y in top..bottom {
            for x in left..right {
                img.put_pixel(x, y, bg);
            }
        }
    }
    erased
}

fn coverage_mismatch(area: BoxN, other: BoxN) -> bool {
    !other.contains_center(area) || (other.x + other.w - area.x - area.w).abs() > 0.1 * area.w
}
