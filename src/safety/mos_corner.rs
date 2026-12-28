//! A readout below a MOS plate can overprint its lower corner. Recover the
//! physical plate from the three intact corners. The readout owns the rest.
use super::*;

pub(super) fn frame(
    image: &RgbImage,
    (x, y, r, b): (u32, u32, u32, u32),
) -> Option<(u32, u32, u32, u32)> {
    let (w, h) = image.dimensions();
    let g = b - y;
    if !(18..=128).contains(&g) || !(3 * g / 2..=3 * g).contains(&(r - x)) {
        return None;
    }
    let rail = |i, j| image.get_pixel(i, j).0 == [95; 3];
    let alarm = |i, j| image.get_pixel(i, j).0 == [255, 0, 255];
    let mid = (x + r) / 2;
    let pad = g / 6;
    let top = (y.saturating_sub(pad)..(y + pad).min(h)).find(|&j| rail(mid, j))?;
    let left = (0..mid).rev().find(|&i| !rail(i, top))? + 1;
    let right = (mid..w).find(|&i| !rail(i, top))?;
    if left.abs_diff(x) > pad || right.abs_diff(r) > pad || left < 2 || right + 1 >= w {
        return None;
    }
    let bottom = (b.saturating_sub(pad)..(b + pad).min(h - 1))
        .rev()
        .find(|&j| rail(mid, j))?
        + 1;
    let seam = (top..bottom).rev().find(|&j| !rail(mid, j))? + 1;
    let alarm_left = alarm(left, seam);
    let (corner, outer, opposite) = if alarm_left {
        (left, left - 1, right - 1)
    } else {
        (right - 1, right, left)
    };
    if !(2..=pad).contains(&(bottom - seam))
        || !alarm(corner, bottom)
        || !(top..seam).all(|j| rail(left, j) && rail(right - 1, j))
    {
        return None;
    }
    let wall =
        (1..=pad).find(|&k| rail(if alarm_left { left + k } else { right - 1 - k }, seam))?;
    if wall < 2
        || !(seam..bottom).all(|j| {
            alarm(outer, j)
                && rail(opposite, j)
                && (left..right).all(|i| {
                    if i.abs_diff(corner) < wall {
                        alarm(i, j)
                    } else {
                        rail(i, j)
                    }
                })
        })
    {
        return None;
    }
    // The obscured corner is the intersection of the two source rails,
    // never an instruction to expand the plate into the adjacent value.
    let side = if alarm_left {
        left + wall
    } else {
        right - 1 - wall
    };
    if !(0..wall).all(|k| rail(if alarm_left { left + k } else { right - 1 - k }, seam - 1))
        || image.get_pixel(side, seam - 1).0 != [128; 3]
    {
        return None;
    }
    Some((left, top, right, bottom))
}
