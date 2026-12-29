//! Compressed Station screenshots have no exact palette. Measure each
//! compartment separately, even when OCR grouped a stack as one token.
use super::*;
use crate::processing::luma;
use image::{GrayImage, Luma};

type Bounds = (u32, u32, u32, u32);

fn frame(src: &RgbImage, x: u32, y: u32, span: u32, identified: bool) -> Option<Bounds> {
    let (w, h) = src.dimensions();
    if !(42..=136).contains(&span) || x < span || y < span / 2 || x + span >= w || y + span / 2 >= h
    {
        return None;
    }
    let v = |i, j| u32::from(luma(src.get_pixel(i, j).0));
    let half = span / 4;
    let horizontal = |j| (x - half..x + half).map(|i| v(i, j)).sum::<u32>() / (2 * half);
    // The inner rails of two adjacent compartments can be only a few pixels apart.
    let rail = |sign: i32| {
        let mut best = (255, 0);
        for offset in span / 10..=span * 3 / 8 {
            let j = y.checked_add_signed(sign * offset as i32)?;
            let level = horizontal(j);
            if offset >= span / 5
                && (best.0 < 107 || (offset >= span / 4 && best.0 < 124))
                && level > 155
            {
                break;
            }
            if level < best.0 {
                best = (level, j);
            }
        }
        (best.0 < 124).then_some(best.1)
    };
    let (t, b) = (rail(-1)?, rail(1)?);
    let height = b - t;
    if !(18..=60).contains(&height) {
        return None;
    }
    let vertical = |i| (t..b).map(|j| v(i, j)).sum::<u32>() / height;
    let wall = |sign: i32| {
        // A letter may be darker than a wall. Prefer the wall that faces
        // a strip of clear background, not the nearest vertical stroke.
        let (contrast, i) = (span / 3..=span * 2 / 3)
            .map(|k| {
                let i = if sign < 0 { x - k } else { x + k };
                let outer = if sign < 0 { i - 6 } else { i + 6 };
                (vertical(i) as i32 - vertical(outer) as i32, i)
            })
            .min()?;
        // A compressed outline may be lighter than the letters. A known
        // interlock still needs two distinct walls and a solid base below.
        (contrast < -32 && vertical(i) < if identified { 165 } else { 123 }).then_some(i)
    };
    let (l, r) = (wall(-1)?, wall(1)?);
    let width = r - l;
    if width * 10 < height * 18
        || width * 10 > height * 29
        || (l + r).abs_diff(2 * x) > height / 2
        || vertical(l - 6) < 138
        || vertical(r + 6) < 138
    {
        return None;
    }
    let support = |j| (l..=r).filter(|&i| v(i, j) < 134).count() as u32;
    let (top, base) = (support(t), support(b));
    let faded = identified && base * 10 >= width * 9 && top * 5 >= width * 3 && horizontal(t) < 97;
    if !faded && top.min(base) * 5 < width * 4 {
        return None;
    }
    Some((l - 1, t - 1, r + 2, b + 2))
}

fn has_stem(src: &RgbImage, (l, t, r, b): Bounds) -> bool {
    let x = (l + r) / 2;
    let pad = ((b - t) / 8).max(3);
    b + pad * 3 < src.height()
        && (b + 2..b + pad * 3)
            .filter(|&j| {
                (x - pad..=x + pad).any(|i| luma(src.get_pixel(i, j).0) < 127)
                    && [l + pad * 2, r - pad * 2]
                        .iter()
                        .all(|&i| luma(src.get_pixel(i, j).0) > 144)
            })
            .count()
            >= pad as usize
}

// A valve may carry up to three interlocks. Only the last compartment
// touches the stem. Follow shared rails without repainting the other faces.
fn connected_to_valve(src: &RgbImage, mut bounds: Bounds) -> bool {
    if has_stem(src, bounds) {
        return true;
    }
    for _ in 0..2 {
        let (l, t, r, b) = bounds;
        // frame() includes one pixel beyond each rail and an exclusive end.
        let height = b - t - 3;
        let x = (l + r) / 2;
        let y = b - 2 + height / 2;
        let Some(next) = frame(src, x, y, r - l - 3, false) else {
            return false;
        };
        let (left, top, right, bottom) = next;
        if (top + 1).abs_diff(b - 2) > 2
            || left.abs_diff(l) > height / 8
            || right.abs_diff(r) > height / 8
            || (bottom - top).abs_diff(b - t) > height / 5
        {
            return false;
        }
        if has_stem(src, next) {
            return true;
        }
        bounds = next;
    }
    false
}

fn restore(
    src: &RgbImage,
    dst: &mut RgbImage,
    mask: &mut GrayImage,
    page: &Page,
    bounds: Bounds,
    identified: bool,
) -> bool {
    let (l, t, r, b) = bounds;
    if page.regions.iter().any(|region| {
        (region.manual
            || region.review_choice.is_some()
            || matches!(region.kind, Kind::Unit | Kind::Protect))
            && region.rect.clipped_local(page.crop).is_some_and(|rect| {
                let (i, j, k, m) = rect.to_pixel_rect(src.width(), src.height());
                i < r && j < b && k > l && m > t
            })
    }) {
        return false;
    }
    let pad = ((b - t) / 8).max(3);
    let mut tones = Vec::new();
    let mut red = 0;
    for y in t + pad..b - pad {
        for x in l + pad..r - pad {
            let p = src.get_pixel(x, y).0;
            tones.push(luma(p));
            red += usize::from(p[0] > p[1].saturating_add(55) && p[0] > p[2].saturating_add(55));
        }
    }
    tones.sort_unstable();
    let n = tones.len();
    let (low, high) = (tones[n / 12], tones[n * 11 / 12]);
    // Exclude the native solid palette, handled by RedSeal, and flat alarms.
    if low < 20 || high < 107 || high.saturating_sub(low) < 44 || high == 255 {
        return false;
    }
    let active = red * 2 > n;
    if !identified && (!active || !connected_to_valve(src, bounds)) {
        return false;
    }
    let inverse = active || (high > 197 && low > 108 && tones[n / 2] > 146);
    let mut counts = [0u32; 3];
    for y in t + pad..b - pad {
        for x in l + pad..r - pad {
            let p = luma(src.get_pixel(x, y).0);
            if (if inverse {
                p.saturating_sub(low)
            } else {
                high.saturating_sub(p)
            }) as u32
                * 4
                > u32::from(high - low) * 3
            {
                counts[((x - l) * 3 / (r - l)) as usize] += 1;
            }
        }
    }
    if counts.iter().any(|&count| count < (n / 65) as u32) {
        return false;
    }
    // Stretch measured coverage only. Do not replace or guess the inscription.
    for y in t..b {
        for x in l..r {
            let edge = (x - l).min(r - 1 - x).min(y - t).min(b - 1 - y);
            let tone = if edge < 3 {
                32
            } else if edge < pad {
                221
            } else {
                let p = luma(src.get_pixel(x, y).0).clamp(low, high);
                let level = if inverse { high - p } else { p - low };
                (221 * u32::from(level) / u32::from(high - low)) as u8
            };
            dst.put_pixel(x, y, Rgb([tone; 3]));
            mask.put_pixel(x, y, Luma([255]));
        }
    }
    true
}

pub(crate) fn apply(src: &RgbImage, dst: &mut RgbImage, mask: &mut GrayImage, page: &Page) {
    let mut done = Vec::<Bounds>::new();
    let mut candidate = |x, y, span, identified| {
        if done
            .iter()
            .any(|&(l, t, r, b)| x >= l && x < r && y >= t && y < b)
        {
            return;
        }
        if let Some(bounds) = frame(src, x, y, span, identified)
            .filter(|&bounds| restore(src, dst, mask, page, bounds, identified))
        {
            done.push(bounds);
        }
    };
    for region in &page.regions {
        if region.kind != Kind::Interlock
            || semantic_kind(&region.text) != Some(Kind::Interlock)
            || region.confidence.unwrap_or_default() < 0.72
        {
            continue;
        }
        let Some(rect) = region.rect.clipped_local(page.crop) else {
            continue;
        };
        let (l, t, r, b) = rect.to_pixel_rect(src.width(), src.height());
        if b - t > r - l {
            continue;
        }
        let x = (l + r) / 2;
        if (b - t) * 3 > 2 * (r - l) {
            candidate(x, t + (b - t) / 4, (r - l) * 4 / 5, true);
            candidate(x, b - (b - t) / 4, (r - l) * 4 / 5, true);
        } else {
            candidate(x, (t + b) / 2, r - l, true);
        }
    }
    // JPEG colour bleed often defeats OCR on active valves. A long run of
    // imperfect red is a search seed only, never a reason to write pixels.
    for (y, row) in src.rows().enumerate().step_by(6) {
        let mut start = 0;
        for (x, p) in row.enumerate() {
            let x = x as u32;
            if p[0] > p[1].saturating_add(38)
                && p[0] > p[2].saturating_add(38)
                && p.0 != [255, 0, 0]
            {
                continue;
            }
            if (42..=136).contains(&(x - start)) {
                candidate((x + start) / 2, y as u32, x - start, false);
            }
            start = x + 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(active: u32) -> RgbImage {
        let mut src = RgbImage::from_pixel(220, 160, Rgb([192; 3]));
        for y in 30..123 {
            for x in 78..143 {
                let row = (y - 30) % 30;
                let glyph = (7..26).contains(&row) && (x - 78) % 21 < 7;
                let p = if x == 79 || x == 141 || row == 1 {
                    [36; 3]
                } else if !(81..140).contains(&x) || row < 3 {
                    [62; 3]
                } else if (y - 30) / 30 == active {
                    if glyph {
                        [242, 144, 140]
                    } else {
                        [207, 32, 30]
                    }
                } else if glyph {
                    [178; 3]
                } else {
                    [98; 3]
                };
                src.put_pixel(x, y, Rgb(p));
            }
        }
        for y in 123..144 {
            src.put_pixel(110, y, Rgb([25; 3]));
        }
        src
    }

    fn normalize(src: &RgbImage) -> (RgbImage, GrayImage) {
        let page = Page::new(
            0,
            "stack".into(),
            crate::model::Source::Image("synthetic.png".into()),
        );
        let mut dst = src.clone();
        let mut mask = GrayImage::new(src.width(), src.height());
        apply(src, &mut dst, &mut mask, &page);
        (dst, mask)
    }

    #[test]
    fn unrecognized_active_face_can_share_a_valve_with_two_other_plates() {
        for active in [0, 1] {
            let src = stack(active);
            let (dst, mask) = normalize(&src);
            let y = 45 + 30 * active;
            assert_eq!(dst.get_pixel(83, y).0, [0; 3]);
            assert_eq!(dst.get_pixel(91, y).0, [221; 3]);
            assert_eq!(mask.get_pixel(91, y).0, [255]);
            for (x, j, before) in src.enumerate_pixels() {
                if !(78..143).contains(&x) || !(y - 15..y + 18).contains(&j) {
                    assert_eq!(dst.get_pixel(x, j), before);
                    assert_eq!(mask.get_pixel(x, j).0, [0]);
                }
            }
        }
    }

    #[test]
    fn stack_requires_closed_aligned_plates_and_a_stem() {
        let mut displaced = stack(0);
        for y in 93..144 {
            for x in (78..151).rev() {
                displaced.put_pixel(x, y, *displaced.get_pixel(x - 8, y));
            }
        }
        assert_eq!(normalize(&displaced).0, displaced);

        for (left, top, right, bottom) in [
            (78, 63, 81, 90),     // Missing wall
            (78, 90, 143, 93),    // Missing divider
            (110, 123, 111, 144), // Missing stem
        ] {
            let mut src = stack(0);
            for y in top..bottom {
                for x in left..right {
                    src.put_pixel(x, y, Rgb([192; 3]));
                }
            }
            let (dst, mask) = normalize(&src);
            assert_eq!(dst, src);
            assert!(mask.as_raw().iter().all(|&m| m == 0));
        }
    }
}
