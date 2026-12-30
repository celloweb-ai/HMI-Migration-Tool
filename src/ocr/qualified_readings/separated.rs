//! Localized digit-only confirmation when a unit is touching its reading or
//! the detector split a decimal across several boxes. No unit is redrawn.
use super::*;

struct Candidate {
    number: String,
    rect: BoxN,
    unit: Option<(String, BoxN)>,
    shadows: Vec<u64>,
    target: usize,
    crop: RgbImage,
    suffix_crop: Option<RgbImage>,
}

fn automatic(r: &Region) -> bool {
    !r.manual && r.review_choice.is_none() && !r.remove && !r.removal_requested
}

fn integer(text: &str) -> bool {
    (1..=6).contains(&text.len()) && text.bytes().all(|c| c.is_ascii_digit())
}

// A rasterized curve can have four columns of antialiasing. Sample the
// first uninterrupted bright column next to the already checked clear gap.
fn left_paper(rgb: &RgbImage, first: u32, start: u32, stop: u32) -> Option<(u32, image::Rgb<u8>)> {
    for pad in [3, 4, 5] {
        let x = first.checked_sub(pad)?;
        if (start..stop).any(|y| {
            let p = rgb.get_pixel(x, y).0;
            crate::pixel_ops::px_sat(p) > 18 || crate::pixel_ops::luma(p) < 146
        }) {
            return None;
        }
        let sample = *rgb.get_pixel(x, start + (stop - start) / 2);
        if crate::pixel_ops::luma(sample.0) >= 205
            && (start..stop).all(|y| {
                let p = rgb.get_pixel(x, y).0;
                crate::pixel_ops::px_sat(p) <= 18
                    && crate::pixel_ops::luma(p).abs_diff(crate::pixel_ops::luma(sample.0)) <= 4
            })
        {
            return Some((pad - 1, sample));
        }
    }
    None
}

// A single, closed readout holding a recognized instrument above the value
// is mandatory. "lp" and "scth" are local OCR spellings, never global units.
fn anchored(rgb: &RgbImage, rows: &[Region], r: &Region, suffix: &str) -> Option<BoxN> {
    let frame = field(rgb, r, rows, suffix)?;
    let caption = |name: &str| {
        rows.iter().any(|c| {
            c.kind == Kind::Label
                && !c.manual
                && c.confidence.unwrap_or_default() >= 0.90
                && c.text.trim() == name
                && frame.contains_center(c.rect)
                && c.rect.x + c.rect.w < r.rect.x
                && if name == "DAY" {
                    (c.rect.y - r.rect.y).abs() <= r.rect.h * 0.5
                } else {
                    (0.5..=2.).contains(&((c.rect.y - r.rect.y) / r.rect.h))
                }
        })
    };
    if suffix == "lp" && !(caption("DAY") && caption("CUM")) {
        return None;
    }
    rows.iter()
        .any(|t| {
            let x = t.rect.x + t.rect.w * 0.5;
            t.kind == Kind::Tag
                && !t.manual
                && t.confidence.unwrap_or_default() >= 0.90
                && is_measurement_tag(&t.text)
                && t.rect.y < frame.y
                && frame.y - t.rect.y <= r.rect.h * 4.
                && (frame.x..=frame.x + frame.w).contains(&x)
                && match suffix {
                    "DegC" if r.text.trim() == "O DegC" => t.text.starts_with("TI-"),
                    "lp" => t.text.starts_with("FQI-"),
                    "scth" | "scfh" | "lph" => {
                        t.text.starts_with("FI-") || t.text.starts_with("FIC-")
                    }
                    _ => true,
                }
        })
        .then_some(frame)
}

fn candidate(rgb: &RgbImage, rows: &[Region], i: usize) -> Option<Candidate> {
    let r = &rows[i];
    if !automatic(r) || !r.rect.valid() || r.confidence.unwrap_or_default() < 0.85 {
        return None;
    }
    let (w, h) = rgb.dimensions();
    let mut target = i;
    let mut proposal = r.clone();
    let text = r.text.trim();
    let temperature_zero = text == "O DegC";
    let embedded = ["lp", "scth", "s cth", "s cfh"]
        .into_iter()
        .find(|&u| text.ends_with(u));
    let spaced = matches!(embedded, Some("s cth" | "s cfh"));
    let mut adjacent = None;
    let mut shadows = Vec::new();
    // A round glyph preceding the independently read temperature unit may
    // have been transcribed as the letter O. Only propose a zero here. The
    // closed field, isolated ink and both numeric reads must still agree.
    let (number, suffix) = if temperature_zero {
        if r.kind != Kind::Label || r.confidence? < 0.95 {
            return None;
        }
        let mut units = rows.iter().filter(|s| {
            s.kind == Kind::Unit
                && s.text == "DegC"
                && !s.manual
                && !s.remove
                && !s.removal_requested
                && s.review_choice != Some(ReviewChoice::Pending)
                && s.independently_confirmed
                && s.confidence.unwrap_or_default() >= 0.95
                && r.rect.contains_center(s.rect)
                && (s.rect.y + 0.5 * s.rect.h - r.rect.y - 0.5 * r.rect.h).abs() < 0.25 * r.rect.h
                && (s.rect.x + s.rect.w - r.rect.x - r.rect.w).abs() * w as f32
                    <= r.rect.h * h as f32 * 0.25
        });
        let unit = units.next()?;
        let width = unit.rect.x - r.rect.x;
        if units.next().is_some()
            || !(0.5..=1.5).contains(&(width * w as f32 / (r.rect.h * h as f32)))
        {
            return None;
        }
        adjacent = Some(unit.rect);
        proposal.rect.w = width;
        ("0".to_owned(), "DegC")
    } else if let Some(suffix) = embedded {
        let number = text.strip_suffix(suffix)?.trim();
        let digits = if suffix != "lp" {
            number.strip_prefix('-').unwrap_or(number)
        } else {
            number
        };
        if r.kind != Kind::Label
            || !integer(digits)
            || (suffix == "scth" && r.confidence? < 0.95)
            || (spaced && (r.confidence? < 0.90 || !text.strip_suffix(suffix)?.ends_with(' ')))
        {
            return None;
        }
        for s in rows
            .iter()
            .filter(|s| s.uid != r.uid && s.rect.iou(r.rect) >= 0.75)
        {
            if !automatic(s)
                || s.kind != Kind::Label
                || s.text.trim().strip_suffix(suffix)?.trim() != number
            {
                return None;
            }
            shadows.push(s.uid);
        }
        if r.confidence? < 0.90 && shadows.is_empty() {
            return None;
        }
        (number.to_owned(), if spaced { "scfh" } else { suffix })
    } else {
        if !r.independently_confirmed || r.confidence? < 0.90 {
            return None;
        }
        let number = if r.kind == Kind::Value && r.numeric_only && integer(text) {
            text.to_owned()
        } else if r.kind == Kind::Label && text.ends_with('.') && integer(text.strip_suffix('.')?) {
            // Join only an independently confirmed prefix ending in a decimal
            // point and a separate confirmed fractional part in the same row.
            let mut tails = rows.iter().enumerate().filter(|(_, s)| {
                !s.manual
                    && s.authorized_for_removal()
                    && s.independently_confirmed
                    && matches!(s.review_choice, None | Some(ReviewChoice::Remove))
                    && s.confidence.unwrap_or_default() >= 0.95
                    && integer(s.text.trim())
                    && (s.rect.y - r.rect.y).abs() < r.rect.h * 0.4
                    && (s.rect.x - r.rect.x - r.rect.w).abs() * (w as f32)
                        < r.rect.h * h as f32 * 0.3
            });
            let (k, tail) = tails.next()?;
            if tails.next().is_some() {
                return None;
            }
            target = k;
            proposal.rect = union_boxes(&[r.rect, tail.rect])?;
            shadows.push(r.uid);
            format!("{text}{}", tail.text.trim())
        } else {
            return None;
        };
        let a = proposal.rect;
        let mut units = rows.iter().filter(|s| {
            s.kind == Kind::Unit
                && !s.manual
                && !s.remove
                && s.review_choice != Some(ReviewChoice::Pending)
                && (s.independently_confirmed
                    || target != i && s.confidence.unwrap_or_default() >= 0.95)
                && s.confidence.unwrap_or_default() >= 0.85
                && numeric::is_known_unit(&s.text)
                && (s.rect.y + s.rect.h * 0.5 - a.y - a.h * 0.5).abs() <= a.h * 0.4
                && s.rect.x >= a.x + a.w
                && (s.rect.x - a.x - a.w) * w as f32 <= a.h * h as f32
        });
        let unit = units.next()?;
        if units.next().is_some() {
            return None;
        }
        adjacent = Some(unit.rect);
        (number, unit.text.trim())
    };
    let frame = anchored(rgb, rows, &proposal, suffix)?;
    if adjacent.is_some_and(|b| !frame.contains_center(b)) {
        return None;
    }
    let (a, b, c, d) = proposal.rect.to_pixel_rect(w, h);
    let (fx, fy, fu, fv) = frame.to_pixel_rect(w, h);
    if !(16..=128).contains(&(d - b)) || c - a > (d - b) * 10 || a < fx + 4 || c >= fu {
        return None;
    }
    let (l, t, u, v) = (a - 4, b.max(fy + 1), c.min(fu - 1), d.min(fv - 1));
    // A small subpixel-rendered zero can have entirely chromatic sides.
    // Its side strokes must have both channel polarities and a black core.
    // Pure signal colors or an adjoining colored border cannot supply that proof.
    let subpixel_ring = temperature_zero && {
        let mut left = false;
        let mut right = false;
        let mut core = false;
        for y in t..v {
            for x in a..u {
                let [red, green, blue] = rgb.get_pixel(x, y).0;
                if red == 255 || green == 255 || blue == 255 {
                    return None;
                }
                let between = (red.min(blue)..=red.max(blue)).contains(&green);
                let span = red.abs_diff(blue);
                if between && (75..=175).contains(&span) {
                    left |= red > blue && x < a + (u - a) / 3;
                    right |= blue > red && x >= u - (u - a) / 3;
                }
                core |= red.max(green).max(blue) <= 30;
            }
        }
        left && right && core
    };
    let ink = |x, y| {
        let p = rgb.get_pixel(x, y).0;
        if subpixel_ring {
            p[0].min(p[1]).min(p[2]) < 185
        } else {
            crate::pixel_ops::px_sat(p) <= 20 && crate::pixel_ops::luma(p) < 146
        }
    };
    let mut top = (b + d) / 2;
    let mut bottom = top;
    while top > t && (l..u).any(|x| ink(x, top - 1)) {
        top -= 1;
    }
    while bottom < v && (l..u).any(|x| ink(x, bottom)) {
        bottom += 1;
    }
    if bottom - top < (d - b) / 3 {
        return None;
    }
    let columns = (l..u)
        .filter(|&x| (top..bottom).filter(|&y| ink(x, y)).take(2).count() == 2)
        .collect::<Vec<_>>();
    let runs = columns.chunk_by(|a, b| b - a == 1).collect::<Vec<_>>();
    let n = number.len();
    let parts = runs.get(..n)?;
    let first = parts[0][0];
    let end = *parts.last()?.last()? + 1;
    let mut ys = (top..bottom).filter(|&y| (first..end).any(|x| ink(x, y)));
    let start = ys.next()?;
    let stop = ys.next_back()? + 1;
    let g = stop - start;
    if !(10..=110).contains(&g)
        || start < fy + 3
        || stop + 2 >= fv
        || first < fx + 5
        || end + 3 >= fu
        || (start..stop).any(|y| (first - 4..first).chain(end..end + 4).any(|x| ink(x, y)))
    {
        return None;
    }
    for (ch, run) in number.bytes().zip(parts) {
        let mut ys = (start..stop).filter(|&y| run.iter().any(|&x| ink(x, y)));
        let high = ys.next()?;
        let low = ys.next_back()? + 1;
        let width = run.len() as u32;
        if if ch == b'-' {
            // An isolated, short crossbar within the digit band. A long
            // wire, an underline or a clipped digit is not a minus sign.
            high < start + g / 3
                || low > start + g * 4 / 5
                || (low - high) * 4 > g
                || width * 5 < g
                || width * 4 > 3 * g
        } else if ch == b'.' {
            high < start + g * 2 / 3 || width * 3 > g
        } else {
            (low - high) * 4 < g * 3 || width * 4 < g || width > g
        } {
            return None;
        }
    }
    let mut suffix_crop = None;
    let unit = if embedded.is_some() {
        let separator = runs.get(n)?[0];
        if !(2..=4).contains(&(runs.len() - n))
            || separator - end < g / 5
            || separator - end > g
            || u - separator < g * 3 / 4
            || (suffix == "lp" && runs.len() != n + 2)
        {
            return None;
        }
        let cut = (end + separator) / 2;
        if spaced {
            // The split in the suffix is only an OCR agenda. Demand two
            // separate confirmations of the isolated suffix as well.
            let right = *runs.last()?.last()? + 1;
            let mut ys = (top..bottom).filter(|&y| (separator..right).any(|x| ink(x, y)));
            let y0 = ys.next()?;
            let y1 = ys.next_back()? + 1;
            let gh = y1 - y0;
            if gh * 2 < g || gh > g * 3 / 2 || right - separator < gh || right - separator > gh * 5
            {
                return None;
            }
            let (px, py) = (gh.div_ceil(5), gh / 4);
            let paper = *rgb.get_pixel(cut, start + g / 2);
            if crate::pixel_ops::px_sat(paper.0) > 18 || crate::pixel_ops::luma(paper.0) < 205 {
                return None;
            }
            let mut patch = RgbImage::from_pixel(right - separator + 2 * px, gh + 2 * py, paper);
            let letters =
                image::imageops::crop_imm(rgb, separator, y0, right - separator, gh).to_image();
            image::imageops::replace(&mut patch, &letters, i64::from(px), i64::from(py));
            suffix_crop = Some(patch);
        }
        Some((
            suffix.to_owned(),
            BoxN {
                x: cut as f32 / w as f32,
                w: (c - cut) as f32 / w as f32,
                ..r.rect
            },
        ))
    } else {
        if runs.len() != n {
            return None;
        }
        None
    };
    let (left_pad, bg) = left_paper(rgb, first, start, stop)?;
    let rect = BoxN {
        x: (first - left_pad) as f32 / w as f32,
        y: (start - 2) as f32 / h as f32,
        w: (end - first + left_pad + 2) as f32 / w as f32,
        h: (g + 4) as f32 / h as f32,
    };
    for other in rows
        .iter()
        .filter(|o| {
            o.uid != r.uid
                && o.uid != rows[target].uid
                && !shadows.contains(&o.uid)
                && o.rect.iou(rect) > 0.
        })
        .collect::<Vec<_>>()
    {
        if target == i
            || !automatic(other)
            || other.kind != Kind::Value
            || other.independently_confirmed
            || !other.numeric_only
            || !proposal.rect.contains_center(other.rect)
            || !((other.text.trim() == text.strip_suffix('.')? && r.rect.iou(other.rect) > 0.65)
                || (other.confidence? < 0.90
                    && other.text.trim().split_once('.')?.1 == rows[target].text.trim()
                    && other.rect.x > r.rect.x
                    && other.rect.x + other.rect.w <= adjacent?.x))
        {
            return None;
        }
        shadows.push(other.uid);
    }
    // Pad the OCR crop only. Never include even a partial unit or a frame rule.
    let crop = if temperature_zero {
        // Preserve the source antialiasing of a rounded single glyph. The
        // trusted unit supplies the cut, never any pixels to be erased.
        // Round only the right separator inwards. Derive the vertical
        // margins from the ink itself. Flooring both OCR edges can shift
        // the sample by a row between a native crop and a PDF projection.
        let c = ((proposal.rect.x + proposal.rect.w) * w as f32).floor() as u32;
        let before = start.saturating_sub(g / 8).max(fy + 1);
        let after = (stop + g.div_ceil(8)).min(fv - 1);
        if a > first
            || b > start
            || c < end
            || d < stop
            || (before..after).any(|y| (end..c).any(|x| ink(x, y)))
            || (before..start)
                .chain(stop..after)
                .any(|y| (a..end).any(|x| ink(x, y)))
        {
            return None;
        }
        image::imageops::crop_imm(rgb, a, before, c - a, after - before).to_image()
    } else {
        let (px, py) = (g * 5 / 12, (g / 6).max(2));
        let mut crop = RgbImage::from_pixel(end - first + px * 2, g + py * 2, bg);
        let digits = image::imageops::crop_imm(rgb, first, start, end - first, g).to_image();
        image::imageops::replace(&mut crop, &digits, i64::from(px), i64::from(py));
        crop
    };
    Some(Candidate {
        number,
        rect,
        unit,
        shadows,
        target,
        crop,
        suffix_crop,
    })
}

pub(super) fn verify(
    rgb: &RgbImage,
    rows: &mut Vec<Region>,
    cancel: &AtomicBool,
    mut read: impl FnMut(&RgbImage, bool) -> Result<Option<(String, f32)>>,
) -> Result<()> {
    let mut retired = std::collections::HashSet::new();
    let mut attempts = 0;
    for i in 0..rows.len() {
        check_cancel(cancel)?;
        if attempts == 32 {
            break;
        }
        if retired.contains(&rows[i].uid) {
            continue;
        }
        let Some(c) = candidate(rgb, rows, i) else {
            continue;
        };
        attempts += 1;
        let Some((fresh, score)) = read(&c.crop, false)? else {
            continue;
        };
        if fresh != c.number || score < 0.95 {
            continue;
        }
        if let Some((unit, rect)) = c.unit {
            let mut u = rows[i].clone();
            if let Some(patch) = c.suffix_crop {
                check_cancel(cancel)?;
                let Some((spelling, confidence)) = read(&patch, true)? else {
                    continue;
                };
                if !matches!(spelling.as_str(), "scfh" | "scth") || confidence < 0.95 {
                    continue;
                }
                u.confidence = Some(confidence);
                u.independently_confirmed = true;
            }
            u.uid = crate::model::new_region_id();
            u.kind = Kind::Unit;
            // Only resolve the f/t ambiguity after the closed FI/FIC field,
            // glyph separation and independent numeric check. Do not change
            // the raw OCR, an equipment tag or the pixels of the suffix.
            u.text = if unit == "scth" { "scfh".into() } else { unit };
            u.rect = rect;
            u.numeric_only = false;
            u.number_bbox = None;
            u.review_choice = Some(ReviewChoice::Keep);
            rows.push(u);
        }
        let value = &mut rows[c.target];
        value.kind = Kind::Value;
        value.text = c.number;
        value.rect = c.rect;
        value.number_bbox = Some(c.rect);
        value.independently_confirmed = true;
        value.numeric_only = true;
        value.confidence = Some(score);
        value.remove = true;
        value.removal_requested = true;
        retired.extend(c.shadows);
    }
    rows.retain(|r| !retired.contains(&r.uid));
    Ok(())
}

#[test]
fn a_curve_fringe_cannot_substitute_for_the_clear_column_beside_it() {
    let mut image = RgbImage::from_pixel(36, 40, image::Rgb([221; 3]));
    for y in 10..31 {
        image.put_pixel(7, y, image::Rgb([169; 3]));
    }
    assert_eq!(
        left_paper(&image, 10, 2, 38),
        Some((3, image::Rgb([221; 3])))
    );
    image.put_pixel(6, 11, image::Rgb([95; 3]));
    assert!(left_paper(&image, 10, 2, 38).is_none());
}
