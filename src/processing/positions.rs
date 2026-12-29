//! Confirmed canvas percentages have no faceplate chamber. Erase their bounded
//! glyph components without allowing a nearby valve to become an infill boundary.
use super::*;

pub(super) mod gauge;
mod split_zero;
pub(super) mod unread;

/// An integer valve opening on the canvas may have no background column
/// between the last digit and %. Require a distinct dark core per glyph.
/// Never bisect the full reading by its length or guess a missing unit.
pub(super) fn opening_geometry(img: &RgbImage, rect: BoxN, digits: &str) -> Option<(BoxN, BoxN)> {
    let (w, h) = img.dimensions();
    let (l, t, r, b) = rect.to_pixel_rect(w, h);
    let height = b - t;
    if !(1..=3).contains(&digits.len())
        || !digits.bytes().all(|c| c.is_ascii_digit())
        || !(8..=160).contains(&height)
        || r - l > height * 5
    {
        return None;
    }
    let mut cores = Vec::new();
    for x in l..r {
        if (t..b).any(|y| luma(img.get_pixel(x, y).0) < 88) {
            if let Some((_, end)) = cores.last_mut().filter(|(_, end)| *end == x) {
                *end += 1;
            } else {
                cores.push((x, x + 1));
            }
        }
    }
    if cores.len() != digits.len() + 1 {
        return None;
    }
    let (sign, end) = *cores.last()?;
    let digit_end = cores[digits.len() - 1].1;
    if (end - sign) * 2 < height || sign - digit_end > height / 2 {
        return None;
    }
    let stop = digit_stop(img, digit_end, sign, t, b);
    // The renderer already guards one extra source pixel left of a Unit.
    let x = (stop + 1) as f32 / w as f32;
    let number = BoxN {
        w: stop as f32 / w as f32 - rect.x,
        ..rect
    };
    let unit = BoxN {
        x,
        w: rect.x + rect.w - x,
        ..rect
    };
    (number.valid() && unit.valid()).then_some((number, unit))
}

// The left loop of % is high on the baseline. Where two antialias
// bands touch, keep its upper fringe and remove the central digit edge.
fn digit_stop(img: &RgbImage, digit_end: u32, sign: u32, t: u32, b: u32) -> u32 {
    let mut stop = sign;
    for x in (digit_end..sign).rev() {
        let mut n = 0;
        let mut sum = 0;
        for y in t..b {
            if luma(img.get_pixel(x, y).0) < 180 {
                n += 1;
                sum += y - t;
            }
        }
        if n == 0 || sum * 5 >= n * (b - t) * 2 {
            break;
        }
        stop = x;
    }
    stop
}

/// The review copy retains the compound OCR entry (e.g. "100%"). Give
/// cleanup and native QA only its measured digits, with the same UID. A
/// separate kept Unit protects the suffix even where antialiasing touches.
pub(super) fn assign_opening_numbers(page: &mut std::borrow::Cow<'_, Page>, settings: &Settings) {
    if !settings.remove_values || !settings.remove_dynamic_status {
        return;
    }
    for i in 0..page.regions.len() {
        let r = &page.regions[i];
        if r.kind != Kind::Status
            || r.manual
            || !r.independently_confirmed
            || r.number_bbox.is_none()
            || !region_is_removable(r, page, settings)
            || !r.numeric_unit_is_separated()
        {
            continue;
        }
        let Some(parsed) = crate::numeric::parse_numeric_reading(&r.text) else {
            continue;
        };
        if parsed.unit_suffix.as_deref() != Some("%") {
            continue;
        }
        let number = &mut page.to_mut().regions[i];
        number.rect = number.effective_numeric_rect();
        number.kind = Kind::Value;
        number.numeric_only = true;
        number.text = parsed.numeric_text;
    }
}

pub(super) fn confirmed_level_number(
    source: &RgbImage,
    page: &Page,
    region: &crate::model::Region,
) -> bool {
    if region.kind != Kind::Value
        || !region.independently_confirmed
        || !region.authorized_for_removal()
    {
        return false;
    }
    let Some(rect) = region.effective_numeric_rect().clipped_local(page.crop) else {
        return false;
    };
    let (w, h) = source.dimensions();
    let (a, b, c, d) = rect.to_pixel_rect(w, h);
    if d - b > 128
        || u64::from(c - a) * u64::from(d - b) > 65_536
        || color_dist(
            crate::cv::Tone::for_region(source, rect).canvas(),
            dominant(source),
        ) > 12.
    {
        return false;
    }
    let limit = crate::numeric::is_level_table_caption;
    let caption = page.regions.iter().any(|r| {
        r.kind == Kind::Label
            && limit(&r.text)
            && r.confidence.unwrap_or(0.) >= 0.85
            && r.rect.clipped_local(page.crop).is_some_and(|q| {
                q.x + q.w <= rect.x + 1. / w as f32
                    && (q.x + q.w - rect.x).abs() * w as f32 <= rect.h * h as f32 * 4.
                    && (q.y + q.h * 0.5 - rect.y - rect.h * 0.5).abs() <= rect.h.max(q.h) * 0.6
            })
    });
    caption
        && page.regions.iter().any(|r| {
            r.kind == Kind::Label
                && crate::numeric::is_level_table_heading(&r.text)
                && r.rect.clipped_local(page.crop).is_some_and(|q| {
                    q.y < rect.y
                        && rect.y - q.y <= rect.h.max(q.h) * 14.
                        && (q.x + q.w * 0.5 - rect.x - rect.w * 0.5).abs() <= q.w
                        && page
                            .regions
                            .iter()
                            .filter(|r| {
                                limit(&r.text)
                                    && r.rect.clipped_local(page.crop).is_some_and(|p| {
                                        p.y > q.y
                                            && p.y - q.y <= rect.h.max(q.h) * 14.
                                            && (p.x + p.w * 0.5 - q.x - q.w * 0.5).abs() <= q.w
                                    })
                            })
                            .count()
                            >= 3
                })
        })
}

/// Complete only the confirmed canvas text core. Unlike a field-chamber
/// heuristic, this does not mistake a nearby table rule for a glyph boundary.
/// Source-proved structures, units and explicit protections retain priority.
// Subpixel text can have stronger chroma than an alarm. Only relax the
// threshold in a separated BAD word with both polarities of the RGB ramp.
pub(super) fn isolated_bad_chroma(img: &RgbImage, rect: BoxN, canvas: [u8; 3]) -> u8 {
    let (x, y, r, b) = rect.to_pixel_rect(img.width(), img.height());
    let h = b - y;
    if !(16..=96).contains(&h) || !(h * 3 / 2..=h * 3).contains(&(r - x)) || canvas != [192; 3] {
        return 24;
    }
    let gap = |j| (x..r).all(|i| img.get_pixel(i, j).0 == canvas);
    let Some(first) = (y..y + h / 3).rev().find(|&j| gap(j)) else {
        return 24;
    };
    let Some(last) = (b - h / 3..b).find(|&j| gap(j)) else {
        return 24;
    };
    let mut edges = [0u32; 2];
    let mut black = 0;
    for j in y..b {
        for i in x..r {
            let p = img.get_pixel(i, j).0;
            let [red, green, blue] = p;
            if j <= first || j >= last {
                if px_sat(p) > 24 {
                    return 24;
                }
                continue;
            }
            if p.iter().any(|&c| c > canvas[0]) || px_sat(p) > 140 {
                return 24;
            }
            black += u32::from(p == [0; 3]);
            if red.abs_diff(blue) >= 60 && red.min(blue) <= green && green <= red.max(blue) {
                edges[usize::from(red > blue)] += 1;
            }
        }
    }
    if black >= h && edges.iter().all(|&n| n >= h) {
        140
    } else {
        24
    }
}

pub(super) fn clear_confirmed_canvas_ink(
    img: &mut RgbImage,
    rect: BoxN,
    hard: &[BoxN],
    units: &[BoxN],
    canvas: [u8; 3],
    static_points: &[(u32, u32)],
    max_chroma: u8,
) {
    let (w, h) = img.dimensions();
    let (a, b, c, d) = rect.to_pixel_rect(w, h);
    if u64::from(c - a) * u64::from(d - b) > 65_536 {
        return;
    }
    for y in b..d {
        for x in a..c {
            let p = img.get_pixel(x, y).0;
            if px_sat(p) <= max_chroma
                && color_dist(p, canvas) >= 6.
                && static_points.binary_search(&(x, y)).is_err()
                && !px_protected(x as usize, y as usize, w as usize, h as usize, hard, units)
            {
                img.put_pixel(x, y, Rgb(canvas));
            }
        }
    }
}

/// A separated numeric prefix of a valve percentage has the same canvas
/// geometry as a confirmed compound position. Do not invent a faceplate wall
/// from the valve directly above it.
pub(super) fn confirmed_canvas_number(
    source: &RgbImage,
    page: &Page,
    region: &crate::model::Region,
) -> bool {
    if region.kind != Kind::Value
        || !region.independently_confirmed
        || !region.authorized_for_removal()
    {
        return false;
    }
    let Some(parsed) = crate::numeric::parse_numeric_reading(&region.text) else {
        return false;
    };
    if parsed.has_unit_suffix || parsed.is_nan || !(0. ..=100.).contains(&parsed.canonical_value) {
        return false;
    }
    let Some(rect) = region.effective_numeric_rect().clipped_local(page.crop) else {
        return false;
    };
    let canvas = dominant(source);
    if color_dist(crate::cv::Tone::for_region(source, rect).canvas(), canvas) > 12. {
        return false;
    }
    let units = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Unit && r.text.trim() == "%")
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .filter(|u| {
            u.x >= rect.x + rect.w - 1. / source.width() as f32
                && u.x - rect.x - rect.w <= rect.h
                && (u.y + u.h * 0.5 - rect.y - rect.h * 0.5).abs() <= rect.h.max(u.h) * 0.6
        })
        .count();
    units == 1
        && page.regions.iter().any(|r| {
            r.kind == Kind::Tag
                && r.confidence.unwrap_or(0.) >= 0.85
                && crate::model::is_valve_tag(&r.text.to_ascii_uppercase())
                && r.rect.clipped_local(page.crop).is_some_and(|t| {
                    t.y < rect.y
                        && rect.y - t.y <= rect.h.max(t.h) * 10.
                        && (t.x + t.w * 0.5 - rect.x - rect.w * 0.5).abs() * source.width() as f32
                            <= rect.h * source.height() as f32 * 4.
                })
        })
}

fn clipped_position(
    image: &RgbImage,
    page: &Page,
    region: &crate::model::Region,
    rect: BoxN,
) -> Option<(u32, u32, u32, u32)> {
    let (w, h) = image.dimensions();
    let (l, t, r, b) = rect.to_pixel_rect(w, h);
    let height = b - t;
    if region.manual
        || region.kind != Kind::Value
        || !region.independently_confirmed
        || !region.authorized_for_removal()
        || !matches!(region.text.trim(), "0" | "1")
        || !(15..=128).contains(&height)
        || (r - l) * 4 > height
        || l <= 2 * height
    {
        return None;
    }
    let mid = (t + b) / 2;
    let percent = page.regions.iter().any(|u| {
        u.kind == Kind::Unit
            && !u.remove
            && u.text.trim() == "%"
            && u.rect.clipped_local(page.crop).is_some_and(|q| {
                let (a, top, _, bottom) = q.to_pixel_rect(w, h);
                a >= r && a - r <= height / 4 && top <= mid && mid < bottom
            })
    });
    if !percent
        || !page.regions.iter().any(|tag| {
            tag.kind == Kind::Tag
                && tag.confidence.unwrap_or(0.) >= 0.85
                && crate::model::is_valve_tag(&tag.text.to_ascii_uppercase())
                && tag.rect.clipped_local(page.crop).is_some_and(|q| {
                    let (a, _, c, d) = q.to_pixel_rect(w, h);
                    d <= t && t - d <= height * 8 && (a + c).abs_diff(l + r) <= height * 12
                })
        })
    {
        return None;
    }
    Some((l, t, r, b))
}

/// Some resampled zeros are recognized as a narrow "1" on the right stroke.
/// Prove a closed counter from the source before recovering the faint outer
/// fringe on the opposite stroke. No expansion towards the percent sign.
pub(super) fn clipped_digit_fringe(
    image: &RgbImage,
    page: &Page,
    region: &crate::model::Region,
    rect: BoxN,
) -> Option<Vec<(u32, u32)>> {
    let (l, t, r, b) = clipped_position(image, page, region, rect)?;
    let height = b - t;
    let mid = (t + b) / 2;
    let bg = dominant(image);
    if luma(bg) < 165 || px_sat(bg) > 16 {
        return None;
    }
    let quiet = |x, y| color_dist(image.get_pixel(x, y).0, bg) <= 6.;
    let dark = |x, y| {
        let p = image.get_pixel(x, y).0;
        px_sat(p) <= 16 && luma(p) <= luma(bg).saturating_sub(80)
    };
    let right = (l..r).find(|&x| dark(x, mid))?;
    // Fractional OCR coordinates may put the first column of the right
    // stroke just outside the box. Cross the counter before seeking its left.
    let left = (l - height * 3 / 4..l)
        .rev()
        .skip_while(|&x| !quiet(x, mid))
        .find(|&x| dark(x, mid))?;
    let center = (right + left) / 2;
    if right - left < height / 6 || !quiet(center, mid) || !quiet(center + 1, mid) {
        return None;
    }
    let top = (t..mid).rev().find(|&y| dark(center, y))?;
    let bottom = (mid + 1..b).find(|&y| dark(center, y))?;
    if bottom - top < height / 3 || bottom - top > height * 9 / 10 {
        return None;
    }
    let mut out = Vec::new();
    let mut rows = 0;
    for y in top + 1..bottom {
        if !dark(left, y) || !dark(right, y) {
            continue;
        }
        let mut x = left;
        while left - x < height / 5 && dark(x, y) {
            x -= 1;
        }
        let end = x;
        while end - x < height / 6 {
            let p = image.get_pixel(x, y).0;
            if px_sat(p) > 16 || luma(p) < luma(bg) - 70 || luma(p) > luma(bg) - 10 {
                break;
            }
            x -= 1;
        }
        if end > x
            && quiet(x, y)
            && quiet(x - 1, y)
            && (x + 1..=end).all(|a| quiet(a, top) && quiet(a, bottom))
        {
            out.extend((x + 1..=end).map(|a| (a, y)));
            rows += 1;
        }
    }
    (rows >= height / 4).then_some(out)
}

/// After infill, a resampled left stroke may leave a detached sliver.
/// Require a single rectangular band with matching faded tips on both ends
/// and a completely empty digit core. Uniform lines are never candidates.
fn finish_clipped_positions(
    image: &mut RgbImage,
    page: &Page,
    canvas: [u8; 3],
    edges: &[(u32, u32)],
) {
    let (w, h) = image.dimensions();
    for region in page.regions.iter().filter(|r| r.kind == Kind::Value) {
        let Some(rect) = region.effective_numeric_rect().clipped_local(page.crop) else {
            continue;
        };
        let Some((l, t, r, b)) = clipped_position(image, page, region, rect) else {
            continue;
        };
        let height = b - t;
        let mid = (t + b) / 2;
        let start = l - height * 3 / 4;
        let ink = |x, y| color_dist(image.get_pixel(x, y).0, canvas) > 6.;
        let Some(a) = (start..l).find(|&x| ink(x, mid)) else {
            continue;
        };
        let c = (a..l).find(|&x| !ink(x, mid)).unwrap_or(l);
        let top = (t..mid).find(|&y| ink(a, y)).unwrap_or(mid);
        let end = (mid..b).find(|&y| !ink(a, y)).unwrap_or(b);
        if a < start + 2
            || l - c < height / 5
            || c - a > height / 6
            || top < t + 2
            || end + 2 > b
            || end - top < height / 4
            || end - top > height * 2 / 3
            || (top + end).abs_diff(t + b) > height / 4
        {
            continue;
        }
        let shade = |x, y| luma(canvas).saturating_sub(luma(image.get_pixel(x, y).0));
        let peak = shade(a, mid);
        if !(24..=65).contains(&peak)
            || !(10..=peak - 8).contains(&shade(a, top))
            || shade(a, top).abs_diff(shade(a, end - 1)) > 3
            || !(t..b).all(|y| {
                (start..r).all(|x| {
                    if (a..c).contains(&x) && (top..end).contains(&y) {
                        px_sat(image.get_pixel(x, y).0) <= 8
                            && (10..=peak + 3).contains(&shade(x, y))
                            && shade(x, y).abs_diff(shade(a, y)) <= 3
                            && edges.binary_search(&(x, y)).is_err()
                    } else {
                        !ink(x, y)
                    }
                })
            })
            || page
                .regions
                .iter()
                .filter_map(|q| q.rect.clipped_local(page.crop))
                .any(|q| {
                    let (x, y, right, bottom) = q.to_pixel_rect(w, h);
                    x < c && right > a && y < end && bottom > top
                })
        {
            continue;
        }
        for y in top..end {
            for x in a..c {
                image.put_pixel(x, y, Rgb(canvas));
            }
        }
    }
}

pub(super) fn clean_canvas_position(
    img: &mut RgbImage,
    rect: BoxN,
    protected: &[BoxN],
    units: &[BoxN],
    canvas: [u8; 3],
    static_points: &[(u32, u32)],
) {
    let (w, h) = img.dimensions();
    let selected = crate::cv::readout::Readout::new(img, rect, canvas, None);
    let (sx, sy) = selected.origin;
    let (sw, sh) = selected.source.dimensions();
    let mut fringe = fringes::capture(img, rect, protected, units);
    let structural: std::collections::HashSet<_> = static_points
        .iter()
        .copied()
        .filter(|&(x, y)| x >= sx && x < sx + sw && y >= sy && y < sy + sh)
        .collect();
    fringe.exclude_structural(|point| structural.contains(&point));
    let glyph = (rect.h * h as f32).round() as u32;
    let aa = (glyph / 8).clamp(1, 5) as u8;
    let structural_mask = imageproc::morphology::dilate(
        &image::GrayImage::from_fn(sw, sh, |x, y| {
            image::Luma([if structural.contains(&(sx + x, sy + y)) {
                255
            } else {
                0
            }])
        }),
        imageproc::distance_transform::Norm::LInf,
        aa,
    );
    let mask = |values: &[bool]| {
        image::GrayImage::from_fn(sw, sh, |x, y| {
            image::Luma([if values[(y * sw + x) as usize] {
                255
            } else {
                0
            }])
        })
    };
    let expanded = imageproc::morphology::dilate(
        &mask(&selected.selected),
        imageproc::distance_transform::Norm::LInf,
        aa,
    );
    let protected_ink = imageproc::morphology::dilate(
        &mask(&selected.static_ink),
        imageproc::distance_transform::Norm::LInf,
        aa,
    );
    for y in 0..sh {
        for x in 0..sw {
            let i = (y * sw + x) as usize;
            let gx = (sx + x) as usize;
            let gy = (sy + y) as usize;
            let remove = selected.selected[i]
                || (expanded.get_pixel(x, y)[0] > 0
                    && protected_ink.get_pixel(x, y)[0] == 0
                    && color_dist(selected.source.get_pixel(x, y).0, canvas) >= 4.);
            if remove
                && !selected.static_ink[i]
                && structural_mask.get_pixel(x, y)[0] == 0
                && !px_protected(gx, gy, w as usize, h as usize, protected, units)
            {
                img.put_pixel(gx as u32, gy as u32, Rgb(canvas));
            }
        }
    }
    fringe.erase_confirmed(img);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ab_glyph::FontRef;
    use imageproc::drawing::draw_text_mut;

    fn opening_page(text: &str, rect: BoxN) -> Page {
        let mut page = Page::new(
            0,
            "Valve".into(),
            crate::model::Source::Image("unused".into()),
        );
        let mut reading = crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Status,
            text: text.into(),
            rect,
            manual: false,
            remove: true,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        };
        page.regions.push(reading.clone());
        reading.uid = crate::model::new_region_id();
        reading.kind = Kind::Tag;
        reading.text = "PV-1020-05".into();
        reading.remove = false;
        reading.rect.y -= rect.h * 1.75;
        page.regions.push(reading);
        page
    }

    #[test]
    fn opening_preserves_the_sign_and_the_original_status_identity() {
        let mut img = RgbImage::from_pixel(400, 240, Rgb([192; 3]));
        let font =
            FontRef::try_from_slice(include_bytes!("../../runtime/models/NotoSans-Regular.ttf"))
                .unwrap();
        draw_text_mut(&mut img, Rgb([20; 3]), 150, 125, 36., &font, "0");
        draw_text_mut(&mut img, Rgb([20; 3]), 172, 125, 36., &font, "%");
        let search = BoxN {
            x: 147. / 400.,
            y: 120. / 240.,
            w: 65. / 400.,
            h: 46. / 240.,
        };
        let rect = crate::cv::readout::Readout::new(&img, search, [192; 3], None)
            .bounds(img.dimensions())
            .unwrap();
        let page = opening_page("0%", rect);
        let original = DynamicImage::ImageRgb8(img.clone());
        let reviewed = operational_page(&original, &page);
        assert_eq!(reviewed.regions.len(), 3);
        assert_eq!(reviewed.regions[0].uid, page.regions[0].uid);
        assert_eq!(reviewed.regions[0].kind, Kind::Status);
        assert_eq!(reviewed.regions[0].text, "0%");
        assert_eq!(reviewed.regions[0].rect, rect);
        assert!(reviewed.regions[0].numeric_unit_is_separated());
        assert_eq!(reviewed.regions[2].kind, Kind::Unit);
        assert_eq!(reviewed.regions[2].text, "%");
        assert!(!reviewed.regions[2].remove);
        assert_eq!(
            operational_page(&original, &reviewed).regions,
            reviewed.regions
        );
        let settings = Settings {
            trim_system_chrome: false,
            ..Settings::default()
        };
        let after = clean(&original, &reviewed, &settings);
        let x = 172;
        let mut digits = 0;
        let mut percent = 0;
        for (i, j, p) in img.enumerate_pixels().filter(|(_, _, p)| p[0] < 120) {
            if i < x {
                digits += 1;
                assert!(
                    after.get_pixel(i, j)[0] >= 180,
                    "{i},{j}: {:?} {:?}",
                    after.get_pixel(i, j),
                    reviewed.regions
                );
            } else {
                percent += 1;
                assert_eq!(after.get_pixel(i, j), p);
            }
        }
        assert!(digits > 50 && percent > 50);
        for (remove_values, remove_dynamic_status) in [(false, true), (true, false)] {
            let opts = Settings {
                remove_values,
                remove_dynamic_status,
                ..settings.clone()
            };
            let mut plan = std::borrow::Cow::Borrowed(&reviewed);
            assign_opening_numbers(&mut plan, &opts);
            assert_eq!(plan.regions, reviewed.regions);
        }
    }

    #[test]
    fn opening_requires_distinct_cores_and_keeps_the_upper_loop_fringe() {
        let mut img = RgbImage::from_pixel(128, 128, Rgb([192; 3]));
        let rect = BoxN {
            x: 32. / 128.,
            y: 64. / 128.,
            w: 60. / 128.,
            h: 32. / 128.,
        };
        // Both pale bands have the same tone. Only the right one belongs
        // to the upper loop of the percent sign.
        for x in 34..52 {
            for y in 65..95 {
                if !(38..48).contains(&x) || !(69..91).contains(&y) {
                    img.put_pixel(x, y, Rgb([0; 3]));
                }
            }
        }
        for x in 52..56 {
            for y in 72..88 {
                img.put_pixel(x, y, Rgb([126; 3]));
            }
        }
        for x in 56..59 {
            for y in 69..79 {
                img.put_pixel(x, y, Rgb([126; 3]));
            }
        }
        assert!(opening_geometry(&img, rect, "0").is_none());
        for x in 59..89 {
            for y in 65..95 {
                if (152..=156).contains(&(x + y)) {
                    img.put_pixel(x, y, Rgb([0; 3]));
                }
            }
        }
        let (number, unit) = opening_geometry(&img, rect, "0").unwrap();
        assert_eq!(number.to_pixel_rect(128, 128).2, 56);
        assert_eq!(unit.to_pixel_rect(128, 128).0, 57);
        assert!(opening_geometry(&img, rect, "10").is_none());
        for x in 52..60 {
            img.put_pixel(x, 94, Rgb([0; 3]));
        }
        assert!(opening_geometry(&img, rect, "0").is_none());
    }

    #[test]
    fn bad_subpixels_need_both_polarities_and_separation_from_signal() {
        let canvas = [192; 3];
        let rect = BoxN {
            x: 0.,
            y: 0.,
            w: 1.,
            h: 1.,
        };
        let mut img = RgbImage::from_pixel(80, 40, Rgb(canvas));
        for x in 0..80 {
            img.put_pixel(x, 0, Rgb([95; 3]));
        }
        for x in [4, 22, 51] {
            for y in 8..36 {
                img.put_pixel(x, y, Rgb([75, 136, 192]));
                img.put_pixel(x + 1, y, Rgb([0; 3]));
                img.put_pixel(x + 2, y, Rgb([192, 164, 106]));
            }
        }
        assert_eq!(isolated_bad_chroma(&img, rect, canvas), 140);
        img.put_pixel(0, 10, Rgb([255, 0, 0]));
        assert_eq!(isolated_bad_chroma(&img, rect, canvas), 24);
        for y in 0..40 {
            img.put_pixel(0, y, Rgb([95; 3]));
        }
        assert_eq!(isolated_bad_chroma(&img, rect, canvas), 24);
    }

    #[test]
    fn clipped_valve_digit_recovers_only_the_left_antialias_strip() {
        // A vertical valve with a percent unit. The OCR detected the right
        // stroke of the zero as "1", leaving the left fringe outside its box.
        let mut source = RgbImage::from_pixel(512, 256, Rgb([192; 3]));
        let mut page = Page::new(
            0,
            "Valve".into(),
            crate::model::Source::Image("unused".into()),
        );
        let region = |kind, text: &str, x: f32, y: f32, w: f32, h: f32| crate::model::Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect: BoxN {
                x: x / 512.,
                y: y / 256.,
                w: w / 512.,
                h: h / 256.,
            },
            manual: false,
            remove: kind == Kind::Value,
            numeric_only: kind == Kind::Value,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: kind == Kind::Value,
            review_choice: None,
        };
        let value = region(Kind::Value, "1", 300., 100., 5., 40.);
        page.regions = vec![
            region(Kind::Tag, "PV-1020-05", 30., 13., 164., 32.),
            value.clone(),
            region(Kind::Unit, "%", 307., 105., 26., 30.),
        ];
        for y in 110..=134 {
            for x in 287..303 {
                if !(290..300).contains(&x) || y == 110 || y == 134 {
                    source.put_pixel(x, y, Rgb([0; 3]));
                }
            }
        }
        for y in 114..131 {
            for x in 283..287 {
                source.put_pixel(x, y, Rgb([147; 3]));
            }
        }
        for y in 70..170 {
            source.put_pixel(251, y, Rgb([60; 3]));
        }
        let font =
            FontRef::try_from_slice(include_bytes!("../../runtime/models/NotoSans-Regular.ttf"))
                .unwrap();
        draw_text_mut(&mut source, Rgb([0; 3]), 307, 105, 27., &font, "%");
        let recovered = numeric_geometry::side_glyphs(&source, &page, &value);
        assert_eq!(recovered.len(), 4 * 17);
        assert!(recovered
            .iter()
            .all(|&(x, y)| (283..287).contains(&x) && (114..131).contains(&y)));
        let mut shifted = value.clone();
        shifted.rect.x += 1. / 512.;
        assert_eq!(
            numeric_geometry::side_glyphs(&source, &page, &shifted),
            recovered
        );

        // The antialiasing that survives a partial mask is three columns
        // wide, with paler ends. The valve stem and percent remain untouched.
        let mut expected = source.clone();
        for y in 100..140 {
            for x in 270..305 {
                expected.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        let mut masked = expected.clone();
        for y in 114..131 {
            let tone = if (118..128).contains(&y) { 147 } else { 166 };
            for x in 283..286 {
                masked.put_pixel(x, y, Rgb([tone; 3]));
            }
        }
        let mut pinned = masked.clone();
        gauge::erase_unread(&mut pinned, &page, [192; 3], &[(284, 120)]);
        assert!(pinned == masked);
        let mut uniform = masked.clone();
        for y in 114..131 {
            for x in 283..286 {
                uniform.put_pixel(x, y, Rgb([147; 3]));
            }
        }
        let line = uniform.clone();
        gauge::erase_unread(&mut uniform, &page, [192; 3], &[]);
        assert!(uniform == line);
        gauge::erase_unread(&mut masked, &page, [192; 3], &[]);
        assert!(masked == expected);
        // A continuation past the digit is a line, even if it is equally faint.
        let mut crossing = source.clone();
        for y in 70..170 {
            for x in 283..287 {
                crossing.put_pixel(x, y, Rgb([147; 3]));
            }
        }
        assert!(numeric_geometry::side_glyphs(&crossing, &page, &value).is_empty());
        let mut open = source.clone();
        for x in 290..300 {
            open.put_pixel(x, 110, Rgb([192; 3]));
        }
        assert!(numeric_geometry::side_glyphs(&open, &page, &value).is_empty());
        page.regions.pop();
        assert!(numeric_geometry::side_glyphs(&source, &page, &value).is_empty());
    }

    #[test]
    fn gray_level_table_numbers_clear_without_damaging_captions_mm_or_rules() {
        let font =
            FontRef::try_from_slice(include_bytes!("../../runtime/models/NotoSans-Regular.ttf"))
                .unwrap();
        let mut source = RgbImage::from_pixel(700, 700, Rgb([192; 3]));
        let mut page = Page::new(
            0,
            "level table".into(),
            crate::model::Source::Image("unused".into()),
        );
        let region = |kind, text: &str, x: f32, y: f32, w: f32, h: f32| crate::model::Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect: BoxN {
                x: x / 700.,
                y: y / 700.,
                w: w / 700.,
                h: h / 700.,
            },
            manual: false,
            remove: kind == Kind::Value,
            numeric_only: kind == Kind::Value,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: kind == Kind::Value,
            review_choice: None,
        };
        page.regions
            .push(region(Kind::Label, "LEVEL SETTING", 90., 75., 300., 30.));
        for (i, (caption, value)) in [
            ("LAHH", "1000"),
            ("LAH", "850"),
            ("NLL", "650"),
            ("LAL", "450"),
            ("LALL", "300"),
            ("BOTTOM OF TANK :", "0"),
        ]
        .iter()
        .enumerate()
        {
            let y = 130 + i as i32 * 60;
            draw_text_mut(&mut source, Rgb([128; 3]), 95, y, 30., &font, caption);
            draw_text_mut(&mut source, Rgb([128; 3]), 430, y, 30., &font, value);
            draw_text_mut(&mut source, Rgb([128; 3]), 510, y, 30., &font, "mm");
            page.regions.extend([
                region(Kind::Label, caption, 92., y as f32, 300., 36.),
                region(Kind::Value, value, 427., y as f32, 80., 36.),
                region(Kind::Unit, "mm", 508., y as f32, 60., 36.),
            ]);
        }
        for y in [120, 130, 131, 132, 133, 485] {
            for x in 80..620 {
                source.put_pixel(x, y, Rgb([100; 3]));
            }
        }
        // Caption ink above a thick header makes the other three rule rows
        // fail the generic quiet-flank test, as in a tight source table.
        for y in 124..127 {
            for x in 80..225 {
                source.put_pixel(x, y, Rgb([100; 3]));
            }
        }
        let settings = Settings {
            trim_system_chrome: false,
            deskew: false,
            ..Settings::default()
        };
        let after = super::super::clean(&DynamicImage::ImageRgb8(source.clone()), &page, &settings);
        for r in &page.regions {
            let (a, b, c, d) = r.rect.to_pixel_rect(700, 700);
            if r.kind == Kind::Value {
                assert!(confirmed_level_number(&source, &page, r));
                for y in b..d {
                    for x in a..c {
                        if (130..=133).contains(&y) {
                            assert_eq!(after.get_pixel(x, y), source.get_pixel(x, y));
                        } else {
                            assert!(after.get_pixel(x, y).0.iter().all(|v| v.abs_diff(192) <= 5));
                        }
                    }
                }
            } else {
                for y in b..d {
                    for x in a..c {
                        assert_eq!(after.get_pixel(x, y), source.get_pixel(x, y));
                    }
                }
            }
        }
        for y in [120, 130, 131, 132, 133, 485] {
            for x in 80..620 {
                assert_eq!(after.get_pixel(x, y), source.get_pixel(x, y));
            }
        }
        let audit = validation::Audit::capture(&source, &page, &settings, 0).finish(&after);
        assert_eq!(
            audit.remaining_values + audit.damaged_edges + audit.damaged_protected,
            0
        );
    }

    #[test]
    fn confirmed_position_preserves_source_proved_static_points_inside_its_core() {
        let mut original = RgbImage::from_pixel(400, 180, Rgb([192; 3]));
        let font =
            FontRef::try_from_slice(include_bytes!("../../runtime/models/NotoSans-Regular.ttf"))
                .unwrap();
        draw_text_mut(&mut original, Rgb([20; 3]), 100, 80, 36., &font, "0%");
        let letters = original.clone();
        let rect = BoxN {
            x: 98. / 400.,
            y: 75. / 180.,
            w: 85. / 400.,
            h: 48. / 180.,
        };
        let static_points: Vec<_> = (170..172)
            .flat_map(|x| (90..100).map(move |y| (x, y)))
            .collect();
        assert_eq!(static_points.len(), 20);
        for &(x, y) in &static_points {
            original.put_pixel(x, y, Rgb([20; 3]));
        }
        for y in 90..100 {
            original.put_pixel(169, y, Rgb([182; 3]));
        }
        let readout = crate::cv::readout::Readout::new(&original, rect, [192; 3], None);
        assert!(
            readout.points().contains(&(170, 90)),
            "The bounded static stroke can otherwise be mistaken for a glyph"
        );
        let mut without_proof = original.clone();
        clean_canvas_position(&mut without_proof, rect, &[], &[], [192; 3], &[]);
        assert_eq!(without_proof.get_pixel(170, 90).0, [192; 3]);
        let mut cleaned = original.clone();
        clean_canvas_position(&mut cleaned, rect, &[], &[], [192; 3], &static_points);
        for y in 90..100 {
            for x in 169..172 {
                assert_eq!(
                    cleaned.get_pixel(x, y),
                    original.get_pixel(x, y),
                    "Static stroke or AA damaged at {x},{y}"
                );
            }
        }
        let mut erased = 0;
        for (x, y, pixel) in letters.enumerate_pixels() {
            if luma(pixel.0) < 150 {
                assert_eq!(cleaned.get_pixel(x, y).0, [192; 3], "reading at {x},{y}");
                erased += 1;
            }
        }
        assert!(erased > 100, "The confirmed reading must still be removed");
    }

    #[test]
    fn confirmed_position_preserves_an_automatic_unit_crossing_the_core_by_one_pixel() {
        let mut original = RgbImage::from_pixel(240, 160, Rgb([192; 3]));
        for y in 68..80 {
            for x in 100..103 {
                original.put_pixel(x, y, Rgb([20; 3]));
            }
            for x in 119..121 {
                original.put_pixel(x, y, Rgb([20; 3]));
            }
        }
        let rect = BoxN {
            x: 98. / 240.,
            y: 65. / 160.,
            w: 22. / 240.,
            h: 21. / 160.,
        };
        let unit = crate::model::Region {
            text: "%".into(),
            kind: Kind::Unit,
            rect: BoxN {
                x: 119. / 240.,
                y: 68. / 160.,
                w: 4. / 240.,
                h: 12. / 160.,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        };
        assert!(!unit.manual && unit.review_choice.is_none());
        let readout = crate::cv::readout::Readout::new(&original, rect, [192; 3], None);
        assert!(readout.points().iter().all(|&(x, _)| x < 119));
        let mut without_unit = original.clone();
        clean_canvas_position(&mut without_unit, rect, &[], &[], [192; 3], &[]);
        assert_eq!(without_unit.get_pixel(119, 70).0, [192; 3]);
        assert_eq!(without_unit.get_pixel(120, 70).0, [192; 3]);
        let mut cleaned = original.clone();
        clean_canvas_position(&mut cleaned, rect, &[], &[unit.rect], [192; 3], &[]);
        let mut preserved = 0;
        let mut erased = 0;
        for y in 68..80 {
            for x in 119..121 {
                assert_eq!(cleaned.get_pixel(x, y), original.get_pixel(x, y));
                preserved += 1;
            }
            for x in 100..103 {
                assert_eq!(cleaned.get_pixel(x, y).0, [192; 3]);
                erased += 1;
            }
        }
        assert_eq!(preserved, 24);
        assert_eq!(erased, 36);
    }

    #[test]
    fn confirmed_position_erases_letters_and_keeps_the_neighboring_valve_complete() {
        let mut image = RgbImage::from_pixel(400, 180, Rgb([192; 3]));
        let font =
            FontRef::try_from_slice(include_bytes!("../../runtime/models/NotoSans-Regular.ttf"))
                .unwrap();
        draw_text_mut(&mut image, Rgb([20; 3]), 100, 80, 36., &font, "0%");
        let text_source = image.clone();
        for y in 60..140 {
            image.put_pixel(170 + (y - 60) / 2, y, Rgb([20; 3]));
        }
        let original = image.clone();
        let rect = BoxN {
            x: 98. / 400.,
            y: 75. / 180.,
            w: 85. / 400.,
            h: 48. / 180.,
        };
        let mut page = Page::new(
            0,
            "position".into(),
            crate::model::Source::Image("synthetic.png".into()),
        );
        page.regions.push(crate::model::Region {
            text: "0%".into(),
            kind: Kind::Status,
            rect,
            manual: false,
            remove: true,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        });
        let audit = validation::Audit::capture(&image, &page, &Settings::default(), 0);
        clean_canvas_position(
            &mut image,
            BoxN {
                x: 98. / 400.,
                y: 75. / 180.,
                w: 85. / 400.,
                h: 48. / 180.,
            },
            &[],
            &[],
            [192; 3],
            &[],
        );
        let mut clipped = original.clone();
        clean_canvas_position(
            &mut clipped,
            BoxN {
                h: 37. / 180.,
                ..rect
            },
            &[],
            &[],
            [192; 3],
            &[],
        );
        assert_eq!(
            clipped, image,
            "A clipped OCR bottom must not leave half of a confirmed percent glyph"
        );
        for y in 60..140 {
            let x = 170 + (y - 60) / 2;
            assert_eq!(
                image.get_pixel(x, y),
                original.get_pixel(x, y),
                "valve at {x},{y}"
            );
        }
        for y in 80..115 {
            for x in 100..156 {
                if luma(text_source.get_pixel(x, y).0) < 188 {
                    assert_eq!(image.get_pixel(x, y).0, [192; 3], "digit at {x},{y}");
                }
            }
        }
        let report = audit.finish(&image);
        assert_eq!(
            report.remaining_status, 0,
            "The preserved valve is not residual numeric ink"
        );
        assert_eq!(report.pending, 0);
        page.regions.push(crate::model::Region {
            text: "keep".into(),
            kind: Kind::Protect,
            rect,
            manual: true,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: None,
            independently_confirmed: false,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        });
        let kept =
            validation::Audit::capture(&original, &page, &Settings::default(), 0).finish(&original);
        assert_eq!(
            kept.remaining_status, 0,
            "QA respects an explicit user keep"
        );
        assert_eq!(kept.pending, 0);
    }
}
