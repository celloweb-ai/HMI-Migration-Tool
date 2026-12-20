//! Source evidence for thin, repeated signal dashes crossing OCR boxes.
use super::*;
use std::collections::HashSet;

#[derive(Clone, Copy)]
struct Run {
    top: u32,
    bottom: u32,
}

/// Read either axis without copying or rotating a full-resolution PDF page.
#[derive(Clone, Copy)]
struct Plane<'a> {
    image: &'a RgbImage,
    transposed: bool,
}
impl<'a> Plane<'a> {
    fn width(self) -> u32 {
        if self.transposed {
            self.image.height()
        } else {
            self.image.width()
        }
    }
    fn height(self) -> u32 {
        if self.transposed {
            self.image.width()
        } else {
            self.image.height()
        }
    }
    fn get_pixel(self, x: u32, y: u32) -> &'a Rgb<u8> {
        if self.transposed {
            self.image.get_pixel(y, x)
        } else {
            self.image.get_pixel(x, y)
        }
    }
    fn rect(self, rect: BoxN) -> BoxN {
        if self.transposed {
            BoxN {
                x: rect.y,
                y: rect.x,
                w: rect.h,
                h: rect.w,
            }
        } else {
            rect
        }
    }
}

fn same_color(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3)
}

fn stroke(
    image: Plane<'_>,
    x: u32,
    y: u32,
    color: [u8; 3],
    max_width: u32,
    excluded: &[(u32, u32, u32, u32)],
) -> Option<(u32, u32)> {
    if !same_color(image.get_pixel(x, y).0, color) {
        return None;
    }
    let (mut left, mut right) = (x, x);
    while left > 0 && same_color(image.get_pixel(left - 1, y).0, color) {
        left -= 1;
        if right - left + 1 > max_width {
            return None;
        }
    }
    while right + 1 < image.width() && same_color(image.get_pixel(right + 1, y).0, color) {
        right += 1;
        if right - left + 1 > max_width {
            return None;
        }
    }
    if left == 0
        || right + 1 == image.width()
        || excluded
            .iter()
            .any(|&(a, b, c, d)| a <= right && c > left && (b..d).contains(&y))
        || color_dist(image.get_pixel(left - 1, y).0, color) < 6.
        || color_dist(image.get_pixel(right + 1, y).0, color) < 6.
    {
        return None;
    }
    Some((left, right))
}

fn branches(image: Plane<'_>, run: Run, left: u32, right: u32, color: [u8; 3]) -> bool {
    for y in [
        run.top.checked_sub(1),
        run.bottom.checked_add(1).filter(|&y| y < image.height()),
    ]
    .into_iter()
    .flatten()
    {
        if (left.saturating_sub(1)..=(right + 1).min(image.width() - 1))
            .any(|x| same_color(image.get_pixel(x, y).0, color))
        {
            // A serif, curved letter shoulder or a wider body is not a dash
            // endpoint. Mere clipping by the target cannot authorize it.
            return true;
        }
    }
    false
}

fn colored_interruption(image: Plane<'_>, a: Run, b: Run, left: u32, right: u32) -> bool {
    a.bottom + 1 < b.top
        && (a.bottom + 1..b.top)
            .all(|y| (left..=right).all(|x| px_sat(image.get_pixel(x, y).0) >= 28))
}

fn horizontal_junction(image: Plane<'_>, y: u32, left: u32, right: u32, minimum: u32) -> bool {
    let center = (left + right) / 2;
    let color = image.get_pixel(center, y).0;
    if px_sat(color) > 24 {
        return false;
    }
    let (mut a, mut b) = (center, center);
    while a > 0 && center - a < minimum && same_color(image.get_pixel(a - 1, y).0, color) {
        a -= 1;
    }
    while b + 1 < image.width()
        && b - center < minimum
        && same_color(image.get_pixel(b + 1, y).0, color)
    {
        b += 1;
    }
    let quiet = |yy| {
        (a..=b)
            .filter(|&x| color_dist(image.get_pixel(x, yy).0, color) >= 6.)
            .count()
            * 100
            >= (b - a + 1) as usize * 60
    };
    let thickness = (minimum / 10).clamp(2, 8);
    b - a + 1 >= minimum
        // A broad uniform background is not a junction. Find quiet rows above
        // and below the complete stroke, including a three-pixel PDF rule.
        && (1..=thickness).any(|offset| y >= offset && quiet(y - offset))
        && (1..=thickness).any(|offset| y + offset < image.height() && quiet(y + offset))
}

/// Return original neutral dash pixels only. Repeated alignment, narrow width,
/// comparable lengths, short quiet gaps and substantial continuation outside
/// the target are mandatory. A two-dash train additionally needs an external
/// horizontal junction; one clipped stem is never structural evidence.
pub(super) fn dashed_vertical(
    image: &RgbImage,
    target: BoxN,
    excluded: &[BoxN],
) -> Vec<(u32, u32)> {
    dashed(image, target, excluded, false)
}

pub(super) fn dashed_horizontal(
    image: &RgbImage,
    target: BoxN,
    excluded: &[BoxN],
) -> Vec<(u32, u32)> {
    dashed(image, target, excluded, true)
}

fn dashed(source: &RgbImage, target: BoxN, excluded: &[BoxN], transposed: bool) -> Vec<(u32, u32)> {
    let image = Plane {
        image: source,
        transposed,
    };
    let (width, height) = (image.width(), image.height());
    if width < 3 || height < 3 || !target.valid() {
        return vec![];
    }
    let (_, top, _, bottom) = target.to_pixel_rect(source.width(), source.height());
    let glyph = bottom - top;
    let (x0, y0, x1, y1) = image.rect(target).to_pixel_rect(width, height);
    if !(8..=512).contains(&glyph) || x1 <= x0 || u64::from(x1 - x0) * u64::from(y1 - y0) > 256_000
    {
        return vec![];
    }
    let reach = (glyph * 4).clamp(32, 512);
    let top = y0.saturating_sub(reach);
    let bottom = (y1 + reach).min(height);
    let max_width = (glyph / 8).clamp(1, 8);
    let min_dash = (glyph / 4).max(5);
    let min_fragment = (glyph / 10).max(3);
    let max_gap = (glyph / 5 + 1).clamp(2, 32);
    let excluded: Vec<_> = excluded
        .iter()
        .map(|&r| image.rect(r).to_pixel_rect(width, height))
        .filter(|&(a, b, c, d)| a < x1 && c > x0 && b < bottom && d > top)
        .collect();
    let tone = crate::cv::Tone::for_region(source, target);
    let mut candidates = HashSet::new();
    let mut result = HashSet::new();
    for x in x0..x1 {
        for y in y0..y1 {
            let color = image.get_pixel(x, y).0;
            if px_sat(color) > 24 || color_dist(color, tone.canvas()) < 6. {
                continue;
            }
            let Some((left, right)) = stroke(image, x, y, color, max_width, &excluded) else {
                continue;
            };
            if !candidates.insert((left, right, color)) {
                continue;
            }
            let aligned =
                |yy| stroke(image, x, yy, color, max_width, &excluded) == Some((left, right));
            let mut runs: Vec<Run> = Vec::new();
            let mut yy = top;
            while yy < bottom {
                if !aligned(yy) {
                    yy += 1;
                    continue;
                }
                let start = yy;
                while yy < bottom && aligned(yy) {
                    yy += 1;
                }
                let run = Run {
                    top: start,
                    bottom: yy - 1,
                };
                if branches(image, run, left, right, color)
                    && ![
                        run.top.checked_sub(1),
                        run.bottom.checked_add(1).filter(|&yy| yy < height),
                    ]
                    .into_iter()
                    .flatten()
                    .any(|yy| {
                        !(y0..y1).contains(&yy)
                            && horizontal_junction(
                                image,
                                yy,
                                left,
                                right,
                                glyph.max((right - left + 1) * 8),
                            )
                    })
                {
                    continue;
                }
                if let Some(previous) = runs.last_mut() {
                    if run.top - previous.bottom - 1 <= max_gap
                        && colored_interruption(image, *previous, run, left, right)
                    {
                        previous.bottom = run.bottom;
                        continue;
                    }
                }
                runs.push(run);
            }
            let mut start = 0;
            while start < runs.len() {
                let mut end = start + 1;
                while end < runs.len() {
                    let gap = runs[end].top - runs[end - 1].bottom - 1;
                    if gap < 2 || gap > max_gap {
                        break;
                    }
                    let quiet = (runs[end - 1].bottom + 1..runs[end].top)
                        .filter(|&yy| {
                            (left..=right).all(|xx| {
                                let pixel = image.get_pixel(xx, yy).0;
                                px_sat(pixel) <= 24 && color_dist(pixel, color) >= 6.
                            })
                        })
                        .count();
                    if quiet < 2 || quiet * 2 < gap as usize {
                        break;
                    }
                    end += 1;
                }
                let train = &runs[start..end];
                start = end;
                if train.len() < 2 || train.iter().any(|r| r.bottom - r.top + 1 < min_fragment) {
                    continue;
                }
                let long: Vec<_> = train
                    .iter()
                    .map(|r| r.bottom - r.top + 1)
                    .filter(|&n| n >= min_dash)
                    .collect();
                let comparable = long.iter().enumerate().any(|(i, &a)| {
                    long[i + 1..]
                        .iter()
                        .any(|&b| a.abs_diff(b) <= a.max(b) / 3 + 1)
                });
                if !comparable {
                    continue;
                }
                let first = train[0].top;
                let last = train[train.len() - 1].bottom;
                let outside = train
                    .iter()
                    .map(|r| {
                        (r.top..=r.bottom)
                            .filter(|&yy| !(y0..y1).contains(&yy) && aligned(yy))
                            .count()
                    })
                    .sum::<usize>();
                let inside = train
                    .iter()
                    .any(|r| (r.top..=r.bottom).any(|yy| (y0..y1).contains(&yy) && aligned(yy)));
                if !inside
                    || outside < min_dash as usize
                    || y0
                        .saturating_sub(first)
                        .max(last.saturating_add(1).saturating_sub(y1))
                        < glyph / 3
                {
                    continue;
                }
                if train.len() == 2 {
                    let junction = [
                        first.checked_sub(1),
                        last.checked_add(1).filter(|&yy| yy < height),
                    ]
                    .into_iter()
                    .flatten()
                    .any(|yy| {
                        !(y0..y1).contains(&yy)
                            && horizontal_junction(
                                image,
                                yy,
                                left,
                                right,
                                glyph.max((right - left + 1) * 8),
                            )
                    });
                    if !junction {
                        continue;
                    }
                }
                for run in train {
                    for yy in run.top..=run.bottom {
                        if aligned(yy) {
                            for xx in left..=right {
                                result.insert((xx, yy));
                            }
                        }
                    }
                }
            }
        }
    }
    let mut result: Vec<_> = result
        .into_iter()
        .map(|(x, y)| if transposed { (y, x) } else { (x, y) })
        .collect();
    result.sort_unstable();
    result
}

/// A readout can pause a signal for longer than an ordinary inter-dash gap.
/// Prove both flanks in the source, rather than treating an unchanged stem in
/// the OCR box as an exception to cleanup QA. Only a minority of the source
/// stripe may cross a lateral edge of the readout; a digit wholly inside it
/// cannot qualify. Hard exclusions are never relaxed.
pub(super) fn readout_gap_dashes(
    image: &RgbImage,
    target: BoxN,
    hard_excluded: &[BoxN],
    excluded: &[BoxN],
    automatic_tags: &[BoxN],
) -> Vec<(u32, u32)> {
    let (width, height) = image.dimensions();
    if width < 3 || height < 3 || !target.valid() {
        return vec![];
    }
    let (x0, y0, x1, y1) = target.to_pixel_rect(width, height);
    let glyph = y1 - y0;
    if !(8..=512).contains(&glyph) || x1 <= x0 || u64::from(x1 - x0) * u64::from(glyph) > 256_000 {
        return vec![];
    }
    let hard: Vec<_> = hard_excluded
        .iter()
        .map(|r| r.to_pixel_rect(width, height))
        .collect();
    let tone = crate::cv::Tone::for_region(image, target);
    let source = image;
    let image = Plane {
        image,
        transposed: false,
    };
    let max_width = (glyph / 8).clamp(1, 8);
    let min_dash = (glyph / 4).max(5);
    let max_gap = (glyph / 5 + 1).clamp(2, 32);
    let reach = (glyph * 4).clamp(32, 512);
    let (top, bottom) = (y0.saturating_sub(reach), (y1 + reach).min(height));
    let mut candidates = HashSet::new();
    let mut result = HashSet::new();
    for x in [x0, x1 - 1] {
        for y in y0..y1 {
            let color = image.get_pixel(x, y).0;
            if px_sat(color) > 24 || color_dist(color, tone.canvas()) < 6. {
                continue;
            }
            let Some((left, right)) = stroke(image, x, y, color, max_width, &hard) else {
                continue;
            };
            let inside = (right + 1).min(x1).saturating_sub(left.max(x0));
            if inside == 0
                || inside * 2 > right - left
                || candidates.len() >= 8
                || !candidates.insert((left, right, color))
            {
                continue;
            }
            // A leading OCR margin can contain the signal mistaken for an
            // "i" before an instrument tag. This applies only to this stripe,
            // only in a small leading margin, and never to a fixed protection.
            let tag_margins: Vec<_> = automatic_tags
                .iter()
                .map(|r| r.to_pixel_rect(width, height))
                .filter(|&(a, _, c, _)| {
                    let margin = ((c - a) / 8).min((glyph / 8).clamp(1, 24));
                    a <= left && right < a + margin
                })
                .collect();
            let filtered: Vec<_> = excluded
                .iter()
                .copied()
                .filter(|r| !tag_margins.contains(&r.to_pixel_rect(width, height)))
                .chain(hard_excluded.iter().copied())
                .collect();
            let excluded_pixels: Vec<_> = filtered
                .iter()
                .map(|r| r.to_pixel_rect(width, height))
                .collect();
            let aligned = |yy| {
                stroke(image, x, yy, color, max_width, &excluded_pixels) == Some((left, right))
            };
            let proof: HashSet<_> = dashed_vertical(source, target, &filtered)
                .into_iter()
                .collect();
            let mut runs = Vec::new();
            let mut yy = top;
            while yy < bottom {
                if !(left..=right).all(|xx| proof.contains(&(xx, yy))) {
                    yy += 1;
                    continue;
                }
                let start = yy;
                while yy < bottom && (left..=right).all(|xx| proof.contains(&(xx, yy))) {
                    yy += 1;
                }
                runs.push(Run {
                    top: start,
                    bottom: yy - 1,
                });
            }
            for upper in [true, false] {
                let boundary = if upper { y0 } else { y1 - 1 };
                let Some(entry_index) = runs
                    .iter()
                    .position(|r| r.top <= boundary && r.bottom >= boundary)
                else {
                    continue;
                };
                let entry = runs[entry_index];
                let mut flank = vec![entry];
                let mut cursor = entry_index;
                while if upper {
                    cursor > 0
                } else {
                    cursor + 1 < runs.len()
                } {
                    let next = if upper { cursor - 1 } else { cursor + 1 };
                    let gap = if upper {
                        runs[cursor].top - runs[next].bottom - 1
                    } else {
                        runs[next].top - runs[cursor].bottom - 1
                    };
                    if !(2..=max_gap).contains(&gap) {
                        break;
                    }
                    flank.push(runs[next]);
                    cursor = next;
                }
                let external: Vec<_> = flank
                    .iter()
                    .filter(|r| {
                        (if upper { r.bottom < y0 } else { r.top >= y1 })
                            && r.bottom - r.top + 1 >= min_dash
                    })
                    .map(|r| r.bottom - r.top + 1)
                    .collect();
                if flank.len() < 3 || external.len() < 2 {
                    continue;
                }
                let opposite_y = if upper { y1 - 1 } else { y0 };
                if !aligned(opposite_y) {
                    continue;
                }
                let mut opposite = Run {
                    top: opposite_y,
                    bottom: opposite_y,
                };
                while opposite.top > top && aligned(opposite.top - 1) {
                    opposite.top -= 1;
                }
                while opposite.bottom + 1 < bottom && aligned(opposite.bottom + 1) {
                    opposite.bottom += 1;
                }
                if opposite.top == top
                    || opposite.bottom + 1 == bottom
                    || branches(image, opposite, left, right, color)
                {
                    continue;
                }
                let (pause_top, pause_bottom, continuation) = if upper {
                    (
                        entry.bottom + 1,
                        opposite.top,
                        opposite.bottom.saturating_add(1).saturating_sub(y1),
                    )
                } else {
                    (
                        opposite.bottom + 1,
                        entry.top,
                        y0.saturating_sub(opposite.top),
                    )
                };
                let pause = pause_bottom.saturating_sub(pause_top);
                let length = opposite.bottom - opposite.top + 1;
                if pause < glyph / 3
                    || pause > glyph
                    || continuation < glyph / 8
                    || !external
                        .iter()
                        .any(|&n| length.abs_diff(n) <= length.max(n) / 3 + 1)
                {
                    continue;
                }
                let quiet = (pause_top..pause_bottom)
                    .filter(|&yy| {
                        (left..=right).all(|xx| {
                            let p = image.get_pixel(xx, yy).0;
                            px_sat(p) <= 24 && color_dist(p, color) >= 6.
                        })
                    })
                    .count();
                if quiet * 100 < pause as usize * 90 {
                    continue;
                }
                for run in flank.iter().chain(std::iter::once(&opposite)) {
                    for yy in run.top..=run.bottom {
                        if aligned(yy) {
                            for xx in left..=right {
                                result.insert((xx, yy));
                            }
                        }
                    }
                }
            }
        }
    }
    let mut result: Vec<_> = result.into_iter().collect();
    result.sort_unstable();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use ab_glyph::FontRef;
    use imageproc::drawing::draw_text_mut;

    fn rect(x: u32, y: u32, w: u32, h: u32, size: (u32, u32)) -> BoxN {
        BoxN {
            x: x as f32 / size.0 as f32,
            y: y as f32 / size.1 as f32,
            w: w as f32 / size.0 as f32,
            h: h as f32 / size.1 as f32,
        }
    }

    fn font() -> FontRef<'static> {
        FontRef::try_from_slice(include_bytes!("../../runtime/models/NotoSans-Regular.ttf"))
            .unwrap()
    }

    fn paused_profile() -> (RgbImage, BoxN, BoxN, Vec<(u32, u32)>) {
        let size = (360, 360);
        let mut image = RgbImage::from_pixel(size.0, size.1, Rgb([192; 3]));
        let mut expected = Vec::new();
        for (top, bottom) in [(88, 114), (121, 147), (155, 164), (231, 257)] {
            for y in top..=bottom {
                for x in 98..101 {
                    image.put_pixel(x, y, Rgb([95; 3]));
                    expected.push((x, y));
                }
            }
        }
        // Like the native OCR prefix "i TI-...", the tag's leading margin
        // includes a pipe dash while its actual text starts farther right.
        let tag = rect(96, 111, 214, 38, size);
        let mut target = rect(100, 160, 54, 82, size);
        // Keep the intended half-open pixel boundary despite f32 ceil rounding.
        target.h -= 0.00001;
        (image, target, tag, expected)
    }

    #[test]
    fn readout_pause_requires_source_dashes_on_both_flanks_and_a_minor_lateral_overlap() {
        for scale in [1u32, 2] {
            for inverted in [false, true] {
                for flipped in [false, true] {
                    let (source, mut target, mut tag, expected) = paused_profile();
                    let mut image =
                        imageops::resize(&source, 360 * scale, 360 * scale, FilterType::Nearest);
                    if inverted {
                        for p in image.pixels_mut() {
                            p.0 = p.0.map(|v| 255 - v);
                        }
                    }
                    if flipped {
                        image = imageops::flip_vertical(&image);
                        let (_, _, _, b) = target.to_pixel_rect(360, 360);
                        target.y = (360 - b) as f32 / 360.;
                        tag.y = 1. - tag.y - tag.h;
                    }
                    let actual: HashSet<_> =
                        readout_gap_dashes(&image, target, &[], &[tag], &[tag])
                            .into_iter()
                            .collect();
                    let expected: HashSet<_> = expected
                        .iter()
                        .flat_map(|&(x, y)| {
                            (0..scale).flat_map(move |dy| {
                                (0..scale).map(move |dx| {
                                    let yy = y * scale + dy;
                                    (
                                        x * scale + dx,
                                        if flipped { 360 * scale - 1 - yy } else { yy },
                                    )
                                })
                            })
                        })
                        .collect();
                    assert_eq!(
                        actual, expected,
                        "scale={scale}, inverted={inverted}, flipped={flipped}"
                    );
                    let (x0, y0, x1, y1) = target.to_pixel_rect(image.width(), image.height());
                    let core = actual
                        .iter()
                        .filter(|&&(x, y)| (x0..x1).contains(&x) && (y0..y1).contains(&y))
                        .count();
                    assert_eq!(core, 16 * (scale * scale) as usize);
                }
            }
        }
    }

    #[test]
    fn readout_pause_never_overrides_fixed_units_keep_protect_or_other_readings() {
        let (image, target, tag, _) = paused_profile();
        assert!(readout_gap_dashes(&image, target, &[tag], &[tag], &[tag]).is_empty());
        let fixed = rect(100, 160, 1, 5, image.dimensions());
        assert!(readout_gap_dashes(&image, target, &[fixed], &[tag, fixed], &[tag]).is_empty());
        // A label or unverified/manual tag is not an eligible OCR margin.
        assert!(readout_gap_dashes(&image, target, &[], &[tag], &[]).is_empty());
    }

    #[test]
    fn a_stem_inside_the_field_missing_flank_and_shifted_continuation_are_not_pause_evidence() {
        let (image, target, tag, _) = paused_profile();
        let fully_inside = rect(96, 160, 58, 82, image.dimensions());
        assert!(readout_gap_dashes(&image, fully_inside, &[], &[tag], &[tag]).is_empty());
        let mostly_inside = rect(99, 160, 55, 82, image.dimensions());
        assert!(readout_gap_dashes(&image, mostly_inside, &[], &[tag], &[tag]).is_empty());
        for shifted in [false, true] {
            let mut changed = image.clone();
            let (top, bottom) = if shifted { (231, 257) } else { (88, 114) };
            for y in top..=bottom {
                for x in 98..101 {
                    changed.put_pixel(x, y, Rgb([192; 3]));
                }
                if shifted {
                    for x in 99..102 {
                        changed.put_pixel(x, y, Rgb([95; 3]));
                    }
                }
            }
            assert!(readout_gap_dashes(&changed, target, &[], &[tag], &[tag]).is_empty());
        }
    }

    fn profile(case: u8) -> (RgbImage, BoxN, Vec<(u32, u32)>) {
        let size = (320, 400);
        let mut image = RgbImage::from_pixel(size.0, size.1, Rgb([192; 3]));
        let (left, width, core_y, core_h, spans, crossing, junction) = match case {
            87 => (
                90,
                4,
                40,
                75,
                vec![(107, 116), (127, 152), (160, 186), (193, 219), (227, 252)],
                117,
                None,
            ),
            88 => (120, 3, 40, 78, vec![(109, 128), (135, 158)], 119, Some(159)),
            _ => (
                75,
                4,
                99,
                39,
                vec![(83, 92), (100, 126), (133, 159)],
                97,
                Some(160),
            ),
        };
        for &(top, bottom) in &spans {
            for y in top..=bottom {
                for x in left..left + width {
                    image.put_pixel(x, y, Rgb([95; 3]));
                }
            }
        }
        for y in crossing..crossing + 3 {
            for x in 20..280 {
                image.put_pixel(x, y, Rgb([255, 198, 39]));
            }
        }
        if let Some(y) = junction {
            for yy in y..y + 3 {
                for x in 20..280 {
                    image.put_pixel(x, yy, Rgb([0; 3]));
                }
            }
        }
        let expected = spans
            .iter()
            .flat_map(|&(top, bottom)| {
                (top..=bottom).flat_map(move |y| (left..left + width).map(move |x| (x, y)))
            })
            .filter(|&(x, y)| image.get_pixel(x, y).0 == [95; 3])
            .collect();
        (image, rect(60, core_y, 110, core_h, size), expected)
    }

    #[test]
    fn source_dash_profiles_keep_clipped_tips_and_complete_crossing_segments() {
        for case in [87, 88, 114] {
            for scale in [1u32, 2] {
                for inverted in [false, true] {
                    let (source, target, expected) = profile(case);
                    let mut image =
                        imageops::resize(&source, 320 * scale, 400 * scale, FilterType::Nearest);
                    if inverted {
                        for pixel in image.pixels_mut() {
                            pixel.0 = pixel.0.map(|v| 255 - v);
                        }
                    }
                    let expected: HashSet<_> = expected
                        .iter()
                        .flat_map(|&(x, y)| {
                            (0..scale).flat_map(move |dy| {
                                (0..scale).map(move |dx| (x * scale + dx, y * scale + dy))
                            })
                        })
                        .collect();
                    let actual: HashSet<_> =
                        dashed_vertical(&image, target, &[]).into_iter().collect();
                    assert_eq!(
                        actual, expected,
                        "profile={case}, scale={scale}, dark={inverted}"
                    );
                }
            }
        }
    }

    #[test]
    fn two_dashes_without_an_external_source_junction_do_not_prove_a_signal() {
        let (mut image, target, _) = profile(88);
        for y in 159..162 {
            for x in 20..280 {
                image.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        assert!(dashed_vertical(&image, target, &[]).is_empty());
    }

    #[test]
    fn single_stems_clipping_and_irregular_or_shifted_runs_are_not_signals() {
        let target = rect(60, 70, 110, 40, (320, 240));
        for spans in [
            vec![(60, 125)],
            vec![(65, 80), (120, 135), (180, 195)],
            vec![(50, 56), (62, 91), (97, 102)],
            vec![(75, 100)],
        ] {
            let mut image = RgbImage::from_pixel(320, 240, Rgb([192; 3]));
            for (i, &(top, bottom)) in spans.iter().enumerate() {
                for y in top..=bottom {
                    for x in 80..83 {
                        image.put_pixel(x, y, Rgb([95; 3]));
                    }
                }
                if i == 1 && spans.len() == 3 {
                    // A branch from a digit's body invalidates its apparent stem.
                    for x in 80..89 {
                        image.put_pixel(x, bottom + 1, Rgb([95; 3]));
                    }
                }
            }
            assert!(dashed_vertical(&image, target, &[]).is_empty());
        }
        let mut shifted = RgbImage::from_pixel(320, 240, Rgb([192; 3]));
        for (left, top) in [(80, 55), (84, 85), (80, 115)] {
            for y in top..top + 24 {
                for x in left..left + 3 {
                    shifted.put_pixel(x, y, Rgb([95; 3]));
                }
            }
        }
        assert!(dashed_vertical(&shifted, target, &[]).is_empty());
    }

    #[test]
    fn aligned_number_columns_mode_letters_and_titles_remain_typography() {
        let target = rect(60, 70, 110, 40, (320, 240));
        for text in ["1", "11", "0", "R", "U", "T", "O", "TITLE"] {
            let mut image = RgbImage::from_pixel(320, 240, Rgb([192; 3]));
            for y in [40, 74, 108, 142] {
                draw_text_mut(&mut image, Rgb([95; 3]), 80, y, 28., &font(), text);
            }
            assert!(
                dashed_vertical(&image, target, &[]).is_empty(),
                "typography {text}"
            );
        }
        // Pure rectangular glyph stems need the caller's independent neighboring
        // text boxes: their raster can be indistinguishable from signal dashes.
        let (image, target, _) = profile(114);
        let neighbors = [
            rect(70, 80, 20, 18, image.dimensions()),
            rect(70, 130, 20, 35, image.dimensions()),
        ];
        assert!(dashed_vertical(&image, target, &neighbors).is_empty());
    }

    #[test]
    fn protected_units_and_labels_never_supply_structural_evidence() {
        let (image, target, _) = profile(87);
        let exclusion = rect(85, 100, 15, 160, image.dimensions());
        assert!(dashed_vertical(&image, target, &[exclusion]).is_empty());
    }
}
