//! G18, sections 10.2 and 10.3. In a static import preserve the lettering
//! and the perimeter of discrete indicators, without an active red surface.
use super::*;
use crate::cv::components::FloodFill;

fn plate([r, g, b]: [u8; 3]) -> bool {
    r >= 245 && (g < 250 || b < 250)
}
fn alarm([r, g, b]: [u8; 3]) -> bool {
    (140..=240).contains(&r) && g < 75 && b < 75 && g.abs_diff(b) < 30
}

/// Empty red outline around a square indicator whose core was already
/// neutralized. Retain the complete stroke, including rounded corners.
fn inactive_rim(
    source: &RgbImage,
    out: &mut RgbImage,
    mask: &image::GrayImage,
    [l, t, r, b]: [u32; 4],
) -> bool {
    let (w, h) = (r - l + 1, b - t + 1);
    if !(55..=125).contains(&h) || h.abs_diff(w) > 5 {
        return false;
    }
    let red = |x, y| alarm(source.get_pixel(x, y).0);
    if (l..=r).filter(|&x| red(x, t) && red(x, b)).count() * 4 < w as usize * 3
        || (t..=b).filter(|&y| red(l, y) && red(r, y)).count() * 4 < h as usize * 3
    {
        return false;
    }
    let mut core = 0;
    for y in t..=b {
        for x in l..=r {
            let p = source.get_pixel(x, y).0;
            let q = out.get_pixel(x, y).0;
            if mask.get_pixel(x, y)[0] != 0
                || luma(p) < 65
                || px_sat(q) > 20 && !red(x, y)
                || red(x, y) && x > l + w / 10 && x < r - w / 10 && y > t + h / 10 && y < b - h / 10
            {
                return false;
            }
            core += u32::from(p == [128; 3] && q == [192; 3]);
        }
    }
    if core * 4 < w * h {
        return false;
    }
    for y in t..=b {
        for x in l..=r {
            if red(x, y) && alarm(out.get_pixel(x, y).0) {
                out.put_pixel(x, y, Rgb([128; 3]));
            }
        }
    }
    true
}

// A dashed invalid-reading placeholder has several separate red glyphs
// on the same baseline. Preserve its dashes as neutral strokes, leaving
// continuous signals, text and the enclosing field intact.
fn invalid_reading(image: &mut RgbImage, mask: &image::GrayImage) {
    let (w, h) = image.dimensions();
    let red =
        |[r, g, b]: [u8; 3]| r >= 208 && g.abs_diff(b) < 5 && g < 162 && r.saturating_sub(g) > 56;
    for y in 2..h.saturating_sub(2) {
        let mut x = 0;
        while x < w {
            if !red(image.get_pixel(x, y).0) {
                x += 1;
                continue;
            }
            let start = x;
            while x < w && red(image.get_pixel(x, y).0) {
                x += 1;
            }
            let end = x;
            if !(80..=240).contains(&(end - start)) {
                continue;
            }
            // Anti-aliased gaps persist between fully red dash cores.
            let mut cores = 0;
            let mut length = 0;
            let mut longest = 0;
            for i in start..end {
                let q = image.get_pixel(i, y).0;
                if q[1] < 12 {
                    length += 1;
                    if length == 5 {
                        cores += 1;
                    }
                    longest = longest.max(length);
                } else {
                    length = 0;
                }
            }
            if cores < 4 || longest > 22 {
                continue;
            }
            if !(start..end).all(|i| {
                let background = |j| {
                    let p = image.get_pixel(i, j).0;
                    px_sat(p) <= 10 && (172..=230).contains(&luma(p))
                };
                background(y - 2)
                    && background(y + 2)
                    && (y - 1..=y + 1).all(|j| {
                        mask.get_pixel(i, j)[0] == 0
                            && (red(image.get_pixel(i, j).0) || background(j))
                    })
            }) {
                continue;
            }
            for j in y - 1..=y + 1 {
                for i in start..end {
                    let p = image.get_pixel(i, j).0;
                    if red(p) {
                        image.put_pixel(i, j, Rgb([luma(p); 3]));
                    }
                }
            }
        }
    }
}

fn normalize_plates(source: &RgbImage, image: &mut RgbImage, mask: &image::GrayImage) {
    let (w, h) = source.dimensions();
    let (sw, sh) = (w as usize, h as usize);
    let mut seen = vec![false; sw * sh];
    let mut flood = FloodFill::default();
    for (x, y, p) in source.enumerate_pixels() {
        if !crate::cv::is_red(p.0) || seen[y as usize * sw + x as usize] {
            continue;
        }
        let inverse = plate(p.0);
        let surface = if inverse {
            plate
        } else if alarm(p.0) {
            alarm
        } else {
            continue;
        };
        let (l, t, r, b) = flood.bounds(
            (sw, sh),
            (x as usize, y as usize),
            &mut seen,
            1,
            |a, b, _, _| surface(source.get_pixel(a as u32, b as u32).0),
        );
        let (l, t, r, b) = (l as u32, t as u32, r as u32, b as u32);
        let (width, height) = (r - l + 1, b - t + 1);
        if !inverse && inactive_rim(source, image, mask, [l, t, r, b]) {
            continue;
        }
        if !(22..=86).contains(&height)
            || width * 2 < height
            || width > height * 2
            || l < 3
            || t < 3
            || r + 3 >= w
            || b + 3 >= h
        {
            continue;
        }
        let area = width * height;
        let mut ground = 0;
        let mut marks = 0;
        let mut left = 0;
        let mut right = 0;
        let mut residual = 0;
        let mut guarded = false;
        for j in t..=b {
            for i in l..=r {
                let c = source.get_pixel(i, j).0;
                let q = image.get_pixel(i, j).0;
                guarded |= mask.get_pixel(i, j)[0] != 0
                    && (!inverse || (i >= l + width / 5 && i + width / 5 <= r));
                ground += u32::from(crate::cv::is_red(c));
                residual += u32::from(crate::cv::is_red(q));
                if inverse {
                    marks += u32::from(c[0] > 240 && c[1].max(c[2]) >= 180);
                    guarded |= c[0] < 235;
                } else if i > l + width / 4
                    && i < r - width / 4
                    && j > t + 2
                    && j + 2 < b
                    && px_sat(c) < 18
                    && luma(c) < 55
                {
                    marks += 1;
                }
            }
            left += u32::from(surface(source.get_pixel(l, j).0));
            right += u32::from(surface(source.get_pixel(r, j).0));
        }
        if guarded
            || residual * 100 < area * 3
            || ground * 10 < area * 6
            || marks * 100 < area * 4
            || marks * 10 > area * 4
            || left * 4 < height * 3
            || right * 4 < height * 3
        {
            continue;
        }
        if !inverse {
            // Bounded exclamation mark with dark rails on all four sides.
            let dark = |x, y| luma(source.get_pixel(x, y).0) < 55;
            if !(1..=3).any(|d| {
                (l..=r)
                    .filter(|&i| dark(i, t - d) && dark(i, b + d))
                    .count()
                    * 4
                    >= width as usize * 3
            }) || !(1..=3).any(|d| {
                (t..=b)
                    .filter(|&j| dark(l - d, j) && dark(r + d, j))
                    .count()
                    * 4
                    >= height as usize * 3
            }) {
                continue;
            }
        }
        for j in t..=b {
            for i in l..=r {
                let c = source.get_pixel(i, j).0;
                if mask.get_pixel(i, j)[0] != 0 {
                    continue;
                }
                if inverse {
                    let ink = (u16::from(c[1]) + u16::from(c[2])) / 2;
                    image.put_pixel(i, j, Rgb([(221 * (255 - ink) / 255) as u8; 3]));
                } else if surface(c) {
                    image.put_pixel(i, j, Rgb([221; 3]));
                }
            }
        }
    }
}

// A narrow lower curve of a black glyph can contain a reversed half-step.
// Accept only the complete channel sequence and a black stroke underneath.
// A red line or an isolated reddish cell cannot supply these witnesses.
fn lower_curve(image: &RgbImage, x: u32, y: u32, [r, g, b]: [u8; 3]) -> bool {
    if g != b || r > 180 || g < 55 || !(60..=85).contains(&r.saturating_sub(g)) {
        return false;
    }
    let other = |i| image.get_pixel(i, y).0 != [r, g, b];
    let Some(left) = (x.saturating_sub(6)..x).rev().find(|&i| other(i)) else {
        return false;
    };
    let Some(right) = (x + 1..(x + 7).min(image.width())).find(|&i| other(i)) else {
        return false;
    };
    let [edge, plane, blue] = image.get_pixel(right, y).0;
    if !(3..=7).contains(&(right - left))
        || image.get_pixel(left, y).0 != [0, g, r]
        || edge != r
        || plane != blue
        || !(185..=235).contains(&plane)
    {
        return false;
    }
    for j in y + 1..(y + 7).min(image.height()) {
        let next = image.get_pixel(x, j).0;
        if next != [r, g, b] {
            return next == [0; 3];
        }
    }
    false
}

// The rasterizer sometimes stores a black stem as successive R/G/B
// subpixels. A step between two neutral plateaus establishes polarity.
// Preserve luminance. A continuous colored stroke is not a subpixel step.
fn subpixels(image: &mut RgbImage, mask: &image::GrayImage) {
    let (w, h) = image.dimensions();
    // Narrow counterforms can alternate polarity without an intervening
    // neutral sample. Require an RGB ramp, a black glyph core and a
    // neighboring bright surface. A solid signal colour cannot match it.
    let mut neutral = Vec::new();
    for y in 0..h {
        for x in 1..w.saturating_sub(1) {
            let [r, g, b] = image.get_pixel(x, y).0;
            if lower_curve(image, x, y, [r, g, b]) && mask.get_pixel(x, y)[0] == 0 {
                neutral.push((x, luma([r, g, b])));
                continue;
            }
            let half_step = g == b && r < g && (60..=85).contains(&(g - r));
            if r.abs_diff(b) < 60
                || g < 55
                || (!half_step && (i16::from(r) + i16::from(b) - 2 * i16::from(g)).abs() > 42)
                || mask.get_pixel(x, y)[0] != 0
            {
                continue;
            }
            let (mut dark, mut light) = (false, false);
            let same = |i| image.get_pixel(i, y).0 == [r, g, b];
            let length = (x.saturating_sub(6)..x)
                .rev()
                .take_while(|&i| same(i))
                .count()
                + (x..(x + 7).min(w)).take_while(|&i| same(i)).count();
            if length > 6 {
                continue;
            }
            let mut complementary = false;
            for i in x.saturating_sub(12)..=(x + 12).min(w - 1) {
                let q = image.get_pixel(i, y).0;
                dark |= q.iter().all(|&a| a < 35);
                light |= px_sat(q) < 10 && luma(q) >= 160;
                if i.abs_diff(x) <= 8
                    && q[0].abs_diff(q[2]) >= 60
                    && (r > b) != (q[0] > q[2])
                    && (q[0].min(q[2])..=q[0].max(q[2])).contains(&q[1])
                {
                    complementary = true;
                }
            }
            if (dark && light && !half_step) || complementary {
                neutral.push((x, luma([r, g, b])));
            }
        }
        for (x, value) in neutral.drain(..) {
            image.put_pixel(x, y, Rgb([value; 3]));
        }
    }
    for y in 0..h {
        let mut x = 1;
        while x < w.saturating_sub(1) {
            let p = image.get_pixel(x, y).0;
            if px_sat(p) < 20 {
                x += 1;
                continue;
            }
            let a = x;
            while x < w && px_sat(image.get_pixel(x, y).0) >= 20 {
                x += 1
            }
            if x >= w || x - a > 12 {
                continue;
            }
            let left = image.get_pixel(a - 1, y).0;
            let right = image.get_pixel(x, y).0;
            if px_sat(left) > 8 || px_sat(right) > 8 || luma(left).abs_diff(luma(right)) < 90 {
                continue;
            }
            let mut last = luma(left);
            let rising = last < luma(right);
            if !(a..x).all(|i| {
                let [r, g, b] = image.get_pixel(i, y).0;
                let next = luma([r, g, b]);
                let valid = mask.get_pixel(i, y)[0] == 0
                    && if rising {
                        r <= g && g <= b && next >= last && next <= luma(right)
                    } else {
                        r >= g && g >= b && next <= last && next >= luma(right)
                    };
                last = next;
                valid
            }) {
                continue;
            }
            for i in a..x {
                let c = luma(image.get_pixel(i, y).0);
                image.put_pixel(i, y, Rgb([c; 3]));
            }
        }
    }
}

// A rounded amber pump halo may cut through a red command, joining the
// outlines in the first border pass. Only finish that pair once the plate
// has been normalized. Never infer an erasure from a pump tag alone.
fn pump_halo(
    source: &RgbImage,
    image: &mut RgbImage,
    mask: &image::GrayImage,
    (left, _, right, bottom): (u32, u32, u32, u32),
) {
    const AMBER: [u8; 3] = [255, 198, 39];
    const RED: [u8; 3] = [255, 0, 0];
    let span = right - left;
    if !(60..=450).contains(&span) {
        return;
    }
    let cx = left + span / 2;
    let radius = span * 3 / 4;
    let mut rim = Vec::new();
    let mut strip = Vec::new();
    for y in bottom..(bottom + span).min(image.height()) {
        for x in cx.saturating_sub(radius)..(cx + radius).min(image.width()) {
            let p = image.get_pixel(x, y).0;
            let points = match p {
                AMBER => &mut rim,
                RED => &mut strip,
                _ => continue,
            };
            if source.get_pixel(x, y).0 != p || mask.get_pixel(x, y)[0] != 0 {
                return;
            }
            points.push((x, y));
        }
    }
    if rim.is_empty() || strip.is_empty() {
        return;
    }
    let bounds = |points: &[(u32, u32)]| {
        points
            .iter()
            .fold((u32::MAX, u32::MAX, 0, 0), |(l, t, r, b), &(x, y)| {
                (l.min(x), t.min(y), r.max(x), b.max(y))
            })
    };
    let (l, t, r, b) = bounds(&rim);
    let (w, h) = (r - l + 1, b - t + 1);
    let amber = |x, y| source.get_pixel(x, y).0 == AMBER;
    if w < span * 3 / 4
        || w > span * 5 / 4
        || h * 2 < w
        || h > w
        || !(l..r).contains(&cx)
        || t - bottom > h / 3
        || l < w / 4
        || r + 1 >= image.width()
        || t == 0
        || b + 1 >= image.height()
        || rim
            .iter()
            .any(|&(x, y)| (x - l).min(r - x).min(y - t).min(b - y) > h / 16)
        || (l..=r).filter(|&x| amber(x, t) && amber(x, b)).count() * 4 < w as usize * 3
        || (t..=b).filter(|&y| amber(l, y) && amber(r, y)).count() * 4 < h as usize * 3
        || [t - 1, b + 1]
            .into_iter()
            .any(|y| (l..=r).any(|x| image.get_pixel(x, y).0 != [192; 3]))
    {
        return;
    }
    // Prove a solid, narrow remnant directly touching the rim opposite
    // the already cleared half of the *same* command, never a signal.
    let (a, top, z, end) = bounds(&strip);
    let rows = end - top + 1;
    if a <= l
        || z - l > h / 16
        || top < t + h / 2
        || end >= b
        || rows < h / 5
        || rows > h / 2
        || strip.len() != ((z - a + 1) * rows) as usize
        || (top..=end).any(|y| {
            !(l..a).all(|x| amber(x, y))
                || source.get_pixel(l - 1, y).0 != RED
                || image.get_pixel(l - 1, y).0 != [221; 3]
        })
        || source.get_pixel(a, top - 1).0 == RED
        || source.get_pixel(a, end + 1).0 == RED
    {
        return;
    }
    let cleared = (top..=end)
        .map(|y| {
            (l - w / 4..l)
                .filter(|&x| source.get_pixel(x, y).0 == RED && image.get_pixel(x, y).0 == [221; 3])
                .count()
        })
        .sum::<usize>();
    if cleared * 16 < (w * rows) as usize {
        return;
    }
    // Follow the rounded rim row by row. A pipe may be several pixels thick
    // after PDF rasterization. Its two ends must start and stop on the same
    // rows. A wide status plate, displaced ends or a single stub cannot join.
    let limit = h / 16;
    let ends = |left: bool, y: u32| {
        let origin = if left { l } else { r - limit };
        let last = origin + limit;
        let start = (origin..=last).find(|&xx| amber(xx, y))?;
        let stop = (start..=last).take_while(|&xx| amber(xx, y)).last()?;
        if start < 2 || stop + 2 >= image.width() || amber(stop + 1, y) {
            return None;
        }
        Some((start, stop))
    };
    let bridge = |x: u32, y: u32| {
        let left = x - l <= limit;
        if !left && r - x > limit || !amber(x, y) {
            return None;
        }
        let (start, stop) = ends(left, y)?;
        let p = image.get_pixel(start - 1, y).0;
        if x > stop || p[0] >= 172 || p != [p[0]; 3] {
            return None;
        }
        let witness = |yy| {
            let (a, z) = ends(left, yy)?;
            let matches = |xx| image.get_pixel(xx, yy).0 == p;
            match (matches(a - 1), matches(z + 1)) {
                (true, true) if matches(a - 2) && matches(z + 2) => Some(true),
                (false, false) => Some(false),
                _ => None,
            }
        };
        if !witness(y)? {
            return None;
        }
        let mut thickness = 1;
        for step in [-1, 1] {
            let mut yy = y;
            loop {
                yy = yy.checked_add_signed(step)?;
                if yy <= t || yy >= b {
                    return None;
                }
                if !witness(yy)? {
                    break;
                }
                thickness += 1;
                if thickness > limit {
                    return None;
                }
            }
        }
        Some(p[0])
    };
    let mut repairs = Vec::new();
    for (x, y) in rim.into_iter().chain(strip) {
        let tone = bridge(x, y).unwrap_or(192);
        repairs.push((x, y, tone));
    }
    for (x, y, tone) in repairs {
        image.put_pixel(x, y, Rgb([tone; 3]));
    }
}

pub(super) fn pump_halos(
    source: &RgbImage,
    image: &mut RgbImage,
    mask: &image::GrayImage,
    page: &Page,
) {
    for tag in &page.regions {
        if tag.kind == Kind::Tag
            && crate::domain_profile::PumpContext::AmberBorder.matches(tag.text.trim())
        {
            if let Some(rect) = tag.rect.clipped_local(page.crop) {
                pump_halo(
                    source,
                    image,
                    mask,
                    rect.to_pixel_rect(image.width(), image.height()),
                );
            }
        }
    }
}

pub(super) fn normalize(source: &RgbImage, image: &mut RgbImage, mask: &image::GrayImage) {
    normalize_plates(source, image, mask);
    invalid_reading(image, mask);
    subpixels(image, mask);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pump_halo_requires_closed_rim_cleared_command_and_no_protected_pixels() {
        let tag = (65, 20, 165, 35);
        let mut source = RgbImage::from_pixel(220, 150, Rgb([192; 3]));
        for x in 40..210 {
            source.put_pixel(x, 65, Rgb([95; 3]));
        }
        for x in 60..84 {
            for y in 85..105 {
                source.put_pixel(x, y, Rgb([255, 0, 0]));
            }
        }
        for x in 80..180 {
            for y in 40..120 {
                if !(82..178).contains(&x) || !(42..118).contains(&y) {
                    source.put_pixel(x, y, Rgb([255, 198, 39]));
                }
            }
        }
        let mut out = source.clone();
        for x in 60..80 {
            for y in 85..105 {
                out.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        out.put_pixel(71, 93, Rgb([0; 3]));
        for gray in [64, 94, 95, 96] {
            for gap in [false, true] {
                let mut src = source.clone();
                let mut result = out.clone();
                for x in 40..210 {
                    if (80..82).contains(&x) || (178..180).contains(&x) {
                        continue;
                    }
                    let p = Rgb([if gap && x == 82 { 192 } else { gray }; 3]);
                    src.put_pixel(x, 65, p);
                    result.put_pixel(x, 65, p);
                }
                pump_halo(&src, &mut result, &image::GrayImage::new(220, 150), tag);
                for x in 80..82 {
                    assert_eq!(result.get_pixel(x, 65).0, [if gap { 192 } else { gray }; 3]);
                }
                assert_eq!(result.get_pixel(178, 65).0, [gray; 3]);
            }
        }
        for (width, offset, connected) in [(3, 0, true), (5, 0, true), (6, 0, false), (3, 1, false)]
        {
            let mut src = source.clone();
            let mut result = out.clone();
            for im in [&mut src, &mut result] {
                for x in 50..120 {
                    if (80..82).contains(&x) {
                        continue;
                    }
                    let start = if x < 80 { 65 } else { 65 + offset };
                    for y in 65..73 {
                        let g = if (start..start + width).contains(&y) {
                            94
                        } else {
                            192
                        };
                        im.put_pixel(x, y, Rgb([g; 3]));
                    }
                }
            }
            pump_halo(&src, &mut result, &image::GrayImage::new(220, 150), tag);
            for x in 80..82 {
                for y in 65..65 + width {
                    assert_eq!(
                        result.get_pixel(x, y).0,
                        [if connected { 94 } else { 192 }; 3]
                    );
                }
            }
        }
        for case in 0..5 {
            let mut src = source.clone();
            let mut result = out.clone();
            let mut mask = image::GrayImage::new(220, 150);
            match case {
                1 => mask.put_pixel(80, 60, image::Luma([255])),
                2 => result = source.clone(),
                3 => {
                    for x in 80..180 {
                        src.put_pixel(x, 40, Rgb([192; 3]));
                    }
                }
                4 => {
                    src.put_pixel(140, 80, Rgb([255, 198, 39]));
                    result.put_pixel(140, 80, Rgb([255, 198, 39]));
                }
                _ => {}
            }
            let before = result.clone();
            pump_halo(&src, &mut result, &mask, tag);
            if case != 0 {
                assert_eq!(result, before);
                continue;
            }
            for (x, y, p) in before.enumerate_pixels() {
                let expected = if p[0] != 255 {
                    *p
                } else if y == 65 {
                    Rgb([95; 3])
                } else {
                    Rgb([192; 3])
                };
                assert_eq!(*result.get_pixel(x, y), expected);
            }
        }
    }

    #[test]
    fn lower_curve_keeps_luma_mask_frame_and_colored_line() {
        let mut src = RgbImage::from_pixel(125, 55, Rgb([210; 3]));
        for x in 5..120 {
            src.put_pixel(x, 4, Rgb([0; 3]));
            src.put_pixel(x, 50, Rgb([0; 3]));
        }
        for y in 4..51 {
            src.put_pixel(5, y, Rgb([0; 3]));
            src.put_pixel(119, y, Rgb([0; 3]));
        }
        for x in [24, 49, 74, 99] {
            for j in 19..23 {
                for i in x - 3..x {
                    src.put_pixel(i, j, Rgb([0, 84, 150]));
                }
                for i in x..x + 4 {
                    src.put_pixel(i, j, Rgb([150, 84, 84]));
                }
                for i in x + 4..x + 8 {
                    src.put_pixel(i, j, Rgb([150, 210, 210]));
                }
            }
            if x != 74 {
                for i in x..x + 4 {
                    src.put_pixel(i, 23, Rgb([0; 3]));
                }
            }
        }
        for i in 87..109 {
            src.put_pixel(i, 22, Rgb([150, 84, 84]));
        }
        let mut mask = image::GrayImage::new(125, 55);
        for y in 19..23 {
            for x in 49..53 {
                mask.put_pixel(x, y, image::Luma([255]));
            }
        }
        let mut after = src.clone();
        subpixels(&mut after, &mask);
        for j in 19..23 {
            for i in 24..28 {
                assert_eq!(after.get_pixel(i, j).0, [98; 3]);
            }
            for i in (49..53).chain(74..78) {
                assert_eq!(after.get_pixel(i, j), src.get_pixel(i, j));
            }
        }
        for i in 87..109 {
            assert_eq!(after.get_pixel(i, 22), src.get_pixel(i, 22));
        }
        for (x, y, p) in src.enumerate_pixels() {
            if p.0 == [0; 3] {
                assert_eq!(after.get_pixel(x, y), p);
            }
        }
    }

    #[test]
    #[ignore = "Requires a private pre-annunciator stage and its old audit"]
    fn native_lower_curve_preserves_source_luminance_and_black_ink() {
        let dir = std::path::PathBuf::from(std::env::var_os("HMI_TEST_SUBPIXEL_CASE").unwrap());
        let read = |name: &str| image::open(dir.join(name)).unwrap().to_rgb8();
        let src = read("stage-before-annunciators.png");
        let previous = read("stage-neutral-fill-v12.png");
        let (w, h) = src.dimensions();
        let mut output = src.clone();
        subpixels(&mut output, &image::GrayImage::new(w, h));
        let mut neutralized = 0usize;
        for (x, y, p) in src.enumerate_pixels() {
            if p.0 == [0; 3] {
                assert_eq!(output.get_pixel(x, y), p);
            }
            if lower_curve(&src, x, y, p.0) && crate::cv::is_red(previous.get_pixel(x, y).0) {
                assert_eq!(output.get_pixel(x, y).0, [luma(p.0); 3]);
                neutralized += 1;
            }
        }
        let q: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("quality.json")).unwrap()).unwrap();
        let expected = q["qa_gate"]["red_pixels"].as_u64().unwrap() as usize;
        assert!(expected > 0);
        assert_eq!(neutralized, expected);
        eprintln!("lower curve pixels={neutralized}");
    }
    #[test]
    fn reverse_letter_keeps_its_strokes_and_rejects_unmarked_or_protected_red() {
        let mut source = RgbImage::from_pixel(180, 70, Rgb([192; 3]));
        let mut mask = image::GrayImage::new(180, 70);
        for x in [12, 70, 128] {
            for i in x..x + 36 {
                for j in 12..56 {
                    let white = x != 70 && (x + 14..x + 22).contains(&i) && (21..48).contains(&j);
                    source.put_pixel(i, j, Rgb(if white { [255; 3] } else { [255, 0, 0] }));
                }
            }
        }
        mask.put_pixel(145, 31, image::Luma([255]));
        let mut image = source.clone();
        normalize(&source, &mut image, &mask);
        assert_eq!(image.get_pixel(13, 30).0, [221; 3]);
        assert_eq!(image.get_pixel(30, 30).0, [0; 3]);
        for x in 70..180 {
            for y in 0..70 {
                assert_eq!(image.get_pixel(x, y), source.get_pixel(x, y));
            }
        }
    }
    #[test]
    fn subpixel_edge_preserves_luma_and_a_continuous_colored_signal() {
        let mut image = RgbImage::from_pixel(90, 20, Rgb([221; 3]));
        for y in 0..20 {
            for x in 20..24 {
                image.put_pixel(x, y, Rgb([157, 86, 0]));
            }
            for x in 24..31 {
                image.put_pixel(x, y, Rgb([0; 3]));
            }
            for x in 44..80 {
                image.put_pixel(x, y, Rgb([157, 86, 0]));
            }
        }
        let mut mask = image::GrayImage::new(90, 20);
        mask.put_pixel(21, 12, image::Luma([255]));
        subpixels(&mut image, &mask);
        assert_eq!(image.get_pixel(21, 4).0, [luma([157, 86, 0]); 3]);
        for (x, y) in [(21, 12), (44, 3), (79, 19)] {
            assert_eq!(image.get_pixel(x, y).0, [157, 86, 0]);
        }
    }
}
