//! Lighten source-proved neutral surfaces without replacing gray ink globally.
use super::*;
use std::collections::VecDeque;

const MAX_COMPONENT: usize = 256_000;

fn close(a: [u8; 3], b: [u8; 3], tolerance: u8) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= tolerance)
}

fn ring(source: &RgbImage, (a, b, c, d): (u32, u32, u32, u32)) -> Vec<[u8; 3]> {
    let gap = ((c - a).min(d - b) / 4).clamp(4, 12);
    let pad = gap * 2 + 4;
    let mut samples = Vec::new();
    for y in b.saturating_sub(pad)..(d + pad).min(source.height()) {
        for x in a.saturating_sub(pad)..(c + pad).min(source.width()) {
            // The near edge may be a bright bevel or thick rail. Read the
            // surrounding surface beyond that edge, not the contour itself.
            if (a.saturating_sub(gap)..c + gap).contains(&x)
                && (b.saturating_sub(gap)..d + gap).contains(&y)
            {
                continue;
            }
            let p = source.get_pixel(x, y).0;
            if px_sat(p) <= 18 {
                samples.push(p);
            }
        }
    }
    samples
}

/// Use a real nearby light surface; a dark/tinted canvas cannot turn a cleared
/// chamber back into a dark fill. This changes surfaces only, never the canvas.
pub(crate) fn light_surface(
    source: &RgbImage,
    bounds: (u32, u32, u32, u32),
    fallback: [u8; 3],
) -> [u8; 3] {
    let surrounding = ring(source, bounds);
    let samples: Vec<_> = surrounding
        .iter()
        .copied()
        .filter(|&p| luma(p) >= 180)
        .collect();
    let fallback = if px_sat(fallback) <= 18 && luma(fallback) >= 180 {
        fallback
    } else {
        [192; 3]
    };
    if samples.len() >= 8 && samples.len() * 2 >= surrounding.len() {
        median_rgb_of(&samples, fallback)
    } else {
        fallback
    }
}

struct Component {
    points: Vec<(u32, u32)>,
    bounds: (u32, u32, u32, u32),
    total: usize,
}

fn component(source: &RgbImage, seed: (u32, u32), visited: &mut [bool]) -> Component {
    let (w, h) = source.dimensions();
    let color = source.get_pixel(seed.0, seed.1).0;
    let mut queue = VecDeque::from([seed]);
    visited[(seed.1 * w + seed.0) as usize] = true;
    let mut points = Vec::new();
    let (mut a, mut b, mut c, mut d) = (seed.0, seed.1, seed.0, seed.1);
    let mut total = 0;
    while let Some((x, y)) = queue.pop_front() {
        total += 1;
        if points.len() < MAX_COMPONENT {
            points.push((x, y));
        }
        a = a.min(x);
        b = b.min(y);
        c = c.max(x);
        d = d.max(y);
        for (xx, yy) in [
            (x.checked_sub(1), Some(y)),
            ((x + 1 < w).then_some(x + 1), Some(y)),
            (Some(x), y.checked_sub(1)),
            (Some(x), (y + 1 < h).then_some(y + 1)),
        ] {
            let (Some(xx), Some(yy)) = (xx, yy) else {
                continue;
            };
            let index = (yy * w + xx) as usize;
            if !visited[index] && close(source.get_pixel(xx, yy).0, color, 4) {
                visited[index] = true;
                queue.push_back((xx, yy));
            }
        }
    }
    Component {
        points,
        bounds: (a, b, c + 1, d + 1),
        total,
    }
}

struct Surface {
    points: Vec<(u32, u32)>,
    counters: Vec<(u32, u32)>,
    white_ink: Vec<(u32, u32)>,
    outer: Vec<bool>,
    explicit_rim: bool,
    rectangular: bool,
}

// A completely filled level column has no bright seed. Its thin core is not
// evidence by itself: require a closed dark frame, regular external graduations
// and a nearby vessel identifier. This proof is independent of the generic
// surface aspect limit, which also excludes pipes and thick letter stems.
fn closed_level_surface(
    source: &RgbImage,
    cc: &Component,
    color: [u8; 3],
    minimum: u32,
    page: &Page,
) -> bool {
    let (a, b, c, d) = cc.bounds;
    let (bw, bh) = (c - a, d - b);
    let (w, h) = source.dimensions();
    if a == 0
        || b == 0
        || c >= w
        || d >= h
        || bw < minimum
        || bh <= bw.saturating_mul(6)
        || bh > bw.saturating_mul(40)
        || cc.total > MAX_COMPONENT
        || cc.total * 100 < (u64::from(bw) * u64::from(bh) * 98) as usize
    {
        return false;
    }
    let vessel = page.regions.iter().any(|r| {
        if r.kind != Kind::Tag || r.confidence.unwrap_or(1.) < 0.75 {
            return false;
        }
        let prefix = r.text.split('-').next().unwrap_or("").to_ascii_uppercase();
        if !["MBD", "MBK", "VES"].contains(&prefix.as_str()) {
            return false;
        }
        let Some(rect) = r.rect.clipped_local(page.crop) else {
            return false;
        };
        let (x0, y0, x1, y1) = rect.to_pixel_rect(w, h);
        ((x0 + x1) / 2).abs_diff((a + c) / 2) <= bh.saturating_mul(3)
            && ((y0 + y1) / 2).abs_diff((b + d) / 2) <= bh
    });
    if !vessel {
        return false;
    }
    let dark = |x, y| {
        let p = source.get_pixel(x, y).0;
        px_sat(p) <= 24 && luma(p) <= luma(color).saturating_sub(24).min(80)
    };
    // Open headers and uncapped process lines cannot supply both caps.
    if !(a..c).all(|x| dark(x, b - 1) && dark(x, d)) {
        return false;
    }
    let mut left = Vec::with_capacity(bh as usize);
    let mut right = Vec::with_capacity(bh as usize);
    for y in b..d {
        let l = (a.saturating_sub(bw * 2)..a)
            .rev()
            .take_while(|&x| dark(x, y))
            .count() as u32;
        let r = (c..(c + bw * 2).min(w)).take_while(|&x| dark(x, y)).count() as u32;
        if l == 0 || r == 0 {
            return false;
        }
        left.push(l);
        right.push(r);
        // Do not turn white writing into white ink on a lightened column.
        if (a..c).any(|x| luma(source.get_pixel(x, y).0) > luma(color).saturating_add(8)) {
            return false;
        }
    }
    let median = |values: &[u32]| {
        let mut sorted = values.to_vec();
        sorted.sort_unstable();
        sorted[sorted.len() / 2]
    };
    let (left_rail, right_rail) = (median(&left), median(&right));
    if left_rail * 2 >= bw || right_rail * 2 >= bw {
        return false;
    }
    let graduations = |runs: &[u32], rail: u32, other: &[u32], other_rail: u32| {
        if other
            .iter()
            .filter(|&&v| v.abs_diff(other_rail) <= 1)
            .count()
            * 100
            < other.len() * 95
        {
            return false;
        }
        let mut ticks = Vec::new();
        let mut row = 0;
        while row < runs.len() {
            if runs[row] < rail + (bw / 3).max(3) {
                row += 1;
                continue;
            }
            let start = row;
            while row < runs.len() && runs[row] >= rail + (bw / 3).max(3) {
                row += 1;
            }
            if row - start > (bw / 3).max(3) as usize {
                return false;
            }
            ticks.push((start + row - 1) / 2);
        }
        if !(3..=12).contains(&ticks.len()) || ticks[ticks.len() - 1] - ticks[0] < bh as usize / 3 {
            return false;
        }
        let gaps: Vec<_> = ticks.windows(2).map(|pair| pair[1] - pair[0]).collect();
        let shortest = *gaps.iter().min().unwrap();
        shortest >= bw as usize
            && gaps
                .iter()
                .all(|&gap| gap.abs_diff(shortest) <= (shortest / 4).max(2))
    };
    graduations(&left, left_rail, &right, right_rail)
        || graduations(&right, right_rail, &left, left_rail)
}

fn surface(
    source: &RgbImage,
    cc: Component,
    color: [u8; 3],
    minimum: u32,
    canvas: [u8; 3],
    units: &[BoxN],
) -> Option<Surface> {
    let (a, b, c, d) = cc.bounds;
    let (bw, bh) = (c - a, d - b);
    if a == 0
        || b == 0
        || c == source.width()
        || d == source.height()
        || bw.min(bh) < minimum
        || bw.max(bh) > bw.min(bh) * 6
        || cc.total > MAX_COMPONENT
        || u64::from(bw + 2) * u64::from(bh + 2) > MAX_COMPONENT as u64
        || cc.total * 100 < (bw * bh) as usize * 45
    {
        return None;
    }
    let (mw, mh) = ((bw + 2) as usize, (bh + 2) as usize);
    let mut mask = vec![false; mw * mh];
    for &(x, y) in &cc.points {
        mask[(y - b + 1) as usize * mw + (x - a + 1) as usize] = true;
    }
    let mut outside = vec![false; mask.len()];
    let mut queue = VecDeque::from([(0usize, 0usize)]);
    outside[0] = true;
    while let Some((x, y)) = queue.pop_front() {
        for (xx, yy) in [
            (x.checked_sub(1), Some(y)),
            ((x + 1 < mw).then_some(x + 1), Some(y)),
            (Some(x), y.checked_sub(1)),
            (Some(x), (y + 1 < mh).then_some(y + 1)),
        ] {
            let (Some(xx), Some(yy)) = (xx, yy) else {
                continue;
            };
            let i = yy * mw + xx;
            if !mask[i] && !outside[i] {
                outside[i] = true;
                queue.push_back((xx, yy));
            }
        }
    }
    let ambient = median_rgb_of(&ring(source, cc.bounds), canvas);
    let mut edges = [0usize; 4];
    let mut framed = [0usize; 4];
    let mut outer = Vec::with_capacity(cc.points.len());
    for &(x, y) in &cc.points {
        let (xx, yy) = ((x - a + 1) as usize, (y - b + 1) as usize);
        let mut boundary = false;
        for (side, (dx, dy)) in [(-1, 0), (1, 0), (0, -1), (0, 1)].into_iter().enumerate() {
            let (nx, ny) = ((xx as i32 + dx) as usize, (yy as i32 + dy) as usize);
            if outside[ny * mw + nx] {
                boundary = true;
                edges[side] += 1;
                let p = source
                    .get_pixel((x as i32 + dx) as u32, (y as i32 + dy) as u32)
                    .0;
                if px_sat(p) <= 24 && color_dist(p, color) >= 16. && color_dist(p, ambient) >= 8. {
                    framed[side] += 1;
                }
            }
        }
        outer.push(boundary);
    }
    let explicit_rim = (0..4).all(|i| edges[i] > 0 && framed[i] * 100 >= edges[i] * 65);
    let mut seen = outside.clone();
    let mut counters = Vec::new();
    let mut white_ink = Vec::new();
    let mut hole_area = 0usize;
    for y in 1..mh - 1 {
        for x in 1..mw - 1 {
            let i = y * mw + x;
            if mask[i] || seen[i] {
                continue;
            }
            seen[i] = true;
            let mut queue = VecDeque::from([(x, y)]);
            let mut hole = Vec::new();
            while let Some((xx, yy)) = queue.pop_front() {
                hole.push((a + xx as u32 - 1, b + yy as u32 - 1));
                for (nx, ny) in [(xx - 1, yy), (xx + 1, yy), (xx, yy - 1), (xx, yy + 1)] {
                    let j = ny * mw + nx;
                    if !mask[j] && !seen[j] {
                        seen[j] = true;
                        queue.push_back((nx, ny));
                    }
                }
            }
            let left = hole.iter().map(|p| p.0).min()?;
            let right = hole.iter().map(|p| p.0).max()?;
            let top = hole.iter().map(|p| p.1).min()?;
            let bottom = hole.iter().map(|p| p.1).max()?;
            let (hw, hh) = (right - left + 1, bottom - top + 1);
            let foreground = hole
                .iter()
                .filter(|&&(xx, yy)| !close(source.get_pixel(xx, yy).0, color, 8))
                .count();
            let white = hole.iter().any(|&(xx, yy)| {
                let p = source.get_pixel(xx, yy).0;
                px_sat(p) <= 24 && luma(p) >= 230
            });
            let dark = hole
                .iter()
                .any(|&(xx, yy)| luma(source.get_pixel(xx, yy).0).saturating_add(12) < luma(color));
            let colored = hole
                .iter()
                .any(|&(xx, yy)| px_sat(source.get_pixel(xx, yy).0) >= 28);
            let text_shape = (hw.min(hh) <= bw.min(bh) / 5 && hw.max(hh) >= hw.min(hh) * 2)
                || foreground * 100 <= (hw * hh) as usize * 70
                || hole.len() * 50 <= cc.total;
            if hole.len() * 3 > cc.total
                || !(((dark || white) && text_shape) || (colored && hole.len() * 10 <= cc.total))
            {
                return None; // An empty chamber/counter is not a filled surface.
            }
            hole_area += hole.len();
            for (xx, yy) in hole {
                let p = source.get_pixel(xx, yy).0;
                if close(p, color, 4) {
                    counters.push((xx, yy));
                } else if white && px_sat(p) <= 24 && luma(p) > luma(color) {
                    white_ink.push((xx, yy));
                }
            }
        }
    }
    let dense_rectangle = (cc.total + hole_area) * 100 >= (bw * bh) as usize * 90;
    let rectangular = dense_rectangle && bw.max(bh) <= bw.min(bh) * 3;
    let ellipse = bw * 4 >= bh * 3
        && bh * 4 >= bw * 3
        && cc
            .points
            .iter()
            .filter(|&&(x, y)| {
                let dx = (2. * f64::from(x - a) - f64::from(bw - 1)) / f64::from(bw - 1);
                let dy = (2. * f64::from(y - b) - f64::from(bh - 1)) / f64::from(bh - 1);
                dx * dx + dy * dy <= 1.20
            })
            .count()
            * 100
            >= cc.total * 95;
    if !(rectangular || ellipse || explicit_rim) {
        return None;
    }
    // A descender touching the lower rail is connected to the outside of
    // the fill, unlike the rest of the lettering. Require the same unit,
    // white companion ink and an intact, darker frame on all four sides.
    if explicit_rim
        && dense_rectangle
        && !white_ink.is_empty()
        && !units.is_empty()
        && cc.total + hole_area < (bw * bh) as usize
    {
        let rail = |x, y| {
            let p = source.get_pixel(x, y).0;
            px_sat(p) <= 18 && luma(p).saturating_add(16) <= luma(color)
        };
        if (a..c).all(|x| rail(x, b - 1) && rail(x, d))
            && (b..d).all(|y| rail(a - 1, y) && rail(c, y))
        {
            let mut stroke = Vec::new();
            let (mut l, mut t, mut r, mut end) = (c, d, a, b);
            for y in b..d {
                for x in a..c {
                    if outside[(y - b + 1) as usize * mw + (x - a + 1) as usize] {
                        stroke.push((x, y));
                        l = l.min(x);
                        t = t.min(y);
                        r = r.max(x + 1);
                        end = end.max(y + 1);
                    }
                }
            }
            if end == d
                && t > b
                && l > a
                && r < c
                && (d - t) * 2 >= bh
                && r - l <= d - t
                && stroke.len() * 10 <= ((r - l) * (d - t)) as usize * 7
                && stroke
                    .iter()
                    .any(|&(x, y)| luma(source.get_pixel(x, y).0) >= 230)
                && stroke.iter().all(|&(x, y)| {
                    let p = source.get_pixel(x, y).0;
                    px_sat(p) <= 18 && luma(p) > luma(color)
                })
                && units.iter().any(|u| {
                    let (x0, y0, x1, y1) = u.to_pixel_rect(source.width(), source.height());
                    x0 <= l
                        && y0 <= t
                        && x1 >= r
                        && y1 >= end
                        && white_ink
                            .iter()
                            .any(|&(x, y)| (x0..x1).contains(&x) && (y0..y1).contains(&y))
                })
            {
                white_ink.extend(stroke);
            }
        }
    }
    Some(Surface {
        points: cc.points,
        counters,
        white_ink,
        outer,
        explicit_rim,
        rectangular: dense_rectangle,
    })
}

/// Neutralize dense, closed gray components. Text-sized shapes inside known
/// captions/units are evidence of lettering, not a license to replace gray ink.
pub(super) fn neutralize(image: &mut RgbImage, page: &Page) -> usize {
    let source = image.clone();
    let (w, h) = source.dimensions();
    if w < 3 || h < 3 {
        return 0;
    }
    let canvas = dominant(&source);
    let minimum =
        (crate::cv::Scale::for_page(w as usize, h as usize, page).pixels(4.) as u32).max(8);
    let explicit: Vec<_> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Protect || (r.manual && !r.remove))
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .collect();
    let text: Vec<_> = page
        .regions
        .iter()
        .filter(|r| matches!(r.kind, Kind::Tag | Kind::Label) || crate::safety::is_safety(r))
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .collect();
    let units: Vec<_> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Unit)
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .collect();
    let protected = |x: u32, y: u32| {
        explicit
            .iter()
            .any(|r| r.contains((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32))
    };
    let mut visited = vec![false; w as usize * h as usize];
    let mut changed = 0;
    for y in 0..h {
        for x in 0..w {
            if visited[(y * w + x) as usize] {
                continue;
            }
            let color = source.get_pixel(x, y).0;
            if px_sat(color) > 14 || !(32..180).contains(&luma(color)) || close(color, canvas, 8) {
                continue;
            }
            let cc = component(&source, (x, y), &mut visited);
            let (a, b, c, d) = cc.bounds;
            let rect = BoxN {
                x: a as f32 / w as f32,
                y: b as f32 / h as f32,
                w: (c - a) as f32 / w as f32,
                h: (d - b) as f32 / h as f32,
            };
            if closed_level_surface(&source, &cc, color, minimum, page) {
                let light = light_surface(&source, (a, b, c, d), canvas);
                for &(xx, yy) in &cc.points {
                    if !protected(xx, yy) && image.get_pixel(xx, yy).0 != light {
                        image.put_pixel(xx, yy, Rgb(light));
                        changed += 1;
                    }
                }
                continue;
            }
            let Some(surface) = surface(&source, cc, color, minimum, canvas, &units) else {
                continue;
            };
            // A bare thick stem can be a perfect rectangle. Without a separate
            // enclosing rim it needs a substantial core, beyond an ink stroke.
            if !surface.explicit_rim && (c - a).min(d - b) < minimum.saturating_mul(2) {
                continue;
            }
            let encloses = |r: &BoxN| {
                let (rx0, ry0, rx1, ry1) = r.to_pixel_rect(w, h);
                a + 1 < rx0 && b + 1 < ry0 && c > rx1 + 1 && d > ry1 + 1
            };
            if text.iter().any(|r| {
                r.iou(rect) > 0.
                    && rect.w * rect.h <= r.w * r.h * 2.
                    && rect.h <= r.h * 1.5
                    && !(surface.explicit_rim && surface.rectangular && encloses(r))
            }) {
                continue;
            }
            if units.iter().any(|r| {
                r.iou(rect) > 0.
                    && rect.w * w as f32 <= r.h * h as f32 * 1.5
                    && rect.h <= r.h * 1.5
                    && !(surface.explicit_rim && surface.rectangular && encloses(r))
            }) {
                continue;
            }
            let light = light_surface(&source, (a, b, c, d), canvas);
            for (&(xx, yy), &outer) in surface.points.iter().zip(&surface.outer) {
                if protected(xx, yy) || (outer && !surface.explicit_rim) {
                    continue;
                }
                if image.get_pixel(xx, yy).0 != light {
                    image.put_pixel(xx, yy, Rgb(light));
                    changed += 1;
                }
            }
            for &(xx, yy) in &surface.counters {
                if protected(xx, yy) {
                    continue;
                }
                if image.get_pixel(xx, yy).0 != light {
                    image.put_pixel(xx, yy, Rgb(light));
                    changed += 1;
                }
            }
            for &(xx, yy) in &surface.white_ink {
                if protected(xx, yy) {
                    continue;
                }
                let p = source.get_pixel(xx, yy).0;
                let alpha = (f32::from(luma(p).saturating_sub(luma(color)))
                    / f32::from(255u8.saturating_sub(luma(color)).max(1)))
                .clamp(0., 1.);
                let ink = light.map(|v| (f32::from(v) * (1. - alpha)).round() as u8);
                if image.get_pixel(xx, yy).0 != ink {
                    image.put_pixel(xx, yy, Rgb(ink));
                    changed += 1;
                }
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Region, ReviewChoice, Source};
    use ab_glyph::FontRef;
    use imageproc::drawing::{draw_filled_circle_mut, draw_text_mut};

    fn region(kind: Kind, text: &str, rect: BoxN) -> Region {
        Region {
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            manual: false,
            remove: kind == Kind::Value,
            numeric_only: kind == Kind::Value,
            number_bbox: (kind == Kind::Value).then_some(rect),
            confidence: Some(0.99),
            independently_confirmed: true,
            text: text.into(),
            kind,
            rect,
        }
    }

    fn page() -> Page {
        Page::new(
            0,
            "neutral surfaces".into(),
            Source::Image("unused.png".into()),
        )
    }
    fn font() -> FontRef<'static> {
        FontRef::try_from_slice(include_bytes!("../../runtime/models/NotoSans-Regular.ttf"))
            .unwrap()
    }

    #[test]
    fn gray_faceplate_with_light_bevel_and_black_unit_ink_is_lightened() {
        let mut image = RgbImage::from_pixel(320, 180, Rgb([192; 3]));
        for y in 50..111 {
            for x in 30..231 {
                image.put_pixel(
                    x,
                    y,
                    Rgb([if matches!(x, 30 | 230) || matches!(y, 50 | 110) {
                        221
                    } else {
                        128
                    }; 3]),
                );
            }
        }
        draw_text_mut(&mut image, Rgb([0; 3]), 45, 62, 30., &font(), "0.00 kg");
        let source = image.clone();
        let mut page = page();
        page.regions.push(region(
            Kind::Value,
            "0.00",
            BoxN {
                x: 45. / 320.,
                y: 62. / 180.,
                w: 70. / 320.,
                h: 30. / 180.,
            },
        ));
        page.regions.push(region(
            Kind::Unit,
            "kg",
            BoxN {
                x: 120. / 320.,
                y: 62. / 180.,
                w: 50. / 320.,
                h: 30. / 180.,
            },
        ));
        page.regions.push(region(
            Kind::Protect,
            "adjacent kept area",
            BoxN {
                x: 190. / 320.,
                y: 65. / 180.,
                w: 15. / 320.,
                h: 20. / 180.,
            },
        ));
        assert!(neutralize(&mut image, &page) > 100);
        assert!(luma(image.get_pixel(210, 90).0) >= 180);
        for y in 65..85 {
            for x in 190..205 {
                assert_eq!(image.get_pixel(x, y), source.get_pixel(x, y));
            }
        }
        for y in 62..92 {
            for x in 120..170 {
                if source.get_pixel(x, y).0 == [128; 3] {
                    assert!(
                        luma(image.get_pixel(x, y).0) >= 180,
                        "An automatic unit cannot freeze its background at {x},{y}"
                    );
                }
            }
        }
        let mut black = 0;
        for (x, y, before) in source.enumerate_pixels() {
            if before.0 == [0; 3] {
                black += 1;
                assert_eq!(image.get_pixel(x, y), before);
            }
            if before.0 == [221; 3] {
                assert_eq!(image.get_pixel(x, y), before);
            }
        }
        assert!(
            black > 100,
            "The number and unit must contain real source ink"
        );
    }

    #[test]
    fn filled_value_indicator_becomes_hollow_without_losing_its_outline() {
        let mut image = RgbImage::from_pixel(240, 180, Rgb([221; 3]));
        draw_filled_circle_mut(&mut image, (80, 90), 20, Rgb([128; 3]));
        let source = image.clone();
        let mut page = page();
        page.regions.push(region(
            Kind::Value,
            "1.00",
            BoxN {
                x: 50. / 240.,
                y: 65. / 180.,
                w: 120. / 240.,
                h: 50. / 180.,
            },
        ));
        assert!(neutralize(&mut image, &page) > 100);
        assert_eq!(image.get_pixel(80, 90).0, [221; 3]);
        assert_eq!(image.get_pixel(100, 90), source.get_pixel(100, 90));
        for (x, y, p) in source.enumerate_pixels() {
            if p.0 == [221; 3] {
                assert_eq!(image.get_pixel(x, y), p);
            }
        }
    }

    #[test]
    fn white_unit_descender_touching_a_dark_rail_follows_its_companion_ink() {
        let mut source = RgbImage::from_pixel(256, 128, Rgb([192; 3]));
        for y in 39..=80 {
            for x in 39..=140 {
                let tone = if matches!(x, 39 | 140) || matches!(y, 39 | 80) {
                    95
                } else if ((68..72).contains(&x) && (48..80).contains(&y))
                    || ((68..77).contains(&x) && matches!(y, 48..=51 | 76..=79))
                    || ((64..68).contains(&x) && (62..66).contains(&y))
                    || ((85..88).contains(&x) && (48..71).contains(&y))
                {
                    255
                } else if x == 72 && (56..63).contains(&y) {
                    216
                } else {
                    128
                };
                source.put_pixel(x, y, Rgb([tone; 3]));
            }
        }
        let mut page = page();
        let unit = BoxN {
            x: 62. / 256.,
            y: 44. / 128.,
            w: 40. / 256.,
            h: 38. / 128.,
        };
        page.regions.push(region(Kind::Unit, "{%", unit));
        let mut image = source.clone();
        neutralize(&mut image, &page);
        for (x, y, p) in source.enumerate_pixels() {
            let expected = match p[0] {
                128 => 192,
                255 => 0,
                216 => 59,
                other => other,
            };
            assert_eq!(image.get_pixel(x, y).0, [expected; 3], "{x},{y}");
        }
        let mut protected = source.clone();
        page.regions.push(region(Kind::Protect, "keep", unit));
        neutralize(&mut protected, &page);
        assert_eq!(protected.get_pixel(69, 79).0, [255; 3]);
        let mut unconfirmed = source.clone();
        page.regions.clear();
        neutralize(&mut unconfirmed, &page);
        assert_eq!(unconfirmed.get_pixel(69, 79).0, [255; 3]);
    }

    #[test]
    fn white_cell_lettering_keeps_its_shape_as_black_and_explicit_guards_win() {
        let mut image = RgbImage::from_pixel(320, 180, Rgb([192; 3]));
        for y in 50..111 {
            for x in 30..231 {
                image.put_pixel(
                    x,
                    y,
                    Rgb([if matches!(x, 30 | 230) || matches!(y, 50 | 110) {
                        40
                    } else {
                        128
                    }; 3]),
                );
            }
        }
        draw_text_mut(&mut image, Rgb([255; 3]), 70, 62, 30., &font(), "ON h");
        let source = image.clone();
        let mut page = page();
        page.regions.push(region(
            Kind::Unit,
            "h",
            BoxN {
                x: 135. / 320.,
                y: 62. / 180.,
                w: 25. / 320.,
                h: 30. / 180.,
            },
        ));
        page.regions.push(region(
            Kind::Label,
            "ON h",
            BoxN {
                x: 35. / 320.,
                y: 55. / 180.,
                w: 180. / 320.,
                h: 50. / 180.,
            },
        ));
        assert!(neutralize(&mut image, &page) > 100);
        let mut white = 0;
        for (x, y, p) in source.enumerate_pixels() {
            if p.0 == [255; 3] {
                white += 1;
                assert!(luma(image.get_pixel(x, y).0) <= 32, "white glyph {x},{y}");
            }
            if p.0 == [40; 3] {
                assert_eq!(image.get_pixel(x, y), p);
            }
        }
        assert!(white > 30);
        for protect in [false, true] {
            let mut guarded = page.clone();
            let mut keep = region(
                Kind::Unit,
                "h",
                BoxN {
                    x: 30. / 320.,
                    y: 50. / 180.,
                    w: 201. / 320.,
                    h: 61. / 180.,
                },
            );
            if protect {
                keep.kind = Kind::Protect;
            } else {
                keep.choose(ReviewChoice::Keep);
            }
            guarded.regions.push(keep);
            let mut kept = source.clone();
            neutralize(&mut kept, &guarded);
            assert_eq!(kept, source);
        }
    }

    #[test]
    fn empty_contours_text_unit_dots_and_process_pipes_are_not_fills() {
        let mut image = RgbImage::from_pixel(420, 240, Rgb([192; 3]));
        draw_filled_circle_mut(&mut image, (60, 100), 20, Rgb([128; 3]));
        draw_filled_circle_mut(&mut image, (60, 100), 17, Rgb([192; 3]));
        draw_text_mut(&mut image, Rgb([128; 3]), 120, 90, 30., &font(), "I 1 O");
        draw_filled_circle_mut(&mut image, (300, 100), 5, Rgb([128; 3]));
        for y in 180..184 {
            for x in 10..400 {
                image.put_pixel(x, y, Rgb([95; 3]));
            }
        }
        for y in 20..220 {
            for x in 390..394 {
                image.put_pixel(x, y, Rgb([95; 3]));
            }
        }
        for (offset, thickness) in [(0, 8), (25, 12), (55, 15)] {
            for y in 20..68 {
                for x in 120 + offset..120 + offset + thickness {
                    image.put_pixel(x, y, Rgb([128; 3]));
                }
            }
        }
        let mut page = page();
        page.regions.push(region(
            Kind::Label,
            "I 1 O",
            BoxN {
                x: 115. / 420.,
                y: 85. / 240.,
                w: 130. / 420.,
                h: 40. / 240.,
            },
        ));
        page.regions.push(region(
            Kind::Unit,
            "o",
            BoxN {
                x: 290. / 420.,
                y: 90. / 240.,
                w: 20. / 420.,
                h: 20. / 240.,
            },
        ));
        let source = image.clone();
        assert_eq!(neutralize(&mut image, &page), 0);
        assert_eq!(image, source);
    }

    #[test]
    fn white_counters_do_not_turn_known_gray_lettering_into_a_filled_cell() {
        let mut image = RgbImage::from_pixel(480, 200, Rgb([255; 3]));
        // A real large glyph has enclosed white counters and enough gray core
        // for a permissive area test. Those counters are still background.
        for dy in -2..=2 {
            for dx in -2..=2 {
                draw_text_mut(
                    &mut image,
                    Rgb([128; 3]),
                    30 + dx,
                    35 + dy,
                    110.,
                    &font(),
                    "B8O I",
                );
            }
        }
        let source = image.clone();
        let mut p = page();
        p.regions.push(region(
            Kind::Label,
            "B8O I",
            BoxN {
                x: 20. / 480.,
                y: 20. / 200.,
                w: 390. / 480.,
                h: 140. / 200.,
            },
        ));
        assert_eq!(neutralize(&mut image, &p), 0);
        assert_eq!(image, source);
    }

    #[test]
    fn enclosed_fields_scale_on_light_and_dark_canvases_without_changing_their_frames() {
        for scale in [1, 2, 3] {
            for canvas in [30, 192, 221] {
                let mut image = RgbImage::from_pixel(180 * scale, 100 * scale, Rgb([canvas; 3]));
                for y in 25 * scale..65 * scale {
                    for x in 25 * scale..135 * scale {
                        let frame =
                            x < 27 * scale || x >= 133 * scale || y < 27 * scale || y >= 63 * scale;
                        image.put_pixel(x, y, Rgb([if frame { 16 } else { 128 }; 3]));
                    }
                }
                for y in 34 * scale..53 * scale {
                    for x in 45 * scale..47 * scale {
                        image.put_pixel(x, y, Rgb([0; 3]));
                    }
                }
                let source = image.clone();
                assert!(neutralize(&mut image, &page()) > 100);
                assert!(luma(image.get_pixel(80 * scale, 45 * scale).0) >= 180);
                for (x, y, before) in source.enumerate_pixels() {
                    if before.0 != [128; 3] {
                        assert_eq!(image.get_pixel(x, y), before);
                    }
                }
            }
        }
    }

    #[test]
    fn dark_canvas_does_not_choose_a_dark_replacement_or_recolor_the_canvas() {
        let mut image = RgbImage::from_pixel(240, 180, Rgb([30; 3]));
        draw_filled_circle_mut(&mut image, (100, 90), 23, Rgb([215; 3]));
        draw_filled_circle_mut(&mut image, (100, 90), 20, Rgb([128; 3]));
        let source = image.clone();
        assert!(neutralize(&mut image, &page()) > 100);
        assert!(luma(image.get_pixel(100, 90).0) >= 180);
        assert_eq!(image.get_pixel(0, 0).0, [30; 3]);
        for (x, y, p) in source.enumerate_pixels() {
            if p.0 == [215; 3] {
                assert_eq!(image.get_pixel(x, y), p);
            }
        }
    }

    #[test]
    fn light_surface_reads_beyond_bright_rails_and_retains_their_contrast() {
        for scale in [1, 2, 3] {
            for (canvas, expected) in [(45, 192), (221, 221)] {
                let mut source = RgbImage::from_pixel(360 * scale, 260 * scale, Rgb([canvas; 3]));
                for y in 55 * scale..215 * scale {
                    for x in 90 * scale..117 * scale {
                        let rail = x < 94 * scale || x >= 114 * scale;
                        source.put_pixel(x, y, Rgb([if rail { 255 } else { 34 }; 3]));
                    }
                }
                // These inward wall faces leave thick bright rails directly
                // outside the bounding box. Their color is not chamber fill.
                let bounds = (94 * scale - 1, 55 * scale, 114 * scale + 1, 215 * scale);
                assert_eq!(
                    light_surface(&source, bounds, [34; 3]),
                    [expected; 3],
                    "scale={scale}, canvas={canvas}"
                );
            }
        }
    }

    fn fully_filled_level_column() -> (RgbImage, Page) {
        let mut image = RgbImage::from_pixel(1000, 680, Rgb([210; 3]));
        // Native P113 geometry: core20x399, rails4/3, caps3/4,
        // three3px ticks at offsets100,203,310, with lengths14/20/14.
        for y in 157..563 {
            for x in 596..623 {
                image.put_pixel(
                    x,
                    y,
                    Rgb([if (600..620).contains(&x) && (160..559).contains(&y) {
                        128
                    } else {
                        0
                    }; 3]),
                );
            }
        }
        for (left, top) in [(586, 260), (580, 363), (586, 470)] {
            for y in top..top + 3 {
                for x in left..600 {
                    image.put_pixel(x, y, Rgb([0; 3]));
                }
            }
        }
        // Unrelated typography and a signal above the column must stay exact.
        draw_text_mut(&mut image, Rgb([128; 3]), 330, 65, 88., &font(), "10");
        for y in 80..150 {
            if (y - 80) % 24 < 18 {
                image.put_pixel(610, y, Rgb([95; 3]));
            }
        }
        let mut p = page();
        p.regions.push(region(
            Kind::Tag,
            "MBD-1001",
            BoxN {
                x: 150. / 1000.,
                y: 170. / 680.,
                w: 140. / 1000.,
                h: 30. / 680.,
            },
        ));
        p.regions.push(region(
            Kind::Label,
            "10",
            BoxN {
                x: 325. / 1000.,
                y: 60. / 680.,
                w: 120. / 1000.,
                h: 110. / 680.,
            },
        ));
        (image, p)
    }

    #[test]
    fn full_twenty_by_399_level_fill_empties_without_changing_caps_rails_ticks_or_digits() {
        let (source, p) = fully_filled_level_column();
        let mut cleaned = source.clone();
        assert_eq!(neutralize(&mut cleaned, &p), 20 * 399);
        for (x, y, before) in source.enumerate_pixels() {
            let expected = if (600..620).contains(&x) && (160..559).contains(&y) {
                Rgb([210; 3])
            } else {
                *before
            };
            assert_eq!(
                *cleaned.get_pixel(x, y),
                expected,
                "native column at{x},{y}"
            );
        }
        for manual_keep in [false, true] {
            let mut protected = p.clone();
            let mut guard = region(
                Kind::Protect,
                "column",
                BoxN {
                    x: 594. / 1000.,
                    y: 155. / 680.,
                    w: 32. / 1000.,
                    h: 410. / 680.,
                },
            );
            if manual_keep {
                guard.kind = Kind::Label;
                guard.choose(ReviewChoice::Keep);
            }
            protected.regions.push(guard);
            let mut kept = source.clone();
            assert_eq!(neutralize(&mut kept, &protected), 0);
            assert_eq!(kept, source);
        }
    }

    #[test]
    fn open_headers_plain_strokes_and_columns_without_graduations_are_not_level_fills() {
        let (source, p) = fully_filled_level_column();
        for variant in 0..4 {
            let mut image = source.clone();
            let mut p = p.clone();
            match variant {
                0 => {
                    for y in 157..160 {
                        for x in 596..623 {
                            image.put_pixel(x, y, Rgb([210; 3]));
                        }
                    }
                }
                1 => {
                    for y in 157..563 {
                        for x in 570..624 {
                            if !(600..620).contains(&x) || !(160..559).contains(&y) {
                                image.put_pixel(x, y, Rgb([210; 3]));
                            }
                        }
                    }
                }
                2 => {
                    for y in 160..559 {
                        for x in 570..596 {
                            image.put_pixel(x, y, Rgb([210; 3]));
                        }
                    }
                }
                _ => p.regions[0].text = "PI-1001".into(),
            }
            let original = image.clone();
            assert_eq!(neutralize(&mut image, &p), 0, "variant{variant}");
            assert_eq!(image, original, "variant{variant}");
        }
    }
}
