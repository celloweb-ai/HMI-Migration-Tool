//! Fallback for ambiguous absolute dark-pixel counts. Do not change render
//! decisions, discard occurrences, or overrule a finding from the primary QA.
use super::*;
use crate::experion_theme::OccurrenceEvidence;
use OccurrenceResult::{Cleared, Preserved};

type Decision = (OccurrenceResult, OccurrenceEvidence);
type Bounds = (u32, u32, u32, u32);

fn proof(
    result: OccurrenceResult,
    method: &'static str,
    samples: usize,
    matched: usize,
) -> Decision {
    (
        result,
        OccurrenceEvidence {
            method,
            samples,
            matched,
        },
    )
}

pub(super) fn verify(
    before: &RgbImage,
    after: &RgbImage,
    rect: BoxN,
    kind: Kind,
    region: &Region,
    navigation: Option<BoxN>,
) -> Option<Decision> {
    let (w, h) = before.dimensions();
    if after.dimensions() != (w, h) {
        return None;
    }
    let [x, y, r, b] = [
        rect.x * w as f32,
        rect.y * h as f32,
        (rect.x + rect.w) * w as f32,
        (rect.y + rect.h) * h as f32,
    ]
    .map(|v| v.round() as u32);
    if r > w || b > h || r <= x || b <= y || u64::from(b - y) * u64::from(r - x) > 16384 {
        return None;
    }
    let (dx, dy) = ((r - x) / 10, (b - y) / 8);
    let width = (r - x - 2 * dx) as usize;
    let mut pixels = Vec::new();
    let mut icons = 0;
    let mut color = 0;
    for j in y + dy..b - dy {
        for i in x + dx..r - dx {
            let p = before.get_pixel(i, j).0;
            pixels.push((luma(p), after.get_pixel(i, j)[0]));
            icons += usize::from(
                p[0] >= 100 && p[2].saturating_sub(p[0]) >= 10 && p[1].saturating_sub(p[0]) >= 4,
            );
            color += usize::from(px_sat(p) > 30);
        }
    }
    let n = pixels.len();
    if n < 6 {
        if kind == Kind::Unit && !region.manual && !region.independently_confirmed {
            return unchanged_fragment(before, after, (x, y, r, b));
        }
        return None;
    }
    if kind != Kind::Unit {
        if kind == Kind::Value && restored_readout(before, after, (x, y, r, b)) {
            return Some(proof(Cleared, "restored_readout", n, n));
        }
        if kind == Kind::Value
            && !region.manual
            && region.numeric_only
            && region.independently_confirmed
            && region.confidence.unwrap_or_default() >= 0.90
        {
            if let Some(result) = restored_with_adjacent_ink(before, after, (x, y, r, b)) {
                return Some(result);
            }
            if let Some(result) = faint_readout(before, after, (x, y, r, b)) {
                return Some(result);
            }
        }
        return cleared_field(&pixels, width, before, after, (x, y, r, b));
    }
    if matches!(region.text.trim(), "A" | "V") && !region.manual {
        if let Some(proof) = centered_tile(before, after, (x, y, r, b)) {
            return Some(proof);
        }
        if region.text.trim() == "A" && region.confidence.unwrap_or_default() >= 0.95 {
            if let Some(proof) = clipped_command_a(before, after, rect, (x, y, r, b)) {
                return Some(proof);
            }
        }
    }
    // Tone conversion can remove colour while leaving a faint or tightly
    // cropped mark exactly unchanged. Empty backgrounds are not evidence.
    let (min, max) = range(pixels.iter().map(|p| p.0));
    if max - min >= 32 && pixels.iter().all(|&(a, b)| a == b) {
        return Some(proof(Preserved, "identical_luminance", n, n));
    }
    if !region.manual
        && !region.independently_confirmed
        && navigation.is_some_and(|nav| coverage(region.rect, nav) > 0.98)
        && icons * 10 >= n
        && min > 145
        && pixels.iter().all(|&(_, v)| v >= 170)
        && pixels.iter().all(|p| p.1 == pixels[0].1)
    {
        // Station pagination occasionally reads as A, V or %. The bounds
        // come from the actual guarded toolbar erase, never page coordinates.
        return Some(proof(Cleared, "station_navigation", n, icons));
    }
    // Valve percentages can be read a second time as an extremely narrow
    // sliver of the coloured rim. Look for the *actual* surviving glyph.
    if !region.manual && region.text.trim() == "%" && (b - y) >= 5 * (r - x) && color * 10 > n {
        return adjacent_percent(before, after, (x, y, r, b));
    }
    // White lettering on an active badge becomes black on light grey.
    // Check both polarities at the same positions. A flat patch cannot pass.
    let mut surface: Vec<u8> = pixels
        .iter()
        .filter_map(|&(a, b)| (a < 150).then_some(b))
        .collect();
    let dark = surface.len();
    if dark < 8 {
        return None;
    }
    let background = *surface.select_nth_unstable(dark / 2).1;
    let mut columns = vec![(0, 0); width];
    let mut bright = 0;
    let mut to_dark = 0;
    let mut to_light = 0;
    let mut visible = 0;
    for (i, &(a, b)) in pixels.iter().enumerate() {
        if a > 180 {
            bright += 1;
            to_dark += usize::from(b < 130);
            // Adjacent punctuation may retain its original polarity. A
            // missing stroke must not be hidden by the rest of the token.
            let present = usize::from(b < 130 || (b > 210 && b.saturating_sub(background) >= 20));
            visible += present;
            let column = &mut columns[i % width];
            column.0 += 1;
            column.1 += present;
        }
        if a < 150 {
            to_light += usize::from(b > 170);
        }
    }
    (bright >= 8
        && to_dark * 3 >= bright * 2
        && to_light * 2 >= dark
        && visible * 10 >= bright * 9
        && columns.iter().all(|&(n, k)| n < 3 || k * 2 >= n))
    .then(|| {
        proof(
            Preserved,
            "inverted_strokes",
            bright + dark,
            visible + to_light,
        )
    })
}

// At the output scale a short OCR fragment may have fewer than six samples.
// Prove pixel identity, not recognition of the letter. A flat field, an
// isolated speck or a surviving neighbour cannot stand in for the fragment.
fn unchanged_fragment(
    before: &RgbImage,
    after: &RgbImage,
    (x, y, r, b): Bounds,
) -> Option<Decision> {
    const RING: u32 = 2;
    if r - x < 2
        || b - y < 2
        || x < RING
        || y < RING
        || before.width() - r < RING
        || before.height() - b < RING
    {
        return None;
    }
    let (mut samples, mut dark, mut light, mut core) = (0, 0, 0, 0);
    for j in y - RING..b + RING {
        for i in x - RING..r + RING {
            let p = before.get_pixel(i, j);
            if p != after.get_pixel(i, j) || px_sat(p.0) != 0 {
                return None;
            }
            samples += 1;
            if p[0] < 128 {
                dark += 1;
                if (x..r).contains(&i) && (y..b).contains(&j) {
                    core += 1;
                }
            }
            light += usize::from(p[0] >= 170);
        }
    }
    (core >= 2 && dark >= 8 && light >= 8).then(|| {
        proof(
            OccurrenceResult::UnchangedFragment,
            "identical_fragment_and_context",
            samples,
            samples,
        )
    })
}

// Use relative contrast only after independent numeric recognition. Require
// multiple distinct strokes on both axes and a flat result across the WHOLE
// box, including margins. Neither an empty field nor a tone change suffices.
fn faint_readout(before: &RgbImage, after: &RgbImage, (x, y, r, b): Bounds) -> Option<Decision> {
    let (w, h) = ((r - x) as usize, (b - y) as usize);
    if w < 8 || h < 8 {
        return None;
    }
    let mut levels = Vec::with_capacity(w * h);
    let (mut min, mut max) = (u8::MAX, 0);
    for j in y..b {
        for i in x..r {
            let a = luma(before.get_pixel(i, j).0);
            let z = after.get_pixel(i, j)[0];
            min = min.min(z);
            max = max.max(z);
            if a < 145 || max - min > 4 {
                return None;
            }
            levels.push(a);
        }
    }
    let n = levels.len();
    let mut sorted = levels.clone();
    let bg = *sorted.select_nth_unstable(n / 2).1;
    if bg.abs_diff(min) > 5 || bg.abs_diff(max) > 5 {
        return None;
    }
    let ink = |i: usize| bg.saturating_sub(levels[i]) >= 18;
    let changed = (0..n).filter(|&i| ink(i)).count();
    if changed < 8 || changed * 50 < n || changed * 3 > n {
        return None;
    }
    let multiple = |start: usize, stride: usize, len: usize| {
        (1..len)
            .filter(|&k| ink(start + k * stride) && !ink(start + (k - 1) * stride))
            .take(2)
            .count()
            == 2
    };
    let rows = (0..h).filter(|j| multiple(j * w, 1, w)).take(2).count();
    let cols = (0..w).filter(|i| multiple(*i, w, h)).take(2).count();
    (rows == 2 && cols == 2).then(|| proof(Cleared, "faint_strokes_on_flat_field", n, changed))
}

// Single-letter equipment commands may be transcribed as electrical units.
// Verify the real inverted strokes and their negative space, irrespective of
// the transcription. Centering may shift the glyph a few rows within its tile.
fn centered_tile(before: &RgbImage, after: &RgbImage, (x, y, r, b): Bounds) -> Option<Decision> {
    let (w, h) = (r - x, b - y);
    if !(12..=80).contains(&w) || w.abs_diff(h) > w / 4 {
        return None;
    }
    let is_red = |[r, g, b]: [u8; 3]| r > 210 && g < 45 && b < 45;
    let is_gray = |p: [u8; 3]| p.iter().all(|v| (115..=149).contains(v));
    let mut red = 0;
    let mut gray = 0;
    let mut ink = Vec::new();
    let (mut left, mut top, mut right, mut bottom) = (r, b, x, y);
    for j in y..b {
        for i in x..r {
            let p = before.get_pixel(i, j).0;
            red += u32::from(is_red(p));
            gray += u32::from(is_gray(p));
            if p.iter().all(|&v| v >= 201) {
                ink.push((i, j));
                left = left.min(i);
                right = right.max(i);
                top = top.min(j);
                bottom = bottom.max(j);
            }
        }
    }
    if red.max(gray) * 2 < w * h
        || ink.len() < 15
        || left <= x
        || right + 1 >= r
        || top <= y
        || bottom >= b - 1
        || right - left < w / 3
        || bottom - top < h / 3
    {
        return None;
    }
    let mut surface = Vec::new();
    for j in top..=bottom {
        for i in left..=right {
            let p = before.get_pixel(i, j).0;
            let background = if red > gray { is_red(p) } else { is_gray(p) };
            if background {
                surface.push((i, j));
            }
        }
    }
    if surface.len() < ink.len() {
        return None;
    }
    for shift in 0..=(top - y).min(h / 5) {
        let dark = ink
            .iter()
            .filter(|&&(i, j)| after.get_pixel(i, j - shift)[0] < 146)
            .count();
        let light = surface
            .iter()
            .filter(|&&(i, j)| after.get_pixel(i, j - shift)[0] > 170)
            .count();
        if dark * 20 >= ink.len() * 19 && light * 5 >= surface.len() * 4 {
            return Some(proof(
                Preserved,
                "centered_command_strokes",
                ink.len() + surface.len(),
                dark + light,
            ));
        }
    }
    None
}

// A narrow OCR box can cut off the feet of a command A. Recover only the
// containing gray component and require a closed frame on that same plate.
// The frame and source ink determine one integer translation, with no search
// over neighboring pixels. A frame pixel cannot stand in for a stroke.
fn clipped_command_a(
    before: &RgbImage,
    after: &RgbImage,
    rect: BoxN,
    (x, y, r, b): Bounds,
) -> Option<Decision> {
    if !(8..=80).contains(&(r - x)) || !(10..=80).contains(&(b - y)) {
        return None;
    }
    let cell = crate::cv::mode_cell::gray_cell(before, rect)?;
    let (iw, ih) = before.dimensions();
    let (l, t, w, h) = (
        (cell.x * iw as f32).round() as u32,
        (cell.y * ih as f32).round() as u32,
        (cell.w * iw as f32).round() as u32,
        (cell.h * ih as f32).round() as u32,
    );
    if !(12..=80).contains(&w)
        || !(w..=w + w / 3).contains(&h)
        || l + w > iw
        || t + h > ih
        || x < l
        || y < t
        || r > l + w
        || b > t + h
    {
        return None;
    }
    let mut ink = Vec::new();
    let mut gray = Vec::new();
    let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
    let (mut fl, mut ft, mut fr, mut fb) = (w, h, 0, 0);
    for j in 0..h {
        for i in 0..w {
            let p = before.get_pixel(l + i, t + j).0;
            let q = after.get_pixel(l + i, t + j).0;
            // Downsampling can leave a darker fringe beside a white stroke.
            // Count that fringe as negative space, but require a gray rim.
            let rim = i == 0 || j == 0 || i + 1 == w || j + 1 == h;
            if px_sat(p) != 0
                || px_sat(q) != 0
                || p[0] < 110
                || (rim && !(115..=149).contains(&p[0]))
            {
                return None;
            }
            if p[0] <= 149 {
                gray.push((i, j));
            } else if p[0] >= 201 {
                ink.push((i, j));
                left = left.min(i);
                top = top.min(j);
                right = right.max(i + 1);
                bottom = bottom.max(j + 1);
            }
            if q[0] < 146 {
                fl = fl.min(i);
                ft = ft.min(j);
                fr = fr.max(i + 1);
                fb = fb.max(j + 1);
            }
        }
    }
    let side = fr.checked_sub(fl)?;
    let target = |i, j| after.get_pixel(l + i, t + j)[0];
    if side < w * 4 / 5
        || side != fb.checked_sub(ft)?
        || (fl + fr).abs_diff(w) > 1
        || (ft + fb).abs_diff(h) > 1
        || !(fl..fr).all(|i| target(i, ft) < 146 && target(i, fb - 1) < 146)
        || !(ft..fb).all(|j| target(fl, j) < 146 && target(fr - 1, j) < 146)
        || gray.len() * 2 < (w * h) as usize
        || ink.len() < 15
    {
        return None;
    }
    let inside = ink
        .iter()
        .filter(|&&(i, j)| (x..r).contains(&(l + i)) && (y..b).contains(&(t + j)))
        .count();
    let (gw, gh) = (right - left, bottom - top);
    if inside * 4 < ink.len() * 3 || gw < w / 3 || gh < h / 3 || gw.max(gh) + 2 > side {
        return None;
    }
    let a = fl + (side - gw) / 2;
    let c = ft + (side - gh) / 2;
    let shift = a.abs_diff(left) + c.abs_diff(top);
    if shift > (w / 8).min(3)
        || !ink
            .iter()
            .all(|&(i, j)| target(a + i - left, c + j - top) < 146)
    {
        return None;
    }
    gray.retain(|&(i, j)| (left..right).contains(&i) && (top..bottom).contains(&j));
    let mut light = 0;
    for &(i, j) in &gray {
        let tone = target(a + i - left, c + j - top);
        if tone < 85 {
            return None;
        }
        light += usize::from(tone > 170);
    }
    (gray.len() >= ink.len() && light * 5 >= gray.len() * 4).then(|| {
        proof(
            Preserved,
            "centered_command_strokes",
            ink.len() + gray.len(),
            ink.len() + light,
        )
    })
}

#[test]
fn cropped_a_proves_the_entire_letter_without_counting_the_frame_or_a_neighbor() {
    use image::Rgb;
    let rect = BoxN {
        x: 14. / 64.,
        y: 14. / 64.,
        w: 10. / 64.,
        h: 15. / 64.,
    };
    let bounds = (14, 14, 24, 29);
    let mut src = RgbImage::from_pixel(64, 64, Rgb([192; 3]));
    let mut out = src.clone();
    for j in 0..24 {
        for i in 0..20 {
            src.put_pixel(10 + i, 10 + j, Rgb([128; 3]));
            let edge = ((i == 1 || i == 18) && (3..21).contains(&j))
                || ((j == 3 || j == 20) && (1..19).contains(&i));
            out.put_pixel(10 + i, 10 + j, Rgb([if edge { 0 } else { 221 }; 3]));
        }
    }
    for j in 0..15 {
        let offset = j / 3;
        for i in 0..12 {
            if (4 - offset..6 - offset).contains(&i)
                || (6 + offset..8 + offset).contains(&i)
                || (j == 9 && (2..10).contains(&i))
            {
                src.put_pixel(13 + i, 15 + j, Rgb([221; 3]));
                out.put_pixel(14 + i, 14 + j, Rgb([0; 3]));
            }
        }
    }
    src.put_pixel(18, 21, Rgb([113; 3]));
    let check = |a: &RgbImage, b: &RgbImage| clipped_command_a(a, b, rect, bounds).is_some();
    assert!(check(&src, &out));
    // Missing foot outside the OCR box, filled counter, broken rim.
    for (x, y, tone) in [(25, 28, 221), (19, 20, 0), (11, 17, 221)] {
        let mut damaged = out.clone();
        damaged.put_pixel(x, y, Rgb([tone; 3]));
        assert!(!check(&src, &damaged));
    }
    let mut neighbor = RgbImage::from_pixel(64, 64, Rgb([221; 3]));
    image::imageops::replace(&mut neighbor, &out, 21, 0);
    assert!(!check(&src, &neighbor));
    src.put_pixel(10, 20, Rgb([221; 3]));
    assert!(!check(&src, &out));
}

#[test]
fn centered_command_requires_both_the_inverted_ink_and_the_open_center() {
    let mut a = RgbImage::from_pixel(20, 20, image::Rgb([255, 0, 0]));
    let mut b = RgbImage::from_pixel(20, 20, image::Rgb([221; 3]));
    for y in 5..18 {
        for x in 4..16 {
            if !(6..14).contains(&x) || y >= 16 {
                a.put_pixel(x, y, image::Rgb([255; 3]));
                b.put_pixel(x, y - 2, image::Rgb([0; 3]));
            }
        }
    }
    let rect = (0, 0, 20, 20);
    assert!(centered_tile(&a, &b, rect).is_some());
    for tone in [0, 221] {
        b.fill(tone);
        assert!(centered_tile(&a, &b, rect).is_none());
    }
}

fn range(data: impl Iterator<Item = u8>) -> (u8, u8) {
    data.fold((255, 0), |(min, max), v| (min.min(v), max.max(v)))
}

// The central sample omits the outer tenth on each side. A whole terminal
// digit can fit there. Only ignore a continuous outside wall and brief
// horizontal rail crossings, never an isolated vertical stroke.
fn margin_stroke(
    before: &RgbImage,
    after: &RgbImage,
    (x, y, r, b): Bounds,
    source_bg: u8,
    bg: u8,
) -> bool {
    let (width, height) = (r - x, b - y);
    let dy = height / 8;
    for right in [false, true] {
        let mut wall = true;
        let mut wall_columns = 0;
        let mut points = 0;
        let mut rows = vec![false; height as usize];
        for offset in 0..width / 10 {
            let i = if right { r - 1 - offset } else { x + offset };
            let retained = |j| {
                luma(before.get_pixel(i, j).0).abs_diff(source_bg) >= 40
                    && after.get_pixel(i, j)[0].abs_diff(bg) > 45
            };
            wall &= (y..b).filter(|&j| retained(j)).count() * 10 >= height as usize * 9;
            if wall {
                wall_columns += 1;
            } else {
                for j in y + dy..b - dy {
                    if retained(j) {
                        rows[(j - y) as usize] = true;
                        points += 1;
                    }
                }
            }
        }
        // A full-height rail can leave a few isolated antialiasing pixels.
        if rows.iter().filter(|&&seen| seen).count() >= 3 && (wall_columns == 0 || points >= 4) {
            return true;
        }
    }
    false
}

/// A reverse-video plate can cover the top rail itself. Verify both rails
/// outside the OCR span and the entire interior, not absolute black counts.
fn readout_rails(out: &RgbImage, (x, y, r, b): Bounds) -> Option<(u32, u32)> {
    let h = b - y;
    if !(18..=64).contains(&h)
        || r - x < h
        || x < 3
        || r + 2 >= out.width()
        || y < 4
        || b + 4 >= out.height()
    {
        return None;
    }
    let rail = |j| {
        let tone = out.get_pixel(x - 3, j)[0];
        (125..=180).contains(&tone)
            && (x - 3..r + 2).all(|i| out.get_pixel(i, j)[0].abs_diff(tone) <= 3)
    };
    let t = (y - 4..y + h / 4).rev().find(|&j| rail(j))?;
    let d = (b - h / 4..b + 4).find(|&j| rail(j))?;
    (d - t >= h * 2 / 3 && d - t <= h + 5).then_some((t, d))
}

fn restored_readout(src: &RgbImage, out: &RgbImage, bounds @ (x, _, r, _): Bounds) -> bool {
    let Some((t, d)) = readout_rails(out, bounds) else {
        return false;
    };
    let (mut dark, mut ink, mut total) = (0, 0, 0);
    for j in t + 1..d {
        for i in x..r {
            let v = out.get_pixel(i, j)[0];
            let next_to_rail = j <= t + 2 || j + 2 >= d;
            if v.abs_diff(221) > 6
                && !(next_to_rail && v >= 175 && v.abs_diff(out.get_pixel(x - 3, j)[0]) <= 3)
            {
                return false;
            }
            if j > t + 2 && j + 2 < d {
                let a = luma(src.get_pixel(i, j).0);
                dark += u32::from(a < 25);
                ink += u32::from(a > 115);
                total += 1;
            }
        }
    }
    dark * 2 > total && ink * 16 > total
}

// A padded OCR box can extend from a black reverse-video plate onto
// the first stroke of its dark-on-light unit. Locate the seam in the
// ORIGINAL only. Never search for a shorter rectangle that passes QA.
fn restored_with_adjacent_ink(
    src: &RgbImage,
    out: &RgbImage,
    bounds @ (x, y, r, b): Bounds,
) -> Option<Decision> {
    let (top, bottom) = readout_rails(out, bounds)?;
    let h = bottom - top;
    let end = r + h / 3;
    if h < 20 || r - x < 2 * h || end > out.width() {
        return None;
    }
    let first = top + 3;
    let last = bottom - 3;
    let source = |i, j| luma(src.get_pixel(i, j).0);
    let target = |i, j| out.get_pixel(i, j)[0];
    // Two uninterrupted black columns must precede a rising edge. The
    // first unit stroke can start *inside* the three resampled columns.
    // Require the full rise above and below it. A smaller rise is allowed
    // only where the original dark stroke continues outside the value box.
    let seam = (r - (r - x) / 10..=r - 3).find(|&i| {
        let rise = |j| source(i + 1, j).saturating_sub(source(i, j));
        let transition = if i + 3 == r { 25..=180 } else { 25..=150 };
        [first, last - 1]
            .iter()
            .all(|&j| rise(j) >= 60 && source(i + 1, j) >= 210 && source(i + 2, j) >= 210)
            && (first..last).all(|j| {
                source(i - 2, j) <= 16
                    && source(i - 1, j) <= 5
                    && transition.contains(&source(i, j))
                    && (rise(j) >= 60
                        || (i + 3 == r
                            && rise(j) > 0
                            && source(r - 1, j) < 110
                            && source(r, j) < 170))
            })
    })?;
    if !restored_readout(src, out, (x, y, seam - 1, b)) {
        return None;
    }

    let mut ink = 0;
    for j in top + 1..bottom {
        if j < first || j >= last {
            // A flat output beside a rail cannot prove that the tip of
            // the unit was absent. Inspect the source at the clipped
            // stem and require the continuation to be unchanged here too.
            if !(seam - 1..r).all(|i| target(i, j) == target(x, j))
                || (seam + 3 == r && source(r - 1, j) < 170)
                || (r..end).any(|i| src.get_pixel(i, j) != out.get_pixel(i, j))
            {
                return None;
            }
            continue;
        }
        // A light resampling halo may face the next stroke. No dark ink
        // is permitted in the last all-black source column after cleanup.
        if !(215..=230).contains(&target(seam - 1, j)) {
            return None;
        }
        // Removing the black backing adds a constant per-column offset
        // over the three antialiased columns. Every stroke must retain its
        // contrast to within a single rounding level, including its ends.
        for i in seam..seam + 3 {
            if target(i, first).abs_diff(221) > 2 {
                return None;
            }
            let delta = |row| i16::from(target(i, row)) - i16::from(source(i, row));
            // At the far edge of the resampling halo, a black stem can
            // clip to zero in both images. It must still be exactly black.
            if i == r - 1 && source(i, j) == 0 {
                if target(i, j) != 0 || delta(first).unsigned_abs() > 6 {
                    return None;
                }
            } else if delta(j).abs_diff(delta(first)) > 1 {
                return None;
            }
        }
        if seam + 3 == r && source(r - 1, j) < 110 && target(r - 1, j) < 110 && source(r, j) < 170 {
            ink += 1;
        }
        // Past the transition require exact preservation through the OCR
        // margin and into the adjacent glyph, including its open spaces.
        for i in seam + 3..end {
            if src.get_pixel(i, j) != out.get_pixel(i, j) {
                return None;
            }
            if i < r && source(i, j) < 110 {
                ink += 1;
            }
        }
    }
    let samples = ((r - x) * (h - 1)) as usize;
    (ink >= h / 4).then(|| proof(Cleared, "restored_readout_adjacent_ink", samples, samples))
}

// A field can be black, grey or white. Verify absence of contrast on the
// output independently of its background, requiring contrasting source ink.
// A straight full-width rail can enter the edge of an OCR box. Reject any
// non-flat middle stroke rather than treating the whole row as a border.
fn cleared_field(
    pixels: &[(u8, u8)],
    width: usize,
    before: &RgbImage,
    after: &RgbImage,
    bounds: Bounds,
) -> Option<Decision> {
    let n = pixels.len();
    let height = n / width;
    let mut tones: Vec<_> = pixels.iter().map(|p| p.1).collect();
    let bg = *tones.select_nth_unstable(n / 2).1;
    let mut source: Vec<_> = pixels.iter().map(|p| p.0).collect();
    let original_bg = *source.select_nth_unstable(n / 2).1;
    let mut rows = vec![0; height];
    let mut cols = vec![0; width];
    for (i, &(_, v)) in pixels.iter().enumerate() {
        if v.abs_diff(bg) > 24 {
            rows[i / width] += 1;
            cols[i % width] += 1;
        }
    }
    let edge = |i: usize, len: usize| i.min(len - 1 - i) < len / 5;
    let mut changed = 0;
    let mut weak = 0;
    let mut new_edge = 0;
    let mut strokes = 0;
    let mut ghost = 0;
    let mut lo = 255u8;
    let mut hi = 0u8;
    let mut count = 0;
    for (i, &(a, b)) in pixels.iter().enumerate() {
        let (x, y) = (i % width, i / width);
        if (edge(y, height) && width >= 8 && rows[y] * 10 >= width * 9)
            || (edge(x, width) && height >= 8 && cols[x] * 10 >= height * 9)
        {
            new_edge += usize::from(a.abs_diff(b) > 24);
            continue;
        }
        if b.abs_diff(bg) > 45 {
            return None;
        }
        if a.abs_diff(original_bg) >= 40 {
            strokes += 1;
            ghost += usize::from(b.abs_diff(bg) > 12);
        }
        weak += usize::from(b.abs_diff(bg) > 24);
        changed += usize::from(a.abs_diff(b) >= 48);
        lo = lo.min(a);
        hi = hi.max(a);
        count += 1;
    }
    if new_edge * 10 > n - count
        || (ghost >= 4 && ghost * 10 > strokes)
        || count * 4 < n * 3
        || hi.saturating_sub(lo) < 48
        || changed < 8
        || weak * 40 > count
        || changed * 100 < count * 2
        || margin_stroke(before, after, bounds, original_bg, bg)
    {
        return None;
    }
    let method = if count < n {
        "flat_field_excluding_edge"
    } else {
        "flat_field"
    };
    Some(proof(Cleared, method, count, changed))
}

// Require an isolated glyph-sized block immediately left of the rim with
// both diagonal extremities and strokes retained from the aligned original.
fn adjacent_percent(before: &RgbImage, after: &RgbImage, (x, y, _, b): Bounds) -> Option<Decision> {
    let h = b - y;
    if !(18..=160).contains(&h) {
        return None;
    }
    let l = x.saturating_sub(h / 2);
    let ink = |i, j| after.get_pixel(i, j)[0] < 150;
    let mut top = None;
    for j in y..b {
        if (l..x).any(|i| ink(i, j)) {
            top.get_or_insert(j);
            continue;
        }
        let Some(t) = top.take() else { continue };
        let size = j - t;
        if t == y || size * 5 < h || size * 2 > h {
            continue;
        }
        let mut min = x;
        let mut max = l;
        let mut total = 0;
        let mut retained = 0;
        for v in t..j {
            for u in l..x {
                if ink(u, v) {
                    min = min.min(u);
                    max = max.max(u);
                    total += 1;
                    retained += usize::from(luma(before.get_pixel(u, v).0) < 155);
                }
            }
        }
        let width = max - min + 1;
        if min == l
            || 5 * width < 3 * size
            || 2 * width > 3 * size
            || total < 12
            || 10 * retained < 9 * total
            || 4 * total > 3 * (width * size) as usize
        {
            continue;
        }
        let d = size.min(width).div_ceil(3);
        // Check both directions. A fragment of the old glyph or the
        // perimeter of a nearby square is not a surviving percent sign.
        let source_ink = (t..j)
            .map(|v| {
                (min..=max)
                    .filter(|&u| luma(before.get_pixel(u, v).0) < 155)
                    .count()
            })
            .sum::<usize>();
        if retained * 10 < source_ink * 9
            || !(t + d..j - d).any(|v| (min + d..max + 1 - d).any(|u| ink(u, v)))
        {
            continue;
        }
        // The two loops occupy more ink than the tips of the slash.
        // An X or a symmetric 8 also reaches all four corners and centre.
        let [upper_left, upper_right, lower_left, lower_right] = [
            (min, t),
            (max + 1 - d, t),
            (min, j - d),
            (max + 1 - d, j - d),
        ]
        .map(|(a, c)| {
            (a..a + d)
                .map(|u| (c..c + d).filter(|&v| ink(u, v)).count())
                .sum::<usize>()
        });
        if upper_right > 0 && lower_left > 0 && upper_left > upper_right && lower_right > lower_left
        {
            return Some(proof(
                Preserved,
                "adjacent_percent",
                source_ink.max(total),
                retained,
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reversed_readout_requires_both_complete_rails_and_zero_residual_digits() {
        let mut a = RgbImage::new(150, 80);
        let mut b = RgbImage::from_pixel(150, 80, image::Rgb([221; 3]));
        for x in 22..100 {
            for y in [20, 50] {
                b.put_pixel(x, y, image::Rgb([150; 3]));
            }
            if x % 7 == 1 {
                for y in 25..45 {
                    a.put_pixel(x, y, image::Rgb([192; 3]));
                }
            }
        }
        let rect = (30, 18, 90, 52);
        assert!(restored_readout(&a, &b, rect));
        for (x, y) in [(59, 20), (55, 50), (83, 32), (31, 22)] {
            let old = *b.get_pixel(x, y);
            b.put_pixel(x, y, image::Rgb([100; 3]));
            assert!(!restored_readout(&a, &b, rect));
            b.put_pixel(x, y, old);
        }
    }
    use image::Rgb;

    #[test]
    fn adjacent_ink_requires_the_original_seam_clean_field_and_unchanged_unit() {
        let mut src = RgbImage::from_pixel(150, 80, Rgb([221; 3]));
        let mut out = src.clone();
        let bounds = (20, 18, 107, 52);
        for i in 14..115 {
            for j in [20, 50] {
                out.put_pixel(i, j, Rgb([150; 3]));
            }
        }
        for j in 21..50 {
            for i in 20..102 {
                let ink = (25..46).contains(&j) && i < 100 && i % 6 == 0;
                src.put_pixel(i, j, Rgb([if ink { 192 } else { 0 }; 3]));
            }
            for (i, tone) in [(102, 91), (103, 239), (104, 217)] {
                let shade = if (30..42).contains(&j) { 40 } else { 0 };
                src.put_pixel(i, j, Rgb([tone - shade; 3]));
                out.put_pixel(i, j, Rgb([221 - shade; 3]));
            }
            if (30..42).contains(&j) {
                for i in [105, 106, 110] {
                    src.put_pixel(i, j, Rgb([20; 3]));
                    out.put_pixel(i, j, Rgb([20; 3]));
                }
            }
        }
        assert!(!restored_readout(&src, &out, bounds));
        assert!(restored_with_adjacent_ink(&src, &out, bounds).is_some());
        for (i, j, value) in [
            (51, 20, 221),
            (105, 50, 221),
            (90, 36, 80),
            (101, 34, 130),
            (102, 35, 221),
            (105, 34, 221),
            (110, 34, 221),
            (108, 34, 35),
        ] {
            let mut damaged = out.clone();
            damaged.put_pixel(i, j, Rgb([value; 3]));
            assert!(restored_with_adjacent_ink(&src, &damaged, bounds).is_none());
        }
        src.put_pixel(101, 34, Rgb([185; 3]));
        assert!(restored_with_adjacent_ink(&src, &out, bounds).is_none());
    }

    #[test]
    fn reverse_plate_touching_unit_proves_the_clipped_stem_and_its_continuation() {
        let mut src = RgbImage::from_pixel(150, 80, Rgb([221; 3]));
        let mut out = src.clone();
        let bounds = (20, 18, 105, 52);
        for i in 14..115 {
            for j in [20, 50] {
                out.put_pixel(i, j, Rgb([150; 3]));
            }
        }
        for j in 21..50 {
            for i in 20..102 {
                let ink = (25..46).contains(&j) && i < 100 && i % 6 == 0;
                src.put_pixel(i, j, Rgb([if ink { 192 } else { 0 }; 3]));
            }
            // The stem touches the last column in the value OCR box.
            let (a, b) = if (30..42).contains(&j) {
                ([127, 150, 0, 130], [192, 136, 0, 130])
            } else {
                ([156, 235, 218, 221], [221; 4])
            };
            for i in 0..4 {
                src.put_pixel(102 + i as u32, j, Rgb([a[i]; 3]));
                out.put_pixel(102 + i as u32, j, Rgb([b[i]; 3]));
            }
        }
        let check = |a: &RgbImage, b: &RgbImage| restored_with_adjacent_ink(a, b, bounds);
        let (result, proof) = check(&src, &out).unwrap();
        assert_eq!(result, Cleared);
        assert_eq!(proof.method, "restored_readout_adjacent_ink");
        assert_eq!(proof.matched, proof.samples);
        for (i, j, value) in [
            (23, 35, 110),  // missed digit in left margin
            (101, 34, 130), // dark backing at the seam
            (103, 34, 221), // lost antialiasing
            (104, 34, 1),   // changed saturated stem
            (104, 34, 221), // removed stem
            (105, 34, 221), // broken continuation
            (105, 47, 0),   // residue outside the OCR box at the lower margin
            (114, 21, 100), // damaged last sample of the upper margin
            (104, 20, 221), // upper rail
            (102, 50, 221), // lower rail
        ] {
            let mut damaged = out.clone();
            damaged.put_pixel(i, j, Rgb([value; 3]));
            assert!(check(&src, &damaged).is_none(), "accepted ({i}, {j})");
        }
        for j in [21, 22, 47, 48, 49] {
            let mut clipped = src.clone();
            clipped.put_pixel(104, j, Rgb([0; 3]));
            assert!(
                check(&clipped, &out).is_none(),
                "missed the erased tip at {j}"
            );
        }
        // A detached vertical stroke cannot prove that this is a unit.
        for j in 30..42 {
            src.put_pixel(105, j, Rgb([221; 3]));
            out.put_pixel(105, j, Rgb([221; 3]));
        }
        assert!(check(&src, &out).is_none());
    }

    #[test]
    fn centered_clearance_does_not_hide_a_digit_in_either_margin() {
        let mut output = RgbImage::from_pixel(100, 20, Rgb([0; 3]));
        for y in 0..20 {
            for x in [0, 1, 98, 99] {
                output.put_pixel(x, y, Rgb([220; 3]));
            }
        }
        let mut source = output.clone();
        for y in 4..16 {
            for x in (4..8).chain(40..45).chain(92..96) {
                source.put_pixel(x, y, Rgb([220; 3]));
            }
        }
        let mut pixels = Vec::new();
        for y in 2..18 {
            for x in 10..90 {
                pixels.push((source.get_pixel(x, y)[0], output.get_pixel(x, y)[0]));
            }
        }
        let check = |img: &RgbImage| cleared_field(&pixels, 80, &source, img, (0, 0, 100, 20));
        assert!(check(&output).is_some());
        for start in [4, 92] {
            let mut missed = output.clone();
            for y in 4..16 {
                for x in start..start + 4 {
                    missed.put_pixel(x, y, Rgb([220; 3]));
                }
            }
            assert!(check(&missed).is_none());
        }
    }

    #[test]
    fn adjacent_cross_and_eight_are_not_percent_signs() {
        for cross in [true, false] {
            let mut image = RgbImage::from_pixel(20, 20, Rgb([192; 3]));
            for y in 0..7 {
                for x in 0..7 {
                    let stroke = if cross {
                        x == y || x + y == 6
                    } else {
                        x == 0 || x == 6 || y % 3 == 0
                    };
                    if stroke {
                        image.put_pixel(2 + x, 6 + y, Rgb([0; 3]));
                    }
                }
            }
            assert!(adjacent_percent(&image, &image, (10, 0, 13, 20)).is_none());
        }
    }
}
