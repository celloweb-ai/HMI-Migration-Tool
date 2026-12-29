//! A compact percentage can touch the flat top of a downward alarm.
//! Never interpret the sloped corners as a text baseline. No page, tag,
//! OCR transcription or source image template is needed.
use super::{luma, sat, RgbImage};

pub(super) fn percent_baseline(
    src: &RgbImage,
    cx: usize,
    top: usize,
    width: usize,
) -> Option<usize> {
    let (w, h) = src.dimensions();
    if width < 16 || cx < width || cx + width >= w as usize || top < width * 2 || top >= h as usize
    {
        return None;
    }
    let dark = |x: usize, y: usize, limit: u8| {
        let p = src.get_pixel(x as u32, y as u32).0;
        sat(p) <= 12 && luma(p) < limit
    };
    let mut base = top;
    while top - base <= width / 4 && (cx - width / 4..cx + width / 4).all(|x| dark(x, base - 1, 51))
    {
        base -= 1;
    }
    if base == top || top - base > width / 4 {
        return None;
    }
    let radius = width * 4 / 5;
    let mut y = base;
    while base - y < width * 5 / 4 && (cx - radius..cx + radius).any(|x| dark(x, y - 1, 88)) {
        y -= 1;
    }
    let height = base - y;
    if height < width / 2 || height >= width * 5 / 4 {
        return None;
    }
    let core = |x| (y..base).any(|j| dark(x, j, 88));
    let last = (cx..cx + radius).rev().find(|&x| core(x))?;
    let left = (cx - radius..last).rev().find(|&x| !core(x))? + 1;
    let size = last + 1 - left;
    if left + height / 6 < cx
        || (left..=last).any(|x| (y..base).any(|j| sat(src.get_pixel(x as u32, j as u32).0) > 12))
    {
        return None;
    }
    percent_shape(src, left, y, size, height).map(|()| base)
}

pub(crate) fn percent_shape(
    src: &RgbImage,
    left: usize,
    y: usize,
    size: usize,
    height: usize,
) -> Option<()> {
    if height < 8
        || size * 4 < 3 * height
        || size * 4 > 5 * height
        || left + size > src.width() as usize
        || y + height > src.height() as usize
    {
        return None;
    }
    let last = left + size - 1;
    // Document rasterizers can use RGB subpixel antialiasing.
    let dark = |x: usize, j: usize, limit: u8| luma(src.get_pixel(x as u32, j as u32).0) < limit;
    // The upper row cuts through a ring and the slash. The lower row
    // cuts first through the slash, then the other ring.
    let sections = |j| {
        let mut spans = [(0, 0); 3];
        let mut n = 0;
        let mut x = left;
        while x <= last {
            if !dark(x, j, 126) {
                x += 1;
                continue;
            }
            let start = x;
            while x <= last && dark(x, j, 126) {
                x += 1;
            }
            *spans.get_mut(n)? = (start - left, x - left);
            n += 1;
        }
        (n == 3).then_some(spans)
    };
    let a = sections(y + height / 4)?;
    let b = sections(y + height * 3 / 4)?;
    let mid = y + height / 2;
    (a[0].0 <= size / 6
        && a[1].1 <= size / 2
        && a[2].0 >= size / 2
        && b[0].1 <= size / 2 + size / 10
        && b[1].0 >= size / 2
        && b[2].1 >= size * 5 / 6
        && a[2].0 > b[0].0
        && a[0].1 < a[1].0
        && b[1].1 < b[2].0
        && (left + size / 3..left + size * 2 / 3).any(|x| dark(x, mid, 126)))
    .then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn protect_only_a_proven_percent_above_a_flat_alarm_rim() {
        for scale in [1, 2] {
            let mut src = RgbImage::from_pixel(160 * scale, 160 * scale, Rgb([192; 3]));
            for j in 0..160 * scale {
                for i in 0..160 * scale {
                    let (x, y) = (i / scale, j / scale);
                    let ring = |a, b| {
                        (a..a + 12).contains(&x)
                            && (b..b + 13).contains(&y)
                            && !((a + 3..a + 9).contains(&x) && (b + 3..b + 10).contains(&y))
                    };
                    if ((60..100).contains(&x) && (100..104).contains(&y))
                        || ring(80, 70)
                        || ring(98, 87)
                        || ((70..100).contains(&y) && (146..149).contains(&(x + y * 3 / 5)))
                    {
                        src.put_pixel(i, j, Rgb([0; 3]));
                    }
                }
            }
            let check = |src: &RgbImage| {
                percent_baseline(
                    src,
                    80 * scale as usize,
                    104 * scale as usize,
                    40 * scale as usize,
                )
            };
            assert_eq!(check(&src), Some(100 * scale as usize));
            let mut hole = src.clone();
            for j in 70 * scale..100 * scale {
                for i in 80 * scale..110 * scale {
                    hole.put_pixel(i, j, Rgb([0; 3]));
                }
            }
            assert_eq!(check(&hole), None);
            src.put_pixel(80 * scale, 104 * scale - 1, Rgb([192; 3]));
            assert_eq!(check(&src), None);
        }
    }
}
