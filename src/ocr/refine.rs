//! Final evidence checks, run for newly recognized and cached automatic rows.
//! The review merge happens afterwards. No screen IDs or QA references enter OCR.
use super::*;
use crate::domain_profile::{is_pdcv_tag, ASUO, LCP, MOS, MSUO, UCP};
use crate::model::ReviewChoice;
use std::collections::HashSet;

mod bad_fragments;
mod clipped_text;
mod flow_mode;
mod inverse_zero;
mod mode_fragment;
mod nested_readings;
mod output_alarm;
mod paired_reading;
mod setpoint_current;
mod status_fragments;
mod trimmed_zero;
mod trip_hint;
mod unit_split;

fn reliable(r: &Region) -> bool {
    !r.manual
        && r.confidence.unwrap_or_default() >= 0.90
        && r.rect.valid()
        && r.review_choice != Some(ReviewChoice::Pending)
}

fn adjacent_number(rows: &[Region], unit: BoxN) -> bool {
    rows.iter().any(|r| {
        let b = r.rect;
        let gap = unit.x - b.x - b.w;
        reliable(r)
            && r.kind == Kind::Value
            && r.independently_confirmed
            && gap >= -b.w * 0.1
            && gap <= b.w * 1.8
            && (unit.y + unit.h * 0.5 - b.y - b.h * 0.5).abs() <= b.h.max(unit.h) * 0.45
    })
}

/// Distinguish a numbered pipeline fitting from a date, range or table row.
/// Require both black horizontal piping and a perpendicular stem close to the label.
fn fitting(rgb: &RgbImage, b: BoxN) -> bool {
    let (w, h) = rgb.dimensions();
    let (x, y, r, v) = b.to_pixel_rect(w, h);
    let g = v - y;
    if !(12..=100).contains(&g) || r - x < g * 3 || r - x > g * 6 {
        return false;
    }
    let left = x.saturating_sub(g * 2);
    let right = (r + 2 * g).min(w);
    let ink = |i, j| crate::pixel_ops::luma(rgb.get_pixel(i, j).0) < 120;
    let mut horizontal = false;
    let mut vertical = false;
    for (start, stop) in [(v, (v + g * 2).min(h)), (y.saturating_sub(g * 2), y)] {
        horizontal |=
            (start..stop).any(|j| (left..right).filter(|&i| ink(i, j)).count() >= g as usize);
        vertical |=
            (left..right).any(|i| (start..stop).filter(|&j| ink(i, j)).count() * 3 >= g as usize);
    }
    horizontal && vertical
}

/// Locate a token within a sentence by the blank columns between words.
/// Keep the complete engineering note and extract the position separately.
fn embedded(rgb: &RgbImage, r: &Region) -> Option<Region> {
    let t = r.text.trim();
    let (s, start, end, kind) = if r.kind == Kind::Tag && t.contains(' ') {
        let mut tags = tag_re()
            .find_iter(t)
            .filter(|m| normalize_tag(m.as_str()).is_some());
        let hit = tags.next()?;
        if tags.next().is_some()
            || hit.as_str().len() < 8
            || hit.as_str().matches('-').count() != 2
            || !hit.as_str().is_ascii()
            || t.len() < hit.as_str().len() + 5
        {
            return None;
        }
        (hit.as_str(), hit.start(), hit.end(), Kind::Tag)
    } else if r.kind == Kind::Label && matches!(t, "Totalizer DAY=" | "Totalizer CUM=") {
        ("Totalizer", 0, 9, Kind::Label)
    } else {
        return None;
    };
    let (w, h) = rgb.dimensions();
    let (l, y, right, b) = r.rect.to_pixel_rect(w, h);
    let g = b - y;
    if !(14..=110).contains(&g) || right - l > 2600 || !t.is_ascii() {
        return None;
    }
    let sep = |index: usize| -> Option<u32> {
        if index == 0 {
            return Some(l);
        }
        if index == t.len() {
            return Some(right);
        }
        let pos = l + (right - l) * index as u32 / t.len() as u32;
        let quiet = |x| (y..b).all(|j| crate::pixel_ops::luma(rgb.get_pixel(x, j).0) > 148);
        let mut best = None;
        let mut n = 0;
        for x in pos.saturating_sub(g).max(l)..(pos + g).min(right) {
            if quiet(x) {
                n += 1;
            } else {
                n = 0;
            }
            if n >= g / 4 && best.is_none_or(|(count, _)| n > count) {
                best = Some((n, x - n / 2));
            }
        }
        best.map(|(_, x)| x)
    };
    let (x, end) = (sep(start)?, sep(end)?);
    if end <= x || (end - x) * 3 < g * s.len() as u32 || end - x > g * s.len() as u32 {
        return None;
    }
    let mut part = r.clone();
    part.uid = crate::model::new_region_id();
    part.kind = kind;
    part.text = s.into();
    part.rect.x = x as f32 / w as f32;
    part.rect.w = (end - x) as f32 / w as f32;
    part.independently_confirmed = false;
    Some(part)
}

fn split_controller(rgb: &RgbImage, r: &Region, rows: &[Region]) -> Option<(BoxN, BoxN, String)> {
    use crate::experion_theme::navigation_name;
    let caption = r.text.split_whitespace().collect::<String>();
    let (_, name) = caption.split_once(':')?;
    if r.kind != Kind::Label || !caption.starts_with("CTRL:") || !navigation_name(name) {
        return None;
    }
    let p = r.rect;
    if !rows.iter().any(|a| {
        a.kind == Kind::Label
            && reliable(a)
            && navigation_name(&a.text)
            && !a.text.trim().eq_ignore_ascii_case(name)
            && a.rect.x >= p.x + p.w
            && a.rect.x - p.x - p.w <= p.w * 0.4
            && (a.rect.y - p.y).abs() < p.h * 0.4
    }) {
        return None;
    }
    let (w, h) = rgb.dimensions();
    let (x, y, end, b) = p.to_pixel_rect(w, h);
    if !(16..=110).contains(&(b - y)) || end - x < 4 * (b - y) || end - x > 12 * (b - y) {
        return None;
    }
    let dark = |i| {
        (y..b)
            .filter(|&j| {
                let q = rgb.get_pixel(i, j).0;
                crate::pixel_ops::px_sat(q) <= 12 && (85..=130).contains(&crate::pixel_ops::luma(q))
            })
            .count()
            * 10
            >= (b - y) as usize * 8
    };
    let cut = (x + (end - x) / 3..x + (end - x) * 2 / 3).find(|&i| (i..i + 4).all(dark))?;
    if (cut..end).filter(|&i| dark(i)).count() * 5 < (end - cut) as usize {
        return None;
    }
    let mid = cut as f32 / w as f32;
    Some((
        BoxN { w: mid - p.x, ..p },
        BoxN {
            x: mid,
            w: p.x + p.w - mid,
            ..p
        },
        name.to_owned(),
    ))
}

fn captions(rows: &mut Vec<Region>, rgb: &RgbImage) {
    static ISA: OnceLock<Regex> = OnceLock::new();
    static EQUIPMENT: OnceLock<Regex> = OnceLock::new();
    static FITTING: OnceLock<Regex> = OnceLock::new();
    let isa = ISA.get_or_init(|| Regex::new(r"^[AEFPTL]l-[0-9]{4}[A-Z]?-[0-9]{2}[A-Z]?$").unwrap());
    let equipment =
        EQUIPMENT.get_or_init(|| Regex::new(r"^UA[0-9]P[0-9](?:PT|TT|LT|FT)[0-9]{2}$").unwrap());
    let number = FITTING.get_or_init(|| Regex::new(r"^[0-9]{4}-[0-9]{3}$").unwrap());
    let mut extra = Vec::new();
    for i in 0..rows.len() {
        let r = &rows[i];
        if !reliable(r) || r.remove || r.removal_requested {
            continue;
        }
        let t = r.text.trim();
        if let Some((caption, button, name)) = split_controller(rgb, r, rows) {
            let mut peer = r.clone();
            peer.uid = crate::model::new_region_id();
            peer.text = name;
            peer.rect = button;
            extra.push(peer);
            rows[i].text = "CTRL :".into();
            rows[i].rect = caption;
        } else if let Some(part) = embedded(rgb, r) {
            if !rows
                .iter()
                .any(|x| x.kind == part.kind && x.text == part.text && x.rect.iou(part.rect) > 0.35)
            {
                if part.kind == Kind::Tag {
                    rows[i].kind = Kind::Label;
                }
                extra.push(part);
            }
        } else if r.kind == Kind::Tag && isa.is_match(t) {
            // OCR lower-case ell only. A real upper-case L is never rewritten.
            rows[i].text = t.replacen('l', "I", 1);
        } else if r.kind == Kind::Label {
            if matches!(t, LCP | UCP | MOS) && crate::safety::preserved_badge(r) {
                rows[i].kind = Kind::Status;
            } else if equipment.is_match(t) || (number.is_match(t) && fitting(rgb, r.rect)) {
                rows[i].kind = Kind::Tag;
            } else if matches!(t, "Hours" | "Seconds" | "Minutes") && adjacent_number(rows, r.rect)
            {
                rows[i].kind = Kind::Unit;
            } else if r.independently_confirmed && r.review_choice.is_none() {
                let Some((primary, suffix)) = ["μS/cm", "µS/cm", "pls/m3", "PF", "pf", "MVAR"]
                    .iter()
                    .find_map(|u| t.strip_suffix(u).map(|a| (a.trim(), *u)))
                else {
                    continue;
                };
                if !numeric::parse_numeric_reading(primary).is_some_and(|p| !p.has_unit_suffix) {
                    continue;
                }
                let Some((value, unit)) = split_number_unit_with_upscale_fallback(
                    rgb,
                    r.rect,
                    primary.chars().count(),
                    suffix.chars().count(),
                ) else {
                    continue;
                };
                if value.x + value.w > unit.x + 1. / rgb.width() as f32 {
                    continue;
                }
                let mut u = r.clone();
                u.text = suffix.into();
                u.kind = Kind::Unit;
                u.rect = unit;
                u.uid = crate::model::new_region_id();
                u.numeric_only = false;
                u.number_bbox = None;
                extra.push(u);
                let text = primary.to_string();
                let v = &mut rows[i];
                v.text = text;
                v.rect = value;
                v.kind = Kind::Value;
                v.number_bbox = Some(value);
                v.numeric_only = true;
                v.remove = true;
            }
        }
    }
    rows.extend(extra);
    let mut drop = HashSet::new();
    for (i, a) in rows.iter().enumerate() {
        if !reliable(a)
            || a.remove
            || !matches!(a.kind, Kind::Tag | Kind::Unit)
            || drop.contains(&i)
        {
            continue;
        }
        for (j, b) in rows.iter().enumerate().skip(i + 1) {
            if reliable(b)
                && a.kind == b.kind
                && a.text == b.text
                && !b.remove
                && a.review_choice == b.review_choice
                && (a.rect.iou(b.rect) >= 0.80
                    || a.kind == Kind::Unit
                        && a.text.len() >= 3
                        && a.independently_confirmed
                        && a.rect.iou(b.rect) >= 0.50
                        && a.rect.contains_center(b.rect)
                        && b.rect.contains_center(a.rect))
                && a.independently_confirmed == b.independently_confirmed
            {
                if a.confidence >= b.confidence {
                    drop.insert(j);
                } else {
                    drop.insert(i);
                    break;
                }
            }
        }
    }
    let mut i = 0;
    rows.retain(|_| {
        i += 1;
        !drop.contains(&(i - 1))
    });
}

// Some pressure-differential valve positions arrive as two independent
// readings. Require a complete local reread and the centered valve tag.
fn split_positions(
    rgb: &RgbImage,
    rows: &mut Vec<Region>,
    models: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    let mut taken = HashSet::new();
    for i in 0..rows.len() {
        let r = &rows[i];
        if !reliable(r)
            || !r.independently_confirmed
            || !r.authorized_for_removal()
            || !matches!(r.text.as_str(), "0" | "100")
        {
            continue;
        }
        let b = r.rect;
        let mut peers = rows.iter().filter(|u| {
            u.kind == Kind::Unit
                && reliable(u)
                && u.text.trim() == "%"
                && u.independently_confirmed
                && !taken.contains(&u.uid)
                && (u.rect.x - b.x - b.w).abs() < u.rect.w * 0.4
                && (u.rect.y - b.y).abs() < b.h * 0.2
        });
        let Some(u) = peers.next() else {
            continue;
        };
        if peers.next().is_some() {
            continue;
        }
        let Some(frame) = union_boxes(&[b, u.rect]) else {
            continue;
        };
        if !rows.iter().any(|t| {
            t.kind == Kind::Tag
                && reliable(t)
                && is_pdcv_tag(&t.text)
                && (frame.x + frame.w * 0.5 - t.rect.x - t.rect.w * 0.5).abs() < frame.w * 0.4
                && (t.rect.h * 2.0..=t.rect.h * 6.0).contains(&(frame.y - t.rect.y))
        }) {
            continue;
        }
        if crate::cv::Tone::for_region(rgb, frame)
            .canvas()
            .into_iter()
            .zip(crate::pixel_ops::dominant(rgb))
            .any(|(a, b)| a.abs_diff(b) > 10)
        {
            continue;
        }
        let text = format!("{}%", r.text);
        if !field_checks::reread(models, rgb, frame, cancel)?
            .is_some_and(|(t, _)| t.replace(' ', "") == text)
        {
            continue;
        }
        taken.insert(u.uid);
        let v = &mut rows[i];
        v.rect = frame;
        v.text = text;
        v.numeric_only = false;
        v.number_bbox = None;
        v.kind = Kind::Status;
    }
    rows.retain(|r| !taken.contains(&r.uid));
    Ok(())
}

/// In clipped totalizer cells, preserve the exact suffix lettering even
/// when its final glyph cannot be resolved. Only the re-read digit can be
/// cleared. Require the DAY/CUM table, FQI tag and an unambiguous split.
fn totalizers(
    rgb: &RgbImage,
    rows: &mut Vec<Region>,
    models: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    let mut resolved: Vec<(BoxN, Region, Region)> = vec![];
    let mut budget = 24;
    for r in rows
        .iter()
        .filter(|r| reliable(r) && r.kind == Kind::Label && r.review_choice.is_none())
    {
        let t = r.text.replace(' ', "");
        let Some(num) = t.strip_suffix("MMSCI") else {
            continue;
        };
        if num.len() != 1
            || !num.as_bytes()[0].is_ascii_digit()
            || budget == 0
            || resolved.iter().any(|(rect, _, _)| rect.iou(r.rect) > 0.6)
        {
            continue;
        }
        let b = r.rect;
        let near = |s: &str| {
            rows.iter().any(|a| {
                reliable(a)
                    && a.text.trim() == s
                    && a.rect.x < b.x
                    && b.x - a.rect.x < b.w * 2.0
                    && (a.rect.y - b.y).abs() < b.h * 1.7
            })
        };
        if !near("DAY")
            || !near("CUM")
            || !rows.iter().any(|a| {
                reliable(a)
                    && a.kind == Kind::Tag
                    && a.text.starts_with("FQI-")
                    && (a.rect.x - b.x).abs() < b.w
                    && a.rect.y < b.y
                    && b.y - a.rect.y < b.h * 2.
            })
        {
            continue;
        }
        let Some((digit, suffix)) = split_number_unit_with_upscale_fallback(rgb, b, 1, 5) else {
            continue;
        };
        if digit.w * 3. > b.w || digit.x + digit.w > suffix.x + 1. / rgb.width() as f32 {
            continue;
        }
        budget -= 1;
        if !field_checks::reread(models, rgb, digit, cancel)?.is_some_and(|(value, _)| value == num)
        {
            continue;
        }
        let mut value = r.clone();
        value.text = num.into();
        value.kind = Kind::Value;
        value.numeric_only = true;
        value.independently_confirmed = true;
        value.rect = digit;
        value.number_bbox = Some(digit);
        value.remove = true;
        let mut unit = r.clone();
        unit.text = "MMSCI".into();
        unit.rect = suffix;
        unit.uid = crate::model::new_region_id();
        unit.kind = Kind::Unit;
        unit.independently_confirmed = false;
        unit.remove = false;
        resolved.push((b, value, unit));
    }
    for (b, value, unit) in resolved {
        rows.retain(|a| {
            a.manual
                || a.kind != Kind::Label
                || a.review_choice.is_some()
                || a.rect.iou(b) < 0.6
                || a.text.replace(' ', "") != format!("{}{}", value.text, unit.text)
        });
        rows.extend([value, unit]);
    }
    Ok(())
}

/// A mode read from a specific controller feedback field is distinct
/// from a static AUTO button. Override plates also need a source frame,
/// instrument and neighbouring value. A pending human decision wins.
fn panel_states(
    rgb: &RgbImage,
    rows: &mut [Region],
    models: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    let mut budget = 24;
    for i in 0..rows.len() {
        let r = &rows[i];
        let word = r.text.trim();
        if r.manual
            || r.kind != Kind::Label
            || r.confidence.unwrap_or_default() < 0.90
            || r.review_choice.is_some_and(|c| c != ReviewChoice::Pending)
            || !matches!(word, ASUO | MSUO | "AUTO")
            || budget == 0
        {
            continue;
        }
        let b = r.rect;
        let anchor = |t: &Region| {
            reliable(t)
                && t.kind == Kind::Tag
                && t.rect.y < b.y
                && b.y - t.rect.y < b.h.max(t.rect.h) * 4.5
                && (t.rect.x - b.x).abs() < b.w * 2.
        };
        if !rows.iter().any(anchor) {
            continue;
        }
        budget -= 1;
        if word == "AUTO" {
            if !rows
                .iter()
                .any(|t| anchor(t) && t.text.contains("-CTR-AU-"))
                || discrete_fields::bright_frame(rgb, b).is_none()
                || !field_checks::reread(models, rgb, b, cancel)?.is_some_and(|(t, _)| t == word)
            {
                continue;
            }
        } else {
            if !rows.iter().any(|v| {
                v.kind == Kind::Value
                    && v.independently_confirmed
                    && (v.rect.x - b.x).abs() <= b.w * 1.5
                    && (v.rect.y - b.y).abs() <= b.h * 3.
            }) {
                continue;
            }
            let field = overrides::framed_word(rgb, b)
                .filter(|(frame, _, _)| {
                    frame.iou(b) >= 0.45 && canvas_override_frame(rgb, *frame, word).is_some()
                })
                .or_else(|| {
                    context::override_body(rgb, b, rows)
                        .map(|(rect, img)| (rect, img, BoxN::default()))
                });
            let Some((frame, patch, body)) = field else {
                continue;
            };
            if !field_checks::reread(models, &patch, body, cancel)?.is_some_and(|(t, _)| t == word)
            {
                continue;
            }
            rows[i].rect = frame;
        }
        let v = &mut rows[i];
        v.independently_confirmed = true;
        v.review_choice = None;
        v.kind = Kind::Status;
        v.remove = !crate::safety::override_badge(&v.text);
    }
    Ok(())
}

// An automatic unit box sometimes includes the black end of an inverted
// plate, or the preceding digit. Align both OCR footprints with the actual
// gap using only the original pixels, before the review merge and QA.
fn align_readout_units(rgb: &RgbImage, rows: &mut [Region]) {
    use crate::processing::residual_fields::{inverse_bounds, reading_bounds};
    let (width, height) = rgb.dimensions();
    for i in 0..rows.len() {
        let unit = &rows[i];
        if !reliable(unit) || unit.kind != Kind::Unit || unit.remove {
            continue;
        }
        let rect = unit.rect.to_pixel_rect(width, height);
        let mut number = None;
        let edge = if unit.text.trim().eq_ignore_ascii_case("rpm") {
            let Some((_, _, edge, _)) = inverse_bounds(rgb, rect) else {
                continue;
            };
            edge
        } else if unit.text.trim().eq_ignore_ascii_case("barg") {
            let Some((index, edge)) = rows.iter().enumerate().find_map(|(idx, v)| {
                if v.kind != Kind::Value || !v.remove || !reliable(v) || !v.independently_confirmed
                {
                    return None;
                }
                let n = v.rect.to_pixel_rect(width, height);
                let g = n.3 - n.1;
                if n.2.abs_diff(rect.0) >= g / 2 || (n.1 + n.3).abs_diff(rect.1 + rect.3) >= g / 2 {
                    return None;
                }
                let (_, top, gap, bottom) = reading_bounds(rgb, n, rect, true)?;
                // A real digit must occupy the part incorrectly marked as
                // the unit. Never transfer empty padding or punctuation.
                (gap > n.2
                    && gap > rect.0
                    && gap - rect.0 >= (bottom - top) / 4
                    && (top..bottom)
                        .filter(|&y| {
                            (rect.0..gap)
                                .any(|x| crate::pixel_ops::luma(rgb.get_pixel(x, y).0) < 110)
                        })
                        .count()
                        * 3
                        >= (bottom - top) as usize)
                    .then_some((idx, gap))
            }) else {
                continue;
            };
            number = Some(index);
            edge
        } else {
            continue;
        };
        if edge <= rect.0
            || edge >= rect.2
            || !(edge..rect.2).any(|x| {
                (rect.1..rect.3).any(|y| crate::pixel_ops::luma(rgb.get_pixel(x, y).0) < 110)
            })
        {
            continue;
        }
        if let Some(index) = number {
            let value = &mut rows[index];
            let right = (edge as f32 - 0.125) / width as f32;
            value.rect.w = right - value.rect.x;
            if let Some(n) = &mut value.number_bbox {
                if n.x + n.w < right {
                    n.w = right - n.x;
                }
            }
        }
        let unit = &mut rows[i];
        let end = unit.rect.x + unit.rect.w;
        // Offset below a quarter pixel prevents floor() from reclaiming
        // the previous column when normalized coordinates round down.
        unit.rect.x = (edge as f32 + 0.125) / width as f32;
        unit.rect.w = end - unit.rect.x;
    }
}

pub(super) fn apply(
    rgb: &RgbImage,
    rows: &mut Vec<Region>,
    models: Option<&Path>,
    cancel: &AtomicBool,
) -> Result<()> {
    let _stage = timing::stage("field_review");
    check_cancel(cancel)?;
    rows.retain(|r| !crate::experion_theme::navigation_alarm_fragment(rgb, r));
    level_tables::retire_digit_shadows(rgb, rows);
    mode_fragment::trim_selection_edge(rgb, rows);
    bad_fragments::retire(rgb, rows);
    mode_fragment::retire(rgb, rows);
    status_fragments::resolve(rgb, rows);
    crate::pump_modes::correct_standby_units(rgb, rows);
    captions(rows, rgb);
    qualified_readings::apply(rgb, rows);
    context::resolve(rows, rgb);
    suo::set_prefix(rgb, rows);
    setpoint_current::apply(rgb, rows);

    let Some(models) = models else {
        flow_mode::trim_unit_padding(rgb, rows);
        unit_split::apply(rgb, rows);
        align_readout_units(rgb, rows);
        nested_readings::prune(rows);
        alarm_slots::printed::classify(rgb, rows);
        return Ok(());
    };
    clipped_text::verify(rgb, rows, models, cancel)?;
    trip_hint::verify(rgb, rows, models, cancel)?;
    tag_lines::verify(rgb, rows, models, cancel)?;
    safety_badges::verify_red_seals(rgb, rows, models, cancel)?;
    qualified_readings::verify(rgb, rows, models, cancel)?;
    inverse_zero::apply(rgb, rows);
    inverse_fields::refine_numeric_plates(rgb, rows, models, cancel)?;
    split_positions(rgb, rows, models, cancel)?;
    totalizers(rgb, rows, models, cancel)?;
    panel_states(rgb, rows, models, cancel)?;
    context::controls::level_modes(rgb, rows, models, cancel)?;
    context::controls::dedup_positions(rgb, rows, models, cancel)?;
    local_fields::apply(rgb, rows, models, cancel)?;
    suo::apply(rgb, rows, models, cancel)?;
    setpoints::confirm_pairs(rgb, rows, models, cancel)?;
    metering::apply(rgb, rows, models, cancel)?;
    flow_mode::trim_unit_padding(rgb, rows);
    flow_mode::confirm_setpoints(rgb, rows);
    alarm_slots::apply(rgb, rows);
    output_alarm::apply(rgb, rows);
    super::last_good::retire_icon_zeros(rgb, rows);
    paired_reading::apply(rgb, rows);
    let mut retries = 0;
    for i in 0..rows.len() {
        let r = &rows[i];
        if !reliable(r) || r.kind != Kind::Status || r.remove || r.review_choice.is_some() {
            continue;
        }
        let word = r.text.trim();
        let tags = rows.iter().filter(|a| a.kind == Kind::Tag && reliable(a));
        let field = if word == "BAD" {
            proven_bad_field(
                rgb,
                r.rect,
                tags.filter(|a| is_measurement_tag(&a.text)).map(|a| a.rect),
            )
        } else if numeric::discrete_state_key(word).is_some() {
            digital_state_field(
                rgb,
                word,
                r.rect,
                tags.filter(|a| is_digital_state_tag(&a.text))
                    .map(|a| a.rect),
            )
        } else {
            None
        };
        let Some(field) = field else {
            continue;
        };
        if !r.independently_confirmed {
            if retries >= 32 {
                continue;
            }
            retries += 1;
            check_cancel(cancel)?;
            if !field_checks::reread(models, rgb, r.rect, cancel)?.is_some_and(|(t, _)| t == word) {
                continue;
            }
        }
        if word != "BAD" && !field.contains_center(r.rect) {
            continue;
        }
        rows[i].independently_confirmed = true;
        rows[i].remove = true;
    }
    unit_split::apply(rgb, rows);
    align_readout_units(rgb, rows);
    nested_readings::prune(rows);
    setpoints::align_unit_boundaries(rgb, rows);
    alarm_slots::printed::classify(rgb, rows);
    check_cancel(cancel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn row(t: &str, k: Kind, x: f32) -> Region {
        Region {
            uid: crate::model::new_region_id(),
            text: t.into(),
            kind: k,
            confidence: Some(0.98),
            manual: false,
            remove: false,
            number_bbox: None,
            rect: BoxN {
                x,
                y: 0.25,
                w: 0.15,
                h: 0.08,
            },
            removal_requested: false,
            numeric_only: false,
            review_choice: None,
            independently_confirmed: false,
        }
    }
    #[test]
    fn pressure_reading_recovers_the_last_digit_and_preserves_the_unit() {
        let mut image = RgbImage::from_pixel(256, 128, Rgb([192; 3]));
        for y in 32..56 {
            for x in 40..199 {
                image.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        for y in 37..51 {
            for x in [
                90, 94, 105, 116, 123, 124, 126, 127, 132, 133, 140, 145, 152,
            ] {
                image.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        for y in 43..55 {
            image.put_pixel(160, y, Rgb([0; 3]));
        }
        let mut value = row("0.13", Kind::Value, 89. / 256.);
        value.rect.y = 28. / 128.;
        value.rect.w = 31. / 256.;
        value.rect.h = 32. / 128.;
        value.independently_confirmed = true;
        value.remove = true;
        value.number_bbox = Some(value.rect);
        let mut unit = row("barg", Kind::Unit, 123. / 256.);
        unit.rect.w = 41. / 256.;
        unit.rect.h = value.rect.h;
        unit.rect.y = value.rect.y;
        let mut rows = vec![value, unit];
        align_readout_units(&image, &mut rows);
        assert_eq!(rows[0].rect.to_pixel_rect(256, 128), (89, 28, 130, 60));
        assert_eq!(rows[0].number_bbox, Some(rows[0].rect));
        assert_eq!(rows[1].rect.to_pixel_rect(256, 128), (130, 28, 164, 60));
        let once = rows.clone();
        align_readout_units(&image, &mut rows);
        assert_eq!(once, rows);
    }
    #[test]
    fn rpm_unit_uses_the_physical_edge_for_automatic_rows_only() {
        let mut image = RgbImage::from_pixel(256, 128, Rgb([221; 3]));
        for y in 32..56 {
            for x in 48..144 {
                image.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        image.put_pixel(150, 42, Rgb([0; 3]));
        let mut unit = row("rpm", Kind::Unit, 141. / 256.);
        unit.rect.w = 32. / 256.;
        unit.rect.h = 24. / 128.;
        let mut manual = unit.clone();
        manual.manual = true;
        let mut rows = vec![unit, manual.clone()];
        align_readout_units(&image, &mut rows);
        assert_eq!(rows[0].rect.to_pixel_rect(256, 128), (144, 32, 173, 56));
        assert_eq!(rows[1].rect, manual.rect);
        let once = rows.clone();
        align_readout_units(&image, &mut rows);
        assert_eq!(once, rows);
    }
    #[test]
    fn paired_controller_recovers_only_the_name_printed_on_the_first_button() {
        let mut img = RgbImage::from_pixel(1200, 400, Rgb([192; 3]));
        for x in 213..248 {
            for y in 100..132 {
                img.put_pixel(x, y, Rgb([96; 3]));
            }
        }
        for (first, second, allowed) in [
            ("DEMO", "AUX", true),
            ("LAB", "WEST", true),
            ("AUTO", "MAN", false),
            ("ASUO", "AUX", false),
            ("MAIN", "MOS", false),
            ("ROOM", "ROOM", false),
        ] {
            let mut rows = vec![
                row(&format!("CTRL : {first}"), Kind::Label, 0.1),
                row(second, Kind::Label, 0.26),
            ];
            captions(&mut rows, &img);
            assert_eq!(rows.len(), if allowed { 3 } else { 2 }, "{first}");
            if allowed {
                assert_eq!(rows[2].text, first);
            }
        }
    }

    #[test]
    fn prefix_has_to_be_an_automatic_complete_instrument_identifier() {
        let img = RgbImage::from_pixel(800, 400, Rgb([192; 3]));
        let mut rows = vec![
            row("Al-3711-13", Kind::Tag, 0.1),
            row("AL-3711-13", Kind::Tag, 0.3),
            row("Fl-7155-61D", Kind::Tag, 0.5),
            row("El-4802A-77E", Kind::Tag, 0.7),
            row("Al-3711", Kind::Tag, 0.4),
            row("Al-3711-13", Kind::Label, 0.5),
        ];
        rows[2].manual = true;
        rows[3].review_choice = Some(ReviewChoice::Pending);
        captions(&mut rows, &img);
        assert_eq!(
            rows.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(),
            [
                "AI-3711-13",
                "AL-3711-13",
                "Fl-7155-61D",
                "El-4802A-77E",
                "Al-3711",
                "Al-3711-13"
            ]
        );
    }
    #[test]
    fn deduplication_never_merges_two_different_occurrences_or_a_manual_unit() {
        let img = RgbImage::new(800, 400);
        let mut rows = vec![
            row("LI-1131-06", Kind::Tag, 0.1),
            row("LI-1131-06", Kind::Tag, 0.102),
            row("LI-1131-06", Kind::Tag, 0.45),
            row("m3/h", Kind::Unit, 0.7),
            row("m3/h", Kind::Unit, 0.7),
        ];
        rows[4].manual = true;
        captions(&mut rows, &img);
        assert_eq!(rows.len(), 4);
        assert!(rows[3].manual);
        assert_eq!(rows[1].rect.x, 0.45);
    }
    #[test]
    fn plain_number_and_time_caption_require_source_context() {
        let img = RgbImage::from_pixel(800, 400, Rgb([192; 3]));
        let mut rows = vec![
            row("7024-033", Kind::Label, 0.1),
            row("Seconds", Kind::Label, 0.5),
            row("LCP", Kind::Label, 0.7),
            row("UA1P1PT02", Kind::Label, 0.35),
        ];
        captions(&mut rows, &img);
        assert_eq!(
            rows.iter().map(|r| r.kind).collect::<Vec<_>>(),
            [Kind::Label, Kind::Label, Kind::Status, Kind::Tag]
        );
        assert!(rows.iter().all(|r| !r.remove));
    }
}
