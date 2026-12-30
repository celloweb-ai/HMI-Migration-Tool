//! Verify an unconfirmed lower limit against a second, independently read
//! display on this page. Never propagate a decision using OCR spelling alone.
use super::*;
use crate::domain_profile::is_suo;
use crate::model::Region;

struct Limit<'a> {
    upper: &'a str,
    badge: &'a str,
    unit: &'a str,
    left: u32,
    top: u32,
    height: u32,
    rows: Vec<Vec<u8>>,
    bounds: BoxN,
}

fn capture<'a>(image: &RgbImage, page: &'a Page, value: &Region) -> Option<Limit<'a>> {
    let (w, h) = image.dimensions();
    let (x, y, r, b) = value.rect.to_pixel_rect(w, h);
    let g = b - y;
    if !(20..=90).contains(&g)
        || !(g * 3 / 2..=5 * g).contains(&(r - x))
        || !page.crop.contains_center(value.rect)
    {
        return None;
    }
    let (cx, cy) = ((x + r) / 2, (y + b) / 2);
    let (mut upper, mut badge, mut unit) = (None, None, None);
    for other in &page.regions {
        if other.uid == value.uid {
            continue;
        }
        let (a, t, c, d) = other.rect.to_pixel_rect(w, h);
        if a < r + g / 12 && c + g / 5 > x && t < b && d > y {
            return None;
        }
        if other.manual || !other.independently_confirmed || !page.crop.contains_center(other.rect)
        {
            continue;
        }
        let (u, v) = ((a + c) / 2, (t + d) / 2);
        if other.authorized_for_removal()
            && cx.abs_diff(u) < g / 2
            && (2 * g..=5 * g).contains(&cy.saturating_sub(v))
        {
            upper = Some(other.text.as_str());
        } else if other.kind == Kind::Status
            && is_suo(other.text.as_str())
            && (2 * g..=4 * g).contains(&u.saturating_sub(cx))
            && v.abs_diff(cy) < g / 3
        {
            badge = Some(other.text.as_str());
        } else if other.kind == Kind::Unit
            && (3 * g..=8 * g).contains(&u.saturating_sub(cx))
            && (g / 2..=2 * g).contains(&cy.saturating_sub(v))
        {
            unit = Some(other.text.as_str());
        }
    }
    let (upper, badge, unit) = (upper?, badge?, unit?);
    let (l, end) = (x.saturating_sub(g / 5), (r + g / 12).min(w));
    let paper = |i, j| image.get_pixel(i, j).0 == [192; 3];
    let blank = |j| (l..end).all(|i| paper(i, j));
    let top = (y..cy).rev().find(|&j| blank(j))? + 1;
    let bottom = (cy..b).find(|&j| blank(j))?;
    if bottom - top < g / 2 {
        return None;
    }
    let marked = |i| (top..bottom).any(|j| !paper(i, j));
    let left = (l..end).find(|&i| marked(i))?;
    let right = (l..end).rev().find(|&i| marked(i))? + 1;
    if left == l || right == end || (right - left) * 5 < (r - x) * 4 {
        return None;
    }
    let mut rows = Vec::new();
    for j in top..bottom {
        let mut row = Vec::new();
        for i in left..right {
            let [s, m, n] = image.get_pixel(i, j).0;
            if s != m || s != n || s > 192 {
                return None;
            }
            row.push(s);
        }
        // PDF scaling may repeat a single scanline three or four times.
        // Preserve every horizontal sample, including partial coverage.
        if rows.last() != Some(&row) {
            rows.push(row);
        }
    }
    if rows.len() < 6 {
        return None;
    }
    let bounds = BoxN {
        x: left as f32 / w as f32,
        y: top as f32 / h as f32,
        w: (right - left) as f32 / w as f32,
        h: (bottom - top) as f32 / h as f32,
    };
    if !page.crop.contains(bounds.x, bounds.y)
        || !page.crop.contains(bounds.x + bounds.w, bounds.y + bounds.h)
    {
        return None;
    }
    Some(Limit {
        upper,
        badge,
        unit,
        left,
        top,
        height: bottom - top,
        rows,
        bounds,
    })
}

pub(super) fn confirm(image: &RgbImage, page: &mut Page) {
    let eligible = |r: &Region| {
        !r.manual
            && r.kind == Kind::Value
            && r.numeric_only
            && r.confidence.unwrap_or_default() >= 0.95
            && r.text.contains('.')
            && crate::numeric::is_standalone_numeric(&r.text)
    };
    let mut decisions = Vec::new();
    for (index, value) in page
        .regions
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            eligible(r)
                && !r.remove
                && !r.removal_requested
                && r.review_choice.is_none()
                && !r.independently_confirmed
        })
        .take(64)
    {
        let mut twins = page.regions.iter().filter(|r| {
            eligible(r)
                && r.text == value.text
                && r.independently_confirmed
                && r.authorized_for_removal()
        });
        let Some(twin) = twins.next() else { continue };
        if twins.next().is_some() {
            continue;
        }
        let (Some(a), Some(b)) = (capture(image, page, value), capture(image, page, twin)) else {
            continue;
        };
        if a.left == b.left
            && a.top.abs_diff(b.top) > a.height * 6
            && a.height.abs_diff(b.height) <= 2
            && a.upper == b.upper
            && a.badge == b.badge
            && a.unit == b.unit
            && a.rows == b.rows
        {
            decisions.push((index, a.bounds));
        }
    }
    for (index, bounds) in decisions {
        let r = &mut page.regions[index];
        // The OCR box can miss the first few columns of the first digit.
        // For this standalone number the confirmed raster is the whole token.
        r.rect = bounds;
        r.number_bbox = Some(bounds);
        r.independently_confirmed = true;
        r.removal_requested = true;
        r.apply_operational_policy();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_limits_require_matching_rows_neighbors_and_no_protection() {
        let mut image = RgbImage::from_pixel(1024, 1024, Rgb([192; 3]));
        let mut page = Page::new(
            0,
            "limits".into(),
            crate::model::Source::Image("unused".into()),
        );
        for (n, top) in [200, 600].into_iter().enumerate() {
            for (kind, text, x, y, w, h) in [
                ("Value", "142.20", 170, top, 120, 40),
                ("Value", "400.00", 170, top - 120, 120, 40),
                ("Unit", "Barg", 390, top - 60, 80, 40),
                ("Status", "ASUO", 310, top, 80, 40),
            ] {
                let confirmed = n == 1 || text != "142.20";
                page.regions.push(serde_json::from_value(serde_json::json!({
                    "kind":kind,"text":text,"numeric_only":kind=="Value","confidence":0.99,
                    "remove":confirmed && kind=="Value","independently_confirmed":confirmed,
                    "rect":{"x":x as f32/1024.,"y":y as f32/1024.,"w":w as f32/1024.,"h":h as f32/1024.}
                })).unwrap());
            }
            for j in 0..30 {
                for x in 168..286 {
                    if x % 20 < 8 || x == 285 || x == 168 {
                        image.put_pixel(x, top + 5 + j, Rgb([(j / 3 * 10) as u8; 3]));
                    }
                }
            }
        }
        let mut good = page.clone();
        confirm(&image, &mut good);
        assert!(good.regions[0].authorized_for_removal());
        assert_eq!(
            good.regions[0]
                .effective_numeric_rect()
                .to_pixel_rect(1024, 1024),
            (168, 205, 286, 235)
        );
        let before = good.regions.clone();
        confirm(&image, &mut good);
        assert_eq!(before, good.regions);
        for variant in 0..5 {
            let mut rejected = page.clone();
            match variant {
                0 => rejected.regions[0].manual = true,
                1 => rejected.regions[3].text = "OTHER".into(),
                2 => rejected.regions[6].text = "DegC".into(),
                3 => {
                    let mut guard = rejected.regions[0].clone();
                    guard.uid = crate::model::new_region_id();
                    guard.kind = Kind::Protect;
                    rejected.regions.push(guard);
                }
                _ => image.put_pixel(185, 221, Rgb([30; 3])),
            }
            confirm(&image, &mut rejected);
            assert!(!rejected.regions[0].remove, "variant {variant}");
        }
    }
}
