use super::*;
use crate::domain_profile::is_trip_valve_prefix;

/// OCR may include the rails in a short label, e.g. "[PSU]". Keep the
/// transcription intact. A closed plate with a centred valve stem owns only
/// its interior, even when the top of its lettering touches the upper rail.
pub(crate) fn align_ambiguous_seals(image: &mut RgbImage, page: &Page) {
    let (w, h) = image.dimensions();
    for tag in page.regions.iter().filter(|r| {
        r.kind == Kind::Tag
            && !r.manual
            && r.confidence.unwrap_or_default() >= 0.90
            && r.text.split('-').next().is_some_and(is_trip_valve_prefix)
    }) {
        if let Some(rect) = tag.rect.clipped_local(page.crop) {
            inverse(image, page, rect.to_pixel_rect(w, h));
        }
    }
    for label in page.regions.iter().filter(|r| {
        !r.manual
            && r.review_choice.is_none()
            && r.kind == Kind::Label
            && matches!(
                r.text.trim().as_bytes(),
                [b'[', b'P' | b'E', b'S', b'D' | b'U' | b'0', b']']
            )
    }) {
        let Some(local) = label.rect.clipped_local(page.crop) else {
            continue;
        };
        let (x, y, r, b) = local.to_pixel_rect(w, h);
        let g = b - y;
        if !(20..=80).contains(&g) || !(g * 3 / 2..=g * 3).contains(&(r - x)) {
            continue;
        }
        let mut valve = false;
        let protected = page.regions.iter().any(|other| {
            let Some(rect) = other.rect.clipped_local(page.crop) else {
                return false;
            };
            let (a, t, c, d) = rect.to_pixel_rect(w, h);
            if other.kind == Kind::Tag
                && other.confidence.unwrap_or_default() >= 0.85
                && other
                    .text
                    .split('-')
                    .next()
                    .is_some_and(is_trip_valve_prefix)
                && d <= y
                && y - d <= g
                && (a + c).abs_diff(x + r) <= g
                && a < x
                && c > r
            {
                valve = true;
            }
            other.uid != label.uid
                && (other.manual
                    || other.review_choice.is_some()
                    || matches!(other.kind, Kind::Protect | Kind::Unit)
                    || is_safety(other))
                && a < r + g / 4
                && c + g / 4 > x
                && t < b + g / 4
                && d + g / 4 > y
        });
        if valve && !protected {
            center(image, (x, y, r, b));
        }
    }
}

/// A missing OCR token is not a reason to write a new seal. Look for an
/// existing valve plate with white type on 128 gray, an exact black base
/// and a centred black stem. Recover coverage over both the rim and face.
fn inverse(image: &mut RgbImage, page: &Page, (x, y, r, b): (u32, u32, u32, u32)) -> Option<()> {
    let g = b - y;
    if !(20..=80).contains(&g) || r - x < 4 * g {
        return None;
    }
    let mid = (x + r) / 2;
    let limit = (b + 3 * g).min(image.height());
    let black = |i, j| image.get_pixel(i, j).0 == [0; 3];
    let base = (b..limit).find(|&j| (mid - g / 2..=mid + g / 2).all(|i| black(i, j)))?;
    let left = (x..mid).rev().find(|&i| !black(i, base))? + 1;
    let right = (mid..r).find(|&i| !black(i, base))?;
    if !(g * 3 / 2..=g * 3).contains(&(right - left)) || (left + right).abs_diff(x + r) > g / 2 {
        return None;
    }
    let wall = |j| black(left, j) && black(right - 1, j);
    let top = (b..base).rev().find(|&j| !wall(j))? + 1;
    let bottom = (base..limit).find(|&j| !wall(j))?;
    let height = bottom - top;
    if !(g * 2 / 3..=g * 4 / 3).contains(&height)
        || bottom + g / 5 >= image.height()
        || page.regions.iter().any(|region| {
            region.rect.clipped_local(page.crop).is_some_and(|rect| {
                let (a, t, c, d) = rect.to_pixel_rect(image.width(), image.height());
                a < right && c > left && t < bottom && d > top
            })
        })
    {
        return None;
    }
    let col = |i| (top..bottom).all(|j| black(i, j));
    let a = (left..right).find(|&i| !col(i))?;
    let c = (left..right).rev().find(|&i| !col(i))? + 1;
    let t = (top..base).find(|&j| (a..c).any(|i| image.get_pixel(i, j).0 == [128; 3]))?;
    if [t - top, bottom - base, a - left, right - c]
        .iter()
        .any(|&s| !(2..=height / 5).contains(&s))
        || !(base..bottom).all(|j| (left..right).all(|i| black(i, j)))
        || !stem(image, left, right, bottom, height, g / 5)
    {
        return None;
    }
    let mut ink = Vec::new();
    let (mut start, mut stop) = (base, top);
    for j in top..base {
        let bg = if j < t { 0 } else { 128 };
        for i in a..c {
            let [k, m, n] = image.get_pixel(i, j).0;
            if k != m || k != n || k < bg {
                return None;
            }
            if k > bg {
                if i == a || i + 1 == c {
                    return None;
                }
                let full = u32::from(255 - bg);
                let tone = ((221 * u32::from(255 - k) + full / 2) / full) as u8;
                ink.push((i, j, tone));
                start = start.min(j);
                stop = stop.max(j + 1);
            }
        }
    }
    let area = ((base - t) * (c - a)) as usize;
    if ink.len() * 8 < area
        || ink.len() * 3 > area * 2
        || stop - start < height / 2
        || stop - start + 2 > base - t
        || !ink.iter().any(|p| p.2 == 0)
    {
        return None;
    }
    for j in top..base {
        for i in a..c {
            image.put_pixel(i, j, Rgb([if j < t { 0 } else { 221 }; 3]));
        }
    }
    let offset = t + (base - t - (stop - start)) / 2;
    for (i, j, k) in ink {
        image.put_pixel(i, offset + (j - start), Rgb([k; 3]));
    }
    Some(())
}

fn stem(image: &RgbImage, left: u32, right: u32, bottom: u32, height: u32, length: u32) -> bool {
    let black = |i, j| image.get_pixel(i, j).0 == [0; 3];
    let Some(stem) = (left..right).find(|&i| black(i, bottom)) else {
        return false;
    };
    let Some(end) = (stem..right).find(|&i| !black(i, bottom)) else {
        return false;
    };
    (2..=height / 5).contains(&(end - stem))
        && (stem + end).abs_diff(left + right) <= height / 4
        && (bottom..bottom + length)
            .all(|j| (left..right).all(|i| black(i, j) == (stem..end).contains(&i)))
}

fn center(image: &mut RgbImage, (x, y, r, b): (u32, u32, u32, u32)) -> Option<()> {
    let g = b - y;
    let mid = (x + r) / 2;
    let lo = y.saturating_sub(g / 4);
    let hi = (b + g / 4).min(image.height());
    let black = |i, j| image.get_pixel(i, j).0 == [0; 3];
    let top = (lo..(y + b) / 2).find(|&j| (mid - g / 2..=mid + g / 2).all(|i| black(i, j)))?;
    let left = (x.saturating_sub(g / 4)..mid)
        .rev()
        .find(|&i| !black(i, top))?
        + 1;
    let right = (mid..(r + g / 4).min(image.width())).find(|&i| !black(i, top))?;
    let bottom = (top..hi).find(|&j| !black(left, j) || !black(right - 1, j))?;
    let height = bottom - top;
    if height * 4 < g * 3
        || height * 4 > g * 5
        || !(2 * height..=3 * height).contains(&(right - left))
        || bottom + g / 5 >= image.height()
    {
        return None;
    }
    let row = |j| (left..right).all(|i| black(i, j));
    let col = |i| (top..bottom).all(|j| black(i, j));
    let t = (top..bottom).find(|&j| !row(j))?;
    let d = (top..bottom).rev().find(|&j| !row(j))? + 1;
    let a = (left..right).find(|&i| !col(i))?;
    let c = (left..right).rev().find(|&i| !col(i))? + 1;
    if [t - top, bottom - d, a - left, right - c]
        .iter()
        .any(|&s| !(2..=height / 5).contains(&s))
    {
        return None;
    }
    if !stem(image, left, right, bottom, height, g / 5) {
        return None;
    }
    let mut ink = Vec::new();
    let (mut start, mut stop) = (d, t);
    for j in t..d {
        for i in a..c {
            let [k, m, n] = image.get_pixel(i, j).0;
            if k != m || k != n || k > 192 {
                return None;
            }
            if k < 192 {
                if i == a || i + 1 == c {
                    return None;
                }
                ink.push((i, j, k));
                start = start.min(j);
                stop = stop.max(j + 1);
            }
        }
    }
    let area = ((d - t) * (c - a)) as usize;
    if ink.len() * 8 < area
        || ink.len() * 2 > area
        || stop - start < height / 2
        || start != t
        || d - stop < 4
    {
        return None;
    }
    let offset = (d - stop) / 2;
    for j in t..d {
        for i in a..c {
            image.put_pixel(i, j, Rgb([221; 3]));
        }
    }
    for (i, j, k) in ink {
        image.put_pixel(
            i,
            j + offset,
            Rgb([((u32::from(k) * 221 + 96) / 192) as u8; 3]),
        );
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse_type_over_top_rail_needs_stem_and_unclaimed_plate() {
        let mut im = RgbImage::from_pixel(512, 256, Rgb([192; 3]));
        let mut page = Page::new(
            0,
            "plate".into(),
            crate::model::Source::Image("test".into()),
        );
        let region = |kind: &str, text: &str, x: u32, y: u32, w: u32, h: u32| -> Region {
            serde_json::from_value(serde_json::json!({
                "kind": kind, "text": text, "confidence": 0.99,
                "rect":{"x":x as f32/512.,"y":y as f32/256.,"w":w as f32/512.,"h":h as f32/256.}
            }))
            .unwrap()
        };
        page.regions
            .push(region("Tag", "SDV-1234-01", 100, 42, 240, 35));
        let ink = |x: u32| (190..250).contains(&x) && (x - 190) % 20 < 8;
        for y in 100..133 {
            for x in 180..260 {
                let tone = if y < 124 && ink(x) {
                    255
                } else if (184..256).contains(&x) && (103..130).contains(&y) {
                    128
                } else {
                    0
                };
                im.put_pixel(x, y, Rgb([tone; 3]));
            }
        }
        let mut open = im.clone();
        align_ambiguous_seals(&mut open, &page);
        assert_eq!(open, im);
        for y in 133..149 {
            for x in 218..221 {
                im.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        page.regions
            .push(region("Protect", "guard", 201, 111, 3, 4));
        let mut result = im.clone();
        align_ambiguous_seals(&mut result, &page);
        assert_eq!(result, im);
        page.regions.pop();
        align_ambiguous_seals(&mut result, &page);
        for (x, y, p) in im.enumerate_pixels() {
            let expected = if (184..256).contains(&x) && (100..130).contains(&y) {
                if y < 103 || (104..128).contains(&y) && ink(x) {
                    [0; 3]
                } else {
                    [221; 3]
                }
            } else {
                p.0
            };
            assert_eq!(result.get_pixel(x, y).0, expected, "at {x},{y}");
        }
    }

    #[test]
    fn bracketed_label_needs_intact_rails_and_a_valve_stem_and_respects_protection() {
        let mut image = RgbImage::from_pixel(512, 256, Rgb([192; 3]));
        for y in 100..133 {
            for x in 180..260 {
                if !(184..256).contains(&x)
                    || !(103..130).contains(&y)
                    || y < 124 && (190..250).contains(&x) && (x - 190) % 20 < 8
                {
                    image.put_pixel(x, y, Rgb([0; 3]));
                }
            }
        }
        let mut page = Page::new(
            0,
            "plate".into(),
            crate::model::Source::Image("test".into()),
        );
        let label = |kind: &str, text: &str, x: u32, y: u32, w: u32, h: u32| -> Region {
            serde_json::from_value(serde_json::json!({
                "kind":kind, "text":text, "confidence":0.99,
                "rect":{"x":x as f32/512.,"y":y as f32/256.,"w":w as f32/512.,"h":h as f32/256.}
            }))
            .unwrap()
        };
        page.regions
            .push(label("Tag", "SDV-1234-01", 100, 42, 240, 35));
        page.regions.push(label("Label", "[PSU]", 177, 95, 86, 36));
        let mut missing_stem = image.clone();
        align_ambiguous_seals(&mut missing_stem, &page);
        assert_eq!(missing_stem, image);
        for y in 133..149 {
            for x in 218..221 {
                image.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        let mut open = image.clone();
        open.put_pixel(180, 104, Rgb([192; 3]));
        let before = open.clone();
        align_ambiguous_seals(&mut open, &page);
        assert_eq!(open, before);
        page.regions.push(label("Protect", "guard", 201, 111, 3, 4));
        let mut kept = image.clone();
        align_ambiguous_seals(&mut kept, &page);
        assert_eq!(kept, image);
        page.regions.pop();
        let mut cleaned = image.clone();
        align_ambiguous_seals(&mut cleaned, &page);
        for (x, y, p) in image.enumerate_pixels() {
            let expected = if (184..256).contains(&x) && (103..130).contains(&y) {
                if (106..127).contains(&y) {
                    image
                        .get_pixel(x, y - 3)
                        .0
                        .map(|v| if v == 0 { 0 } else { 221 })
                } else {
                    [221; 3]
                }
            } else {
                p.0
            };
            assert_eq!(cleaned.get_pixel(x, y).0, expected);
        }
        assert_eq!(page.regions[1].text, "[PSU]");
    }
}
