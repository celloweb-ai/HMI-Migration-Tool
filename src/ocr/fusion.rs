use super::*;
use crate::domain_profile::{is_suo, quality_field_tag, ASUO, MOS, MSUO};

/// A clipped compound such as `).01 Bar` must not protect an independently
/// confirmed `0.01` plus `Bar` at the same occurrence. Only the redundant
/// automatic label is retired; the recognized number/unit keep their identity.
fn redundant_compound_label(label: &Region, text: &str, regions: &[Region]) -> bool {
    if label.independently_confirmed
        || label.confidence.unwrap_or(0.) < 0.85
        || !text
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit() || "+-−.,".contains(c))
    {
        return false;
    }
    let Some(parsed) = numeric::parse_numeric_reading(text) else {
        return false;
    };
    let Some(suffix) = parsed
        .unit_suffix
        .as_deref()
        .filter(|u| numeric::is_known_unit(u))
    else {
        return false;
    };
    // The general parser also accepts leading alarm icons and trailing mode
    // badges. Those are independent states, not part of this duplicate rule.
    if !text
        .get(text.len().saturating_sub(suffix.len())..)
        .is_some_and(|tail| tail.eq_ignore_ascii_case(suffix))
    {
        return false;
    }
    if parsed.is_nan
        || regions.iter().any(|other| {
            (other.kind == Kind::Protect || other.manual && !other.remove)
                && other.rect.iou(label.rect) > 0.
        })
    {
        return false;
    }
    regions.iter().any(|number| {
        number.kind == Kind::Value
            && !number.manual
            && number.remove
            && number.numeric_only
            && number.number_bbox.is_some()
            && number.independently_confirmed
            && number.confidence.unwrap_or(0.) >= 0.9
            && !matches!(
                number.review_choice,
                Some(crate::model::ReviewChoice::Keep | crate::model::ReviewChoice::Pending)
            )
            && numeric::parse_numeric_reading(&number.text).is_some_and(|value| {
                !value.has_unit_suffix && numeric::numbers_agree(&parsed, &value)
            })
            && label.rect.contains_center(number.rect)
            && regions.iter().any(|unit| {
                if unit.kind != Kind::Unit
                    || unit.manual
                    || unit.remove
                    || !unit.independently_confirmed
                    || unit.confidence.unwrap_or(0.) < 0.9
                    || matches!(
                        unit.review_choice,
                        Some(
                            crate::model::ReviewChoice::Remove
                                | crate::model::ReviewChoice::Pending
                        )
                    )
                    || !unit.text.trim().eq_ignore_ascii_case(suffix)
                    || !label.rect.contains_center(unit.rect)
                {
                    return false;
                }
                let (n, u, r) = (number.rect, unit.rect, label.rect);
                let (left, right) = (n.x.min(u.x), (n.x + n.w).max(u.x + u.w));
                let (top, bottom) = (n.y.min(u.y), (n.y + n.h).max(u.y + u.h));
                let width = right - left;
                let height = bottom - top;
                u.x >= n.x + n.w * 0.9
                    && u.x - n.x - n.w <= n.w * 0.75
                    && (u.y + u.h * 0.5 - n.y - n.h * 0.5).abs() <= n.h.max(u.h) * 0.35
                    && r.x >= left - width * 0.05
                    && r.x + r.w <= right + width * 0.05
                    && r.y >= top - height * 0.15
                    && r.y + r.h <= bottom + height * 0.15
                    && r.h >= height * 0.5
            })
    })
}

/// G18 7.3.3 / 10.2.1. A compound "O Bar" can survive as an
/// independently read label over an independently proven zero + unit.
/// Compare final, split occurrences. Never manufacture a zero from an O.
fn redundant_zero_label(label: &Region, regions: &[Region], rgb: &RgbImage) -> bool {
    if label.manual
        || label.kind != Kind::Label
        || label.review_choice.is_some()
        || !label.independently_confirmed
        || label.confidence.unwrap_or_default() < 0.9
    {
        return false;
    }
    let Some(suffix) = label
        .text
        .trim()
        .strip_prefix(['O', 'o'])
        .map(str::trim)
        .filter(|s| s.len() >= 2 && numeric::is_known_unit(s))
    else {
        return false;
    };
    let loc = label.rect;
    if regions
        .iter()
        .any(|r| (r.manual || r.kind == Kind::Protect) && loc.iou(r.rect) > 0.)
    {
        return false;
    }
    let mut inside = regions.iter().filter(|r| {
        !r.manual
            && r.independently_confirmed
            && loc.contains_center(r.rect)
            && r.review_choice != Some(crate::model::ReviewChoice::Pending)
            && matches!(r.kind, Kind::Unit | Kind::Value)
    });
    let (Some(a), Some(b), None) = (inside.next(), inside.next(), inside.next()) else {
        return false;
    };
    let (number, unit) = if a.kind == Kind::Value {
        (a, b)
    } else {
        (b, a)
    };
    let (n, u) = (number.rect, unit.rect);
    if number.kind != Kind::Value
        || !number.remove
        || !number.numeric_only
        || number.blocks_export()
        || number.review_choice == Some(crate::model::ReviewChoice::Keep)
        || number.number_bbox.is_none()
        || number.text.trim() != "0"
        || number.confidence.unwrap_or_default() < 0.9
        || unit.kind != Kind::Unit
        || unit.remove
        || unit.text.trim() != suffix
        || unit.confidence.unwrap_or_default() < 0.85
        || n.x + n.w > u.x
        || u.x - n.x - n.w > n.w
        || (n.y + n.h * 0.5 - u.y - u.h * 0.5).abs() > n.h.min(u.h) * 0.3
        || !union_boxes(&[n, u]).is_some_and(|row| row.iou(loc) >= 0.5 && row.contains_center(loc))
    {
        return false;
    }
    let Some(frame) = super::discrete_fields::bright_frame(rgb, loc) else {
        return false;
    };
    let (w, h) = rgb.dimensions();
    frame.contains_center(n)
        && frame.contains_center(u)
        && regions.iter().any(|tag| {
            tag.kind == Kind::Tag
                && tag.confidence.unwrap_or_default() >= 0.9
                && tag.rect.y < loc.y
                && loc.y - tag.rect.y < loc.h * 4.
                && (tag.rect.x + tag.rect.w * 0.5 - loc.x - loc.w * 0.5).abs() * (w as f32)
                    < loc.h * h as f32 * 5.
        })
}

/// A strict numeric equipment identifier is still a label. A cropped first
/// group from another OCR pass is redundant, not a four-digit process value.
fn numeric_identifier_head(text: &str) -> Option<&str> {
    let text = text.trim();
    let bytes = text.as_bytes();
    (bytes.len() == 8
        && bytes[4] == b'-'
        && bytes[..4].iter().chain(&bytes[5..]).all(u8::is_ascii_digit))
    .then(|| &text[..4])
}

/// A padded detector crop may extend above and below the identifier.
/// Require another member of the same series on that row and prove the
/// extra pixels contain no ink. Both halves must share a printed baseline.
fn padded_identifier_prefix(
    part: &Region,
    label: &Region,
    regions: &[Region],
    rgb: &RgbImage,
) -> bool {
    let (a, b) = (part.rect, label.rect);
    let automatic = |r: &Region| {
        !r.manual
            && !r.removal_requested
            && r.review_choice.is_none()
            && r.confidence.is_some_and(|c| c >= 0.98)
    };
    if !automatic(part)
        || !automatic(label)
        || label.remove
        || part.number_bbox != Some(a)
        || !(b.h * 1.2..=b.h * 1.5).contains(&a.h)
        || !(b.w * 0.45..=b.w * 0.6).contains(&a.w)
        || (a.x - b.x).abs() > b.w * 0.04
        || (a.y + a.h * 0.5 - b.y - b.h * 0.5).abs() > b.h * 0.05
        || !regions.iter().any(|peer| {
            let c = peer.rect;
            peer.kind == Kind::Label
                && automatic(peer)
                && !peer.remove
                && peer.text.trim() != label.text.trim()
                && numeric_identifier_head(&peer.text) == Some(part.text.trim())
                && (b.w * 0.9..=b.w * 1.1).contains(&c.w)
                && (b.h * 0.85..=b.h * 1.15).contains(&c.h)
                && (b.w * 1.1..=b.w * 3.).contains(&(c.x - b.x).abs())
                && (c.y + c.h * 0.5 - b.y - b.h * 0.5).abs() <= b.h * 0.2
        })
    {
        return false;
    }
    let (x0, y0, x1, y1) = a.to_pixel_rect(rgb.width(), rgb.height());
    let (lx, top, right, bottom) = b.to_pixel_rect(rgb.width(), rgb.height());
    if bottom - top < 8 || x1 <= lx || x1 >= right || y0 >= top || y1 <= bottom {
        return false;
    }
    let mut shared_rows = 0;
    for y in y0..y1 {
        let mut ink = [0u32; 2];
        for x in x0.min(lx)..right {
            let pixel = rgb.get_pixel(x, y).0;
            let level = crate::pixel_ops::luma(pixel);
            if crate::pixel_ops::px_sat(pixel) > 12 {
                return false;
            }
            if x < lx || !(top..bottom).contains(&y) {
                if x < x1 && !(180..=230).contains(&level) {
                    return false;
                }
            } else if level < 170 {
                ink[usize::from(x >= x1)] += 1;
            }
        }
        if ink[0] >= 2 && ink[1] >= 2 {
            shared_rows += 1;
        }
    }
    shared_rows * 2 >= bottom - top
}

fn numeric_identifier_prefix(part: &Region, regions: &[Region], rgb: Option<&RgbImage>) -> bool {
    let prefix = part.text.trim();
    if part.kind != Kind::Value
        || part.manual
        || !part.remove
        || !part.numeric_only
        || !part.independently_confirmed
        || part.confidence.unwrap_or(0.) < 0.9
        || matches!(
            part.review_choice,
            Some(crate::model::ReviewChoice::Keep | crate::model::ReviewChoice::Pending)
        )
        || prefix.len() != 4
        || !prefix.bytes().all(|c| c.is_ascii_digit())
        || regions.iter().any(|other| {
            ((other.kind == Kind::Protect || other.manual) && other.rect.iou(part.rect) > 0.)
                || (other.kind == Kind::Unit
                    && (other.rect.y + other.rect.h * 0.5 - part.rect.y - part.rect.h * 0.5).abs()
                        <= other.rect.h.max(part.rect.h) * 0.8
                    && other.rect.x + other.rect.w >= part.rect.x
                    && other.rect.x <= part.rect.x + part.rect.w * 1.75)
        })
    {
        return false;
    }
    regions.iter().any(|label| {
        let (a, b) = (part.rect, label.rect);
        label.kind == Kind::Label
            && !label.manual
            && label.confidence.unwrap_or(0.) >= 0.9
            && numeric_identifier_head(&label.text) == Some(prefix)
            && a.x >= b.x - b.w * 0.06
            && a.x <= b.x + b.w * 0.06
            && a.x + a.w <= b.x + b.w * 0.65
            && a.h >= b.h * 0.6
            && ((a.y >= b.y - b.h * 0.15 && a.y + a.h <= b.y + b.h * 1.2)
                || rgb.is_some_and(|img| padded_identifier_prefix(part, label, regions, img)))
    })
}

/// A weak fragment inside a qualified BAD flag must not protect part of the
/// same word. Require the complete flag and a confirmed adjacent measurement
/// unit; explicit decisions and independently recognized labels remain intact.
fn redundant_bad_fragment(part: &Region, regions: &[Region]) -> bool {
    let text = part.text.trim().to_ascii_uppercase();
    if part.kind != Kind::Label
        || part.manual
        || part.review_choice.is_some()
        || part.independently_confirmed
        || part.confidence.unwrap_or(1.) >= 0.9
        || text.is_empty()
        || text.len() >= 3
        || !"BAD".contains(&text)
        || regions.iter().any(|guard| {
            (guard.kind == Kind::Protect || guard.manual || guard.review_choice.is_some())
                && guard.rect.iou(part.rect) > 0.
        })
    {
        return false;
    }
    regions.iter().any(|whole| {
        let (a, b) = (part.rect, whole.rect);
        whole.kind == Kind::Status
            && whole.text.trim().eq_ignore_ascii_case("BAD")
            && whole.remove
            && !whole.manual
            && whole.review_choice.is_none()
            && whole.confidence.unwrap_or(0.) >= 0.95
            && a.x >= b.x
            && a.x + a.w <= b.x + b.w
            && a.y >= b.y - b.h * 0.05
            && a.y + a.h <= b.y + b.h * 1.05
            && a.w <= b.w * 0.75
            && a.h >= b.h * 0.4
            && regions.iter().any(|unit| {
                unit.kind == Kind::Unit
                    && !unit.manual
                    && !unit.remove
                    && unit.independently_confirmed
                    && unit.confidence.unwrap_or(0.) >= 0.9
                    && numeric::is_known_unit(&unit.text)
                    && !matches!(
                        unit.review_choice,
                        Some(
                            crate::model::ReviewChoice::Remove
                                | crate::model::ReviewChoice::Pending
                        )
                    )
                    && unit.rect.x + unit.rect.w <= b.x
                    && b.x - unit.rect.x - unit.rect.w <= b.h * 3.
                    && (unit.rect.y + unit.rect.h * 0.5 - b.y - b.h * 0.5).abs()
                        <= b.h.max(unit.rect.h) * 0.9
            })
    })
}

/// Discard contradictory duplicate boxes, never independent static labels.
/// A detector can read the last zero as ')' and attach it to a known unit, or
/// include a neighboring border as '1' before a timer. The narrower semantic
/// detection remains the protection/removal reference for the same pixels.
fn prune_shadow_labels_with_source(regions: &mut Vec<Region>, rgb: Option<&RgbImage>) {
    let semantic = regions.clone();
    regions.retain(|part| !redundant_bad_fragment(part, &semantic));
    regions.retain(|part| !numeric_identifier_prefix(part, &semantic, rgb));
    let semantic = regions.clone();
    // Independent OCR can confirm both a complete reading and a clipped
    // suffix (10.0 / 0.0). Only the complete occurrence owns those pixels.
    // Keep explicit interventions and every neighboring or distinct reading.
    regions.retain(|part| {
        part.kind != Kind::Value
            || part.manual
            || part.review_choice == Some(crate::model::ReviewChoice::Keep)
            || !part.independently_confirmed
            || !semantic.iter().any(|whole| {
                let a = part.rect;
                let b = whole.rect;
                whole.uid != part.uid
                    && whole.kind == Kind::Value
                    && !whole.manual
                    && whole.independently_confirmed
                    && whole.confidence.unwrap_or(0.) >= 0.9
                    && whole.remove
                    && whole.numeric_only
                    && whole.number_bbox.is_some()
                    && whole.text.trim().len() > part.text.trim().len()
                    && whole.text.trim().ends_with(part.text.trim())
                    && numeric::is_standalone_numeric(&whole.text)
                    && numeric::is_standalone_numeric(&part.text)
                    && a.x >= b.x
                    && a.x + a.w <= b.x + b.w
                    && a.y >= b.y - b.h * 0.05
                    && a.y + a.h <= b.y + b.h * 1.05
                    && a.w < b.w * 0.8
            })
    });
    regions.retain(|unit| {
        unit.kind != Kind::Unit
            || unit.manual
            || unit.independently_confirmed
            || unit.review_choice.is_some()
            || unit.text.trim().chars().count() != 1
            || !semantic.iter().any(|tag| {
                let a = unit.rect;
                let b = tag.rect;
                tag.kind == Kind::Tag
                    && !tag.manual
                    && tag.independently_confirmed
                    && tag.confidence.unwrap_or(0.) >= 0.9
                    && tag
                        .text
                        .trim()
                        .to_ascii_uppercase()
                        .ends_with(&unit.text.trim().to_ascii_uppercase())
                    && a.x >= b.x - b.w * 0.02
                    && a.x + a.w <= b.x + b.w * 1.02
                    && a.y >= b.y - b.h * 0.05
                    && a.y + a.h <= b.y + b.h * 1.05
                    && a.w <= b.w * 0.35
            })
    });
    regions.retain(|r| {
        r.manual
            || r.independently_confirmed
            || r.review_choice.is_some()
            || r.confidence.unwrap_or(0.) >= 0.7
            || !matches!(r.kind, Kind::Label | Kind::Unit | Kind::Value)
            || !semantic.iter().any(|number| {
                let b = number.rect;
                number.uid != r.uid
                    && number.kind == Kind::Value
                    && number.remove
                    && number.numeric_only
                    && number.independently_confirmed
                    && number.confidence.unwrap_or(0.) >= 0.9
                    && r.rect.x >= b.x - b.w * 0.02
                    && r.rect.x + r.rect.w <= b.x + b.w * 1.02
                    && r.rect.y >= b.y - b.h * 0.02
                    && r.rect.y + r.rect.h <= b.y + b.h * 1.02
                    && r.rect.w <= b.w * 0.8
                    && r.rect.h <= b.h * 0.8
            })
    });
    let semantic = regions.clone();
    regions.retain(|r| {
        if r.kind != Kind::Label || r.manual || r.review_choice.is_some() {
            return true;
        }
        if numeric_identifier_head(&r.text).is_some() {
            // A conflicting oversized Value must not retire the full static
            // identifier through the generic numeric-fragment fallback.
            return true;
        }
        let text = r
            .text
            .trim_matches(|c: char| c.is_whitespace() || "()[]|:;".contains(c));
        if redundant_compound_label(r, text, &semantic) {
            return false;
        }
        !semantic.iter().any(|other| {
            let contained_number = other.kind == Kind::Value
                && other.remove
                && other.numeric_only
                && other.independently_confirmed
                && other.effective_numeric_rect().contains_center(r.rect)
                && r.rect.w <= other.rect.w * 1.2
                && r.rect.h <= other.rect.h * 1.2;
            let contains_timer = other.kind == Kind::Status
                && other.remove
                && numeric::is_dynamic_timer_text(&other.text)
                && other.rect.x >= r.rect.x
                && other.rect.x + other.rect.w <= r.rect.x + r.rect.w
                && other.rect.y >= r.rect.y
                && other.rect.y + other.rect.h <= r.rect.y + r.rect.h
                && !semantic.iter().any(|g| {
                    (g.kind == Kind::Protect || g.manual && !g.remove)
                        && g.rect.iou(other.rect) > 0.
                });
            if other.confidence.unwrap_or(0.) < 0.9
                || (!contained_number && !contains_timer && r.rect.iou(other.rect) < 0.5)
            {
                return false;
            }
            let timer = other.kind == Kind::Status
                && other.remove
                && numeric::is_dynamic_timer_text(&other.text)
                && r.text.trim().ends_with(other.text.trim());
            let timer_prefix =
                timer.then(|| r.text.trim().trim_end_matches(other.text.trim()).trim());
            let numeric_prefix = timer_prefix.is_some_and(|prefix| {
                prefix
                    .chars()
                    .all(|c| c.is_ascii_digit() || c.is_whitespace())
            });
            let proven_badge_prefix = timer_prefix.is_some_and(|prefix| {
                matches!(prefix, MSUO | ASUO | MOS)
                    && semantic.iter().any(|label| {
                        label.uid != r.uid
                            && label.text.trim() == prefix
                            && label.confidence.unwrap_or(0.) >= 0.9
                            && r.rect.contains_center(label.rect)
                    })
            });
            let clipped_timer = other.kind == Kind::Status
                && other.remove
                && numeric::is_dynamic_timer_text(&other.text)
                && other.rect.contains_center(r.rect)
                && r.rect.w < other.rect.w
                && r.text.trim().len() >= 4
                && r.text.contains(':')
                && r.text.chars().all(|c| c.is_ascii_digit() || c == ':')
                && other.text.trim().starts_with(r.text.trim());
            let mode_shadow = !r.independently_confirmed
                && other.kind == Kind::Status
                && other.independently_confirmed
                && other.review_choice != Some(crate::model::ReviewChoice::Pending)
                && is_suo(other.text.trim())
                && text.eq_ignore_ascii_case(other.text.trim())
                && r.rect.contains_center(other.rect)
                && r.rect.x >= other.rect.x - other.rect.w * 0.3
                && r.rect.x + r.rect.w <= other.rect.x + other.rect.w * 1.2
                && r.rect.y >= other.rect.y - other.rect.h * 0.2
                && r.rect.y + r.rect.h <= other.rect.y + other.rect.h * 1.2
                && !semantic.iter().any(|guard| {
                    (guard.kind == Kind::Protect || guard.manual) && guard.rect.iou(r.rect) > 0.
                });
            (other.kind == Kind::Unit
                && numeric::is_known_unit(text)
                && other.text.trim().eq_ignore_ascii_case(text))
                || (timer && (numeric_prefix || proven_badge_prefix))
                || clipped_timer
                || mode_shadow
                || (contained_number
                    && r.text.chars().any(|c| c.is_ascii_digit())
                    && r.text
                        .chars()
                        .all(|c| c.is_ascii_digit() || ".,+-− ".contains(c)))
        })
    });
}

// A separately recognized last line can be a noun in a caption. Require an
// aligned neighboring line, never borrow the state in the next column.
fn multiline_description(r: &Region, regions: &[Region], rgb: &RgbImage) -> bool {
    if r.manual
        || !matches!(r.kind, Kind::Label | Kind::Status | Kind::Alarm)
        || !matches!(
            r.text.trim().to_ascii_uppercase().as_str(),
            "ALARM" | "FAULT"
        )
        || is_inside_status_cell(rgb, r.rect)
    {
        return false;
    }
    let a = r.rect;
    regions.iter().any(|caption| {
        let b = caption.rect;
        let h = a.h.max(b.h);
        let dy = (a.y + a.h * 0.5 - b.y - b.h * 0.5).abs();
        caption.kind == Kind::Label
            && caption.uid != r.uid
            && caption.text.chars().filter(|c| c.is_alphabetic()).count() >= 3
            && !numeric::is_operational_state(&caption.text)
            && (h * 0.72..=h * 2.25).contains(&dy)
            && (a.x + a.w).min(b.x + b.w) - a.x.max(b.x) >= a.w.min(b.w) * 0.65
    })
}

fn is_inside_status_cell(rgb: &RgbImage, rect: BoxN) -> bool {
    let (w_u32, h_u32) = rgb.dimensions();
    let (w, h) = (w_u32 as usize, h_u32 as usize);
    if w < 16 || h < 16 || !rect.valid() {
        return false;
    }
    let (rx0, ry0, rx1, ry1) = rect.to_pixel_rect(w_u32, h_u32);
    let (rx0, ry0, rx1, ry1) = (rx0 as usize, ry0 as usize, rx1 as usize, ry1 as usize);
    let bh = (ry1 - ry0).max(4);
    let cy = (ry0 + ry1) / 2;
    let pad_y = (bh * 2).clamp(8, 32);
    let y_top = cy.saturating_sub(pad_y);
    let y_bot = (cy + pad_y).min(h);
    let span_x0 = rx0.saturating_sub(4);
    let span_x1 = (rx1 + 4).min(w);
    if span_x1 <= span_x0 + 4 {
        return false;
    }

    let px_lum =
        |x: usize, y: usize| -> u8 { crate::pixel_ops::luma(rgb.get_pixel(x as u32, y as u32).0) };
    let req_cols = ((span_x1 - span_x0) * 75) / 100;
    let has_top_border = (y_top..ry0.max(y_top + 1))
        .any(|y| (span_x0..span_x1).filter(|&x| px_lum(x, y) <= 95).count() >= req_cols);
    let has_bot_border = (ry1.min(y_bot)..y_bot)
        .any(|y| (span_x0..span_x1).filter(|&x| px_lum(x, y) <= 95).count() >= req_cols);
    // Also check cell interior background just beside text is darker status fill (~90..175) or bright box
    let mut bg_lums = Vec::new();
    for y in ry0..ry1 {
        for x in [rx0.saturating_sub(4), (rx1 + 3).min(w - 1)] {
            let l = px_lum(x, y);
            if l >= 75 {
                bg_lums.push(l);
            }
        }
    }
    let dark_status_fill = if !bg_lums.is_empty() {
        bg_lums.sort_unstable();
        bg_lums[bg_lums.len() / 2] <= 165
    } else {
        false
    };
    (has_top_border && has_bot_border) || dark_status_fill
}

/// Source geometry for a BAD quality flag at the right edge of an instrument
/// field. Callers supply actual instrument captions, never a guessed value or
/// unit. This same proof can be used by review QA when the reading is empty.
pub(crate) fn proven_bad_field(
    rgb: &RgbImage,
    bad: BoxN,
    anchors: impl Iterator<Item = BoxN>,
) -> Option<BoxN> {
    let (w, h) = rgb.dimensions();
    let glyph = bad.h * h as f32;
    let word_width = bad.w * w as f32;
    if !(8. ..=128.).contains(&glyph) || word_width < glyph * 0.75 || word_width > glyph * 3.5 {
        return None;
    }
    let gx = glyph / w as f32;
    for tag in anchors.filter(|tag| {
        tag.y < bad.y
            && bad.y - tag.y <= bad.h.max(tag.h) * 4.
            && tag.x + tag.w * 0.5 < bad.x + gx * 0.75
            && bad.x - tag.x - tag.w * 0.5 <= gx * 6.
    }) {
        // A right-aligned tag may start over BAD itself only when the
        // closed cell independently proves a dashed invalid measurement.
        if tag.x + tag.w * 0.5 >= bad.x {
            if let Some(field) = super::discrete_fields::failed_readout(rgb, bad).filter(|field| {
                tag.x >= field.x
                    && tag.x + tag.w <= field.x + field.w + gx * 0.2
                    && tag.y + tag.h <= field.y
                    && field.y - tag.y - tag.h <= bad.h * 2.
            }) {
                return Some(field);
            }
            continue;
        }
        let probe = BoxN {
            x: (tag.x + tag.w * 0.5 - gx * 2.5).max(0.),
            y: bad.y,
            w: gx * 5.,
            h: bad.h,
        };
        let Some(field) = super::discrete_fields::bright_frame(rgb, probe) else {
            continue;
        };
        let gap = bad.x - field.x - field.w;
        // A failed instrument can replace its reading with BAD inside the
        // chamber, instead of appending the flag outside it. The complete
        // word must still occupy the chamber's right end; a caption to its
        // left or in a neighbouring cell is never covered by this proof.
        let at_right = gap >= -gx * 0.25 && gap <= gx * 1.5;
        let inside_right = field.contains_center(bad)
            && bad.x >= field.x + field.w * 0.5
            && bad.x + bad.w <= field.x + field.w + gx * 0.2
            && field.x + field.w - bad.x - bad.w <= gx * 0.75;
        if (at_right || inside_right)
            && (bad.y + bad.h * 0.5 - field.y - field.h * 0.5).abs() <= bad.h.max(field.h) * 0.4
            && tag.x + tag.w * 0.5 >= field.x
            && tag.x + tag.w * 0.5 <= field.x + field.w
            && tag.y + tag.h <= field.y + bad.h * 0.5
            && field.y - tag.y - tag.h <= bad.h * 2.
        {
            return Some(field);
        }
    }
    None
}

pub(super) fn normalize_volume_zeros(
    detections: &mut [Detection],
    rgb: &RgbImage,
    value_pills: &[(usize, usize, usize, usize)],
) {
    // Only a volume-totalizer chamber can disambiguate an initial O as zero.
    // Keep the independent-reading requirement below; context alone never
    // authorizes erasing an OCR guess.
    let evidence = detections.to_vec();
    for d in detections {
        let text = d.text.trim();
        let Some(unit) = text.strip_prefix(['O', 'o']) else {
            continue;
        };
        if !matches!(
            unit.trim().to_ascii_uppercase().as_str(),
            "MMSCF" | "MMSCFD" | "MMSCFH" | "SCF" | "SM3" | "M3"
        ) || d.confidence < 0.9
        {
            continue;
        }
        let (cx, cy) = (
            (d.rect.x + d.rect.w * 0.5) * rgb.width() as f32,
            (d.rect.y + d.rect.h * 0.5) * rgb.height() as f32,
        );
        let chamber = value_pills
            .iter()
            .any(|&(a, b, c, e)| cx > a as f32 && cx < c as f32 && cy > b as f32 && cy < e as f32);
        let totalizer = evidence.iter().any(|tag| {
            normalize_tag(&tag.text).is_some_and(|t| t.starts_with("FQI-"))
                && (tag.rect.x - d.rect.x).abs() < 0.06
                && (tag.rect.y - d.rect.y).abs() < d.rect.h * 6.
        });
        let row = evidence.iter().any(|r| {
            matches!(r.text.trim().to_ascii_uppercase().as_str(), "DAY" | "CUM")
                && (r.rect.y - d.rect.y).abs() < d.rect.h * 4.
                && d.rect.x >= r.rect.x
                && d.rect.x - r.rect.x < 0.10
        });
        let flow = evidence.iter().any(|tag| {
            tag.confidence >= 0.9
                && normalize_tag(&tag.text)
                    .is_some_and(|t| t.starts_with("FI-") || t.starts_with("FIC-"))
                && tag.rect.y < d.rect.y
                && d.rect.y - tag.rect.y < d.rect.h.max(tag.rect.h) * 5.
                && (tag.rect.x + tag.rect.w * 0.5 - d.rect.x - d.rect.w * 0.5).abs()
                    * rgb.width() as f32
                    <= d.rect.h * rgb.height() as f32 * 5.
        });
        if chamber && (totalizer && row || flow) {
            d.text = format!("0 {}", unit.trim());
        }
    }
}

/// Express a vertical glyph height in normalized horizontal coordinates.
/// Distances on a text row must stay the same when the canvas gets wider.
fn glyph_width_scale(rgb: &RgbImage, height: f32) -> f32 {
    height * rgb.height() as f32 / rgb.width().max(1) as f32
}

fn repair_unit_boundaries(
    regions: &mut [Region],
    rgb: &RgbImage,
    alerts: &crate::ocr::valve_alarms::SourceAlerts,
) {
    let snapshot = regions.to_vec();
    for (i, value) in snapshot.iter().enumerate().filter(|(_, r)| {
        r.kind == Kind::Value && !r.manual && r.independently_confirmed && r.numeric_only
    }) {
        let candidates: Vec<_> = snapshot
            .iter()
            .enumerate()
            .filter(|(_, u)| {
                u.kind == Kind::Unit
                    && !u.manual
                    && u.confidence.unwrap_or(0.) >= 0.85
                    && (value.effective_numeric_rect().iou(u.rect) > 0.
                        || (u.rect.x - value.rect.x - value.rect.w).abs()
                            <= glyph_width_scale(rgb, value.rect.h.max(u.rect.h)) * 0.35)
                    && u.rect.x > value.rect.x
                    && (value.rect.y + value.rect.h * 0.5 - u.rect.y - u.rect.h * 0.5).abs()
                        <= value.rect.h.max(u.rect.h) * 0.6
            })
            .collect();
        if candidates.len() != 1 {
            continue;
        }
        let (j, unit) = candidates[0];
        let Some(bounds) = union_boxes(&[value.rect, unit.rect]) else {
            continue;
        };
        let counts = (
            value.text.chars().filter(|c| !c.is_whitespace()).count(),
            unit.text.chars().filter(|c| !c.is_whitespace()).count(),
        );
        let split = if let Some((patch, context)) = alerts.numeric_patch(rgb, bounds) {
            crate::cv::ink::split_number_unit_by_ink_projection(
                &patch,
                BoxN::default(),
                counts.0,
                counts.1,
            )
            .map(|(number, unit)| (number.global(context), unit.global(context)))
        } else {
            crate::cv::ink::split_number_unit_by_ink_projection(rgb, bounds, counts.0, counts.1)
        };
        let Some((number, engineering)) = split else {
            continue;
        };
        let horizontal_glyph = glyph_width_scale(rgb, value.rect.h);
        let loses_unit =
            unit.independently_confirmed && engineering.x > unit.rect.x + horizontal_glyph * 0.5;
        if loses_unit
            || engineering.x < unit.rect.x - horizontal_glyph * 0.5
                && engineering.x
                    < value.effective_numeric_rect().x + value.effective_numeric_rect().w
                        - horizontal_glyph * 0.25
        {
            // A later projection cannot trade already located numeric and
            // unit glyphs. Small repairs can still recover a clipped letter
            // or release a zero's trailing stem from a percentage unit.
            continue;
        }
        let shift = (unit.rect.x - engineering.x).abs();
        let independently_located = unit.independently_confirmed
            && unit.rect.iou(engineering) >= 0.35
            && shift <= horizontal_glyph * 1.25;
        if value.rect.contains_center(number)
            && (unit.rect.iou(engineering) >= 0.5 && shift <= horizontal_glyph * 0.5
                || independently_located)
        {
            regions[i].rect = number;
            regions[i].number_bbox = Some(number);
            regions[j].rect = engineering;
        }
    }
}

/// A short integer can be a valve stroke or a navigation index. Require a
/// confirmed reading, a MOS count caption on that row, and an isolated gray
/// rectangular cell with two clear flanks around the digit.
fn mos_counter(rgb: &RgbImage, number: &Region, regions: &[Region]) -> bool {
    if !number.independently_confirmed
        || number.confidence.unwrap_or_default() < 0.9
        || number.text.is_empty()
        || number.text.len() > 3
        || !number.text.bytes().all(|c| c.is_ascii_digit())
    {
        return false;
    }
    let (w, h) = rgb.dimensions();
    let (x, y, r, b) = number.rect.to_pixel_rect(w, h);
    let glyph = b - y;
    if !(10..=128).contains(&glyph) || r - x > glyph * 3 || x < glyph || r + glyph >= w {
        return false;
    }
    let mid = (b + y) / 2;
    let caption = regions.iter().any(|label| {
        if label.kind != Kind::Label || label.confidence.unwrap_or_default() < 0.9 {
            return false;
        }
        let (_, top, right, bot) = label.rect.to_pixel_rect(w, h);
        if right >= x || x - right > glyph * 4 || ((top + bot) / 2).abs_diff(mid) > glyph / 3 {
            return false;
        }
        let text = label.text.trim().trim_end_matches(':').trim_end();
        text.split_whitespace()
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case(MOS))
            && text
                .split_whitespace()
                .next_back()
                .is_some_and(|s| s.eq_ignore_ascii_case("COUNT"))
    });
    if !caption {
        return false;
    }
    let seed = x - glyph / 2;
    let surface = rgb.get_pixel(seed, mid).0;
    if crate::pixel_ops::px_sat(surface) > 10
        || !(100..=145).contains(&crate::pixel_ops::luma(surface))
    {
        return false;
    }
    let flat = |xx, yy| {
        rgb.get_pixel(xx, yy)
            .0
            .iter()
            .zip(surface)
            .all(|(a, b)| a.abs_diff(b) <= 5)
    };
    let (mut l, mut t, mut right, mut bot) = (seed, mid, r + glyph / 2, mid);
    while l > x.saturating_sub(4 * glyph) && flat(l - 1, mid) {
        l -= 1;
    }
    while right < (r + 4 * glyph).min(w) && flat(right, mid) {
        right += 1;
    }
    while t > mid.saturating_sub(glyph) && flat(seed, t - 1) {
        t -= 1;
    }
    while bot < (mid + glyph).min(h) && flat(seed, bot) {
        bot += 1;
    }
    let (cw, ch) = (right - l, bot - t);
    if l == 0
        || t == 0
        || right == w
        || bot == h
        || t > y
        || bot < b
        || ch >= glyph * 2
        || cw < ch * 2
        || cw > ch * 5
        || ((l + right) / 2).abs_diff((x + r) / 2) > glyph / 2
        || flat(l - 1, mid)
        || flat(right, mid)
    {
        return false;
    }
    let mut ink = 0;
    for yy in t..bot {
        for xx in l..right {
            if flat(xx, yy) {
                continue;
            }
            let pixel = rgb.get_pixel(xx, yy).0;
            if xx + 1 < x
                || xx > r
                || yy + 1 < y
                || yy > b
                || crate::pixel_ops::px_sat(pixel) > 18
                || crate::pixel_ops::luma(pixel) > crate::pixel_ops::luma(surface) + 8
            {
                return false;
            }
            if crate::pixel_ops::luma(pixel) < 80 {
                ink += 1;
            }
        }
    }
    ink >= glyph && ink * 5 < cw * ch
}

/// A single CTC timestep localizes the recognition peak, not the glyph's
/// full width. Require the exact padded line crop and one isolated source
/// glyph. Its ink must cross the frame and be centered in the detector box.
fn isolated_digit_witness(primary: &Candidate, other: &Candidate, rgb: &RgbImage) -> bool {
    let a = &primary.region;
    let b = &other.region;
    if primary.engine != Engine::Paddle
        || other.engine != Engine::LineRecognition
        || primary.parent_rect.is_some()
        || other.parent_rect.is_some()
        || a.text.len() != 1
        || !a.text.as_bytes()[0].is_ascii_digit()
        || a.text != b.text
        || ![a, b]
            .iter()
            .all(|r| r.rect.valid() && r.confidence.is_some_and(|c| (0.95..=1.).contains(&c)))
    {
        return false;
    }
    let (w, h) = rgb.dimensions();
    let (x, y, r, d) = a.rect.to_pixel_rect(w, h);
    let (l, t, end, base) = b.rect.to_pixel_rect(w, h);
    let glyph = d - y;
    // paddle::confirmations pads both vertical edges by 15%. One CTC
    // frame at the 48-pixel recognition height spans roughly 1/6 of it.
    let pad = (glyph as f32 * 0.15).round() as u32;
    let frame = b.rect.w * w as f32 / (b.rect.h * h as f32);
    if !(12..=256).contains(&glyph)
        || !(glyph / 3..=glyph * 5 / 2).contains(&(r - x))
        || !(0.14..=0.19).contains(&frame)
        || l < x
        || end > r
        || t.abs_diff(y.saturating_sub(pad)) > 2
        || base.abs_diff(d + pad) > 2
    {
        return false;
    }
    let light = |xx, yy| crate::pixel_ops::luma(rgb.get_pixel(xx, yy).0);
    let bg = light(x, (y + d) / 2);
    if bg < 100 || light(r - 1, (y + d) / 2).abs_diff(bg) > 12 {
        return false;
    }
    let mut left = r;
    let mut right = x;
    let mut top = d;
    let mut bottom = y;
    let mut overlap = 0;
    for xx in x..r {
        let mut ink = 0;
        for yy in y..d {
            if light(xx, yy) < bg - 42 {
                ink += 1;
                top = top.min(yy);
                bottom = bottom.max(yy + 1);
            }
        }
        if ink >= 2 {
            if xx > right && right != x {
                return false;
            }
            left = left.min(xx);
            right = xx + 1;
            overlap += u32::from((l..end).contains(&xx));
        }
    }
    left > x
        && right < r
        && top > y
        && bottom < d
        && overlap * 2 >= end - l
        && (left + right).abs_diff(x + r) <= glyph / 3
        && (glyph / 6..=glyph * 4 / 5).contains(&right.saturating_sub(left))
        && bottom.saturating_sub(top) >= glyph * 2 / 5
}

// Both crops must actually cover the same number. A matching token somewhere
// in the parent (which can include the unit) is only a search hint.
fn numeric_witness_matches(primary: &Region, other: &Region, width: u32, height: u32) -> bool {
    // The same minimum as the line recognition request in paddle::confirmations.
    // The final context and removal confidence requirements still apply.
    if ![primary, other]
        .iter()
        .all(|r| r.confidence.is_some_and(|c| (0.6..=1.).contains(&c)))
    {
        return false;
    }

    let a = primary.rect;
    let b = other.rect;
    let common = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
    if !a.valid()
        || !b.valid()
        || a.h.min(b.h) < a.h.max(b.h) * 0.5
        || (a.y + a.h * 0.5 - b.y - b.h * 0.5).abs() > a.h.max(b.h) * 0.4
        || common < a.w.min(b.w) * 0.5
    {
        return false;
    }
    if a.w.min(b.w) >= a.w.max(b.w) * 0.3 {
        return true;
    }

    // Narrow leading detector boxes get 0.6 glyphs of horizontal padding
    // on each side. Only a strong reread of that same digit may use it.
    let glyph = a.h * height as f32;
    let pad = glyph * 0.61;
    primary.text.len() == 1
        && primary.text.as_bytes()[0].is_ascii_digit()
        && primary.text == other.text
        && other.confidence.unwrap_or_default() >= 0.9
        && a.w * (width as f32) < glyph * 0.35
        && b.w > a.w * 1.5
        && (a.x - b.x) * width as f32 <= pad
        && (b.x + b.w - a.x - a.w) * width as f32 <= pad
}

pub(super) fn fuse_detections_with_verifier(
    mut detections: Vec<Detection>,
    rgb: &RgbImage,
    value_pills: &[(usize, usize, usize, usize)],
) -> Vec<Region> {
    normalize_volume_zeros(&mut detections, rgb, value_pills);
    let context: Vec<_> = detections
        .iter()
        .map(|d| Region {
            uid: crate::model::new_region_id(),
            text: d.text.clone(),
            rect: d.rect,
            kind: classify(&d.text),
            confidence: Some(d.confidence),
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            independently_confirmed: false,
            removal_requested: false,
            review_choice: None,
        })
        .collect();
    let alerts = crate::ocr::valve_alarms::SourceAlerts::capture(rgb, &context);
    let contextual = super::readouts::verified_context_readings(rgb, &detections, value_pills);
    let mut expanded = Vec::new();
    for (index, det) in detections.iter().enumerate() {
        if let Some(parts) = super::setpoints::expand(det, rgb) {
            expanded.extend(parts);
            continue;
        }
        let reading = contextual
            .iter()
            .find(|(i, _)| *i == index)
            .map(|(_, p)| p.clone())
            .or_else(|| numeric::parse_numeric_reading(det.text.trim()));
        if reading.as_ref().is_some_and(|p| p.has_unit_suffix) {
            // A/V/D can be a neighboring identifier. Even native PDF geometry
            // proves the spelling only. A physical marker must coincide with
            // the prefix, not merely touch the wide number-and-unit rectangle.
            if det.text.trim().starts_with(['A', 'V', 'D'])
                && !det.char_boxes.first().is_some_and(|prefix| {
                    prefix.valid()
                        && det.rect.contains_center(*prefix)
                        && alerts.has_marker_in(*prefix)
                })
            {
                let mut region = context[index].clone();
                region.kind = Kind::Value;
                region.review_choice = Some(crate::model::ReviewChoice::Pending);
                expanded.push(Candidate {
                    region,
                    parsed: None,
                    engine: det.engine,
                    from_unit_split: false,
                    parent_rect: None,
                });
                continue;
            }
            if let Some((patch, context)) = alerts.numeric_patch(rgb, det.rect) {
                let mut local = det.clone();
                local.rect = det.rect.local(context);
                local.char_boxes = det.char_boxes.iter().map(|r| r.local(context)).collect();
                let parts = expand_detection_with_reading(&local, &patch, reading);
                expanded.extend(parts.into_iter().map(|mut part| {
                    part.region.rect = part.region.rect.global(context);
                    part.region.number_bbox = part.region.number_bbox.map(|r| r.global(context));
                    part.parent_rect = part.parent_rect.map(|r| r.global(context));
                    part
                }));
                continue;
            }
        }
        expanded.extend(expand_detection_with_reading(det, rgb, reading));
    }

    // Native text precedes full-page detection and cropped line confirmation.
    let rank = |e: Engine| match e {
        Engine::PdfNative => 0u8,
        Engine::Paddle => 1,
        Engine::LineRecognition => 2,
    };
    expanded.sort_by(|a, b| {
        rank(a.engine).cmp(&rank(b.engine)).then_with(|| {
            b.region
                .confidence
                .unwrap_or(0.)
                .total_cmp(&a.region.confidence.unwrap_or(0.))
        })
    });

    let has_primary = expanded
        .iter()
        .any(|d| matches!(d.engine, Engine::PdfNative | Engine::Paddle));
    let mut used = vec![false; expanded.len()];
    let mut fused: Vec<(Region, bool)> = Vec::new();

    for i in 0..expanded.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let primary = &expanded[i];
        let mut reg = primary.region.clone();
        // PDF character geometry is direct source evidence, without an ML recognition guess.
        reg.independently_confirmed |= primary.engine == Engine::PdfNative && reg.numeric_only;
        let mut from_unit_split = primary.from_unit_split;

        // When primary (Paddle / native PDF) detections exist, drop full-page secondary noise words
        // (giant line/pipe hallucinations like "Sr"/"COO", labels, or misreads overlapping primary boxes).
        if has_primary && matches!(primary.engine, Engine::LineRecognition) {
            let confirmed_mode = numeric::is_scada_mode_badge(&reg.text)
                && reg.confidence.unwrap_or(0.) >= 0.9
                && is_inside_status_cell(rgb, reg.rect);
            let too_big_or_label = (reg.kind == Kind::Label && !confirmed_mode)
                || reg.rect.w > 0.14
                || reg.rect.h > 0.04;
            let overlaps_primary = fused.iter().any(|(fr, _)| overlaps(fr.rect, reg.rect));
            if too_big_or_label || overlaps_primary {
                continue;
            }
        }

        if reg.kind == Kind::Value && reg.numeric_only {
            if let Some(p_i) = primary.parsed.as_ref() {
                for j in (i + 1)..expanded.len() {
                    if used[j] {
                        continue;
                    }
                    let other = &expanded[j];
                    if !overlaps(reg.rect, other.region.rect)
                        && !primary
                            .parent_rect
                            .is_some_and(|parent| overlaps(parent, other.region.rect))
                    {
                        continue;
                    }
                    if other.region.kind == Kind::Value && other.region.numeric_only {
                        if let Some(p_j) = other.parsed.as_ref() {
                            let independent_evidence = primary.engine != other.engine;
                            if numeric::numbers_agree(p_i, p_j)
                                && patch_token_agrees(p_i, &other.region.text, false)
                            {
                                if independent_evidence
                                    && primary.engine != Engine::PdfNative
                                    && !numeric_witness_matches(
                                        &primary.region,
                                        &other.region,
                                        rgb.width(),
                                        rgb.height(),
                                    )
                                    && !isolated_digit_witness(primary, other, rgb)
                                {
                                    continue;
                                }
                                used[j] = true;
                                from_unit_split |= other.from_unit_split;
                                if independent_evidence {
                                    let leading_zero = p_i.numeric_text.starts_with(['.', ','])
                                        && p_j.numeric_text == format!("0{}", p_i.numeric_text);
                                    let clipped_digit = p_i.numeric_text.len() == 1
                                        && p_i.numeric_text.chars().all(|c| c.is_ascii_digit())
                                        && reg.rect.w * (rgb.width() as f32)
                                            < reg.rect.h * rgb.height() as f32 * 0.35
                                        && other.region.rect.w > reg.rect.w * 1.5;
                                    let a = reg.rect;
                                    let b = other.region.rect;
                                    let glyph = a.h * rgb.height() as f32;
                                    let bounded_matching_geometry = p_i.numeric_text
                                        == p_j.numeric_text
                                        && (a.y + a.h / 2. - b.y - b.h / 2.).abs()
                                            * rgb.height() as f32
                                            <= glyph * 0.3
                                        && b.h >= a.h * 0.6
                                        && b.h <= a.h * 1.5
                                        && (a.x - b.x).max(0.) * rgb.width() as f32 <= glyph * 0.7
                                        && (b.x + b.w - a.x - a.w).max(0.) * rgb.width() as f32
                                            <= glyph * 0.7
                                        && (a.y - b.y).max(0.) * rgb.height() as f32 <= glyph * 0.3
                                        && (b.y + b.h - a.y - a.h).max(0.) * rgb.height() as f32
                                            <= glyph * 0.3;
                                    if primary.engine != Engine::PdfNative
                                        && (leading_zero
                                            || clipped_digit
                                            || bounded_matching_geometry)
                                        && other.region.confidence.unwrap_or(0.) >= 0.9
                                    {
                                        // Only independently read numeric ink can extend a
                                        // detector box that clipped its leading/digit edge.
                                        reg.rect = union_boxes(&[reg.rect, other.region.rect])
                                            .unwrap_or(reg.rect);
                                        reg.number_bbox = Some(reg.rect);
                                        reg.text = p_j.numeric_text.clone();
                                    }
                                    reg.independently_confirmed = true;
                                    reg.confidence = Some(
                                        reg.confidence
                                            .unwrap_or(0.8)
                                            .max(other.region.confidence.unwrap_or(0.8)),
                                    );
                                }
                            }
                        }
                    }
                }
            }
        } else {
            // Deduplicate identical/overlapping non-numeric text across engines.
            for j in (i + 1)..expanded.len() {
                if used[j] {
                    continue;
                }
                let other = &expanded[j];
                if same_occurrence(reg.rect, other.region.rect)
                    && other.region.kind == reg.kind
                    && other.region.text.eq_ignore_ascii_case(&reg.text)
                {
                    used[j] = true;
                    reg.independently_confirmed |= primary.engine != other.engine
                        && (!numeric::is_scada_mode_badge(&reg.text)
                            || (reg.confidence.unwrap_or_default() >= 0.85
                                && other.region.confidence.unwrap_or_default() >= 0.9));
                }
            }
        }

        fused.push((reg, from_unit_split));
    }

    let mut regions: Vec<Region> = fused.iter().map(|(r, _)| r.clone()).collect();
    merge_split_tags(&mut regions);

    // Apply contextual qualification and independent-crop confirmation for automatic removal.
    let snapshot = regions.clone();
    let state_alerts = crate::ocr::valve_alarms::source_alert_boxes(rgb, &snapshot);
    for reg in &mut regions {
        // G18 10.3.4. A separate MOS badge under a confirmed, closed
        // digital field is not a second line of its ALARM/FAULT text.
        let digital = digital_state_field(
            rgb,
            &reg.text,
            reg.rect,
            snapshot
                .iter()
                .filter(|r| {
                    r.kind == Kind::Tag
                        && r.confidence.unwrap_or_default() >= 0.9
                        && is_digital_state_tag(&r.text)
                })
                .map(|r| r.rect),
        );
        if multiline_description(reg, &snapshot, rgb)
            && !(reg.independently_confirmed
                && reg.confidence.unwrap_or_default() >= 0.9
                && digital.is_some_and(|field| {
                    field.contains_center(reg.rect) && reg.rect.w < field.w && reg.rect.h <= field.h
                }))
        {
            reg.kind = Kind::Label;
            reg.remove = false;
            reg.removal_requested = false;
            continue;
        }
        if let Some(field) = digital {
            if !reg.independently_confirmed || reg.confidence.unwrap_or(0.) < 0.9 {
                reg.remove = false;
                continue;
            }
            let other_caption = snapshot.iter().any(|r| {
                matches!(r.kind, Kind::Tag | Kind::Label | Kind::Unit)
                    && !r.text.trim().eq_ignore_ascii_case(reg.text.trim())
                    && !(numeric::discrete_state_key(&r.text).is_some()
                        && numeric::discrete_state_key(&r.text)
                            == numeric::discrete_state_key(&reg.text))
                    && !state_alerts.iter().any(|b| {
                        b.contains_center(r.rect) && r.rect.w <= b.w * 1.5 && r.rect.h <= b.h * 1.5
                    })
                    && field.contains_center(r.rect)
            });
            if !other_caption {
                reg.kind = Kind::Status;
                reg.remove = true;
            } else {
                reg.remove = false;
            }
            continue;
        }
        if reg.kind == Kind::Status {
            let horizontal_glyph = glyph_width_scale(rgb, reg.rect.h);
            let cy = reg.rect.y + reg.rect.h * 0.5;
            let rx0 = reg.rect.x;
            let rx1 = reg.rect.x + reg.rect.w;
            let trimmed = numeric::normalize_minus(reg.text.trim());
            let trimmed = trimmed.trim();
            let norm_up = trimmed.trim_end_matches(':').to_ascii_uppercase();
            let long_state = norm_up == "SIM" || trimmed.len() >= 5;
            let is_timer = numeric::is_dynamic_timer_text(&reg.text);
            let inline_prose = !is_timer
                && snapshot.iter().any(|other| {
                    other.rect != reg.rect
                        && other.kind == Kind::Label
                        && !numeric::is_scada_mode_badge(other.text.trim())
                        && ((other.rect.y + other.rect.h * 0.5) - cy).abs()
                            <= reg.rect.h.max(other.rect.h) * 0.65
                        && ((other.rect.x + other.rect.w <= rx0
                            && rx0 - (other.rect.x + other.rect.w) <= horizontal_glyph * 1.1)
                            || (other.rect.x >= rx1
                                && other.rect.x - rx1 <= horizontal_glyph * 1.1))
                });
            let in_cell = is_inside_status_cell(rgb, reg.rect);
            let conf_ok = reg.confidence.unwrap_or(0.0) >= 0.72;
            let quality_flag = norm_up == "BAD"
                && snapshot.iter().any(|other| {
                    matches!(other.kind, Kind::Value | Kind::Unit)
                        && ((other.rect.y + other.rect.h * 0.5) - cy).abs()
                            <= reg.rect.h.max(other.rect.h) * 0.9
                        && other.rect.x + other.rect.w <= rx0 + horizontal_glyph * 0.25
                        && rx0 - other.rect.x - other.rect.w <= horizontal_glyph * 3.
                });
            let field_quality_flag = norm_up == "BAD"
                && reg.confidence.unwrap_or(0.) >= 0.9
                && !reg.manual
                && reg.review_choice.is_none()
                && !snapshot.iter().any(|guard| {
                    (guard.kind == Kind::Protect || guard.manual && !guard.remove)
                        && guard.rect.iou(reg.rect) > 0.
                })
                && proven_bad_field(
                    rgb,
                    reg.rect,
                    snapshot
                        .iter()
                        .filter(|tag| {
                            tag.kind == Kind::Tag
                                && tag.confidence.unwrap_or(0.) >= 0.9
                                && quality_field_tag(&tag.text)
                        })
                        .map(|tag| tag.rect),
                )
                .is_some();
            reg.remove = conf_ok
                && (!inline_prose || field_quality_flag)
                && (long_state
                    || is_timer
                    || in_cell
                    || quality_flag
                    || field_quality_flag
                    || reg.independently_confirmed);
            if reg.remove && field_quality_flag {
                reg.removal_requested = true;
            }
            continue;
        }
        if reg.kind != Kind::Value || !reg.numeric_only {
            reg.remove = false;
            continue;
        }
        let cy = reg.rect.y + reg.rect.h * 0.5;
        let rx0 = reg.rect.x;
        let rx1 = reg.rect.x + reg.rect.w;

        let in_level_table = super::level_tables::proven_cell(rgb, reg, &snapshot);

        let preceded_by_nav_or_header = snapshot.iter().any(|other| {
            other.kind == Kind::Label
                && is_header_or_nav_keyword(&other.text)
                && ((other.rect.y + other.rect.h * 0.5) - cy).abs()
                    <= reg.rect.h.max(other.rect.h) * 1.1
                && other.rect.x + other.rect.w <= rx0 + 0.015
                && rx0 - (other.rect.x + other.rect.w) <= 0.14
        });

        let is_nan_value =
            numeric::parse_numeric_reading(&reg.text).is_some_and(|parsed| parsed.is_nan);
        let short_integer =
            !is_nan_value && !reg.text.contains(['.', ',', 'e', 'E']) && reg.text.len() <= 3;
        let adjacent_to_pagination_arrow = short_integer
            && snapshot.iter().any(|other| {
                let t = other.text.trim();
                (!t.is_empty()
                    && t.chars().count() <= 4
                    && t.chars()
                        .all(|c| matches!(c, '<' | '>' | '«' | '»' | '‹' | '›')))
                    && ((other.rect.y + other.rect.h * 0.5) - cy).abs()
                        <= reg.rect.h.max(other.rect.h) * 1.1
                    && ((other.rect.x + other.rect.w <= rx0 + 0.015
                        && rx0 - (other.rect.x + other.rect.w) <= 0.08)
                        || (other.rect.x >= rx1 - 0.015 && other.rect.x - rx1 <= 0.08))
            });

        let near_unit = fused
            .iter()
            .any(|(fr, split)| *split && overlaps(fr.rect, reg.rect))
            || snapshot.iter().any(|other| {
                other.kind == Kind::Unit
                    && ((other.rect.y + other.rect.h * 0.5) - cy).abs()
                        <= reg.rect.h.max(other.rect.h) * 1.2
                    && other.rect.x >= rx1 - 0.01
                    && other.rect.x - rx1 <= 0.14
            });

        let near_tag = snapshot.iter().any(|other| {
            if other.kind != Kind::Tag || other.text.len() > 16 {
                return false;
            }
            let ocy = other.rect.y + other.rect.h * 0.5;
            let dy = (ocy - cy).abs();
            let dx = if other.rect.x + other.rect.w <= rx0 {
                rx0 - (other.rect.x + other.rect.w)
            } else if other.rect.x >= rx1 {
                other.rect.x - rx1
            } else {
                0.0
            };
            let max_h = reg.rect.h.max(other.rect.h);
            (dx <= 0.09 && dy <= max_h * 5.2) || (dy <= max_h * 2.5 && dx <= 0.30)
        });

        let is_decimal_scada = (reg.text.contains('.') || reg.text.contains(','))
            && reg.rect.y >= 0.08
            && snapshot.iter().any(|other| {
                matches!(other.kind, Kind::Tag | Kind::Unit | Kind::Value)
                    && other.rect != reg.rect
                    && ((other.rect.x + other.rect.w * 0.5) - (rx0 + reg.rect.w * 0.5)).abs()
                        <= 0.18
                    && ((other.rect.y + other.rect.h * 0.5) - cy).abs()
                        <= reg.rect.h.max(other.rect.h) * 6.5
            });
        let near_indicator_cue = is_nan_value
            || is_decimal_scada
            || snapshot.iter().any(|other| {
                let up = other.text.trim().to_uppercase();
                let has_table_kw = up.split_whitespace().any(|w| {
                    matches!(
                        w,
                        "CUM"
                            | "DAY"
                            | "PV"
                            | "SV"
                            | "SP"
                            | "OP"
                            | "MV"
                            | "FO"
                            | "FC"
                            | "TIME"
                            | "REMAINING"
                            | "COUNT"
                            | "TOTAL"
                            | "FLUSH"
                            | "FLUSHES"
                            | "HOURS"
                            | "HRS"
                            | "RUN"
                            | "CIP"
                            | "RECOVERY"
                            | "TIMER"
                            | "TRIGGER"
                            | "LIMIT"
                            | "RATE"
                            | "DURATION"
                            | "CYCLE"
                            | MOS
                    )
                });
                let is_cue = has_table_kw
                    || (other.kind == Kind::Value && other.numeric_only && other.rect != reg.rect);
                if !is_cue {
                    return false;
                }
                let ocy = other.rect.y + other.rect.h * 0.5;
                let dy = (ocy - cy).abs();
                let dx = if other.rect.x + other.rect.w <= rx0 {
                    rx0 - (other.rect.x + other.rect.w)
                } else if other.rect.x >= rx1 {
                    other.rect.x - rx1
                } else {
                    0.0
                };
                let max_h = reg.rect.h.max(other.rect.h);
                (dx <= 0.10 && dy <= max_h * 3.5)
                    || (has_table_kw && dx <= 0.45 && dy <= max_h * 2.2)
            });

        let in_top_chrome = reg.rect.y < 0.055 && short_integer;
        // A valve/level-gauge stroke can look like "1" or "4" to both engines. A nearby tag
        // alone is not evidence of a numeric readout. Require its actual row or value chamber.
        let numeric_row = snapshot.iter().any(|other| {
            let dy = ((other.rect.y + other.rect.h * 0.5) - cy).abs();
            let h = reg.rect.h.max(other.rect.h);
            let gap = other.rect.x - rx1;
            (other.kind == Kind::Unit && dy <= h * 0.65 && (-0.003..=0.08).contains(&gap))
                || (matches!(
                    other.text.trim().to_uppercase().as_str(),
                    "PV" | "OP" | "SP" | "SV" | "MV"
                ) && dy <= h * 0.75
                    && rx0 >= other.rect.x + other.rect.w
                    && rx0 - (other.rect.x + other.rect.w) <= 0.12)
        });
        let center_x = (reg.rect.x + reg.rect.w * 0.5) * rgb.width() as f32;
        let center_y = cy * rgb.height() as f32;
        let in_value_pill = value_pills.iter().any(|&(x0, y0, x1, y1)| {
            center_x > x0 as f32
                && center_x < x1 as f32
                && center_y > y0 as f32
                && center_y < y1 as f32
                && (y1 - y0) as f32 <= reg.rect.h * rgb.height() as f32 * 3.0
        });
        let anchor = snapshot
            .iter()
            .filter(|other| other.kind == Kind::Tag && other.confidence.unwrap_or(0.) >= 0.85)
            .filter_map(|other| {
                let dx = (other.rect.x + other.rect.w * 0.5 - center_x / rgb.width() as f32).abs();
                let dy = (other.rect.y + other.rect.h * 0.5 - cy).abs();
                (dx <= 0.16 && dy <= 0.14).then_some((dx * dx + dy * dy, other.rect.h))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        // A whole valve body "recognized" as a single 0/4 must not become a removal mask.
        // Real readouts with unusually large fonts remain available for explicit review.
        let oversized_integer = short_integer && anchor.is_some_and(|(_, h)| reg.rect.h > h * 2.2);
        let count_cell = short_integer && mos_counter(rgb, reg, &snapshot);
        let context_qualified = !in_top_chrome
            && !preceded_by_nav_or_header
            && !adjacent_to_pagination_arrow
            && (near_unit || near_tag || near_indicator_cue || in_level_table)
            && (!short_integer || numeric_row || in_value_pill || in_level_table || count_cell)
            && !oversized_integer;
        // Cropped recognition has already run once as a batch before fusion.
        let conf_ok = reg.confidence.unwrap_or(0.0) >= 0.72;
        reg.remove =
            reg.numeric_only && reg.independently_confirmed && context_qualified && conf_ok;
        if reg.remove && (in_level_table || count_cell) {
            // Page policy must retain the request even when engineering units
            // are supplied by the table heading rather than by each row.
            reg.removal_requested = true;
        }
    }

    // Proximity proposes a flag for review. It cannot corroborate its spelling.
    // Limits belong to the alarm policy. Confirmed overrides stay static.
    let flag_snapshot = regions.clone();
    for reg in &mut regions {
        if reg.kind != Kind::Label || reg.remove {
            continue;
        }
        let up = reg.text.trim().to_ascii_uppercase();
        let is_field_mode = matches!(up.as_str(), "M" | "M*" | "A*");
        let is_short_flag = is_field_mode || matches!(up.as_str(), "B" | "SI");
        // A tile seam can isolate the final letter of a train name next to
        // the step number. It is not a mode attached to that number.
        if up == "B"
            && flag_snapshot.iter().any(|other| {
                let gap = reg.rect.x - other.rect.x - other.rect.w;
                other.kind == Kind::Label
                    && other.text.to_ascii_uppercase().ends_with(" TRAIN")
                    && other.confidence.unwrap_or_default() >= 0.9
                    && gap.abs() < reg.rect.w * 0.65
                    && (reg.rect.y + reg.rect.h * 0.5 - other.rect.y - other.rect.h * 0.5).abs()
                        < reg.rect.h * 0.35
            })
        {
            continue;
        }
        let is_override_flag = crate::safety::override_badge(&up);
        if is_short_flag {
            if reg.rect.w > 0.032
                || reg.rect.h > 0.028
                || reg.confidence.unwrap_or(0.0) < 0.55
                || super::modes::inside_red_badge(rgb, reg.rect)
            {
                continue;
            }
        } else if is_override_flag {
            if reg.rect.w > 0.042 || reg.rect.h > 0.028 || reg.confidence.unwrap_or(0.0) < 0.75 {
                continue;
            }
        } else {
            continue;
        }
        let adj_faceplate = flag_snapshot.iter().any(|other| {
            matches!(other.kind, Kind::Unit | Kind::Value | Kind::Tag)
                && other.rect != reg.rect
                && {
                    let dy = ((other.rect.y + other.rect.h * 0.5)
                        - (reg.rect.y + reg.rect.h * 0.5))
                        .abs();
                    let dx = if other.rect.x + other.rect.w <= reg.rect.x {
                        reg.rect.x - (other.rect.x + other.rect.w)
                    } else if reg.rect.x + reg.rect.w <= other.rect.x {
                        other.rect.x - (reg.rect.x + reg.rect.w)
                    } else {
                        0.0
                    };
                    dx <= 0.075 && dy <= 0.032
                }
        });
        let inside_multiword_label = flag_snapshot.iter().any(|other| {
            other.rect != reg.rect
                && other.text.trim().len() >= 4
                && ((other.kind == Kind::Label)
                    || (other.kind == Kind::Tag
                        && !(up == MOS && other.text.trim().to_ascii_uppercase().ends_with(MOS))))
                && !(is_override_flag
                    && other.text.len() == 4
                    && other.text.to_ascii_uppercase().ends_with("SUO")
                    && other.rect.iou(reg.rect) > 0.5)
                && overlaps(reg.rect, other.rect)
        });
        if adj_faceplate && !inside_multiword_label {
            if up == "M"
                && !reg.manual
                && reg.confidence.is_some_and(|c| c >= 0.9)
                && (super::symbols::wired_motor(rgb, reg.rect)
                    || (reg.review_choice.is_none()
                        && reg.confidence.is_some_and(|c| c >= 0.97)
                        && super::symbols::signal_label(rgb, reg.rect)))
            {
                // Keep labels on wired enclosures and dotted signal lines.
                continue;
            }
            // Only modes::apply can establish field geometry and the independent
            // pair for M, M* and A*. Its verified region replaces this candidate.
            if is_field_mode || !reg.independently_confirmed {
                if up != MOS {
                    reg.review_choice = Some(crate::model::ReviewChoice::Pending);
                }
                continue;
            }
            reg.kind = Kind::Status;
            reg.remove = !is_override_flag;
        }
    }

    // A second OCR tile/crop can read the final O of ASUO as numeric zero,
    // or produce a conflicting short spelling inside the same proven badge.
    // The confirmed occurrence owns those pixels even when kept on the canvas.
    let flags: Vec<_> = regions
        .iter()
        .filter(|r| {
            r.kind == Kind::Status
                && ((r.remove && numeric::is_scada_mode_badge(&r.text))
                    || (r.independently_confirmed
                        && r.review_choice != Some(crate::model::ReviewChoice::Pending)
                        && crate::safety::override_badge(&r.text)))
        })
        .map(|r| (r.rect, r.text.len()))
        .collect();
    regions.retain(|r| {
        r.manual
            || !flags.iter().any(|(rect, len)| {
                rect.contains_center(r.rect)
                    && r.rect.h <= rect.h * 1.25
                    && (r.kind == Kind::Value
                        || (r.kind == Kind::Label && r.text.len() <= *len + 1))
            })
    });

    let separate_mos: Vec<BoxN> = regions
        .iter()
        .filter(|r| {
            r.kind == Kind::Status
                && r.independently_confirmed
                && r.text.trim().eq_ignore_ascii_case(MOS)
        })
        .map(|r| r.rect)
        .collect();
    for reg in &mut regions {
        if reg.kind != Kind::Tag || reg.manual || reg.review_choice.is_some() {
            continue;
        }
        let trimmed = reg.text.trim_end();
        let upper = trimmed.to_ascii_uppercase();
        if !upper.ends_with(MOS) {
            continue;
        }
        if let Some(mos) = separate_mos
            .iter()
            .find(|&&m| overlaps(reg.rect, m) && m.x > reg.rect.x + 0.008)
        {
            let new_w = (mos.x - 0.001 - reg.rect.x).max(0.004);
            reg.rect.w = reg.rect.w.min(new_w);
            if let Some(prefix) = trimmed.get(..trimmed.len().saturating_sub(3)) {
                let stripped = prefix.trim_end();
                if !stripped.is_empty() {
                    reg.text = stripped.to_owned();
                }
            }
        }
    }

    super::recovery::apply_positions(&mut regions, &detections, rgb);
    super::modes::apply(&mut regions, &detections, rgb);
    super::overrides::apply(&mut regions, &detections, rgb);
    crate::pump_modes::normalize_mode_labels(&mut regions, rgb);
    // L (litres) and h (hours) inside a bright value field remain units.
    // The separate limit labels sit outside the field and keep Alarm semantics.
    let roles = regions.clone();
    for r in regions
        .iter_mut()
        .filter(|r| r.kind == Kind::Alarm && matches!(r.text.trim(), "L" | "l" | "h"))
    {
        let reading = roles.iter().any(|v| {
            v.kind == Kind::Value
                && (v.rect.y + v.rect.h * 0.5 - r.rect.y - r.rect.h * 0.5).abs() <= r.rect.h * 0.7
                && v.rect.x + v.rect.w <= r.rect.x
                && r.rect.x - v.rect.x - v.rect.w <= glyph_width_scale(rgb, r.rect.h) * 0.8
        });
        let (x0, y0, x1, y1) = r.rect.to_pixel_rect(rgb.width(), rgb.height());
        let mut samples = Vec::new();
        for y in y0..y1 {
            for x in [x0.saturating_sub(2), (x1 + 2).min(rgb.width() - 1)] {
                let p = rgb.get_pixel(x, y).0;
                if crate::pixel_ops::px_sat(p) < 15 {
                    samples.push(crate::pixel_ops::luma(p));
                }
            }
        }
        samples.sort_unstable();
        if reading && samples.get(samples.len() / 2).is_some_and(|&v| v >= 210) {
            r.kind = Kind::Unit;
            r.remove = false;
        }
    }
    repair_unit_boundaries(&mut regions, rgb, &alerts);
    let shadows: Vec<_> = regions
        .iter()
        .filter(|r| redundant_zero_label(r, &regions, rgb))
        .map(|r| r.uid)
        .collect();
    regions.retain(|r| !shadows.contains(&r.uid));
    prune_shadow_labels_with_source(&mut regions, Some(rgb));
    super::fire_zones::apply(&mut regions, rgb);
    for r in &mut regions {
        if !r.manual
            && r.kind == Kind::Status
            && r.text.trim() == "B"
            && !super::modes::field_anchor(
                rgb,
                &Detection {
                    text: r.text.clone(),
                    rect: r.rect,
                    char_boxes: vec![],
                    confidence: r.confidence.unwrap_or(0.),
                    engine: Engine::Paddle,
                },
                &detections,
            )
        {
            r.kind = Kind::Label;
            r.remove = false;
            r.removal_requested = false;
        }
        if crate::safety::preserved_badge(r) {
            r.apply_operational_policy();
        }
    }
    regions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prune_shadow_labels(regions: &mut Vec<Region>) {
        prune_shadow_labels_with_source(regions, None);
    }

    #[test]
    fn clipped_source_alert_cannot_move_decimal_digits_into_the_unit() {
        let mut rgb = RgbImage::from_pixel(600, 300, image::Rgb([192; 3]));
        for y in 130..205 {
            for x in 70..520 {
                rgb.put_pixel(
                    x,
                    y,
                    image::Rgb(
                        [if x == 70 || x == 519 || y == 130 || y == 204 {
                            128
                        } else {
                            221
                        }; 3],
                    ),
                );
            }
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(
            &mut rgb,
            image::Rgb([20; 3]),
            145,
            143,
            38.,
            &font,
            "6553.50barg",
        );
        for y in 145..176 {
            for x in 110..140 {
                rgb.put_pixel(
                    x,
                    y,
                    image::Rgb(if x == 110 || x == 139 || y == 145 || y == 175 {
                        [20; 3]
                    } else {
                        [250, 35, 35]
                    }),
                );
            }
        }
        for y in 151..163 {
            rgb.put_pixel(125, y, image::Rgb([20; 3]));
        }
        rgb.put_pixel(125, 170, image::Rgb([20; 3]));
        let rect = |x: f32, y: f32, w: f32, h: f32| BoxN {
            x: x / 600.,
            y: y / 300.,
            w: w / 600.,
            h: h / 300.,
        };
        let make = |text: &str, rect, engine| Detection {
            text: text.into(),
            rect,
            char_boxes: vec![],
            confidence: 0.99,
            engine,
        };
        let tag = make("PI-1001-01", rect(190., 90., 150., 20.), Engine::Paddle);
        let mut reading = make("6553.50barg", rect(138., 143., 280., 44.), Engine::Paddle);
        let chars: Vec<_> = "6553.50barg".chars().collect();
        for i in 0..chars.len() {
            let prefix: String = chars[..i].iter().collect();
            let next: String = chars[..i + 1].iter().collect();
            let x = 145 + imageproc::drawing::text_size(38., &font, &prefix).0;
            let right = 145 + imageproc::drawing::text_size(38., &font, &next).0;
            reading.char_boxes.push(rect(
                x as f32,
                143.,
                right.saturating_sub(x).max(1) as f32,
                44.,
            ));
        }
        let r_start = 145 + imageproc::drawing::text_size(38., &font, "6553.50ba").0;
        let g_start = 145 + imageproc::drawing::text_size(38., &font, "6553.50bar").0;
        for x in r_start..g_start + 3 {
            rgb.put_pixel(x, 163, image::Rgb([20; 3]));
        }
        let original = rgb.clone();
        let fused = fuse_detections_with_verifier(
            vec![
                tag,
                reading.clone(),
                Detection {
                    engine: Engine::LineRecognition,
                    ..reading.clone()
                },
            ],
            &rgb,
            &[],
        );
        assert_eq!(rgb, original, "Recognition geometry never edits the source");
        let number = fused
            .iter()
            .find(|r| r.kind == Kind::Value && r.text == "6553.50")
            .unwrap();
        let unit = fused
            .iter()
            .find(|r| r.kind == Kind::Unit && r.text == "barg")
            .unwrap();
        let unit_start = 145 + imageproc::drawing::text_size(38., &font, "6553.50").0;
        assert!(number.independently_confirmed && number.numeric_only);
        assert!(
            unit.rect.x * 600. >= unit_start as f32 - 4.,
            "A decimal suffix is not unit ink: {unit:?}"
        );
        assert!((number.rect.x + number.rect.w) * 600. >= unit_start as f32 - 8.);
        let alerts = crate::ocr::valve_alarms::SourceAlerts::capture(&rgb, &fused);
        let (patch, _) = alerts
            .numeric_patch(&rgb, reading.rect)
            .expect("Source-proved alert fragment");
        assert!(patch.pixels().all(|p| crate::pixel_ops::px_sat(p.0) < 24));
        let no_context: Vec<_> = fused.into_iter().filter(|r| r.kind != Kind::Tag).collect();
        assert!(
            crate::ocr::valve_alarms::SourceAlerts::capture(&rgb, &no_context)
                .numeric_patch(&rgb, reading.rect)
                .is_none()
        );
    }

    #[test]
    fn revisiting_a_unit_keeps_confirmed_numeric_ink_on_a_wide_canvas() {
        let mut source = RgbImage::from_pixel(600, 300, image::Rgb([221; 3]));
        // Seven numeric components and three unit components: the final two
        // unit letters touch. The wide decimal gap must not become a unit.
        for (a, b) in [
            (100, 115),
            (122, 137),
            (144, 159),
            (166, 181),
            (203, 207),
            (212, 227),
            (234, 249),
            (258, 269),
            (275, 286),
            (292, 319),
        ] {
            for y in if a == 203 { 135..140 } else { 110..140 } {
                for x in a..b {
                    source.put_pixel(x, y, image::Rgb([20; 3]));
                }
            }
        }
        let rect = |x: f32, width: f32| BoxN {
            x: x / 600.,
            y: 95. / 300.,
            w: width / 600.,
            h: 75. / 300.,
        };
        let make = |kind, text: &str, rect| Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect,
            confidence: Some(0.99),
            manual: false,
            remove: kind == Kind::Value,
            numeric_only: kind == Kind::Value,
            number_bbox: (kind == Kind::Value).then_some(rect),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        };
        let mut regions = vec![
            make(Kind::Value, "1234.50", rect(98., 153.)),
            make(Kind::Unit, "barg", rect(258., 62.)),
        ];
        let original = regions.clone();
        let bounds = union_boxes(&[regions[0].rect, regions[1].rect]).unwrap();
        let (_, wrong_unit) =
            crate::cv::ink::split_number_unit_by_ink_projection(&source, bounds, 7, 4).unwrap();
        let glyph_x = regions[0].rect.h * 300. / 600.;
        assert!(
            wrong_unit.x < regions[1].rect.x - glyph_x * 0.5,
            "The fixture must exercise the misleading decimal gap"
        );
        let alerts = crate::ocr::valve_alarms::SourceAlerts::capture(&source, &regions);
        repair_unit_boundaries(&mut regions, &source, &alerts);
        assert_eq!(regions,original,"Compare horizontal distance against a glyph's pixel height, accounting for image aspect");
    }

    #[test]
    fn bad_quality_uses_a_real_empty_instrument_field_and_preserves_its_frame() {
        let mut source = RgbImage::from_pixel(600, 300, image::Rgb([192; 3]));
        // A wide readout and a right-aligned instrument caption reproduce the
        // actual PDI/PY fields; a centered caption would miss a clipped probe.
        for y in 120..158 {
            for x in 80..359 {
                source.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(
            &mut source,
            image::Rgb([20; 3]),
            379,
            124,
            28.,
            &font,
            "BAD",
        );
        let make = |text: &str, x: f32, y: f32, w: f32, h: f32| Detection {
            text: text.into(),
            rect: BoxN {
                x: x / 600.,
                y: y / 300.,
                w: w / 600.,
                h: h / 300.,
            },
            char_boxes: vec![],
            confidence: 0.99,
            engine: Engine::Paddle,
        };
        let tag = make("PDI-1440-07", 197., 80., 160., 25.);
        let bad = make("BAD", 379., 124., 55., 32.);
        let prose = make("sensor", 440., 124., 80., 32.);
        assert!(proven_bad_field(&source, bad.rect, std::iter::once(tag.rect)).is_some());
        let regions = fuse_detections_with_verifier(
            vec![tag.clone(), bad.clone(), prose.clone()],
            &source,
            &[],
        );
        let flag = regions.iter().find(|r| r.text == "BAD").unwrap();
        assert!(flag.kind == Kind::Status && flag.remove && flag.removal_requested);
        for image in [
            RgbImage::from_pixel(600, 300, image::Rgb([192; 3])),
            RgbImage::from_pixel(600, 300, image::Rgb([221; 3])),
        ] {
            let rs = fuse_detections_with_verifier(
                vec![tag.clone(), bad.clone(), prose.clone()],
                &image,
                &[],
            );
            assert!(
                !rs.iter().find(|r| r.text == "BAD").unwrap().remove,
                "No actual value chamber"
            );
        }
        let mut equipment = tag.clone();
        equipment.text = "PBE-1440A".into();
        let rs = fuse_detections_with_verifier(vec![equipment, bad.clone(), prose], &source, &[]);
        assert!(!rs.iter().find(|r| r.text == "BAD").unwrap().remove);
        let mut page = Page::new(
            0,
            "BAD field".into(),
            crate::model::Source::Image("unused.png".into()),
        );
        page.regions = regions;
        page.apply_operational_policy();
        let result = processing::clean(
            &DynamicImage::ImageRgb8(source.clone()),
            &page,
            &crate::model::Settings {
                trim_system_chrome: false,
                deskew: false,
                ..Default::default()
            },
        );
        for y in 120..158 {
            for x in 80..359 {
                assert_eq!(
                    result.get_pixel(x, y),
                    source.get_pixel(x, y),
                    "Empty readout/frame"
                );
            }
        }
        let (a, b, c, d) = bad.rect.to_pixel_rect(600, 300);
        assert!((b..d)
            .flat_map(|y| (a..c).map(move |x| (x, y)))
            .all(|(x, y)| result.get_pixel(x, y)[0] >= 145));
    }

    #[test]
    fn a_bad_quality_word_may_replace_the_right_end_of_its_instrument_readout() {
        let mut source = RgbImage::from_pixel(600, 300, image::Rgb([192; 3]));
        for y in 120..158 {
            for x in 80..359 {
                source.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(
            &mut source,
            image::Rgb([20; 3]),
            278,
            123,
            28.,
            &font,
            "BAD",
        );
        let rect = |x: f32, y: f32, w: f32, h: f32| BoxN {
            x: x / 600.,
            y: y / 300.,
            w: w / 600.,
            h: h / 300.,
        };
        let tag = rect(180., 80., 140., 25.);
        let bad = rect(275., 122., 70., 32.);
        assert!(proven_bad_field(&source, bad, std::iter::once(tag)).is_some());
        for wrong in [
            rect(110., 122., 70., 32.),
            rect(390., 184., 70., 32.),
            rect(390., 122., 140., 32.),
        ] {
            assert!(proven_bad_field(&source, wrong, std::iter::once(tag)).is_none());
        }
        assert!(proven_bad_field(&source, bad, std::iter::empty()).is_none());
        for tone in [192, 221] {
            let image = RgbImage::from_pixel(600, 300, image::Rgb([tone; 3]));
            assert!(proven_bad_field(&image, bad, std::iter::once(tag)).is_none());
        }
    }

    #[test]
    fn a_strict_numeric_identifier_retires_only_its_automatic_prefix_duplicate() {
        let label = Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Label,
            text: "7059-039".into(),
            rect: BoxN {
                x: 0.3,
                y: 0.4,
                w: 0.2,
                h: 0.04,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: false,
            removal_requested: false,
            review_choice: None,
        };
        let rect = BoxN {
            x: 0.301,
            y: 0.399,
            w: 0.105,
            h: 0.043,
        };
        let prefix = Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Value,
            text: "7059".into(),
            rect,
            remove: true,
            numeric_only: true,
            number_bbox: Some(rect),
            independently_confirmed: true,
            removal_requested: true,
            review_choice: Some(crate::model::ReviewChoice::Remove),
            ..label.clone()
        };
        let mut regions = vec![prefix.clone(), label.clone()];
        prune_shadow_labels(&mut regions);
        assert_eq!(regions, vec![label.clone()]);
        prune_shadow_labels(&mut regions);
        assert_eq!(regions, vec![label.clone()]);
        for text in [
            "7060-039",
            "7059-039 RANGE",
            "7059 - 039",
            "7059-0039",
            "7059-03",
            "7059/039",
        ] {
            let full = Region {
                text: text.into(),
                ..label.clone()
            };
            let mut rs = vec![prefix.clone(), full.clone()];
            prune_shadow_labels(&mut rs);
            assert_eq!(rs, vec![prefix.clone(), full], "{text}");
        }
        for changed in [
            Region {
                manual: true,
                ..prefix.clone()
            },
            Region {
                review_choice: Some(crate::model::ReviewChoice::Keep),
                ..prefix.clone()
            },
            Region {
                rect: BoxN {
                    x: 0.6,
                    ..prefix.rect
                },
                ..prefix.clone()
            },
            Region {
                rect: BoxN {
                    y: 0.6,
                    ..prefix.rect
                },
                ..prefix.clone()
            },
            Region {
                rect: BoxN {
                    w: 0.19,
                    ..prefix.rect
                },
                ..prefix.clone()
            },
            Region {
                text: "7060".into(),
                ..prefix.clone()
            },
        ] {
            let mut rs = vec![changed.clone(), label.clone()];
            prune_shadow_labels(&mut rs);
            assert!(rs.contains(&changed));
            assert!(rs.contains(&label));
        }
        for changed in [
            Region {
                confidence: Some(0.7),
                ..label.clone()
            },
            Region {
                kind: Kind::Tag,
                ..label.clone()
            },
            Region {
                manual: true,
                ..label.clone()
            },
            Region {
                rect: BoxN {
                    y: 0.3,
                    ..label.rect
                },
                ..label.clone()
            },
        ] {
            let mut rs = vec![prefix.clone(), changed];
            prune_shadow_labels(&mut rs);
            assert!(rs.contains(&prefix));
        }
        for guard in [
            Region {
                uid: crate::model::new_region_id(),
                kind: Kind::Protect,
                text: "keep".into(),
                ..label.clone()
            },
            Region {
                uid: crate::model::new_region_id(),
                kind: Kind::Unit,
                text: "Bar".into(),
                rect: BoxN {
                    x: 0.42,
                    y: 0.4,
                    w: 0.05,
                    h: 0.04,
                },
                ..label.clone()
            },
        ] {
            let mut rs = vec![prefix.clone(), label.clone(), guard.clone()];
            prune_shadow_labels(&mut rs);
            assert!(rs.contains(&prefix));
            assert!(rs.contains(&guard));
        }
    }

    #[test]
    fn padded_identifier_prefix_requires_a_sibling_and_empty_detector_margins() {
        let mut source = RgbImage::from_pixel(512, 256, image::Rgb([192; 3]));
        let rect = |x: f32, y: f32, w: f32, h: f32| BoxN {
            x: x / 512.,
            y: y / 256.,
            w: w / 512.,
            h: h / 256.,
        };
        let label = Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Label,
            text: "8253-027".into(),
            rect: rect(256., 96., 128., 32.),
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: false,
            removal_requested: false,
            review_choice: None,
        };
        let sibling = Region {
            uid: crate::model::new_region_id(),
            text: "8253-028".into(),
            rect: rect(64., 95., 128., 32.),
            ..label.clone()
        };
        let crop = rect(254., 89., 70., 46.);
        let part = Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Value,
            text: "8253".into(),
            rect: crop,
            remove: true,
            numeric_only: true,
            number_bbox: Some(crop),
            independently_confirmed: true,
            ..label.clone()
        };
        let all = vec![part.clone(), label.clone(), sibling.clone()];
        let matches = |rgb: &RgbImage| numeric_identifier_prefix(&part, &all, Some(rgb));
        assert!(!matches(&source));
        for x in [68, 84, 100, 116, 260, 276, 292, 308] {
            for y in 101..123 {
                source.put_pixel(x, y, image::Rgb([135; 3]));
            }
        }
        assert!(!matches(&source), "the suffix must be visible");
        for x in [148, 164, 180, 340, 356, 372] {
            for y in 101..123 {
                source.put_pixel(x, y, image::Rgb([135; 3]));
            }
        }
        assert!(matches(&source));
        assert!(!numeric_identifier_prefix(&part, &all, None));
        assert!(!numeric_identifier_prefix(&part, &all[..2], Some(&source)));
        let mut rows = all.clone();
        prune_shadow_labels_with_source(&mut rows, Some(&source));
        assert_eq!(rows, all[1..]);
        for changed in [
            Region {
                text: "8254-028".into(),
                ..sibling.clone()
            },
            Region {
                text: label.text.clone(),
                ..sibling.clone()
            },
            Region {
                rect: rect(64., 65., 128., 32.),
                ..sibling.clone()
            },
            Region {
                confidence: Some(0.75),
                ..sibling.clone()
            },
        ] {
            let rows = vec![part.clone(), label.clone(), changed];
            assert!(!numeric_identifier_prefix(&part, &rows, Some(&source)));
        }
        for changed in [
            Region {
                removal_requested: true,
                ..part.clone()
            },
            Region {
                review_choice: Some(crate::model::ReviewChoice::Remove),
                ..part.clone()
            },
            Region {
                number_bbox: Some(label.rect),
                ..part.clone()
            },
        ] {
            assert!(!numeric_identifier_prefix(&changed, &all, Some(&source)));
        }
        let mut guarded = all.clone();
        guarded.push(Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Unit,
            text: "bar".into(),
            rect: rect(325., 96., 35., 32.),
            ..label
        });
        assert!(!numeric_identifier_prefix(&part, &guarded, Some(&source)));
        for (x, y, px) in [
            (254, 107, [90; 3]),
            (302, 130, [110; 3]),
            (281, 93, [140, 230, 220]),
        ] {
            let mut image = source.clone();
            image.put_pixel(x, y, image::Rgb(px));
            assert!(!matches(&image));
        }
    }

    #[test]
    fn retiring_a_numeric_identifier_prefix_preserves_every_identifier_and_frame_pixel() {
        let mut source = RgbImage::from_pixel(800, 300, image::Rgb([192; 3]));
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        let (w, h) = imageproc::drawing::text_size(26., &font, "7059-039");
        let (pw, _) = imageproc::drawing::text_size(26., &font, "7059");
        imageproc::drawing::draw_text_mut(
            &mut source,
            image::Rgb([128; 3]),
            220,
            120,
            26.,
            &font,
            "7059-039",
        );
        for x in 180..500 {
            for y in [100, 180] {
                source.put_pixel(x, y, image::Rgb([64; 3]));
            }
        }
        for y in 100..181 {
            for x in [180, 499] {
                source.put_pixel(x, y, image::Rgb([64; 3]));
            }
        }
        let rect = BoxN {
            x: 220. / 800.,
            y: 120. / 300.,
            w: w as f32 / 800.,
            h: h as f32 / 300.,
        };
        let label = Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Label,
            text: "7059-039".into(),
            rect,
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: false,
            removal_requested: false,
            review_choice: None,
        };
        let rect = BoxN {
            x: 221. / 800.,
            y: 119. / 300.,
            w: pw as f32 / 800.,
            h: (h + 2) as f32 / 300.,
        };
        let prefix = Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Value,
            text: "7059".into(),
            rect,
            remove: true,
            numeric_only: true,
            number_bbox: Some(rect),
            independently_confirmed: true,
            removal_requested: true,
            ..label.clone()
        };
        let mut regions = vec![label.clone(), prefix];
        prune_shadow_labels(&mut regions);
        assert_eq!(regions, vec![label]);
        let mut page = Page::new(
            0,
            "numeric identifier".into(),
            crate::model::Source::Image("unused.png".into()),
        );
        page.regions = regions;
        let output = crate::processing::clean(
            &DynamicImage::ImageRgb8(source.clone()),
            &page,
            &crate::model::Settings {
                trim_system_chrome: false,
                deskew: false,
                ..Default::default()
            },
        );
        assert_eq!(
            output, source,
            "Retiring duplicate metadata must preserve the full identifier and its frame"
        );
    }

    #[test]
    fn o_unit_shadow_requires_proven_zero_exact_suffix_and_instrument_geometry() {
        let make = |kind: Kind, text: &str, x: f32, w: f32| {
            let rect = BoxN {
                x,
                y: 0.45,
                w,
                h: 0.1,
            };
            Region {
                uid: crate::model::new_region_id(),
                kind,
                text: text.into(),
                rect,
                manual: false,
                remove: kind == Kind::Value,
                numeric_only: kind == Kind::Value,
                number_bbox: (kind == Kind::Value).then_some(rect),
                confidence: Some(0.99),
                independently_confirmed: true,
                removal_requested: kind == Kind::Value,
                review_choice: None,
            }
        };
        let mut tag = make(Kind::Tag, "PI-1234-01", 0.4, 0.22);
        tag.rect.y = 0.28;
        let mut regions = vec![
            make(Kind::Value, "0", 0.4, 0.05),
            make(Kind::Unit, "Bar", 0.46, 0.13),
            tag,
        ];
        let label = make(Kind::Label, "OBar", 0.39, 0.21);
        let rgb = RgbImage::from_fn(400, 240, |x, y| {
            image::Rgb(
                [if (84..305).contains(&x) && (103..137).contains(&y) {
                    221
                } else {
                    192
                }; 3],
            )
        });
        assert!(redundant_zero_label(&label, &regions, &rgb));
        assert!(!redundant_zero_label(
            &label,
            &regions,
            &RgbImage::from_pixel(400, 240, image::Rgb([192; 3]))
        ));
        assert!(!redundant_zero_label(&label, &regions[..2], &rgb));
        regions[1].text = "Barg".into();
        assert!(!redundant_zero_label(&label, &regions, &rgb));
        regions[1].text = "Bar".into();
        regions[0].independently_confirmed = false;
        assert!(!redundant_zero_label(&label, &regions, &rgb));
        regions[0].independently_confirmed = true;
        regions[0].review_choice = Some(crate::model::ReviewChoice::Keep);
        assert!(!redundant_zero_label(&label, &regions, &rgb));
        regions[0].review_choice = None;
        regions.push(make(Kind::Protect, "", 0.41, 0.1));
        assert!(!redundant_zero_label(&label, &regions, &rgb));
    }

    #[test]
    fn a_compound_numeric_shadow_requires_the_same_confirmed_number_unit_and_occurrence() {
        let make = |kind, text: &str, rect| Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect,
            manual: false,
            remove: kind == Kind::Value,
            numeric_only: kind == Kind::Value,
            number_bbox: (kind == Kind::Value).then_some(rect),
            confidence: Some(0.99),
            independently_confirmed: kind != Kind::Label,
            removal_requested: kind == Kind::Value,
            review_choice: None,
        };
        let number = make(
            Kind::Value,
            "0.01",
            BoxN {
                x: 0.3,
                y: 0.3,
                w: 0.08,
                h: 0.06,
            },
        );
        let unit = make(
            Kind::Unit,
            "Bar",
            BoxN {
                x: 0.4,
                y: 0.3,
                w: 0.05,
                h: 0.06,
            },
        );
        let shadow = make(
            Kind::Label,
            ").01 Bar",
            BoxN {
                x: 0.315,
                y: 0.308,
                w: 0.14,
                h: 0.045,
            },
        );
        for text in [").01 Bar", ".01 Bar", "0.01 Bar", "(0.01 Bar)"] {
            let candidate = Region {
                text: text.into(),
                ..shadow.clone()
            };
            let mut regions = vec![number.clone(), unit.clone(), candidate];
            prune_shadow_labels(&mut regions);
            assert_eq!(regions, vec![number.clone(), unit.clone()], "{text}");
            prune_shadow_labels(&mut regions);
            assert_eq!(
                regions,
                vec![number.clone(), unit.clone()],
                "Pruning must be idempotent"
            );
        }
        for text in [
            "SET @ 0.01 Bar",
            "PRESSURE 0.01 Bar",
            "A 0.01 Bar",
            "V0.01 Bar",
            "0.01 Bar M",
            ").02 Bar",
            ").01 Barg",
        ] {
            let candidate = Region {
                text: text.into(),
                ..shadow.clone()
            };
            let mut regions = vec![number.clone(), unit.clone(), candidate.clone()];
            prune_shadow_labels(&mut regions);
            assert!(regions.contains(&candidate), "{text}");
        }
        for candidate in [
            Region {
                manual: true,
                ..shadow.clone()
            },
            Region {
                review_choice: Some(crate::model::ReviewChoice::Keep),
                ..shadow.clone()
            },
            Region {
                independently_confirmed: true,
                ..shadow.clone()
            },
            Region {
                kind: Kind::Tag,
                ..shadow.clone()
            },
            Region {
                rect: BoxN {
                    x: 0.6,
                    ..shadow.rect
                },
                ..shadow.clone()
            },
            Region {
                rect: BoxN {
                    y: 0.5,
                    ..shadow.rect
                },
                ..shadow.clone()
            },
            Region {
                rect: BoxN {
                    w: 0.4,
                    ..shadow.rect
                },
                ..shadow.clone()
            },
        ] {
            let mut regions = vec![number.clone(), unit.clone(), candidate.clone()];
            prune_shadow_labels(&mut regions);
            assert!(regions.contains(&candidate), "{candidate:?}");
        }
        for changed in [
            Region {
                independently_confirmed: false,
                ..number.clone()
            },
            Region {
                confidence: Some(0.7),
                ..number.clone()
            },
            Region {
                number_bbox: None,
                ..number.clone()
            },
            Region {
                numeric_only: false,
                ..number.clone()
            },
            Region {
                remove: false,
                ..number.clone()
            },
            Region {
                manual: true,
                ..number.clone()
            },
            Region {
                review_choice: Some(crate::model::ReviewChoice::Keep),
                ..number.clone()
            },
            Region {
                text: "0.02".into(),
                ..number.clone()
            },
            Region {
                rect: BoxN {
                    x: 0.1,
                    ..number.rect
                },
                ..number.clone()
            },
        ] {
            let mut regions = vec![changed, unit.clone(), shadow.clone()];
            prune_shadow_labels(&mut regions);
            assert!(regions.contains(&shadow));
        }
        for changed in [
            Region {
                independently_confirmed: false,
                ..unit.clone()
            },
            Region {
                confidence: Some(0.7),
                ..unit.clone()
            },
            Region {
                text: "Barg".into(),
                ..unit.clone()
            },
            Region {
                manual: true,
                ..unit.clone()
            },
            Region {
                review_choice: Some(crate::model::ReviewChoice::Pending),
                ..unit.clone()
            },
            Region {
                rect: BoxN {
                    x: 0.6,
                    ..unit.rect
                },
                ..unit.clone()
            },
            Region {
                rect: BoxN {
                    y: 0.5,
                    ..unit.rect
                },
                ..unit.clone()
            },
        ] {
            let mut regions = vec![number.clone(), changed, shadow.clone()];
            prune_shadow_labels(&mut regions);
            assert!(regions.contains(&shadow));
        }
        for guard in [
            make(Kind::Protect, "protected", shadow.rect),
            Region {
                uid: crate::model::new_region_id(),
                manual: true,
                text: "static annotation".into(),
                ..shadow.clone()
            },
        ] {
            let mut regions = vec![number.clone(), unit.clone(), shadow.clone(), guard.clone()];
            prune_shadow_labels(&mut regions);
            assert!(regions.contains(&shadow));
            assert!(regions.contains(&guard));
        }
        for mut incomplete in [
            vec![number.clone(), shadow.clone()],
            vec![unit.clone(), shadow.clone()],
        ] {
            prune_shadow_labels(&mut incomplete);
            assert!(incomplete.contains(&shadow));
        }
    }

    #[test]
    fn retiring_a_compound_shadow_cleans_digits_without_changing_units_frame_or_signal() {
        let mut source = RgbImage::from_pixel(800, 300, image::Rgb([192; 3]));
        for y in 110..165 {
            for x in 180..560 {
                let rim = x == 180 || x == 559 || y == 110 || y == 164;
                source.put_pixel(x, y, image::Rgb([if rim { 128 } else { 221 }; 3]));
            }
        }
        for y in 25..275 {
            if y % 22 < 14 && !(110..165).contains(&y) {
                source.put_pixel(230, y, image::Rgb([96; 3]));
            }
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        let (nw, nh) = imageproc::drawing::text_size(36., &font, "0.01");
        let (uw, _) = imageproc::drawing::text_size(36., &font, "Bar");
        let ux = 300 + nw + 12;
        imageproc::drawing::draw_text_mut(
            &mut source,
            image::Rgb([20; 3]),
            300,
            119,
            36.,
            &font,
            "0.01",
        );
        imageproc::drawing::draw_text_mut(
            &mut source,
            image::Rgb([20; 3]),
            ux as i32,
            119,
            36.,
            &font,
            "Bar",
        );
        let make = |kind, text: &str, x: u32, width: u32| Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect: BoxN {
                x: x as f32 / 800.,
                y: 119. / 300.,
                w: width as f32 / 800.,
                h: nh as f32 / 300.,
            },
            manual: false,
            remove: kind == Kind::Value,
            numeric_only: kind == Kind::Value,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: kind != Kind::Label,
            removal_requested: kind == Kind::Value,
            review_choice: None,
        };
        let mut number = make(Kind::Value, "0.01", 300, nw);
        number.number_bbox = Some(number.rect);
        let unit = make(Kind::Unit, "Bar", ux, uw);
        let shadow = make(Kind::Label, ").01 Bar", 310, ux + uw - 310);
        let mut page = crate::model::Page::new(
            0,
            "compound shadow".into(),
            crate::model::Source::Image("unused.png".into()),
        );
        page.regions = vec![number.clone(), unit.clone(), shadow];
        let settings = crate::model::Settings {
            trim_system_chrome: false,
            deskew: false,
            ..crate::model::Settings::default()
        };
        let original = DynamicImage::ImageRgb8(source.clone());
        let before = crate::processing::clean(&original, &page, &settings);
        let dark = |img: &RgbImage| {
            (119..119 + nh)
                .flat_map(|y| (300..300 + nw).map(move |x| (x, y)))
                .filter(|&(x, y)| img.get_pixel(x, y)[0] < 145)
                .count()
        };
        assert!(dark(&source) > 20);
        assert!(
            dark(&before) > 20,
            "The duplicate label reproduces the protective conflict"
        );
        prune_shadow_labels(&mut page.regions);
        assert_eq!(page.regions, vec![number, unit.clone()]);
        let after = crate::processing::clean(&original, &page, &settings);
        assert_eq!(
            dark(&after),
            0,
            "Retiring only the duplicate must remove the confirmed digits"
        );
        let (a, b, c, d) = unit.rect.to_pixel_rect(800, 300);
        for y in b..d {
            for x in a..c {
                assert_eq!(
                    after.get_pixel(x, y),
                    source.get_pixel(x, y),
                    "Unit at {x},{y}"
                );
            }
        }
        for x in 180..560 {
            for y in [110, 164] {
                assert_eq!(after.get_pixel(x, y), source.get_pixel(x, y), "Field frame");
            }
        }
        for y in 110..165 {
            for x in [180, 559] {
                assert_eq!(after.get_pixel(x, y), source.get_pixel(x, y), "Field frame");
            }
        }
        for y in 25..275 {
            assert_eq!(
                after.get_pixel(230, y),
                source.get_pixel(230, y),
                "Dashed source signal"
            );
        }
    }

    #[test]
    fn a_confirmed_complete_reading_retires_only_its_contained_numeric_suffix() {
        let whole = Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Value,
            text: "10.0".into(),
            rect: BoxN {
                x: 0.4,
                y: 0.5,
                w: 0.08,
                h: 0.04,
            },
            manual: false,
            remove: true,
            numeric_only: true,
            number_bbox: Some(BoxN {
                x: 0.4,
                y: 0.5,
                w: 0.08,
                h: 0.04,
            }),
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: true,
            review_choice: Some(crate::model::ReviewChoice::Remove),
        };
        let part = Region {
            uid: crate::model::new_region_id(),
            text: "0.0".into(),
            rect: BoxN {
                x: 0.44,
                y: 0.502,
                w: 0.035,
                h: 0.035,
            },
            ..whole.clone()
        };
        let mut regions = vec![whole.clone(), part.clone()];
        prune_shadow_labels(&mut regions);
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].text, "10.0");
        for changed in [
            Region {
                manual: true,
                ..part.clone()
            },
            Region {
                review_choice: Some(crate::model::ReviewChoice::Keep),
                ..part.clone()
            },
            Region {
                rect: BoxN {
                    x: 0.6,
                    ..part.rect
                },
                ..part.clone()
            },
            Region {
                text: "5.0".into(),
                ..part.clone()
            },
        ] {
            let mut rs = vec![whole.clone(), changed];
            prune_shadow_labels(&mut rs);
            assert_eq!(rs.len(), 2);
        }
    }
    #[test]
    fn a_tag_suffix_is_not_a_second_engineering_unit_but_explicit_units_survive() {
        let make = |kind, text: &str, rect, confirmed| Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect,
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: confirmed,
            removal_requested: false,
            review_choice: None,
        };
        let tag = make(
            Kind::Tag,
            "PBE-1001C",
            BoxN {
                x: 0.1,
                y: 0.2,
                w: 0.2,
                h: 0.05,
            },
            true,
        );
        let unit = make(
            Kind::Unit,
            "C",
            BoxN {
                x: 0.27,
                y: 0.205,
                w: 0.025,
                h: 0.04,
            },
            false,
        );
        let mut regions = vec![tag.clone(), unit.clone()];
        prune_shadow_labels(&mut regions);
        assert_eq!(regions.len(), 1);
        for (manual, confirmed) in [(true, false), (false, true)] {
            let mut kept = unit.clone();
            kept.manual = manual;
            kept.independently_confirmed = confirmed;
            let mut regions = vec![tag.clone(), kept];
            prune_shadow_labels(&mut regions);
            assert_eq!(regions.len(), 2);
        }
    }
    #[test]
    fn faint_unit_and_label_fragments_inside_a_verified_number_are_not_protective_units() {
        let make = |kind, text: &str, x, w, confidence, confirmed, manual| Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect: BoxN {
                x,
                y: 0.4,
                w,
                h: 0.1,
            },
            manual,
            remove: kind == Kind::Value,
            numeric_only: kind == Kind::Value,
            number_bbox: None,
            confidence: Some(confidence),
            independently_confirmed: confirmed,
            removal_requested: false,
            review_choice: None,
        };
        let number = make(Kind::Value, "25.49", 0.3, 0.2, 0.99, true, false);
        let mut fragment = make(Kind::Unit, "C", 0.31, 0.04, 0.43, false, false);
        fragment.rect.h = 0.02;
        let mut explicit = fragment.clone();
        explicit.uid = crate::model::new_region_id();
        explicit.manual = true;
        let unit = make(Kind::Unit, "DegC", 0.53, 0.1, 0.99, true, false);
        let mut regions = vec![number, fragment, unit, explicit.clone()];
        prune_shadow_labels(&mut regions);
        assert_eq!(regions.len(), 3);
        assert!(regions.iter().any(|r| r.uid == explicit.uid));
        assert!(regions.iter().any(|r| r.text == "DegC"));
    }

    #[test]
    fn a_flow_field_can_schedule_zero_confirmation_without_totalizer_captions() {
        let mut source = RgbImage::from_pixel(600, 300, image::Rgb([192; 3]));
        for y in 120..180 {
            for x in 100..400 {
                source.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        let make = |text: &str, rect| Detection {
            text: text.into(),
            rect,
            char_boxes: vec![],
            confidence: 0.99,
            engine: Engine::Paddle,
        };
        let field = BoxN {
            x: 150. / 600.,
            y: 130. / 300.,
            w: 160. / 600.,
            h: 40. / 300.,
        };
        let tag = make(
            "FIC-1001-22",
            BoxN {
                x: 180. / 600.,
                y: 80. / 300.,
                w: 150. / 600.,
                h: 30. / 300.,
            },
        );
        let mut detections = vec![tag, make("OMMSCF", field)];
        normalize_volume_zeros(&mut detections, &source, &[(100, 120, 400, 180)]);
        assert_eq!(detections[1].text, "0 MMSCF");
        detections[0].text = "STATIC LABEL".into();
        detections[1].text = "OMMSCF".into();
        normalize_volume_zeros(&mut detections, &source, &[(100, 120, 400, 180)]);
        assert_eq!(detections[1].text, "OMMSCF");
    }

    #[test]
    fn normal_and_trip_require_a_bright_discrete_field_tag_and_two_readings() {
        for word in ["NORMAL", "TRIP"] {
            for anchor in ["XY-1001A-99", "XA-6218-01", "XS-7011A-99"] {
                let mut rgb = RgbImage::from_pixel(800, 400, image::Rgb([192; 3]));
                for y in 180..240 {
                    for x in 250..600 {
                        rgb.put_pixel(x, y, image::Rgb([221; 3]));
                    }
                }
                let number = BoxN {
                    x: 360. / 800.,
                    y: 193. / 400.,
                    w: 180. / 800.,
                    h: 32. / 400.,
                };
                let tag = BoxN {
                    x: 320. / 800.,
                    y: 140. / 400.,
                    w: 210. / 800.,
                    h: 28. / 400.,
                };
                let make = |text: &str, rect, engine| Detection {
                    text: text.into(),
                    rect,
                    char_boxes: vec![],
                    confidence: 0.99,
                    engine,
                };
                let mut ds = vec![
                    make(anchor, tag, Engine::Paddle),
                    make(word, number, Engine::Paddle),
                ];
                let incomplete = fuse_detections_with_verifier(ds.clone(), &rgb, &[]);
                if word == "NORMAL" {
                    assert!(!incomplete.iter().find(|r| r.text == word).unwrap().remove);
                }
                ds.push(make(word, number, Engine::LineRecognition));
                let complete = fuse_detections_with_verifier(ds.clone(), &rgb, &[]);
                let state = complete.iter().find(|r| r.text == word).unwrap();
                assert_eq!(state.kind, Kind::Status);
                assert!(state.remove && state.independently_confirmed);
                ds[0].text = "PI-1001".into();
                let ordinary = fuse_detections_with_verifier(ds, &rgb, &[]);
                if word == "NORMAL" {
                    assert_eq!(
                        ordinary.iter().find(|r| r.text == word).unwrap().kind,
                        Kind::Label
                    );
                }
                assert!(digital_state_field(
                    &rgb,
                    "NORMAL OPERATING RANGE",
                    number,
                    std::iter::once(tag)
                )
                .is_none());
            }
        }
    }
    #[test]
    fn a_comparison_in_timer_prose_is_not_a_pagination_arrow() {
        let rgb = RgbImage::from_pixel(1000, 600, image::Rgb([192; 3]));
        let make = |text: &str, rect, engine| Detection {
            text: text.into(),
            rect,
            char_boxes: vec![],
            confidence: 0.999,
            engine,
        };
        let number = BoxN {
            x: 0.5,
            y: 0.4,
            w: 0.06,
            h: 0.04,
        };
        let detections = vec![
            make("300", number, Engine::Paddle),
            make("300", number, Engine::LineRecognition),
            make(
                "sec",
                BoxN {
                    x: 0.58,
                    w: 0.05,
                    ..number
                },
                Engine::Paddle,
            ),
            make(
                "Delay Timer in case OIW < 29ppm",
                BoxN {
                    x: 0.5,
                    y: 0.44,
                    w: 0.38,
                    h: 0.03,
                },
                Engine::Paddle,
            ),
            make(
                "Attention! Oil in Water >= 29ppm",
                BoxN {
                    x: 0.45,
                    y: 0.35,
                    w: 0.42,
                    h: 0.03,
                },
                Engine::Paddle,
            ),
        ];
        let regions = fuse_detections_with_verifier(detections, &rgb, &[]);
        let value = regions.iter().find(|r| r.text == "300").unwrap();
        assert!(value.remove && value.independently_confirmed);
        assert!(regions
            .iter()
            .any(|r| r.text == "sec" && r.kind == Kind::Unit && !r.remove));
        assert!(regions
            .iter()
            .filter(|r| r.text.contains("29ppm"))
            .all(|r| r.kind == Kind::Label && !r.remove));
    }

    #[test]
    fn a_confirmed_nan_with_attached_ppm_keeps_the_unit_and_removes_bad() {
        let rgb = RgbImage::from_pixel(1000, 500, image::Rgb([192; 3]));
        let number = BoxN {
            x: 0.3,
            y: 0.4,
            w: 0.06,
            h: 0.04,
        };
        let unit = BoxN {
            x: 0.37,
            y: 0.4,
            w: 0.06,
            h: 0.04,
        };
        let full = BoxN {
            x: 0.3,
            y: 0.4,
            w: 0.13,
            h: 0.04,
        };
        let make = |engine| Detection {
            text: "NaNppm".into(),
            rect: full,
            char_boxes: vec![
                BoxN { w: 0.02, ..number },
                BoxN {
                    x: 0.32,
                    w: 0.02,
                    ..number
                },
                BoxN {
                    x: 0.34,
                    w: 0.02,
                    ..number
                },
                BoxN { w: 0.02, ..unit },
                BoxN {
                    x: 0.39,
                    w: 0.02,
                    ..unit
                },
                BoxN {
                    x: 0.41,
                    w: 0.02,
                    ..unit
                },
            ],
            confidence: 0.999,
            engine,
        };
        let regions = fuse_detections_with_verifier(
            vec![
                make(Engine::Paddle),
                make(Engine::LineRecognition),
                Detection {
                    text: "BAD".into(),
                    rect: BoxN {
                        x: 0.46,
                        y: 0.4,
                        w: 0.07,
                        h: 0.04,
                    },
                    char_boxes: vec![],
                    confidence: 0.999,
                    engine: Engine::Paddle,
                },
            ],
            &rgb,
            &[],
        );
        assert!(regions
            .iter()
            .any(|r| r.text.eq_ignore_ascii_case("nan") && r.remove && r.numeric_only));
        assert!(regions
            .iter()
            .any(|r| r.text == "ppm" && r.kind == Kind::Unit && !r.remove));
        assert!(regions.iter().any(|r| r.text == "BAD" && r.remove));
    }
    #[test]
    fn overlapping_confirmation_recovers_the_complete_unit_ink_before_final_audit() {
        use ab_glyph::FontRef;
        use imageproc::drawing::{draw_text_mut, text_size};
        let font =
            FontRef::try_from_slice(include_bytes!("../../runtime/models/NotoSans-Regular.ttf"))
                .unwrap();
        let mut rgb = RgbImage::from_pixel(600, 180, image::Rgb([221; 3]));
        draw_text_mut(&mut rgb, image::Rgb([0; 3]), 100, 65, 42., &font, "1MMSCF");
        let nw = text_size(42., &font, "1").0;
        let (tw, th) = text_size(42., &font, "1MMSCF");
        let make = |kind, text: &str, x, w| Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect: BoxN {
                x: x / 600.,
                y: 65. / 180.,
                w: w / 600.,
                h: th as f32 / 180.,
            },
            manual: false,
            remove: kind == Kind::Value,
            numeric_only: kind == Kind::Value,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        };
        let mut regions = vec![
            make(Kind::Value, "1", 100., nw as f32 + 12.),
            make(
                Kind::Unit,
                "MMSCF",
                100. + nw as f32 + 8.,
                tw as f32 - nw as f32 - 8.,
            ),
        ];
        let clipped = regions[1].rect;
        let alerts = crate::ocr::valve_alarms::SourceAlerts::capture(&rgb, &regions);
        repair_unit_boundaries(&mut regions, &rgb, &alerts);
        assert!(regions[1].rect.x < clipped.x);
        assert_eq!(regions[0].rect.iou(regions[1].rect), 0.);
        assert!(regions[0].rect.x + regions[0].rect.w < regions[1].rect.x);
    }
    #[test]
    fn a_one_pixel_gap_can_still_hide_zero_ink_inside_the_percent_unit_box() {
        use ab_glyph::FontRef;
        use imageproc::drawing::{draw_text_mut, text_size};
        let font =
            FontRef::try_from_slice(include_bytes!("../../runtime/models/NotoSans-Regular.ttf"))
                .unwrap();
        let mut rgb = RgbImage::from_pixel(600, 180, image::Rgb([192; 3]));
        draw_text_mut(&mut rgb, image::Rgb([20; 3]), 100, 65, 42., &font, "0%");
        let (nw, th) = text_size(42., &font, "0");
        let (tw, _) = text_size(42., &font, "0%");
        let make = |kind, text: &str, x, w| Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect: BoxN {
                x: x / 600.,
                y: 65. / 180.,
                w: w / 600.,
                h: th as f32 / 180.,
            },
            manual: false,
            remove: kind == Kind::Value,
            numeric_only: kind == Kind::Value,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        };
        let mut regions = vec![
            make(Kind::Value, "0", 100., nw as f32 - 6.),
            make(
                Kind::Unit,
                "%",
                100. + nw as f32 - 5.,
                tw as f32 - nw as f32 + 5.,
            ),
        ];
        let old = regions[1].rect;
        assert_eq!(regions[0].rect.iou(old), 0.);
        let alerts = crate::ocr::valve_alarms::SourceAlerts::capture(&rgb, &regions);
        repair_unit_boundaries(&mut regions, &rgb, &alerts);
        assert!(
            regions[1].rect.x > old.x,
            "The zero's trailing stem must leave the protected unit"
        );
        assert!(regions[0].rect.x + regions[0].rect.w < regions[1].rect.x);
    }

    #[test]
    fn bad_beside_a_readout_is_removed_but_bad_prose_is_not() {
        let rgb = RgbImage::from_pixel(1000, 500, image::Rgb([221; 3]));
        let make = |text: &str, x, w| Detection {
            text: text.into(),
            rect: BoxN {
                x,
                y: 0.4,
                w,
                h: 0.04,
            },
            char_boxes: vec![],
            confidence: 0.99,
            engine: Engine::Paddle,
        };
        let regions = fuse_detections_with_verifier(
            vec![make("Barg", 0.25, 0.08), make("BAD", 0.37, 0.06)],
            &rgb,
            &[],
        );
        let bad = regions.iter().find(|r| r.text == "BAD").unwrap();
        assert_eq!(bad.kind, Kind::Status);
        assert!(bad.remove);
        let regions = fuse_detections_with_verifier(vec![make("BAD ACTOR", 0.25, 0.2)], &rgb, &[]);
        assert!(regions.iter().all(|r| !r.remove));
    }

    #[test]
    fn a_qualified_bad_flag_retires_only_its_weak_contained_fragment() {
        let make = |kind, text: &str, x: f32, width: f32| Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect: BoxN {
                x: x / 800.,
                y: 105. / 300.,
                w: width / 800.,
                h: 36. / 300.,
            },
            manual: false,
            remove: kind == Kind::Status,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: kind == Kind::Unit,
            removal_requested: false,
            review_choice: None,
        };
        let unit = make(Kind::Unit, "V", 350., 24.);
        let status = make(Kind::Status, "BAD", 420., 70.);
        let mut fragment = make(Kind::Label, "D", 464., 24.);
        fragment.confidence = Some(0.85);
        fragment.rect.y += 5. / 300.;
        fragment.rect.h = 26. / 300.;
        let mut regions = vec![unit.clone(), status.clone(), fragment.clone()];
        prune_shadow_labels(&mut regions);
        assert_eq!(regions, vec![unit.clone(), status.clone()]);
        for changed in [
            Region {
                manual: true,
                ..fragment.clone()
            },
            Region {
                review_choice: Some(crate::model::ReviewChoice::Keep),
                ..fragment.clone()
            },
            Region {
                independently_confirmed: true,
                ..fragment.clone()
            },
            Region {
                confidence: Some(0.96),
                ..fragment.clone()
            },
            Region {
                text: "E".into(),
                ..fragment.clone()
            },
            Region {
                rect: BoxN {
                    x: 0.8,
                    ..fragment.rect
                },
                ..fragment.clone()
            },
        ] {
            let mut rs = vec![unit.clone(), status.clone(), changed.clone()];
            prune_shadow_labels(&mut rs);
            assert!(rs.contains(&changed));
        }
        for changed in [
            Region {
                remove: false,
                ..status.clone()
            },
            Region {
                confidence: Some(0.9),
                ..status.clone()
            },
            Region {
                text: "BAD ACTOR".into(),
                ..status.clone()
            },
            Region {
                manual: true,
                ..status.clone()
            },
        ] {
            let mut rs = vec![unit.clone(), changed, fragment.clone()];
            prune_shadow_labels(&mut rs);
            assert!(rs.contains(&fragment));
        }
        for changed in [
            Region {
                independently_confirmed: false,
                ..unit.clone()
            },
            Region {
                confidence: Some(0.7),
                ..unit.clone()
            },
            Region {
                text: "caption".into(),
                ..unit.clone()
            },
        ] {
            let mut rs = vec![changed, status.clone(), fragment.clone()];
            prune_shadow_labels(&mut rs);
            assert!(rs.contains(&fragment));
        }
        let mut without_unit = vec![status.clone(), fragment.clone()];
        prune_shadow_labels(&mut without_unit);
        assert!(without_unit.contains(&fragment));
        for guard in [
            Region {
                kind: Kind::Protect,
                ..fragment.clone()
            },
            Region {
                kind: Kind::Unit,
                manual: true,
                ..fragment.clone()
            },
            Region {
                kind: Kind::Unit,
                review_choice: Some(crate::model::ReviewChoice::Keep),
                ..fragment.clone()
            },
        ] {
            let mut guarded = vec![unit.clone(), status.clone(), fragment.clone(), guard];
            prune_shadow_labels(&mut guarded);
            assert!(guarded.contains(&fragment));
        }

        let mut source = RgbImage::from_pixel(800, 300, image::Rgb([192; 3]));
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        for (text, x) in [("V", 350), ("BAD", 420)] {
            imageproc::drawing::draw_text_mut(
                &mut source,
                image::Rgb([20; 3]),
                x,
                105,
                36.,
                &font,
                text,
            );
        }
        let mut page = Page::new(
            0,
            "quality overlap".into(),
            crate::model::Source::Image("unused".into()),
        );
        page.regions = vec![unit.clone(), status, fragment.clone()];
        let settings = crate::model::Settings {
            trim_system_chrome: false,
            deskew: false,
            ..Default::default()
        };
        let original = DynamicImage::ImageRgb8(source.clone());
        let before = processing::clean(&original, &page, &settings);
        let dark = |img: &RgbImage| {
            (110..141)
                .flat_map(|y| (464..488).map(move |x| (x, y)))
                .filter(|&(x, y)| img.get_pixel(x, y)[0] < 145)
                .count()
        };
        assert!(
            dark(&before) > 10,
            "The automatic D must reproduce the residual"
        );
        prune_shadow_labels(&mut page.regions);
        let after = processing::clean(&original, &page, &settings);
        assert_eq!(dark(&after), 0, "The complete BAD must be cleared");
        let (a, b, c, d) = unit.rect.to_pixel_rect(800, 300);
        for y in b..d {
            for x in a..c {
                assert_eq!(
                    after.get_pixel(x, y),
                    source.get_pixel(x, y),
                    "Electrical unit"
                );
            }
        }
    }
    #[test]
    fn adding_horizontal_canvas_does_not_attach_a_limit_or_quality_flag_to_a_distant_field() {
        for width in [500, 1500] {
            let rgb = RgbImage::from_pixel(width, 500, image::Rgb([221; 3]));
            let make = |text: &str, x: f32| Detection {
                text: text.into(),
                rect: BoxN {
                    x: x / width as f32,
                    y: 0.4,
                    w: 30. / width as f32,
                    h: 0.04,
                },
                confidence: 0.99,
                char_boxes: vec![],
                engine: Engine::Paddle,
            };
            for (gap, expected) in [(10., Kind::Unit), (25., Kind::Alarm)] {
                let regions = fuse_detections_with_verifier(
                    vec![make("10", 120.), make("L", 150. + gap)],
                    &rgb,
                    &[],
                );
                let limit = regions.iter().find(|r| r.text == "L").unwrap();
                assert_eq!(limit.kind, expected, "canvas width {width}, gap {gap}");
                assert!(!limit.remove);
            }
            for (gap, remove) in [(35., true), (80., false)] {
                let regions = fuse_detections_with_verifier(
                    vec![make("bar", 120.), make("BAD", 150. + gap)],
                    &rgb,
                    &[],
                );
                let quality = regions.iter().find(|r| r.text == "BAD").unwrap();
                assert_eq!(quality.remove, remove, "canvas width {width}, gap {gap}");
            }
        }
    }
    #[test]
    fn litre_and_hour_units_inside_readouts_are_distinct_from_external_alarm_limits() {
        let mut rgb = RgbImage::from_pixel(1000, 500, image::Rgb([192; 3]));
        for y in 190..235 {
            for x in 100..340 {
                rgb.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        let make = |text: &str, x| Detection {
            text: text.into(),
            rect: BoxN {
                x,
                y: 0.4,
                w: 0.03,
                h: 0.04,
            },
            char_boxes: vec![],
            confidence: 0.99,
            engine: Engine::Paddle,
        };
        for unit in ["L", "h"] {
            let r = fuse_detections_with_verifier(
                vec![make("10", 0.2), make(unit, 0.24), make("H", 0.36)],
                &rgb,
                &[],
            );
            let inside = r.iter().find(|v| v.text == unit).unwrap();
            assert_eq!(inside.kind, Kind::Unit);
            assert!(!inside.remove);
            let outside = r.iter().find(|v| v.text == "H").unwrap();
            assert_eq!(outside.kind, Kind::Alarm);
            assert!(
                !outside.remove,
                "Alarm annotations are preserved in the source background"
            );
        }
    }
    #[test]
    fn clipped_timer_label_does_not_protect_the_prefix_of_a_confirmed_timer() {
        let make = |kind, text: &str, width| Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect: BoxN {
                x: 0.3,
                y: 0.3,
                w: width,
                h: 0.02,
            },
            manual: false,
            remove: kind == Kind::Status,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        };
        let timer = make(Kind::Status, "00:15", 0.08);
        let shadow = make(Kind::Label, "00:1", 0.055);
        let mut other = shadow.clone();
        other.uid = crate::model::new_region_id();
        other.rect.y += 0.1;
        let mut kept = shadow.clone();
        kept.uid = crate::model::new_region_id();
        kept.choose(crate::model::ReviewChoice::Keep);
        let mut regions = vec![timer, shadow, other.clone(), kept.clone()];
        prune_shadow_labels(&mut regions);
        assert_eq!(regions.len(), 3);
        assert!(regions.iter().any(|r| r.uid == other.uid));
        assert!(regions.iter().any(|r| r.uid == kept.uid));
    }

    #[test]
    fn a_punctuated_mode_shadow_needs_the_same_confirmed_override_occurrence() {
        let rect = BoxN {
            x: 0.4,
            y: 0.4,
            w: 0.15,
            h: 0.05,
        };
        let status = Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Status,
            text: "ASUO".into(),
            rect,
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: Some(crate::model::ReviewChoice::Keep),
        };
        let shadow = Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Label,
            text: ") ASUO".into(),
            rect: BoxN {
                x: 0.37,
                y: 0.402,
                w: 0.18,
                h: 0.045,
            },
            remove: false,
            independently_confirmed: false,
            removal_requested: false,
            review_choice: None,
            ..status.clone()
        };
        let mut rs = vec![status.clone(), shadow.clone()];
        prune_shadow_labels(&mut rs);
        assert_eq!(rs, vec![status.clone()]);
        for changed in [
            Region {
                manual: true,
                ..shadow.clone()
            },
            Region {
                review_choice: Some(crate::model::ReviewChoice::Keep),
                ..shadow.clone()
            },
            Region {
                independently_confirmed: true,
                ..shadow.clone()
            },
            Region {
                text: "MODE ASUO".into(),
                ..shadow.clone()
            },
            Region {
                rect: BoxN {
                    y: 0.6,
                    ..shadow.rect
                },
                ..shadow.clone()
            },
        ] {
            let mut rs = vec![status.clone(), changed.clone()];
            prune_shadow_labels(&mut rs);
            assert!(rs.contains(&changed));
        }
        for changed in [
            Region {
                review_choice: Some(crate::model::ReviewChoice::Pending),
                ..status.clone()
            },
            Region {
                independently_confirmed: false,
                ..status.clone()
            },
            Region {
                confidence: Some(0.7),
                ..status.clone()
            },
            Region {
                text: "MOS".into(),
                ..status.clone()
            },
        ] {
            let mut rs = vec![changed, shadow.clone()];
            prune_shadow_labels(&mut rs);
            assert!(rs.contains(&shadow));
        }
        let guard = Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Protect,
            text: "keep".into(),
            ..shadow.clone()
        };
        let mut rs = vec![status, shadow.clone(), guard.clone()];
        prune_shadow_labels(&mut rs);
        assert!(rs.contains(&shadow));
        assert!(rs.contains(&guard));
    }

    #[test]
    fn retiring_an_override_shadow_keeps_the_badge_and_clears_adjacent_numeric_ink() {
        let mut source = RgbImage::from_pixel(800, 300, image::Rgb([192; 3]));
        for y in 140..176 {
            for x in 285..385 {
                source.put_pixel(x, y, image::Rgb([128; 3]));
            }
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(
            &mut source,
            image::Rgb([20; 3]),
            222,
            140,
            30.,
            &font,
            "-0.50",
        );
        imageproc::drawing::draw_text_mut(
            &mut source,
            image::Rgb([255; 3]),
            285,
            140,
            30.,
            &font,
            "ASUO",
        );
        for x in 180..420 {
            for y in [125, 190] {
                source.put_pixel(x, y, image::Rgb([64; 3]));
            }
        }
        let make = |kind, text: &str, x, width| Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect: BoxN {
                x: x as f32 / 800.,
                y: 140. / 300.,
                w: width as f32 / 800.,
                h: 36. / 300.,
            },
            manual: false,
            remove: kind != Kind::Label,
            numeric_only: kind == Kind::Value,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: kind != Kind::Label,
            removal_requested: kind != Kind::Label,
            review_choice: None,
        };
        let mut number = make(Kind::Value, "-0.50", 222, 58);
        number.number_bbox = Some(number.rect);
        let mut status = make(Kind::Status, "ASUO", 285, 100);
        status.apply_operational_policy();
        assert!(!status.remove && !status.removal_requested);
        let shadow = make(Kind::Label, ") ASUO", 258, 127);
        let mut page = Page::new(
            0,
            "mode shadow".into(),
            crate::model::Source::Image("unused.png".into()),
        );
        page.regions = vec![number.clone(), status.clone(), shadow];
        let settings = crate::model::Settings {
            trim_system_chrome: false,
            deskew: false,
            ..Default::default()
        };
        let original = DynamicImage::ImageRgb8(source.clone());
        assert!((140..176)
            .flat_map(|y| (258..280).map(move |x| (x, y)))
            .any(|(x, y)| source.get_pixel(x, y)[0] < 145));
        prune_shadow_labels(&mut page.regions);
        assert_eq!(page.regions, vec![number, status]);
        let after = processing::clean(&original, &page, &settings);
        assert_eq!(
            (140..176)
                .flat_map(|y| (200..280).map(move |x| (x, y)))
                .filter(|&(x, y)| after.get_pixel(x, y)[0] < 145)
                .count(),
            0,
            "The preceding reading should clear through its last digit"
        );
        let interior = image::imageops::crop_imm(&after, 289, 144, 92, 28).to_image();
        assert!(interior.pixels().any(|p| p[0] < 100), "ASUO lettering");
        assert!(interior.pixels().any(|p| p[0] >= 190), "Light backing");
        for x in 180..420 {
            for y in [125, 190] {
                assert_eq!(
                    after.get_pixel(x, y),
                    source.get_pixel(x, y),
                    "Static frame"
                );
            }
        }
    }
    #[test]
    fn unit_and_timer_shadow_boxes_cannot_override_semantic_geometry_or_manual_keep() {
        let rect = BoxN {
            x: 0.3,
            y: 0.3,
            w: 0.08,
            h: 0.02,
        };
        let region = |kind, text: &str| Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect,
            manual: false,
            remove: kind == Kind::Status,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        };
        let mut regions = vec![
            region(Kind::Unit, "MMSCFD"),
            region(Kind::Label, ")MMSCFD"),
            region(Kind::Unit, "%"),
            region(Kind::Label, ") %"),
            region(Kind::Status, "02:00:00"),
            region(Kind::Label, "102:00:00"),
            region(Kind::Label, "DELAY 102:00:00"),
        ];
        let mut kept = region(Kind::Label, ")MMSCFD");
        kept.choose(crate::model::ReviewChoice::Keep);
        regions.push(kept.clone());
        prune_shadow_labels(&mut regions);
        assert_eq!(regions.len(), 5);
        assert!(regions.iter().any(|r| r.uid == kept.uid));
        assert!(regions.iter().any(|r| r.text == "DELAY 102:00:00"));
        let gray = RgbImage::from_pixel(500, 300, image::Rgb([192; 3]));
        let mut caption = region(Kind::Label, "PUMP");
        caption.rect.y -= 0.025;
        for text in ["FAULT", "ALARM"] {
            let state = region(Kind::Status, text);
            assert!(multiline_description(&state, &[caption.clone()], &gray));
            assert!(!multiline_description(&state, &[], &gray));
        }
        let mut unproven = region(Kind::Unit, "MMSCFD");
        unproven.confidence = Some(0.5);
        let mut unresolved = vec![unproven, region(Kind::Label, ")MMSCFD")];
        prune_shadow_labels(&mut unresolved);
        assert_eq!(unresolved.len(), 2);
        let mut number = region(Kind::Value, "0.5");
        number.remove = true;
        number.numeric_only = true;
        let mut partial = region(Kind::Label, "0.");
        partial.rect.w *= 0.4;
        partial.rect.h *= 0.5;
        let mut candidates = vec![number, partial];
        prune_shadow_labels(&mut candidates);
        assert_eq!(
            candidates.len(),
            1,
            "partial OCR cannot protect an accepted number"
        );
        let mut timer = region(Kind::Status, "02:00:00");
        timer.rect.x += 0.02;
        timer.rect.w = 0.06;
        let mut badge = region(Kind::Label, "MSUO");
        badge.rect.w = 0.02;
        let mut compound = region(Kind::Label, "MSUO 02:00:00");
        compound.rect.w = 0.16;
        assert!(compound.rect.iou(timer.rect) < 0.5);
        let mut merged = vec![timer, badge.clone(), compound];
        prune_shadow_labels(&mut merged);
        assert_eq!(merged.len(), 2);
        assert!(merged.iter().any(|r| r.uid == badge.uid));
    }
    #[test]
    fn totalizer_zero_confused_with_o_needs_chamber_context_and_an_independent_reading() {
        use ab_glyph::FontRef;
        let mut rgb = RgbImage::from_pixel(1000, 500, image::Rgb([192; 3]));
        for y in 200..235 {
            for x in 300..520 {
                rgb.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        let font =
            FontRef::try_from_slice(include_bytes!("../../runtime/models/NotoSans-Regular.ttf"))
                .unwrap();
        imageproc::drawing::draw_text_mut(
            &mut rgb,
            image::Rgb([20; 3]),
            385,
            203,
            26.,
            &font,
            "0 MMSCF",
        );
        let make = |text: &str, rect, engine| Detection {
            text: text.into(),
            rect,
            engine,
            confidence: 0.99,
            char_boxes: vec![],
        };
        let value = make(
            "OMMSCF",
            BoxN {
                x: 0.385,
                y: 0.406,
                w: 0.12,
                h: 0.056,
            },
            Engine::Paddle,
        );
        let tag = make(
            "FQI-1001",
            BoxN {
                x: 0.38,
                y: 0.365,
                w: 0.1,
                h: 0.04,
            },
            Engine::Paddle,
        );
        let day = make(
            "DAY",
            BoxN {
                x: 0.305,
                y: 0.408,
                w: 0.04,
                h: 0.024,
            },
            Engine::Paddle,
        );
        let proof = Detection {
            engine: Engine::LineRecognition,
            ..value.clone()
        };
        let regions = fuse_detections_with_verifier(
            vec![value.clone(), proof, tag.clone(), day.clone()],
            &rgb,
            &[(300, 200, 520, 235)],
        );
        assert!(
            regions
                .iter()
                .any(|r| r.kind == Kind::Value && r.text == "0" && r.remove),
            "{regions:#?}"
        );
        assert!(regions
            .iter()
            .any(|r| r.kind == Kind::Unit && r.text == "MMSCF" && !r.remove));
        let ambiguous =
            fuse_detections_with_verifier(vec![value.clone()], &rgb, &[(300, 200, 520, 235)]);
        assert!(ambiguous
            .iter()
            .any(|r| r.kind == Kind::Label && r.text == "OMMSCF"));
        let single =
            fuse_detections_with_verifier(vec![value, tag, day], &rgb, &[(300, 200, 520, 235)]);
        assert!(!single.iter().any(|r| r.kind == Kind::Value && r.remove));
    }
    #[test]
    fn scan_counter_requires_confirmed_digits_a_caption_and_a_real_gray_cell() {
        let plain = RgbImage::from_pixel(1000, 500, image::Rgb([192; 3]));
        let mut rgb = plain.clone();
        for y in 170..210 {
            for x in 400..520 {
                let ink = (456..463).contains(&x) && (180..200).contains(&y);
                rgb.put_pixel(x, y, image::Rgb([if ink { 0 } else { 128 }; 3]));
            }
        }
        let read = |image: &RgbImage, caption: &str, proof: bool| {
            let digit = Detection {
                text: "3".into(),
                rect: BoxN {
                    x: 0.45,
                    y: 0.35,
                    w: 0.02,
                    h: 0.06,
                },
                char_boxes: vec![],
                confidence: 0.99,
                engine: Engine::Paddle,
            };
            let mut ds = vec![
                Detection {
                    text: caption.into(),
                    rect: BoxN {
                        x: 0.20,
                        y: 0.36,
                        w: 0.19,
                        h: 0.04,
                    },
                    ..digit.clone()
                },
                digit.clone(),
            ];
            if proof {
                ds.push(Detection {
                    engine: Engine::LineRecognition,
                    ..digit
                });
            }
            fuse_detections_with_verifier(ds, image, &[])
                .iter()
                .any(|r| r.text == "3" && r.remove && r.authorized_for_removal())
        };
        assert!(read(&rgb, "MOS ACTIVE COUNT :", true));
        assert!(!read(&rgb, "SYSTEM", true));
        assert!(!read(&plain, "MOS ACTIVE COUNT :", true));
        assert!(!read(&rgb, "MOS ACTIVE COUNT :", false));
    }

    #[test]
    fn narrow_ctc_digit_needs_an_isolated_glyph_and_the_same_padded_crop() {
        let mut rgb = RgbImage::from_pixel(1000, 500, image::Rgb([128; 3]));
        let detector = Detection {
            text: "7".into(),
            rect: BoxN {
                x: 0.300,
                y: 0.4,
                w: 0.036,
                h: 0.08,
            },
            char_boxes: vec![],
            confidence: 0.999,
            engine: Engine::Paddle,
        };
        let witness = Detection {
            rect: BoxN {
                x: 0.322,
                y: 0.388,
                w: 0.0086,
                h: 0.104,
            },
            engine: Engine::LineRecognition,
            ..detector.clone()
        };
        let confirms = |image: &RgbImage, reading: Detection| {
            let first = expand_detection(&detector, image).remove(0);
            let second = expand_detection(&reading, image).remove(0);
            assert!(!numeric_witness_matches(
                &first.region,
                &second.region,
                1000,
                500
            ));
            isolated_digit_witness(&first, &second, image)
        };
        assert!(!confirms(&rgb, witness.clone()));
        for x in 306..330 {
            for y in 204..209 {
                rgb.put_pixel(x, y, image::Rgb([25; 3]));
            }
        }
        for y in 209..236 {
            let left = 325 - (y - 209) / 2;
            for x in left..left + 4 {
                rgb.put_pixel(x, y, image::Rgb([25; 3]));
            }
        }
        assert!(confirms(&rgb, witness.clone()));
        let mut other = witness.clone();
        other.confidence = 0.85;
        assert!(!confirms(&rgb, other));
        other = witness.clone();
        other.text = "1".into();
        assert!(!confirms(&rgb, other));
        other = witness.clone();
        other.rect.y += 0.02;
        assert!(!confirms(&rgb, other));
        for y in 209..232 {
            rgb.put_pixel(303, y, image::Rgb([0; 3]));
        }
        assert!(!confirms(&rgb, witness));
    }

    #[test]
    fn numeric_confirmation_requires_two_reliable_reads_of_the_same_ink() {
        let rgb = RgbImage::from_pixel(1000, 500, image::Rgb([221; 3]));
        let rect = BoxN {
            x: 0.3,
            y: 0.4,
            w: 0.08,
            h: 0.04,
        };
        let detection = |text: &str, rect, confidence, engine| Detection {
            text: text.into(),
            rect,
            char_boxes: vec![],
            confidence,
            engine,
        };
        let run = |primary, secondary, bounds, text: &str| {
            fuse_detections_with_verifier(
                vec![
                    detection("14.5", rect, primary, Engine::Paddle),
                    detection(text, bounds, secondary, Engine::LineRecognition),
                    detection("bar", BoxN { x: 0.39, ..rect }, 0.99, Engine::Paddle),
                ],
                &rgb,
                &[],
            )
        };
        for (primary, secondary, bounds) in [
            (0.99, 0.01, rect),
            (0.01, 0.99, rect),
            (
                0.99,
                0.99,
                BoxN {
                    x: 0.338,
                    w: 0.004,
                    ..rect
                },
            ),
            (
                0.99,
                0.99,
                BoxN {
                    y: 0.419,
                    h: 0.002,
                    ..rect
                },
            ),
            (0.99, 0.99, BoxN { y: 0.421, ..rect }),
            (0.99, 0.99, BoxN { x: 0.348, ..rect }),
        ] {
            let rows = run(primary, secondary, bounds, "14.5");
            let number = rows.iter().find(|r| r.kind == Kind::Value).unwrap();
            assert!(!number.independently_confirmed && !number.remove);
            assert_eq!(number.rect, rect);
        }
        for (primary, secondary, text) in [(0.6, 0.99, "14.50"), (0.99, 0.6, "14.5")] {
            let rows = run(primary, secondary, rect, text);
            let number = rows.iter().find(|r| r.kind == Kind::Value).unwrap();
            assert!(number.independently_confirmed && number.remove);
            assert!(rows.iter().any(|r| r.kind == Kind::Unit && !r.remove));
            let mut unknown = number.clone();
            unknown.confidence = None;
            assert!(!numeric_witness_matches(number, &unknown, 1000, 500));
        }
    }

    #[test]
    fn agreeing_numeric_boxes_recover_a_leading_digit_without_crossing_the_unit() {
        let rgb = RgbImage::from_pixel(1000, 500, image::Rgb([221; 3]));
        let primary = Detection {
            text: "100.0".into(),
            rect: BoxN {
                x: 0.31,
                y: 0.4,
                w: 0.07,
                h: 0.04,
            },
            char_boxes: vec![],
            confidence: 0.99,
            engine: Engine::Paddle,
        };
        let proof = Detection {
            rect: BoxN {
                x: 0.3,
                w: 0.08,
                ..primary.rect
            },
            engine: Engine::LineRecognition,
            ..primary.clone()
        };
        let unit = Detection {
            text: "bar".into(),
            rect: BoxN {
                x: 0.39,
                w: 0.04,
                ..primary.rect
            },
            ..primary.clone()
        };
        let regions = fuse_detections_with_verifier(vec![primary, proof, unit.clone()], &rgb, &[]);
        let value = regions.iter().find(|r| r.kind == Kind::Value).unwrap();
        assert!(value.remove && value.independently_confirmed);
        assert!((value.rect.x - 0.3).abs() < 0.00001);
        assert!(value.rect.x + value.rect.w <= unit.rect.x);
    }
    #[test]
    fn overlapping_tile_halos_do_not_merge_two_neighboring_identical_tags() {
        let rgb = RgbImage::from_pixel(1000, 400, image::Rgb([192; 3]));
        let token = |x: f32| Detection {
            text: "PT-403".into(),
            rect: BoxN {
                x,
                y: 0.4,
                w: 0.10,
                h: 0.045,
            },
            char_boxes: vec![],
            confidence: 0.99,
            engine: Engine::Paddle,
        };
        for (left, right) in [(0.30, 0.36), (0.36, 0.30)] {
            let regions = fuse_detections_with_verifier(
                vec![token(left), token(right), token(left + 0.002)],
                &rgb,
                &[],
            );
            let mut xs: Vec<_> = regions
                .iter()
                .filter(|r| r.kind == Kind::Tag)
                .map(|r| r.rect.x)
                .collect();
            xs.sort_by(f32::total_cmp);
            assert_eq!(xs.len(), 2, "{xs:?}");
            assert!((xs[0] - 0.30).abs() < 0.005 && (xs[1] - 0.36).abs() < 0.005);
        }
    }

    #[test]
    fn ambiguous_letter_prefix_needs_badge_evidence_even_for_native_characters() {
        let rgb = RgbImage::from_pixel(800, 400, image::Rgb([192; 3]));
        for prefix in ["A", "V", "D"] {
            let text = format!("{prefix}12.5 bar");
            let det = Detection {
                text: text.clone(),
                rect: BoxN {
                    x: 0.30,
                    y: 0.50,
                    w: 0.16,
                    h: 0.05,
                },
                char_boxes: (0..8)
                    .map(|n| BoxN {
                        x: 0.30 + n as f32 * 0.02,
                        y: 0.5,
                        w: 0.019,
                        h: 0.05,
                    })
                    .collect(),
                confidence: 1.,
                engine: Engine::PdfNative,
            };
            let regions = fuse_detections_with_verifier(vec![det], &rgb, &[]);
            assert!(!regions.iter().any(|r| r.remove), "{text}: {regions:?}");
            assert!(
                regions.iter().any(|r| r.text == text
                    && r.review_choice == Some(crate::model::ReviewChoice::Pending)),
                "{regions:?}"
            );
        }
    }

    #[test]
    fn nearby_unit_and_repeated_tile_are_not_independent_mode_proof() {
        let rgb = RgbImage::from_pixel(1000, 500, image::Rgb([221; 3]));
        let unit = Detection {
            text: "bar".into(),
            rect: BoxN {
                x: 0.25,
                y: 0.4,
                w: 0.03,
                h: 0.02,
            },
            char_boxes: vec![],
            confidence: 0.99,
            engine: Engine::Paddle,
        };
        for text in ["M", "M*", "A*", "ASUO", "MSUO", "SI"] {
            let badge = Detection {
                text: text.into(),
                rect: BoxN {
                    x: 0.3,
                    w: 0.02,
                    ..unit.rect
                },
                ..unit.clone()
            };
            let fused = fuse_detections_with_verifier(
                vec![unit.clone(), badge.clone(), badge.clone()],
                &rgb,
                &[],
            );
            let candidate = fused.iter().find(|r| r.text == text).unwrap();
            assert!(
                !candidate.independently_confirmed && !candidate.remove,
                "{text}"
            );
            let mut page = crate::model::Page::new(
                0,
                "s".into(),
                crate::model::Source::Image("unused.png".into()),
            );
            page.regions = fused;
            page.apply_operational_policy();
            let issues = crate::worker::regional_issues(&page, &Default::default());
            assert_eq!(issues.len(), 1, "{text}");
            assert_eq!(page.regions[issues[0].region.unwrap()].text, text);
            let line = Detection {
                engine: Engine::LineRecognition,
                ..badge.clone()
            };
            let verified =
                fuse_detections_with_verifier(vec![unit.clone(), badge, line], &rgb, &[]);
            let resolved: Vec<_> = verified.iter().filter(|r| r.text == text).collect();
            assert_eq!(resolved.len(), 1, "{text}");
            assert!(resolved[0].independently_confirmed, "{text}");
            if matches!(text, "ASUO" | "MSUO") {
                assert!(
                    !resolved[0].remove && !resolved[0].removal_requested,
                    "{text}"
                );
                assert_eq!(
                    resolved[0].review_choice,
                    Some(crate::model::ReviewChoice::Keep)
                );
            } else {
                assert!(resolved[0].remove, "{text}");
                assert_eq!(resolved[0].review_choice, None);
            }
        }
    }
    #[test]
    fn confirmed_override_keeps_its_o_and_retires_the_false_zero() {
        let rgb = RgbImage::from_pixel(1000, 500, image::Rgb([221; 3]));
        for text in ["ASUO", "MSUO"] {
            let flag = Detection {
                text: text.into(),
                rect: BoxN {
                    x: 0.3,
                    y: 0.4,
                    w: 0.035,
                    h: 0.02,
                },
                char_boxes: vec![],
                confidence: 0.99,
                engine: Engine::Paddle,
            };
            let alias = Detection {
                text: "ISUO".into(),
                rect: BoxN {
                    x: 0.301,
                    ..flag.rect
                },
                ..flag.clone()
            };
            let zero = Detection {
                text: "0".into(),
                rect: BoxN {
                    x: 0.326,
                    w: 0.006,
                    ..flag.rect
                },
                ..flag.clone()
            };
            let unit = Detection {
                text: "bar".into(),
                rect: BoxN {
                    x: 0.27,
                    w: 0.025,
                    ..flag.rect
                },
                ..flag.clone()
            };
            let unverified = fuse_detections_with_verifier(
                vec![flag.clone(), alias.clone(), zero.clone(), unit.clone()],
                &rgb,
                &[],
            );
            assert!(unverified
                .iter()
                .any(|r| r.text == text && !r.remove && !r.independently_confirmed));
            assert!(unverified.iter().any(|r| r.text == "0"));
            let proof = Detection {
                engine: Engine::LineRecognition,
                ..flag.clone()
            };
            let regions =
                fuse_detections_with_verifier(vec![flag, alias, zero, unit, proof], &rgb, &[]);
            assert!(regions.iter().any(|r| r.kind == Kind::Status
                && r.text == text
                && !r.remove
                && r.independently_confirmed
                && r.review_choice == Some(crate::model::ReviewChoice::Keep)));
            assert!(!regions.iter().any(|r| r.text == "ISUO" || r.text == "0"));
        }
    }
    #[test]
    fn independent_numeric_geometry_recovers_a_clipped_single_digit() {
        let rgb = RgbImage::from_pixel(1000, 500, image::Rgb([221; 3]));
        let narrow = Detection {
            text: "0".into(),
            rect: BoxN {
                x: 0.3,
                y: 0.35,
                w: 0.004,
                h: 0.04,
            },
            char_boxes: vec![],
            confidence: 0.95,
            engine: Engine::Paddle,
        };
        let full = Detection {
            rect: BoxN {
                x: 0.295,
                w: 0.02,
                ..narrow.rect
            },
            engine: Engine::LineRecognition,
            ..narrow.clone()
        };
        let unit = Detection {
            text: "%".into(),
            rect: BoxN {
                x: 0.32,
                w: 0.02,
                ..narrow.rect
            },
            ..narrow.clone()
        };
        for engine in [Engine::Paddle, Engine::PdfNative] {
            let regions = fuse_detections_with_verifier(
                vec![
                    Detection {
                        engine,
                        ..narrow.clone()
                    },
                    full.clone(),
                    unit.clone(),
                ],
                &rgb,
                &[],
            );
            let value = regions.iter().find(|r| r.kind == Kind::Value).unwrap();
            assert!(value.independently_confirmed && value.remove);
            if engine == Engine::Paddle {
                assert!(value.rect.w >= 0.019);
            } else {
                assert_eq!(
                    value.rect, narrow.rect,
                    "Native PDF geometry takes precedence"
                );
            }
            assert!(value.rect.x + value.rect.w <= unit.rect.x);
        }
    }
}
