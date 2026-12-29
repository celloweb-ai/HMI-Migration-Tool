//! A wide gap inside a decimal can move its last digit into the OCR unit
//! box. Require a clean gap and a matching digit or engineering suffix
//! elsewhere in the source before shifting the split.
use super::*;
use crate::model::Region;

fn same_ink(image: &RgbImage, bounds: (u32, u32, u32, u32), left: u32, top: i64) -> bool {
    same_foreground(image, bounds, left, top, 221, 90)
}

fn same_foreground(
    image: &RgbImage,
    (x, y, end, bottom): (u32, u32, u32, u32),
    left: u32,
    top: i64,
    background: u8,
    minimum: u64,
) -> bool {
    let (w, h) = image.dimensions();
    let width = end - x;
    let height = bottom - y;
    (left.saturating_sub(1)..=left + 1).any(|column| {
        (top - 2..=top + 2).any(|row| {
            if column + width > w || row < 0 || row + height as i64 > h as i64 {
                return false;
            }
            let mut ink = 0;
            let mut overlap = 0_u64;
            let mut total = 0_u64;
            for j in 0..height {
                for i in 0..width {
                    let a = luma(image.get_pixel(x + i, y + j).0);
                    let b = luma(image.get_pixel(column + i, row as u32 + j).0);
                    ink += u32::from(a < 160 && b < 160);
                    let a = u64::from(background.saturating_sub(a));
                    let b = u64::from(background.saturating_sub(b));
                    overlap += a * b;
                    total += a * a + b * b;
                }
            }
            // Compare both the dark cores and a soft Dice score on intensity
            // below the field tone, retaining fractional edge coverage.
            ink * 8 >= width * height && overlap * 200 >= total * minimum
        })
    })
}

// The engineering suffix may occur just once. In that case require a
// corroborated terminal digit of the same size from a different field.
fn matching_digit(
    image: &RgbImage,
    regions: &[Region],
    value: &Region,
    digit: u8,
    bounds @ (x, y, end, bottom): (u32, u32, u32, u32),
) -> bool {
    let (w, h) = image.dimensions();
    let width = end - x;
    regions.iter().any(|other| {
        if other.manual
            || !other.independently_confirmed
            || other.confidence.unwrap_or_default() < 0.95
            || !other.text.ends_with(char::from(digit))
            || !other.text.contains('.')
            || !other.authorized_for_removal()
            || other.rect.iou(value.rect) > 0.
        {
            return false;
        }
        let (l, t, r, b) = other.effective_numeric_rect().to_pixel_rect(w, h);
        if (b - t).abs_diff(bottom - y) > 1 || r - l < width + 3 {
            return false;
        }
        let ink = |i| (t..b).any(|j| luma(image.get_pixel(i, j).0) < 195);
        let Some(last) = (r - 3..r).rfind(|&i| ink(i)) else {
            return false;
        };
        let left = last + 1 - width;
        !ink(left - 1) && (left..=last).all(ink) && same_ink(image, bounds, left, i64::from(t))
    })
}

/// Compare the complete visible suffix against another confirmed instance
/// at the same scale. OCR boxes can vary by a couple of rows vertically.
fn matching_unit(
    image: &RgbImage,
    regions: &[Region],
    unit: &Region,
    (x, y, end, bottom): (u32, u32, u32, u32),
) -> bool {
    let (w, h) = image.dimensions();
    let width = end - x;
    let height = bottom - y;
    regions.iter().any(|other| {
        if other.kind != Kind::Unit
            || other.manual
            || other.remove
            || !other.independently_confirmed
            || other.confidence.unwrap_or_default() < 0.95
            || other.text != unit.text
            || (other.rect.w * w as f32 - width as f32).abs() > (height / 7).max(2) as f32
            || ((other.rect.h - unit.rect.h).abs() * h as f32).round() > (height / 5).max(3) as f32
            || unit.rect.iou(other.rect) > 0.
        {
            return false;
        }
        let left = (other.rect.x * w as f32).round() as u32;
        let center_shift = other.rect.y - unit.rect.y + (other.rect.h - unit.rect.h) / 2.;
        let top = y as i64 + (center_shift * h as f32).round() as i64;
        same_ink(image, (x, y, end, bottom), left, top)
    })
}

/// A negative display can end at the unit itself. Locate the transition
/// from the black plate to the light suffix before polarity normalization.
/// Require two consecutive matching glyphs with separate black gutters.
fn inverted_pair(image: &RgbImage, [l, t, r, b, u, end]: [u32; 6]) -> Option<(u32, u32)> {
    let g = b - t;
    let tone = |x, y| luma(image.get_pixel(x, y).0);
    let black = |x| (t..b).all(|y| image.get_pixel(x, y).0 == [0; 3]);
    let next = (u..end).find(|&x| (t..b).all(|y| tone(x, y) >= 180))?;
    if next <= u + 2
        || !(g / 2..=g * 3 / 2).contains(&(end - next))
        || !(next..end).any(|x| (t..b).any(|y| tone(x, y) < 100))
    {
        return None;
    }
    let glyph = |stop| {
        let right = (l..stop).rfind(|&x| !black(x))? + 1;
        let left = (l..right).rfind(|&x| black(x))? + 1;
        Some((left, right))
    };
    let (left, right) = glyph(next)?;
    let (a, c) = glyph(left)?;
    let width = right - left;
    if left.abs_diff(u) > 2
        || next - right < 3
        || left - c < 3
        || c > r
        || c - a != width
        || !(g / 3..=g).contains(&width)
        || !(t..b).all(|y| (a..right).all(|x| px_sat(image.get_pixel(x, y).0) <= 16))
    {
        return None;
    }
    // One pixel of horizontal phase can shift resampled antialiasing.
    (left - 1..=left + 1)
        .any(|start| {
            let mut rows = 0;
            let mut mismatches = 0;
            for y in t..b {
                let mut occupied = false;
                for i in 0..width {
                    let p = tone(a + i, y) >= 96;
                    let q = tone(start + i, y) >= 96;
                    occupied |= p && q;
                    mismatches += u32::from(p != q);
                }
                rows += u32::from(occupied);
            }
            rows * 4 >= g * 3 && mismatches * 7 < width * g
        })
        .then_some((right + 1, next))
}

fn boundary(
    image: &RgbImage,
    regions: &[Region],
    value: &Region,
    unit: &Region,
) -> Option<(u32, u32)> {
    let (w, h) = image.dimensions();
    let (l, t, r, b) = value.effective_numeric_rect().to_pixel_rect(w, h);
    let (u, _, end, _) = unit.rect.to_pixel_rect(w, h);
    let g = b - t;
    if !(12..=110).contains(&g) || r > u || u - r > g / 3 || end - l > 12 * g {
        return None;
    }
    let text = value.text.trim().as_bytes();
    let (&digit, prefix) = text.split_last()?;
    if digit.is_ascii_digit() && prefix.last() == Some(&digit) && unit.text.trim() == "%" {
        if let Some(split) = inverted_pair(image, [l, t, r, b, u, end]) {
            return Some(split);
        }
    }
    let signed = text.starts_with(b"-");
    let text = text.strip_prefix(b"-").unwrap_or(text);
    let prefix = prefix.strip_prefix(b"-").unwrap_or(prefix);
    let repeated = prefix.iter().position(|&c| c == digit);
    if !digit.is_ascii_digit()
        || !prefix.contains(&b'.')
        || !prefix.iter().all(|c| c.is_ascii_digit() || *c == b'.')
    {
        return None;
    }
    let pixel = |x, y| image.get_pixel(x, y).0;
    // A resampled pair can be joined only by the intermediate gray of
    // a beveled display. In that case the full suffix must match a peer.
    let gray_bridge = prefix.last() == Some(&digit)
        && u - r >= 4
        && (r..u).all(|x| {
            (t..b).all(|y| matches!(pixel(x, y), [192, 192, 192] | [221, 221, 221]))
                && (t..b).any(|y| pixel(x, y) == [192; 3])
        });
    let threshold = if gray_bridge { 160 } else { 195 };
    let ink = |x| (t..b).any(|y| luma(pixel(x, y)) < threshold);
    let mut columns = Vec::new();
    let mut x = l;
    if signed {
        // The minus may touch the first digit. Ignore it only for counting
        // glyphs, preserving the original start of the removal rectangle.
        x = (l..r).find(|&i| {
            (t..t + g / 3).any(|j| luma(pixel(i, j)) < 195)
                || (b - g / 4..b).any(|j| luma(pixel(i, j)) < 195)
        })?;
        if x - l > g || (l..x).filter(|&i| ink(i)).count() < (g / 5) as usize {
            return None;
        }
    }
    while x < end {
        if !ink(x) {
            x += 1;
            continue;
        }
        let start = x;
        while x < end && ink(x) {
            x += 1;
        }
        columns.push((start, x));
    }
    let &(left, right) = columns.get(prefix.len())?;
    let &(next, first_end) = columns.get(text.len())?;
    let width = right - left;
    let reference = repeated.or_else(|| {
        prefix.iter().enumerate().position(|(i, c)| {
            c.is_ascii_digit() && (columns[i].1 - columns[i].0).abs_diff(width) <= g / 10
        })
    })?;
    let (a, c) = columns[reference];
    let (previous, tail) = columns[prefix.len() - 1];
    if tail.saturating_sub(r) * 4 > tail - previous
        || left.abs_diff(u) > 2
        || (repeated.is_some() && c - a != width)
        || width < g / 3
        || width > g
        || next - right < 4
        || first_end - next < g / 5
        || end - next < g
        || !(t..b).all(|y| (right..next).all(|i| pixel(i, y) == [221; 3]))
    {
        return None;
    }
    let mut mismatches = 0;
    let mut rows = 0;
    for y in t..b {
        let (mut reference_ink, mut digit_ink) = (false, false);
        for i in 0..width {
            let p = pixel(a + i * (c - a) / width, y);
            let q = pixel(left + i, y);
            if px_sat(p) > 16 || px_sat(q) > 16 {
                return None;
            }
            reference_ink |= luma(p) < 160;
            digit_ink |= luma(q) < 160;
            mismatches += u32::from((luma(p) < 160) != (luma(q) < 160));
        }
        rows += u32::from(reference_ink && digit_ink);
    }
    if rows * 4 < g * 3 {
        return None;
    }
    // An OCR split that also clips the preceding digit needs the stronger
    // same-digit evidence, even if the suffix has a matching reference.
    let verified = if gray_bridge {
        tail.abs_diff(r) <= 1
            && left.abs_diff(u) <= 1
            && tail - previous == width
            && same_foreground(image, (left, t, right, b), previous, i64::from(t), 221, 88)
            && matching_unit(image, regions, unit, (next, t, end, b))
    } else if tail > r {
        matching_digit(image, regions, value, digit, (left, t, right, b))
    } else if repeated.is_some() {
        mismatches * 7 < width * g
    } else {
        matching_unit(image, regions, unit, (next, t, end, b))
            || matching_digit(image, regions, value, digit, (left, t, right, b))
    };
    verified.then_some((right + 1, next - 1))
}

// A separately recognized hours label may have enough left padding to
// protect a stroke of the last zero. Leave the number untouched. Release
// only the overlap, after proving both zeros and the entire faint suffix
// against another instance on the same background.
fn hours_overlap(image: &RgbImage, regions: &[Region], value: &Region) -> Option<(usize, BoxN)> {
    if !value.text.ends_with(".00") {
        return None;
    }
    let (w, h) = image.dimensions();
    let (l, t, r, b) = value.effective_numeric_rect().to_pixel_rect(w, h);
    let g = b - t;
    if !(16..=110).contains(&g) || value.rect.to_pixel_rect(w, h).2 != r {
        return None;
    }
    let hours = |u: &Region| {
        u.kind == Kind::Unit
            && !u.manual
            && !u.remove
            && u.text == "hrs"
            && u.confidence.unwrap_or_default() >= 0.99
    };
    let (j, unit) = regions
        .iter()
        .enumerate()
        .find(|(_, u)| hours(u) && u.rect.iou(value.rect) > 0.)?;
    let (u, top, end, bottom) = unit.rect.to_pixel_rect(w, h);
    if u >= r
        || r - u > g / 2
        || top.abs_diff(t) > g / 6
        || bottom < b
        || end <= r + g
        || end - r > 4 * g
        || bottom - top > 2 * g
        || regions.iter().any(|p| {
            !std::ptr::eq(p, unit) && !std::ptr::eq(p, value) && p.rect.iou(value.rect) > 0.
        })
    {
        return None;
    }
    let blank = |x| (t..b).all(|y| image.get_pixel(x, y).0 == [192; 3]);
    let glyph = |stop| {
        let right = (l..stop).rfind(|&x| !blank(x))? + 1;
        let left = (l..right).rfind(|&x| blank(x))? + 1;
        Some((left, right))
    };
    let (left, right) = glyph(r)?;
    let (previous, tail) = glyph(left)?;
    if left >= u
        || right <= u
        || r - right < g / 8
        || right - left != tail - previous
        || !(g / 2..=g).contains(&(right - left))
        || !(previous..r).all(|x| (t..b).all(|y| px_sat(image.get_pixel(x, y).0) == 0))
        || !same_foreground(image, (left, t, right, b), previous, i64::from(t), 192, 85)
    {
        return None;
    }
    let suffix = |(x, y, e, d): (u32, u32, u32, u32)| {
        if e - x > 4 * g || d - y > 2 * g {
            return None;
        }
        let ink = |i, j| image.get_pixel(i, j).0 != [192; 3];
        let occupied = |&i: &u32| (y..d).any(|j| ink(i, j));
        let row = |&j: &u32| (x..e).any(|i| ink(i, j));
        Some((
            (x..e).find(occupied)?,
            (y..d).find(row)?,
            (x..e).rfind(occupied)? + 1,
            (y..d).rfind(row)? + 1,
        ))
    };
    let bounds @ (x, y, e, d) = suffix((r, top, end, bottom))?;
    if x - r < g / 4
        || e - x < g
        || d - y < g / 2
        || !regions.iter().any(|p| {
            if !hours(p) || unit.rect.iou(p.rect) > 0. {
                return false;
            }
            suffix(p.rect.to_pixel_rect(w, h)).is_some_and(|(a, c, z, f)| {
                z - a == e - x
                    && (f - c).abs_diff(d - y) <= 1
                    && same_foreground(image, bounds, a, i64::from(c), 192, 96)
            })
        })
    {
        return None;
    }
    let start = value.rect.x + value.rect.w;
    Some((
        j,
        BoxN {
            x: start,
            w: unit.rect.x + unit.rect.w - start,
            ..unit.rect
        },
    ))
}

pub(super) fn refine(image: &RgbImage, page: &mut Page) {
    let w = image.width() as f32;
    for i in 0..page.regions.len() {
        let value = &page.regions[i];
        if value.manual
            || !value.independently_confirmed
            || !value.authorized_for_removal()
            || value.confidence.unwrap_or_default() < 0.95
            || !value.text.contains('.')
        {
            continue;
        }
        if let Some((j, rect)) = hours_overlap(image, &page.regions, value) {
            page.regions[j].rect = rect;
            continue;
        }
        let mut peers = page.regions.iter().enumerate().filter(|(_, u)| {
            u.kind == Kind::Unit
                && !u.manual
                && !u.remove
                && u.independently_confirmed
                && u.confidence.unwrap_or_default() >= 0.9
                && u.rect.y == value.rect.y
                && u.rect.h == value.rect.h
                && u.rect.x >= value.rect.x + value.rect.w
                && (u.rect.x - value.rect.x - value.rect.w) * w
                    <= value.rect.h * image.height() as f32 / 3.
                && crate::numeric::is_known_unit(&u.text)
        });
        let Some((j, unit)) = peers.next() else {
            continue;
        };
        if peers.next().is_some() {
            continue;
        }
        let Some((right, left)) = boundary(image, &page.regions, value, unit) else {
            continue;
        };
        let new_unit = BoxN {
            x: left as f32 / w,
            w: unit.rect.x + unit.rect.w - left as f32 / w,
            ..unit.rect
        };
        let number = value.effective_numeric_rect();
        let expanded = BoxN {
            w: right as f32 / w - value.rect.x,
            ..value.rect
        };
        if page
            .regions
            .iter()
            .enumerate()
            .any(|(k, r)| k != i && k != j && r.rect.iou(expanded) > 0.)
        {
            continue;
        }
        page.regions[j].rect = new_unit;
        page.regions[i].rect = expanded;
        page.regions[i].number_bbox = Some(BoxN {
            w: right as f32 / w - number.x,
            ..number
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Source;

    fn reading(kind: Kind, text: &str, x: u32, w: u32) -> Region {
        serde_json::from_value(serde_json::json!({
            "kind":kind,"text":text,"remove":kind==Kind::Value,
            "numeric_only":kind==Kind::Value,"confidence":0.99,"independently_confirmed":true,
            "rect":{"x":x as f32 /256.,"y":48./128.,"w":w as f32 /256.,"h":32./128.}
        }))
        .unwrap()
    }

    fn fixture() -> (RgbImage, Page) {
        let mut image = RgbImage::from_pixel(256, 128, Rgb([221; 3]));
        for y in 50..78 {
            for x in 26..42 {
                if !(30..38).contains(&x) || !(54..74).contains(&y) {
                    for i in [x, x + 50] {
                        image.put_pixel(i, y, Rgb([20; 3]));
                    }
                }
            }
            for x in (55..63).chain(100..116).chain(120..156) {
                image.put_pixel(x, y, Rgb([20; 3]));
            }
        }
        for y in 74..78 {
            for x in 45..49 {
                image.put_pixel(x, y, Rgb([20; 3]));
            }
        }
        let mut page = Page::new(0, "decimal".into(), Source::Image("synthetic.png".into()));
        page.regions = vec![
            reading(Kind::Value, "0.10", 24, 44),
            reading(Kind::Unit, "barg", 76, 84),
        ];
        (image, page)
    }

    #[test]
    fn gray_bridge_needs_a_verified_copy_of_the_suffix() {
        let (mut image, mut page) = fixture();
        page.regions[0] = reading(Kind::Value, "1.00", 24, 46);
        for y in 48..80 {
            for x in 54..70 {
                image.put_pixel(x, y, *image.get_pixel(x + 22, y));
            }
            for x in 100..160 {
                image.put_pixel(x, y - 44, *image.get_pixel(x, y));
            }
        }
        for x in 70..76 {
            image.put_pixel(x, 62, Rgb([192; 3]));
        }
        let before = page.regions.clone();
        refine(&image, &mut page);
        assert_eq!(page.regions, before);
        let mut peer = reading(Kind::Unit, "barg", 100, 60);
        peer.rect.y = 4. / 128.;
        page.regions.push(peer);
        refine(&image, &mut page);
        assert_eq!(page.regions[0].rect.to_pixel_rect(256, 128).2, 93);
        assert_eq!(page.regions[1].rect.to_pixel_rect(256, 128).0, 99);
    }

    #[test]
    fn hours_release_only_the_overlap_with_a_proven_pair_and_suffix() {
        let (_, mut page) = fixture();
        let mut image = RgbImage::from_pixel(256, 128, Rgb([192; 3]));
        page.regions = vec![
            reading(Kind::Value, "1.00", 24, 76),
            reading(Kind::Unit, "hrs", 86, 74),
        ];
        page.regions[1].independently_confirmed = false;
        for y in 50..78 {
            for x in 54..70 {
                if !(58..66).contains(&x) || !(54..74).contains(&y) {
                    for i in [x, x + 22] {
                        image.put_pixel(i, y, Rgb([20; 3]));
                    }
                }
            }
            for x in (114..132).chain(136..154) {
                image.put_pixel(x, y, Rgb([125; 3]));
                image.put_pixel(x, y - 44, Rgb([125; 3]));
            }
        }
        let before = page.regions.clone();
        refine(&image, &mut page);
        assert_eq!(page.regions, before);
        let mut peer = reading(Kind::Unit, "hrs", 110, 50);
        peer.rect.y = 4. / 128.;
        page.regions.push(peer);
        for variant in 0..3 {
            let mut probe = page.clone();
            let mut im = image.clone();
            match variant {
                0 => probe.regions[1].manual = true,
                1 => probe.regions.push(reading(Kind::Protect, "", 86, 10)),
                _ => im.put_pixel(101, 51, Rgb([20; 3])),
            }
            let original = probe.regions.clone();
            refine(&im, &mut probe);
            assert_eq!(probe.regions, original);
        }
        refine(&image, &mut page);
        assert_eq!(page.regions[0], before[0]);
        assert_eq!(
            page.regions[1].rect.to_pixel_rect(256, 128),
            (100, 48, 160, 80)
        );
    }

    #[test]
    fn repeated_inverse_digit_requires_a_black_gap_before_the_percent() {
        let (mut image, mut page) = fixture();
        page.regions = vec![
            reading(Kind::Value, "-2.00", 24, 48),
            reading(Kind::Unit, "%", 76, 48),
        ];
        for y in 48..80 {
            for x in 24..96 {
                image.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        for y in 50..78 {
            for x in 56..72 {
                if !(60..68).contains(&x) || !(54..74).contains(&y) {
                    for i in [x, x + 20] {
                        image.put_pixel(i, y, Rgb([192; 3]));
                    }
                }
            }
        }
        let mut touched = image.clone();
        touched.put_pixel(94, 60, Rgb([192; 3]));
        let before = page.regions.clone();
        refine(&touched, &mut page);
        assert_eq!(page.regions, before);
        refine(&image, &mut page);
        assert_eq!(
            page.regions[0].rect.to_pixel_rect(256, 128),
            (24, 48, 93, 80)
        );
        assert_eq!(
            page.regions[1].rect.to_pixel_rect(256, 128),
            (96, 48, 124, 80)
        );
    }

    #[test]
    fn clipped_prefix_requires_the_same_terminal_digit_in_another_reading() {
        let (mut image, mut page) = fixture();
        page.regions[0] = reading(Kind::Value, "-5.10", 14, 53);
        for y in 50..78 {
            for x in 26..42 {
                let bar = (62..66).contains(&y) || !(54..74).contains(&y);
                let stem = if y < 64 { x < 30 } else { x >= 38 };
                image.put_pixel(x, y, Rgb([if bar || stem { 20 } else { 221 }; 3]));
            }
            for x in 55..69 {
                image.put_pixel(x, y, Rgb([if x >= 61 { 20 } else { 221 }; 3]));
            }
            for x in 76..92 {
                image.put_pixel(x - 50, y - 44, *image.get_pixel(x, y));
            }
        }
        for x in 14..26 {
            for y in 64..67 {
                image.put_pixel(x, y, Rgb([20; 3]));
            }
        }
        let mut peer = reading(Kind::Value, "2.08", 2, 41);
        peer.rect.y = 4. / 128.;
        page.regions.push(peer);
        let before = page.regions.clone();
        refine(&image, &mut page);
        assert_eq!(page.regions, before);
        page.regions[2].text = "2.00".into();
        refine(&image, &mut page);
        assert_eq!(
            page.regions[0].rect.to_pixel_rect(256, 128),
            (14, 48, 93, 80)
        );
        assert_eq!(
            page.regions[1].rect.to_pixel_rect(256, 128),
            (99, 48, 160, 80)
        );
    }

    #[test]
    fn differing_final_digit_needs_matching_suffix_ink_in_another_reading() {
        let (mut image, mut page) = fixture();
        page.regions[0].text = "0.15".into();
        for y in 50..78 {
            for x in 76..92 {
                let bar = (62..66).contains(&y) || !(54..74).contains(&y);
                let stem = if y < 64 { x < 80 } else { x >= 88 };
                image.put_pixel(x, y, Rgb([if bar || stem { 20 } else { 221 }; 3]));
            }
        }
        let mut other = reading(Kind::Unit, "barg", 100, 60);
        other.rect.y = 4. / 128.;
        page.regions.push(other);
        let before = page.regions.clone();
        refine(&image, &mut page);
        assert_eq!(page.regions, before);
        for y in 48..80 {
            for x in 100..160 {
                image.put_pixel(x, y - 44, *image.get_pixel(x, y));
            }
        }
        refine(&image, &mut page);
        assert_eq!(
            page.regions[0].rect.to_pixel_rect(256, 128),
            (24, 48, 93, 80)
        );
        assert_eq!(
            page.regions[1].rect.to_pixel_rect(256, 128),
            (99, 48, 160, 80)
        );
        assert_eq!(page.regions[2], before[2]);
    }

    #[test]
    fn wider_gap_before_the_repeated_digit_does_not_protect_it_as_unit_ink() {
        let (image, mut page) = fixture();
        for variant in 0..5 {
            let mut p = page.clone();
            let mut source = image.clone();
            match variant {
                0 => p.regions[1].manual = true,
                1 => p.regions[0].text = "0.12".into(),
                2 => p.regions.push(reading(Kind::Protect, "", 80, 8)),
                3 => source.put_pixel(96, 67, Rgb([20; 3])),
                _ => {
                    for y in 50..78 {
                        for x in 76..92 {
                            source.put_pixel(x, y, Rgb([20; 3]));
                        }
                    }
                }
            }
            let before = p.regions.clone();
            refine(&source, &mut p);
            assert_eq!(before, p.regions);
        }
        refine(&image, &mut page);
        assert_eq!(
            page.regions[0]
                .effective_numeric_rect()
                .to_pixel_rect(256, 128),
            (24, 48, 93, 80)
        );
        assert_eq!(
            page.regions[1].rect.to_pixel_rect(256, 128),
            (99, 48, 160, 80)
        );
    }
}
