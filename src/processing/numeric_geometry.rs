//! Tighten oversized vertical numeric bounds to complete source glyphs. A
//! neighboring faceplate border must not be analyzed as part of the reading.
use super::*;

mod diagonal;
mod integer_signal;
pub(crate) use diagonal::crossed_nan;
mod repeated_digit;
mod valve_wedge;

fn digit_columns(readout: &crate::cv::readout::Readout, threshold: u8) -> usize {
    let w = readout.source.width() as usize;
    let mut spans = vec![None::<(usize, usize)>; w];
    for (i, &selected) in readout.selected.iter().enumerate() {
        if selected && luma(readout.source.get_pixel((i % w) as u32, (i / w) as u32).0) <= threshold
        {
            let span = spans[i % w].get_or_insert((i / w, i / w));
            span.0 = span.0.min(i / w);
            span.1 = span.1.max(i / w);
        }
    }
    let maximum = spans
        .iter()
        .flatten()
        .map(|&(a, b)| b - a + 1)
        .max()
        .unwrap_or(1);
    // Decimal points and signs are legitimate reading pixels, but cannot be
    // counted as an extra full-height digit when proving a crossing line.
    let columns: Vec<_> = spans
        .iter()
        .map(|s| s.is_some_and(|(a, b)| (b - a + 1) * 5 >= maximum * 2))
        .collect();
    columns
        .iter()
        .enumerate()
        .filter(|&(x, &on)| on && (x == 0 || !columns[x - 1]))
        .count()
}

// A signed single digit can be narrower than the height of its readout.
// Remove only the connected band between two complete, blank rows.
fn signed_digit_band(image: &RgbImage, rect: BoxN, text: &str) -> Option<BoxN> {
    let [b'-' | b'+', b'0'..=b'9'] = text.trim().as_bytes() else {
        return None;
    };
    let (w, h) = image.dimensions();
    let (x, t, r, b) = rect.to_pixel_rect(w, h);
    let height = b - t;
    if !(24..=140).contains(&height) || r - x > height || r - x < height / 3 {
        return None;
    }
    let blank = |j| (x..r).all(|i| image.get_pixel(i, j).0 == [221; 3]);
    let top = (t..t + height / 3).rfind(|&j| blank(j) && blank(j + 1))? + 2;
    let bottom = (t + height * 2 / 3..b).find(|&j| blank(j) && blank(j - 1))? - 1;
    if bottom - top < height * 2 / 5
        || bottom - top > height * 4 / 5
        || !(top..bottom).all(|j| (x..r).any(|i| image.get_pixel(i, j)[0] < 128))
    {
        return None;
    }
    let columns: Vec<_> = (x..r)
        .map(|i| {
            (top..bottom)
                .filter(|&j| image.get_pixel(i, j)[0] < 128)
                .count()
        })
        .collect();
    let groups = columns
        .split(|n| *n == 0)
        .filter(|g| !g.is_empty())
        .collect::<Vec<_>>();
    let [sign, digit] = groups.as_slice() else {
        return None;
    };
    if sign.len() < 3
        || digit.len() < 3
        || *sign.iter().max()? * 3 > (bottom - top) as usize
        || *digit.iter().max()? * 2 < (bottom - top) as usize
    {
        return None;
    }
    Some(BoxN {
        y: top as f32 / h as f32,
        h: (bottom - top) as f32 / h as f32,
        ..rect
    })
}

#[test]
fn signed_band_excludes_rails_and_requires_two_shapes() {
    let mut img = RgbImage::from_pixel(256, 256, image::Rgb([221; 3]));
    let rect = BoxN {
        x: 0.25,
        y: 0.25,
        w: 40. / 256.,
        h: 64. / 256.,
    };
    for i in 64..104 {
        for j in [64, 65, 120, 121] {
            img.put_pixel(i, j, image::Rgb([150; 3]));
        }
    }
    for j in 78..110 {
        for i in 92..99 {
            img.put_pixel(i, j, image::Rgb([0; 3]));
        }
    }
    assert!(signed_digit_band(&img, rect, "-1").is_none());
    for j in 92..96 {
        for i in 67..81 {
            img.put_pixel(i, j, image::Rgb([0; 3]));
        }
    }
    assert_eq!(
        signed_digit_band(&img, rect, "-1")
            .unwrap()
            .to_pixel_rect(256, 256),
        (64, 78, 104, 110)
    );
    assert!(signed_digit_band(&img, rect, "-12").is_none());
}

pub(super) fn refine(image: &RgbImage, page: &mut Page) {
    engineering_legend::refine(image, page);
    let canvas = dominant(image);
    let (w, h) = image.dimensions();
    for r in page
        .regions
        .iter_mut()
        .filter(|r| !r.manual && r.independently_confirmed && r.authorized_for_removal())
    {
        let rect = r.effective_numeric_rect();
        let (x0, y0, x1, y1) = rect.to_pixel_rect(w, h);
        if u64::from(x1 - x0) * u64::from(y1 - y0) > 256_000 {
            continue;
        }
        // Oversized OCR bounds can put most of their surrounding ring on the
        // canvas below the faceplate. Identify the actual field inside them.
        let field = dominant(&imageops::crop_imm(image, x0, y0, x1 - x0, y1 - y0).to_image());
        if luma(field) < 180 || px_sat(field) > 24 || color_dist(field, canvas) < 14. {
            continue;
        }
        if let Some(glyph) = signed_digit_band(image, rect, &r.text) {
            r.number_bbox = Some(glyph);
            continue;
        }
        let readout = crate::cv::readout::Readout::new(image, rect, field, None);
        let Some(bounds) = readout.bounds((w, h)) else {
            continue;
        };
        // Retain the original horizontal extent, including minus signs and
        // decimal points. Reject partial glyph groups and marginal changes.
        if bounds.w < rect.w * 0.85
            || bounds.h < rect.h * 0.4
            || bounds.h > rect.h * 0.9
            || bounds.y < rect.y
            || bounds.y + bounds.h > rect.y + rect.h
        {
            continue;
        }
        r.number_bbox = Some(BoxN {
            y: bounds.y,
            h: bounds.h,
            ..rect
        });
    }
    repeated_digit::refine(image, page);
    // Reprojecting a unit to a trimmed page can round its left
    // edge down onto the final all-black column of a sealed plate. Recover
    // only this fractional overlap. Never take a column containing ink.
    let (w, h) = image.dimensions();
    let mut borders = Vec::new();
    for r in &page.regions {
        if r.kind != Kind::Value
            || r.manual
            || !r.independently_confirmed
            || !r.authorized_for_removal()
        {
            continue;
        }
        let rect = r.effective_numeric_rect();
        if rect.valid() {
            if let Some((_, t, u, d)) = crate::ocr::inverse_fields::sealed_bounds(image, rect) {
                borders.push((t, u, d));
            }
        }
    }
    for r in &mut page.regions {
        if r.kind != Kind::Unit
            || r.manual
            || r.remove
            || !r.independently_confirmed
            || !(r.text.trim() == "%" || crate::numeric::is_known_unit(&r.text))
        {
            continue;
        }
        let local = r.rect;
        let x = local.x * w as f32;
        let (_, y, _, b) = local.to_pixel_rect(w, h);
        if let Some(&(_, u, _)) = borders.iter().find(|&&(t, u, d)| {
            (0.0..0.5).contains(&(u as f32 - x)) && (y + b).abs_diff(t + d) < (d - t) / 3
        }) {
            let left = (u as f32 + 0.01) / w as f32;
            if left > r.rect.x && left < r.rect.x + r.rect.w {
                r.rect.w -= left - r.rect.x;
                r.rect.x = left;
            }
        }
    }
}

/// A compact percentage can overlap the edge of a neighboring valve. Prove
/// every numeric glyph before treating a component that crosses both padded
/// flanks as structure. A clipped digit or a local speck cannot supply proof.
pub(super) fn canvas_contours(
    image: &RgbImage,
    page: &Page,
    region: &crate::model::Region,
) -> Vec<(u32, u32)> {
    let digits = region.text.trim();
    if digits.eq_ignore_ascii_case("NaN") {
        return diagonal::split(image, page, region).map_or_else(Vec::new, |s| s.contour);
    }
    if let Some(split) = integer_signal::split(image, page, region) {
        return split.wire;
    }
    if region.manual
        || !region.independently_confirmed
        || digits.is_empty()
        || digits.len() > 12
        || !digits
            .bytes()
            .all(|c| c.is_ascii_digit() || b".,+-".contains(&c))
        || crate::numeric::parse_numeric_reading(digits).is_none()
    {
        return Vec::new();
    }
    let Some(rect) = region.effective_numeric_rect().clipped_local(page.crop) else {
        return Vec::new();
    };
    let (w, h) = image.dimensions();
    let (x0, y0, x1, y1) = rect.to_pixel_rect(w, h);
    if !(8..=128).contains(&(y1 - y0)) || u64::from(x1 - x0) * u64::from(y1 - y0) > 65_536 {
        return Vec::new();
    }
    let units = page
        .regions
        .iter()
        .filter(|r| {
            r.kind == Kind::Unit && r.text.trim() == "%" && r.confidence.unwrap_or(0.) >= 0.85
        })
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .filter(|u| {
            u.x >= rect.x + rect.w - 1. / w as f32
                && u.x - rect.x - rect.w <= rect.h
                && (u.y + u.h * 0.5 - rect.y - rect.h * 0.5).abs() <= rect.h.max(u.h) * 0.5
        })
        .count();
    let side_instrument = page.regions.iter().any(|tag| {
        tag.kind == Kind::Tag
            && tag.confidence.unwrap_or(0.) >= 0.9
            && tag.rect.clipped_local(page.crop).is_some_and(|t| {
                t.x >= rect.x + rect.w
                    && (t.x - rect.x - rect.w) * w as f32 <= rect.h * h as f32 * 3.
                    && (t.y + t.h * 0.5 - rect.y - rect.h * 0.5).abs() <= rect.h * 0.6
            })
    });
    if units != 1 && !side_instrument {
        return Vec::new();
    }
    // The OCR box can straddle the bottom point of a valve and its
    // percentage. Register the proved wedge with the normal edge audit.
    // Every pixel of the numeric band still goes through residual QA.
    if units == 1 && region.confidence.unwrap_or_default() >= 0.98 {
        if let Some(points) = valve_wedge::prove(image, (x0, y0, x1, y1), digits) {
            return points;
        }
    }
    let canvas = dominant(image);
    let tone = crate::cv::Tone::for_region(image, rect);
    if luma(canvas) < 180 || color_dist(canvas, tone.canvas()) > 12. {
        return Vec::new();
    }
    let readout = crate::cv::readout::Readout::new(image, rect, canvas, None);
    if side_instrument {
        if let Some(spine) = side_signal_spine(image, rect, digits, &readout, canvas) {
            return spine.pixels;
        }
    }
    let (sw, sh) = (
        readout.source.width() as usize,
        readout.source.height() as usize,
    );
    let glyphs = digit_columns(&readout, luma(canvas).saturating_sub(80));
    if glyphs != digits.bytes().filter(|c| c.is_ascii_digit()).count() {
        return Vec::new();
    }
    let mut seen = vec![false; sw * sh];
    let mut fill = crate::cv::components::FloodFill::default();
    let mut points = Vec::new();
    for y in 0..sh {
        for x in 0..sw {
            if seen[y * sw + x] || !readout.static_ink[y * sw + x] {
                continue;
            }
            let cc = fill.take((sw, sh), (x, y), &mut seen, 1, |xx, yy, _, _| {
                readout.static_ink[yy * sw + xx]
            });
            let (a, b, c, d) = cc.bounds;
            let through = b == 0 && d + 1 == sh || a == 0 && c + 1 == sw;
            let overlap = cc.points.iter().any(|&(xx, yy)| {
                let (gx, gy) = (readout.origin.0 + xx as u32, readout.origin.1 + yy as u32);
                gx >= x0 && gx < x1 && gy >= y0 && gy < y1
            });
            if through && overlap {
                for (xx, yy) in cc.points {
                    let (gx, gy) = (readout.origin.0 + xx as u32, readout.origin.1 + yy as u32);
                    if gx < x0 || gx >= x1 || gy < y0 || gy >= y1 {
                        continue;
                    }
                    // Protect the invading outline and its immediate AA only;
                    // a connected gray valve fill must still become light.
                    let outline = (yy.saturating_sub(1)..=(yy + 1).min(sh - 1)).any(|y| {
                        (xx.saturating_sub(1)..=(xx + 1).min(sw - 1)).any(|x| {
                            readout.static_ink[y * sw + x]
                                && luma(readout.source.get_pixel(x as u32, y as u32).0) <= 80
                        })
                    });
                    if outline {
                        points.push((gx, gy));
                    }
                }
            }
        }
    }
    points
}

struct SideSignal {
    pixels: Vec<(u32, u32)>,
    fringe: u32,
}

/// A dashed signal can terminate at a field immediately below the reading.
/// Require a train already proved in the immutable source, two complete lead
/// dashes and two matching dashes through the reading. Keep the actual source
/// ink at intersections. Never paint a new dash or close an intentional gap.
fn overprinted_dashes(image: &RgbImage, rect: BoxN, canvas: [u8; 3]) -> Option<SideSignal> {
    let (a, b, c, d) = rect.to_pixel_rect(image.width(), image.height());
    let glyph = d - b;
    let source = signals::dashed_vertical(image, rect, &[]);
    let &(left, top) = source.first()?;
    let right = source.last()?.0;
    let width = right - left + 1;
    let ink = image.get_pixel(left, top).0;
    if left <= a
        || right + 1 >= c
        || width > glyph / 8
        || !(85..=145).contains(&luma(ink))
        || px_sat(ink) > 12
        || px_sat(canvas) > 12
    {
        return None;
    }
    let mut leads = Vec::new();
    let mut run = 0;
    for y in top..b {
        if (left..=right)
            .all(|x| source.binary_search(&(x, y)).is_ok() && image.get_pixel(x, y).0 == ink)
        {
            run += 1;
        } else if run > 0 {
            if run >= glyph / 4 {
                leads.push(run);
            }
            run = 0;
        }
    }
    let [.., prior, length] = leads.as_slice() else {
        return None;
    };
    if prior.abs_diff(*length) > 2 {
        return None;
    }
    let mut points = Vec::new();
    let mut spans = 0;
    let mut y = b;
    let gray = |y| {
        (left..=right)
            .all(|x| image.get_pixel(x, y).0 == ink && source.binary_search(&(x, y)).is_ok())
    };
    while y < d {
        if (left..=right).all(|x| image.get_pixel(x, y).0 == canvas) {
            y += 1;
            continue;
        }
        let start = y;
        while y < d && gray(y) {
            y += 1;
        }
        let cross = y;
        while y < d
            && (left - 1..=right + 1).all(|x| {
                let p = image.get_pixel(x, y).0;
                px_sat(p) <= 18 && luma(p) <= 80
            })
        {
            y += 1;
        }
        let end = y;
        while y < d && gray(y) {
            y += 1;
        }
        let anchor = width.max(3);
        if cross - start < anchor
            || y - end < anchor
            || !(1..=glyph / 8).contains(&(end - cross))
            || (y - start).abs_diff(*length) > 2
        {
            return None;
        }
        for j in start..y {
            for x in left..=right {
                points.push((x, j));
            }
        }
        spans += 1;
    }
    (spans >= 2).then_some(SideSignal {
        pixels: points,
        fringe: glyph.div_ceil(16).clamp(2, 4),
    })
}

/// A gray signal printed over a number can start its last three dashes
/// just above the OCR box and end on the next field. In this case the field
/// below cannot provide a full-height continuation. Require three complete,
/// identical-width source dashes, each reaching the box and both flanks
/// continuing outside it. Only the actual stroke becomes an audited edge.
fn through_dashes(image: &RgbImage, rect: BoxN, canvas: [u8; 3]) -> Option<SideSignal> {
    let (w, h) = image.dimensions();
    let (l, t, r, b) = rect.to_pixel_rect(w, h);
    let glyph = b - t;
    if !(12..=128).contains(&glyph) || r - l < glyph {
        return None;
    }
    let above = t.saturating_sub(glyph);
    let below = (b + glyph).min(h);
    for x in l + 1..r - 1 {
        let ink = image.get_pixel(x, t).0;
        if px_sat(ink) > 12
            || !(85..=145).contains(&luma(ink))
            || image.get_pixel(x - 1, t).0 == ink
            || image.get_pixel(x, b - 1).0 != ink
        {
            continue;
        }
        let mut right = x + 1;
        while right < r && image.get_pixel(right, t).0 == ink {
            right += 1;
        }
        if right >= r || right - x > glyph / 8 {
            continue;
        }
        let stroke = |y| (x..right).all(|i| image.get_pixel(i, y).0 == ink);
        let mut first = t;
        let mut end = b;
        while first > above && stroke(first - 1) {
            first -= 1;
        }
        while end < below && stroke(end) {
            end += 1;
        }
        if first == above
            || end == below
            || t - first < glyph / 8
            || end - b < glyph / 8
            || t - first + end - b < glyph / 2
        {
            continue;
        }
        let mut spans = Vec::new();
        let mut quiet = Vec::new();
        let mut y = first;
        while y < end && spans.len() < 3 {
            let start = y;
            while y < end
                && stroke(y)
                && image.get_pixel(x - 1, y).0 != ink
                && image.get_pixel(right, y).0 != ink
            {
                y += 1;
            }
            spans.push((start, y));
            if y == end {
                break;
            }
            let gap = y;
            while y < end && (x..right).all(|i| color_dist(image.get_pixel(i, y).0, canvas) <= 6.) {
                y += 1;
            }
            if y - gap < 2 || y - gap > glyph / 5 {
                break;
            }
            quiet.push(y - gap);
        }
        if y != end || spans.len() != 3 || quiet.len() != 2 || quiet[0].abs_diff(quiet[1]) > 1 {
            continue;
        }
        let length = spans[0].1 - spans[0].0;
        if !(glyph / 4..=glyph).contains(&length)
            || spans.iter().any(|&(a, b)| (b - a).abs_diff(length) > 2)
        {
            continue;
        }
        let pixels = spans
            .into_iter()
            .flat_map(|(a, z)| {
                (a.max(t)..z.min(b)).flat_map(move |j| (x..right).map(move |i| (i, j)))
            })
            .collect();
        return Some(SideSignal {
            pixels,
            fringe: glyph.div_ceil(16).clamp(2, 4),
        });
    }
    None
}

/// A gray signal can cross a black digit and connect it to the source line.
/// Prove all black glyphs separately, then protect only narrow columns whose
/// gray trajectory exists above and below the reading, never the whole digit.
fn side_signal_spine(
    image: &RgbImage,
    rect: BoxN,
    digits: &str,
    readout: &crate::cv::readout::Readout,
    canvas: [u8; 3],
) -> Option<SideSignal> {
    let (w, h) = image.dimensions();
    let (a, b, c, d) = rect.to_pixel_rect(w, h);
    let glyph = d - b;
    let mut contrast = readout.source.clone();
    for p in contrast.pixels_mut() {
        if luma(p.0) > 80 || px_sat(p.0) > 24 {
            *p = Rgb(canvas);
        }
    }
    let local = BoxN {
        x: (a - readout.origin.0) as f32 / contrast.width() as f32,
        y: (b - readout.origin.1) as f32 / contrast.height() as f32,
        w: (c - a) as f32 / contrast.width() as f32,
        h: glyph as f32 / contrast.height() as f32,
    };
    let strong = crate::cv::readout::Readout::new(&contrast, local, canvas, Some(glyph));
    let count = digit_columns(&strong, 80);
    if count != digits.bytes().filter(|c| c.is_ascii_digit()).count() {
        return None;
    }
    if count >= 3 && digits.contains(['.', ',']) {
        if let Some(spine) = through_dashes(image, rect, canvas) {
            return Some(spine);
        }
    }
    let top = b.saturating_sub(glyph);
    let bottom = (d + glyph).min(h);
    if b - top < glyph / 2 || bottom - d < glyph / 2 {
        return None;
    }
    let gray = |x, y| {
        let p = image.get_pixel(x, y).0;
        px_sat(p) <= 18 && (64..=160).contains(&luma(p)) && color_dist(p, canvas) >= 24.
    };
    let dark = |x, y| {
        let p = image.get_pixel(x, y).0;
        px_sat(p) <= 18 && luma(p) <= 160 && color_dist(p, canvas) >= 24.
    };
    let mut line = vec![false; (c - a) as usize];
    let mut black_line = vec![false; line.len()];
    for x in a..c {
        let index = (x - a) as usize;
        let gray_trajectory = (top..b).filter(|&y| gray(x, y)).count() * 3 >= (b - top) as usize
            && (d..bottom).filter(|&y| gray(x, y)).count() * 3 >= (bottom - d) as usize;
        // A black process line needs near-continuous proof on both flanks.
        // All numeric glyphs have already been proved independently above.
        black_line[index] = !gray_trajectory
            && (top..b).filter(|&y| dark(x, y)).count() * 10 >= (b - top) as usize * 9
            && (d..bottom).filter(|&y| dark(x, y)).count() * 10 >= (bottom - d) as usize * 9;
        line[index] = gray_trajectory || black_line[index];
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < line.len() {
        if !line[i] {
            i += 1;
            continue;
        }
        let start = i;
        while i < line.len() && line[i] {
            i += 1;
        }
        if i - start > (glyph as usize / 6).max(2) {
            continue;
        }
        // Do not protect the neighboring AA of a digit connected to a black
        // line: only columns with a proved trajectory are structural.
        let strict = black_line[start..i].iter().any(|&v| v);
        let range = if strict {
            start..i
        } else {
            start.saturating_sub(1)..(i + 1).min(line.len())
        };
        for y in b..d {
            for x in range.clone() {
                let x = a + x as u32;
                let p = image.get_pixel(x, y).0;
                if px_sat(p) <= 24 && color_dist(p, canvas) >= 8. {
                    out.push((x, y));
                }
            }
        }
    }
    if !out.is_empty() {
        return Some(SideSignal {
            pixels: out,
            fringe: 2,
        });
    }
    if count >= 3 && digits.contains(['.', ',']) {
        return overprinted_dashes(image, rect, canvas);
    }
    None
}

/// Recover the glyph pixels that a crossing gray signal joined to a static
/// component. The independent reading, right-hand instrument and complete
/// black glyph count must all be proved before any such pixels are returned.
pub(super) fn side_glyphs(
    image: &RgbImage,
    page: &Page,
    region: &crate::model::Region,
) -> Vec<(u32, u32)> {
    if region.text.trim().eq_ignore_ascii_case("NaN") {
        return diagonal::split(image, page, region).map_or_else(Vec::new, |s| s.glyphs);
    }
    if let Some(split) = integer_signal::split(image, page, region) {
        return split.ink;
    }
    let Some(rect) = region.effective_numeric_rect().clipped_local(page.crop) else {
        return Vec::new();
    };
    if let Some(fringe) = positions::clipped_digit_fringe(image, page, region, rect) {
        return fringe;
    }
    if !region.authorized_for_removal()
        || !region.independently_confirmed
        || !page.regions.iter().any(|tag| {
            tag.kind == Kind::Tag
                && tag.confidence.unwrap_or(0.) >= 0.9
                && tag.rect.clipped_local(page.crop).is_some_and(|t| {
                    t.x >= rect.x + rect.w
                        && (t.x - rect.x - rect.w) * image.width() as f32
                            <= rect.h * image.height() as f32 * 3.
                        && (t.y + t.h * 0.5 - rect.y - rect.h * 0.5).abs() <= rect.h * 0.6
                })
        })
    {
        return Vec::new();
    }
    let contour = canvas_contours(image, page, region);
    if contour.is_empty() {
        return Vec::new();
    }
    let canvas = dominant(image);
    let readout = crate::cv::readout::Readout::new(image, rect, canvas, None);
    let Some(spine) = side_signal_spine(image, rect, &region.text, &readout, canvas) else {
        return Vec::new();
    };
    let radius = spine.fringe;
    let (a, b, c, d) = rect.to_pixel_rect(image.width(), image.height());
    let mut out = Vec::new();
    for y in b..d {
        for x in a..c {
            let p = image.get_pixel(x, y).0;
            if px_sat(p) > 24 || color_dist(p, canvas) < 6. {
                continue;
            }
            let glyph = (y.saturating_sub(radius).max(b)..=(y + radius).min(d - 1)).any(|yy| {
                (x.saturating_sub(radius).max(a)..=(x + radius).min(c - 1))
                    .any(|xx| luma(image.get_pixel(xx, yy).0) <= 80)
            });
            if glyph {
                out.push((x, y));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn side_value_across_three_gray_dashes_keeps_the_source_signal_under_qa() {
        let mut source = RgbImage::from_pixel(512, 512, Rgb([192; 3]));
        let mut expected = source.clone();
        for (start, end) in [(170, 194), (200, 223), (229, 253)] {
            for y in start..end {
                for x in 242..245 {
                    source.put_pixel(x, y, Rgb([95; 3]));
                    expected.put_pixel(x, y, Rgb([95; 3]));
                }
            }
        }
        for y in 205..232 {
            for x in 158..164 {
                source.put_pixel(x, y, Rgb([0; 3]));
            }
            for left in [175, 196, 225, 248] {
                for x in left..left + 17 {
                    if !(208..229).contains(&y) || x < left + 4 || x >= left + 13 {
                        source.put_pixel(x, y, Rgb([0; 3]));
                    }
                }
            }
            if y >= 228 {
                for x in 216..219 {
                    source.put_pixel(x, y, Rgb([0; 3]));
                }
            }
        }
        let rect = BoxN {
            x: 148. / 512.,
            y: 192. / 512.,
            w: 123. / 512.,
            h: 52. / 512.,
        };
        let value = crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Value,
            text: "100.00".into(),
            rect,
            manual: false,
            remove: true,
            numeric_only: true,
            number_bbox: Some(rect),
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: true,
            review_choice: None,
        };
        let tag = crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Tag,
            text: "FI-1234-05".into(),
            rect: BoxN {
                x: 380. / 512.,
                y: 198. / 512.,
                w: 100. / 512.,
                h: 40. / 512.,
            },
            remove: false,
            removal_requested: false,
            numeric_only: false,
            number_bbox: None,
            ..value.clone()
        };
        let mut page = Page::new(
            0,
            "Side dashes".into(),
            crate::model::Source::Image("unused".into()),
        );
        page.regions = vec![value, tag];
        let contour = canvas_contours(&source, &page, &page.regions[0]);
        assert_eq!(contour.len(), 3 * (2 + 23 + 15));
        assert!(contour.contains(&(243, 216)) && !contour.contains(&(243, 224)));
        let settings = Settings {
            remove_values: true,
            remove_dynamic_status: false,
            trim_system_chrome: false,
            deskew: false,
            ..Settings::default()
        };
        let audit =
            |out: &RgbImage| validation::Audit::capture(&source, &page, &settings, 0).finish(out);
        let cleaned =
            super::super::clean(&DynamicImage::ImageRgb8(source.clone()), &page, &settings);
        assert_eq!(cleaned, expected);
        let qa = audit(&cleaned);
        assert_eq!(qa.remaining_values + qa.damaged_edges, 0);
        let mut broken = cleaned;
        broken.put_pixel(243, 216, Rgb([192; 3]));
        for y in 209..223 {
            broken.put_pixel(241, y, Rgb([0; 3]));
        }
        let qa = audit(&broken);
        assert!(qa.remaining_values > 0 && qa.damaged_edges > 0);
        let mut incomplete = source;
        incomplete.put_pixel(243, 216, Rgb([192; 3]));
        assert!(through_dashes(&incomplete, rect, [192; 3]).is_none());
    }

    #[test]
    fn a_side_reading_crossing_the_final_two_dashes_keeps_every_signal_pixel() {
        let mut source = RgbImage::from_pixel(512, 512, Rgb([192; 3]));
        for (start, end) in [(130, 157), (163, 190), (196, 223), (230, 256)] {
            for y in start..end {
                for x in 235..238 {
                    source.put_pixel(x, y, Rgb([95; 3]));
                }
            }
        }
        // A separate field interrupts the train immediately below the value.
        for x in 198..420 {
            for y in 263..320 {
                source.put_pixel(x, y, Rgb([if y < 266 { 150 } else { 221 }; 3]));
            }
        }
        for y in 210..240 {
            for x in 151..157 {
                source.put_pixel(x, y, Rgb([0; 3]));
            }
            if y >= 236 {
                for x in 218..222 {
                    source.put_pixel(x, y, Rgb([0; 3]));
                }
            }
            for left in [173, 196, 228, 251] {
                for x in left..left + 17 {
                    if !(213..236).contains(&y) || x < left + 4 || x >= left + 13 {
                        source.put_pixel(x, y, Rgb([0; 3]));
                    }
                }
            }
        }
        for y in 215..232 {
            for x in 245..249 {
                source.put_pixel(x, y, Rgb([126; 3]));
            }
        }
        let rect = BoxN {
            x: 144. / 512.,
            y: 192. / 512.,
            w: 130. / 512.,
            h: 64. / 512.,
        };
        let value = crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Value,
            text: "100.00".into(),
            rect,
            manual: false,
            remove: true,
            numeric_only: true,
            number_bbox: Some(rect),
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: true,
            review_choice: None,
        };
        let tag = crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Tag,
            text: "PI-1001-12".into(),
            rect: BoxN {
                x: 392. / 512.,
                y: 202. / 512.,
                w: 100. / 512.,
                h: 40. / 512.,
            },
            remove: false,
            removal_requested: false,
            numeric_only: false,
            number_bbox: None,
            ..value.clone()
        };
        let mut page = Page::new(
            0,
            "side reading".into(),
            crate::model::Source::Image("unused".into()),
        );
        page.regions = vec![value, tag];
        let settings = Settings {
            remove_values: true,
            remove_dynamic_status: false,
            trim_system_chrome: false,
            deskew: false,
            ..Settings::default()
        };
        let contour = canvas_contours(&source, &page, &page.regions[0]);
        assert_eq!(contour.len(), 3 * (27 + 26));
        assert!(contour.contains(&(236, 211)) && !contour.contains(&(236, 225)));
        let clean = super::super::clean(&DynamicImage::ImageRgb8(source.clone()), &page, &settings);
        for (x, y, pixel) in source.enumerate_pixels() {
            if (144..274).contains(&x) && (192..256).contains(&y) && !(235..238).contains(&x) {
                assert_eq!(clean.get_pixel(x, y).0, [192; 3], "ink at {x},{y}");
            } else {
                assert_eq!(clean.get_pixel(x, y), pixel, "structure at {x},{y}");
            }
        }
        let audit = |after: &RgbImage| {
            validation::Audit::capture(&source, &page, &settings, 0).finish(after)
        };
        let qa = audit(&clean);
        assert_eq!(qa.remaining_values + qa.damaged_edges, 0);
        let mut failed = clean;
        failed.put_pixel(236, 211, Rgb([192; 3]));
        for y in 213..231 {
            failed.put_pixel(252, y, Rgb([0; 3]));
        }
        let qa = audit(&failed);
        assert!(qa.remaining_values > 0 && qa.damaged_edges > 0);
        let mut broken = source.clone();
        broken.put_pixel(236, 211, Rgb([192; 3]));
        assert!(overprinted_dashes(&broken, rect, [192; 3]).is_none());
        for y in 130..157 {
            for x in 235..238 {
                source.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        assert!(overprinted_dashes(&source, rect, [192; 3]).is_none());
    }
    #[test]
    fn a_black_process_line_is_not_numeric_ink_and_cannot_hide_a_real_residue() {
        use imageproc::drawing::draw_text_mut;
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        let mut source = RgbImage::from_pixel(400, 220, Rgb([192; 3]));
        draw_text_mut(&mut source, Rgb([0; 3]), 90, 80, 30., &font, "450.00");
        let glyphs: Vec<_> = source
            .enumerate_pixels()
            .filter(|(_, _, p)| luma(p.0) < 50)
            .map(|(x, y, _)| (x, y))
            .collect();
        let left = glyphs.iter().map(|p| p.0).min().unwrap();
        let top = glyphs.iter().map(|p| p.1).min().unwrap() - 2;
        let right = glyphs.iter().map(|p| p.0).max().unwrap() + 3;
        let bottom = glyphs.iter().map(|p| p.1).max().unwrap() + 3;
        let spine = left - 4;
        for y in 0..220 {
            for x in spine..spine + 3 {
                source.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        let bridge_y = glyphs.iter().find(|p| p.0 == left).unwrap().1;
        source.put_pixel(left - 1, bridge_y, Rgb([130; 3]));
        let rect = BoxN {
            x: (spine - 1) as f32 / 400.,
            y: top as f32 / 220.,
            w: (right - spine + 1) as f32 / 400.,
            h: (bottom - top) as f32 / 220.,
        };
        let value = crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Value,
            text: "450.00".into(),
            rect,
            manual: false,
            remove: true,
            numeric_only: true,
            number_bbox: Some(rect),
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: true,
            review_choice: None,
        };
        let tag = crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Tag,
            text: "PI-1001-12".into(),
            rect: BoxN {
                x: (right + 20) as f32 / 400.,
                w: 80. / 400.,
                ..rect
            },
            remove: false,
            removal_requested: false,
            numeric_only: false,
            number_bbox: None,
            ..value.clone()
        };
        let mut page = Page::new(
            0,
            "black signal".into(),
            crate::model::Source::Image("unused".into()),
        );
        page.regions = vec![value, tag];
        let settings = Settings {
            remove_dynamic_status: false,
            trim_system_chrome: false,
            deskew: false,
            ..Settings::default()
        };
        let contours = canvas_contours(&source, &page, &page.regions[0]);
        assert!(contours.contains(&(spine + 1, top + 1)));
        assert!(
            !contours.contains(&(left - 1, bridge_y)),
            "A glyph fringe must not become a protected signal"
        );
        let clean = super::super::clean(&DynamicImage::ImageRgb8(source.clone()), &page, &settings);
        let report = validation::Audit::capture(&source, &page, &settings, 0).finish(&clean);
        assert_eq!(report.remaining_values + report.damaged_edges, 0);
        assert_eq!(clean.get_pixel(left - 1, bridge_y).0, [192; 3]);
        for y in 0..220 {
            for x in spine..spine + 3 {
                assert_eq!(clean.get_pixel(x, y), source.get_pixel(x, y));
            }
        }
        let mut dirty = clean.clone();
        for &(x, y) in glyphs.iter().filter(|&&(x, _)| x > right - 18) {
            dirty.put_pixel(x, y, *source.get_pixel(x, y));
        }
        assert_eq!(
            validation::Audit::capture(&source, &page, &settings, 0)
                .finish(&dirty)
                .remaining_values,
            1
        );
        let mut damaged = clean;
        damaged.put_pixel(spine + 1, top + 1, Rgb([192; 3]));
        assert!(
            validation::Audit::capture(&source, &page, &settings, 0)
                .finish(&damaged)
                .damaged_edges
                > 0
        );
        let mut partial = page.regions[0].clone();
        partial.number_bbox = Some(BoxN {
            x: (left + 7) as f32 / 400.,
            w: (right - left - 7) as f32 / 400.,
            ..rect
        });
        assert!(canvas_contours(&source, &page, &partial).is_empty());
    }
    #[test]
    fn a_gray_signal_crossing_a_decimal_protects_only_its_spine_and_keeps_numeric_qa() {
        use imageproc::drawing::{draw_text_mut, text_size};
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        let mut source = RgbImage::from_pixel(400, 220, Rgb([192; 3]));
        let width = text_size(30., &font, "450.00").0;
        let signal = 90 + width - 9;
        for y in 0..220 {
            source.put_pixel(signal, y, Rgb([100; 3]));
        }
        draw_text_mut(&mut source, Rgb([0; 3]), 90, 80, 30., &font, "450.00");
        let points: Vec<_> = source
            .enumerate_pixels()
            .filter(|(_, _, p)| luma(p.0) < 50)
            .map(|(x, y, _)| (x, y))
            .collect();
        let (a, b, c, d) = (
            points.iter().map(|p| p.0).min().unwrap() - 2,
            points.iter().map(|p| p.1).min().unwrap() - 2,
            points.iter().map(|p| p.0).max().unwrap() + 3,
            points.iter().map(|p| p.1).max().unwrap() + 3,
        );
        let rect = BoxN {
            x: a as f32 / 400.,
            y: b as f32 / 220.,
            w: (c - a) as f32 / 400.,
            h: (d - b) as f32 / 220.,
        };
        let value = crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Value,
            text: "450.00".into(),
            rect,
            manual: false,
            remove: true,
            numeric_only: true,
            number_bbox: Some(rect),
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: true,
            review_choice: None,
        };
        let mut tag = value.clone();
        tag.uid = crate::model::new_region_id();
        tag.kind = Kind::Tag;
        tag.text = "PI-1001-12".into();
        tag.remove = false;
        tag.numeric_only = false;
        tag.number_bbox = None;
        tag.rect = BoxN {
            x: (c + 20) as f32 / 400.,
            y: rect.y,
            w: 80. / 400.,
            h: rect.h,
        };
        let mut p = Page::new(
            0,
            "decimal with signal".into(),
            crate::model::Source::Image("unused".into()),
        );
        p.regions = vec![value, tag];
        let contour = canvas_contours(&source, &p, &p.regions[0]);
        assert!(contour.iter().any(|&(x, _)| x == signal));
        assert!(contour.iter().all(|&(x, _)| x.abs_diff(signal) <= 2));
        let settings = Settings {
            remove_values: true,
            remove_dynamic_status: false,
            trim_system_chrome: false,
            deskew: false,
            ..Settings::default()
        };
        let clean = super::super::clean(&DynamicImage::ImageRgb8(source.clone()), &p, &settings);
        let report = validation::Audit::capture(&source, &p, &settings, 0).finish(&clean);
        assert_eq!(report.remaining_values + report.damaged_edges, 0);
        let mut dirty = clean.clone();
        for &(x, y) in points
            .iter()
            .filter(|&&(x, _)| x < signal.saturating_sub(10))
        {
            dirty.put_pixel(x, y, *source.get_pixel(x, y));
        }
        assert!(
            validation::Audit::capture(&source, &p, &settings, 0)
                .finish(&dirty)
                .remaining_values
                > 0
        );
    }

    #[test]
    fn a_proven_valve_edge_is_audited_as_structure_but_a_remaining_digit_still_blocks() {
        use imageproc::drawing::{draw_hollow_circle_mut, draw_line_segment_mut, draw_text_mut};
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        let mut image = RgbImage::from_pixel(320, 180, Rgb([192; 3]));
        draw_hollow_circle_mut(&mut image, (82, 89), 20, Rgb([20; 3]));
        for (a, b) in [
            ((62., 55.), (102., 55.)),
            ((62., 55.), (82., 89.)),
            ((102., 55.), (82., 89.)),
            ((62., 123.), (102., 123.)),
            ((62., 123.), (82., 89.)),
            ((102., 123.), (82., 89.)),
        ] {
            draw_line_segment_mut(&mut image, a, b, Rgb([20; 3]));
        }
        draw_text_mut(&mut image, Rgb([20; 3]), 103, 73, 32., &font, "100");
        draw_text_mut(&mut image, Rgb([20; 3]), 157, 73, 32., &font, "%");
        let mut page = Page::new(
            0,
            "canvas percentage".into(),
            crate::model::Source::Image("unused".into()),
        );
        let rect = BoxN {
            x: 100. / 320.,
            y: 78. / 180.,
            w: 54. / 320.,
            h: 32. / 180.,
        };
        let region = crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Value,
            text: "100".into(),
            rect,
            manual: false,
            remove: true,
            numeric_only: true,
            number_bbox: Some(rect),
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: true,
            review_choice: None,
        };
        page.regions.push(region.clone());
        page.regions.push(crate::model::Region {
            kind: Kind::Unit,
            text: "%".into(),
            rect: BoxN {
                x: 157. / 320.,
                w: 25. / 320.,
                ..rect
            },
            remove: false,
            numeric_only: false,
            number_bbox: None,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            ..region
        });
        let contours = canvas_contours(&image, &page, &page.regions[0]);
        assert!(
            contours.contains(&(102, 89)),
            "The source valve invades the OCR box"
        );
        let dirty =
            validation::Audit::capture(&image, &page, &Settings::default(), 0).finish(&image);
        assert_eq!(dirty.remaining_values, 1, "Real numbers must still block");
        let mut clipped = page.regions[0].clone();
        clipped.number_bbox = Some(BoxN {
            x: 109. / 320.,
            w: 45. / 320.,
            ..rect
        });
        assert!(
            canvas_contours(&image, &page, &clipped).is_empty(),
            "Clipped text cannot prove structure"
        );
        let rendered = clean_with_geometry(
            &DynamicImage::ImageRgb8(image.clone()),
            &page,
            &Settings::default(),
            None,
        );
        assert_eq!(rendered.cleanup_validation.remaining_values, 0);
        assert_eq!(rendered.cleanup_validation.damaged_edges, 0);
        for &(x, y) in &contours {
            assert_eq!(rendered.image.get_pixel(x, y), image.get_pixel(x, y));
        }
        let mut residue = rendered.image;
        for y in 78..110 {
            for x in 131..145 {
                residue.put_pixel(x, y, *image.get_pixel(x, y));
            }
        }
        let dirty =
            validation::Audit::capture(&image, &page, &Settings::default(), 0).finish(&residue);
        assert_eq!(
            dirty.remaining_values, 1,
            "Restoring a real zero must block export"
        );
    }
    #[test]
    fn oversized_timer_bounds_exclude_the_closed_frame_without_waiving_numeric_residue() {
        use imageproc::drawing::{draw_text_mut, text_size};
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        let mut image = RgbImage::from_pixel(500, 240, Rgb([192; 3]));
        for y in 70..147 {
            for x in 90..245 {
                let border = !(74..141).contains(&y) || !(94..241).contains(&x);
                image.put_pixel(x, y, Rgb([if border { 95 } else { 221 }; 3]));
            }
        }
        draw_text_mut(&mut image, Rgb([20; 3]), 111, 80, 64., &font, "300");
        let mut page = Page::new(
            0,
            "timer".into(),
            crate::model::Source::Image("unused".into()),
        );
        let (width, _) = text_size(64., &font, "300");
        let rect = BoxN {
            x: 110. / 500.,
            y: 77. / 240.,
            w: (width + 4) as f32 / 500.,
            h: 70. / 240.,
        };
        page.regions.push(crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Value,
            text: "300".into(),
            rect,
            number_bbox: Some(rect),
            manual: false,
            remove: true,
            numeric_only: true,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: true,
            review_choice: None,
        });
        refine(&image, &mut page);
        let refined = page.regions[0].number_bbox.unwrap();
        assert!(refined.h < rect.h, "original={rect:?}, refined={refined:?}");
        let (before_x0, _, before_x1, _) = rect.to_pixel_rect(500, 240);
        let (after_x0, _, after_x1, _) = refined.to_pixel_rect(500, 240);
        assert_eq!(
            (after_x0, after_x1),
            (before_x0, before_x1),
            "Horizontal source pixels must remain identical"
        );
        let still_dirty =
            validation::Audit::capture(&image, &page, &Settings::default(), 0).finish(&image);
        assert_eq!(
            still_dirty.remaining_values, 1,
            "Actual digits remain blocking"
        );
        let original = DynamicImage::ImageRgb8(image.clone());
        let rendered = clean_with_geometry(&original, &page, &Settings::default(), None);
        assert_eq!(rendered.cleanup_validation.remaining_values, 0);
        for x in 90..245 {
            for y in [70, 71, 141, 142, 146] {
                assert_eq!(
                    rendered.image.get_pixel(x, y),
                    image.get_pixel(x, y),
                    "frame {x},{y}"
                );
            }
        }
    }
}
