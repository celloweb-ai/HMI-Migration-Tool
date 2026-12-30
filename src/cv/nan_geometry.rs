//! An outlined actuator can touch the first N of a NaN percentage. A
//! black staircase joins two edges, while the two N stems and a are on
//! the same baseline. Keep the former in the static pixel audit.
use crate::{
    cv::components::FloodFill,
    model::{BoxN, Kind, Page},
    pixel_ops::px_sat,
};
#[cfg(test)]
use image::Rgb;
use image::RgbImage;
mod crossed_nan;
pub(crate) use crossed_nan::recover;

pub(crate) struct Split {
    pub contour: Vec<(u32, u32)>,
    pub glyphs: Vec<(u32, u32)>,
}

pub(crate) fn split(image: &RgbImage, page: &Page, r: &crate::model::Region) -> Option<Split> {
    if r.manual
        || !r.independently_confirmed
        || !r.authorized_for_removal()
        || r.confidence.unwrap_or_default() < 0.97
        || !r.text.trim().eq_ignore_ascii_case("NaN")
    {
        return None;
    }
    let rect = r.effective_numeric_rect().clipped_local(page.crop)?;
    let (w, h) = image.dimensions();
    let area = rect.to_pixel_rect(w, h);
    if page
        .regions
        .iter()
        .filter(|u| {
            u.kind == Kind::Unit && u.text.trim() == "%" && u.confidence.unwrap_or_default() >= 0.90
        })
        .filter_map(|u| u.rect.clipped_local(page.crop))
        .map(|b| b.to_pixel_rect(w, h))
        .filter(|&(x, y, _, b)| {
            x + 1 >= area.2
                && x <= area.2 + (b - y) / 4
                && (y + b).abs_diff(area.1 + area.3) < (b - y) / 3
        })
        .count()
        != 1
    {
        return None;
    }
    prove(image, area).or_else(|| crossed_nan::split(image, page, rect))
}

fn prove(image: &RgbImage, (l, t, r, b): (u32, u32, u32, u32)) -> Option<Split> {
    let (w, h) = ((r - l) as usize, (b - t) as usize);
    if !(32..=96).contains(&h) || !(h * 4 / 3..=2 * h).contains(&w) || l < 3 || t < 3 {
        return None;
    }
    let xy = |x: usize, y: usize| (l + x as u32, t + y as u32);
    let p = |x: usize, y: usize| image.get_pixel(l + x as u32, t + y as u32).0;
    let canvas = p(0, h - 1);
    if !(180..=220).contains(&canvas[0])
        || px_sat(canvas) != 0
        || (0..h).any(|y| (0..w).any(|x| px_sat(p(x, y)) != 0 || p(x, y)[0] > canvas[0]))
    {
        return None;
    }
    let black = |x: usize, y: usize| p(x, y) == [0; 3];
    let mut flood = FloodFill::default();
    let mut seen = vec![false; w * h];
    let mut contour = Vec::new();
    let mut diagonal = false;
    for x in 0..w {
        if seen[x] || !black(x, 0) {
            continue;
        }
        let part = flood.take((w, h), (x, 0), &mut seen, 1, |i, j, _, _| black(i, j));
        let (a, _, c, d) = part.bounds;
        if !(a..=c).any(|i| {
            black(i, 0)
                && (l + i as u32 - 1..=(l + i as u32 + 1).min(image.width() - 1))
                    .any(|xx| image.get_pixel(xx, t - 1).0 == [0; 3])
        }) {
            return None;
        }
        if a == 0 && !diagonal {
            if !(h / 3..=h * 2 / 3).contains(&d) || c.abs_diff(d) > 3 || part.points.len() > h * 4 {
                return None;
            }
            // The first upright may touch the stair at one corner. Trace
            // only its monotonically descending runs; return any branch
            // to the glyph mask for the three-letter proof below.
            let mut right = c;
            for &(i, j) in &part.points {
                seen[j * w + i] = false;
            }
            for j in 0..=d {
                let end = (0..=right).rev().find(|&i| black(i, j))?;
                let start = (0..=end).rev().take_while(|&i| black(i, j)).last()?;
                if end - start > h / 9
                    || right - end > h / 9
                    || (end + j).abs_diff(c) > h / 9
                    || (j == d && start != 0)
                {
                    return None;
                }
                for i in start..=end {
                    seen[j * w + i] = true;
                    contour.push(xy(i, j));
                }
                right = end;
            }
            diagonal = true;
            continue;
        } else if d > h / 6 || c >= w / 4 || part.points.len() > h * 2 {
            return None;
        }
        contour.extend(part.points.into_iter().map(|(i, j)| xy(i, j)));
    }
    if !diagonal {
        return None;
    }
    let mut boxes = Vec::new();
    let mut glyphs = Vec::new();
    for y in 0..h {
        for x in 0..w {
            if seen[y * w + x] || p(x, y) == canvas {
                continue;
            }
            let cc = flood.take((w, h), (x, y), &mut seen, 1, |i, j, _, _| p(i, j) != canvas);
            let (a, f, c, d) = cc.bounds;
            if boxes.len() == 3
                || a == 0
                || f < h / 6
                || d + 3 >= h
                || cc.points.len() * 3 < (c + 1 - a) * (d + 1 - f)
            {
                return None;
            }
            boxes.push(cc.bounds);
            glyphs.extend(cc.points.into_iter().map(|(i, j)| xy(i, j)));
        }
    }
    boxes.sort_unstable();
    let [first, middle, last] = boxes.as_slice() else {
        return None;
    };
    let height = first.3 - first.1 + 1;
    let stem = |&(a, f, c, d): &(usize, usize, usize, usize)| {
        let width = c + 1 - a;
        width * 3 >= 2 * height
            && width <= height
            && (a..a + width / 3).any(|i| (f + height / 5..=d).all(|j| p(i, j) != canvas))
            && (c - width / 3..=c).any(|i| (f..=d).all(|j| p(i, j) != canvas))
    };
    if first.2 >= middle.0
        || middle.2 >= last.0
        || first.1 != last.1
        || first.3 != last.3
        || first.3 != middle.3
        || middle.1 <= first.1 + height / 8
        || middle.1 >= first.1 + height / 3
        || !(h * 2 / 5..=h * 2 / 3).contains(&height)
        || !stem(first)
        || !stem(last)
    {
        return None;
    }
    Some(Split { contour, glyphs })
}

#[test]
fn touching_nan_keeps_only_the_connected_diagonal() {
    let mut src = RgbImage::from_pixel(120, 100, Rgb([192; 3]));
    for y in 0..26 {
        for x in [8, 64] {
            for i in 0u32..21 {
                if !(5..16).contains(&i) || i.abs_diff((y * 20) / 25) < 3 {
                    src.put_pixel(10 + x + i, 25 + y, Rgb([55; 3]));
                }
            }
        }
        if y >= 6 {
            for i in 0..17 {
                src.put_pixel(45 + i, 25 + y, Rgb([55; 3]));
            }
        }
    }
    for j in 0..=27 {
        src.put_pixel(37 - j, 9 + j, Rgb([0; 3]));
    }
    let rect = (10, 10, 100, 62);
    let proof = prove(&src, rect).unwrap();
    assert_eq!(proof.contour.len(), 27);
    assert!(proof.glyphs.iter().all(|&(x, y)| x + y != 46));
    src.put_pixel(35, 11, Rgb([192; 3]));
    assert!(prove(&src, rect).is_none());
}
