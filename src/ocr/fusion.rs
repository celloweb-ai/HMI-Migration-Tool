use super::*;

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

fn numeric_identifier_prefix(part: &Region, regions: &[Region]) -> bool {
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
            && a.y >= b.y - b.h * 0.15
            && a.y + a.h <= b.y + b.h * 1.2
            && a.h >= b.h * 0.6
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
pub(super) fn prune_shadow_labels(regions: &mut Vec<Region>) {
    let semantic = regions.clone();
    regions.retain(|part| !redundant_bad_fragment(part, &semantic));
    regions.retain(|part| !numeric_identifier_prefix(part, &semantic));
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
            if other.confidence.unwrap_or(0.) < 0.9
                || (!contained_number && r.rect.iou(other.rect) < 0.5)
            {
                return false;
            }
            let timer = other.kind == Kind::Status
                && other.remove
                && numeric::is_dynamic_timer_text(&other.text)
                && r.text.trim().ends_with(other.text.trim());
            let timer_prefix = timer.then(|| r.text.trim().trim_end_matches(other.text.trim()));
            let numeric_prefix = timer_prefix.is_some_and(|prefix| {
                prefix
                    .chars()
                    .all(|c| c.is_ascii_digit() || c.is_whitespace())
            });
            let proven_badge_prefix = timer_prefix.is_some_and(|prefix| {
                matches!(prefix, "MSUO" | "ASUO" | "MOS")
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
                && other.remove
                && other.independently_confirmed
                && matches!(other.text.trim(), "ASUO" | "MSUO")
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
        |x: usize, y: usize| -> u8 { processing::luma(rgb.get_pixel(x as u32, y as u32).0) };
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
    if !(8. ..=128.).contains(&glyph) {
        return None;
    }
    let gx = glyph / w as f32;
    for tag in anchors.filter(|tag| {
        tag.y < bad.y
            && bad.y - tag.y <= bad.h.max(tag.h) * 4.
            && tag.x + tag.w * 0.5 < bad.x
            && bad.x - tag.x - tag.w * 0.5 <= gx * 6.
    }) {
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
        if gap >= -gx * 0.25
            && gap <= gx * 1.5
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

fn repair_unit_boundaries(
    regions: &mut [Region],
    rgb: &RgbImage,
    alerts: &processing::SourceAlerts,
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
                            <= value.rect.h.max(u.rect.h) * 0.35)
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
            processing::split_number_unit_by_ink_projection(
                &patch,
                BoxN::default(),
                counts.0,
                counts.1,
            )
            .map(|(number, unit)| (number.global(context), unit.global(context)))
        } else {
            processing::split_number_unit_by_ink_projection(rgb, bounds, counts.0, counts.1)
        };
        let Some((number, engineering)) = split else {
            continue;
        };
        let horizontal_glyph = value.rect.h * rgb.height() as f32 / rgb.width() as f32;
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
            && shift <= value.rect.h * 1.25;
        if value.rect.contains_center(number)
            && (unit.rect.iou(engineering) >= 0.5 && shift <= value.rect.h * 0.5
                || independently_located)
        {
            regions[i].rect = number;
            regions[i].number_bbox = Some(number);
            regions[j].rect = engineering;
        }
    }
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
    let alerts = processing::SourceAlerts::capture(rgb, &context);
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
                if overlaps(reg.rect, other.region.rect)
                    && other.region.kind == reg.kind
                    && other.region.text.eq_ignore_ascii_case(&reg.text)
                {
                    used[j] = true;
                    reg.independently_confirmed |= primary.engine != other.engine;
                }
            }
        }

        fused.push((reg, from_unit_split));
    }

    let mut regions: Vec<Region> = fused.iter().map(|(r, _)| r.clone()).collect();
    merge_split_tags(&mut regions);

    // Apply contextual qualification and independent-crop confirmation for automatic removal.
    let snapshot = regions.clone();
    let state_alerts = processing::source_alert_boxes(rgb, &snapshot);
    for reg in &mut regions {
        if let Some(field) = digital_state_field(
            rgb,
            &reg.text,
            reg.rect,
            snapshot
                .iter()
                .filter(|r| {
                    r.kind == Kind::Tag
                        && r.confidence.unwrap_or(0.) >= 0.9
                        && is_digital_state_tag(&r.text)
                })
                .map(|r| r.rect),
        ) {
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
                            && rx0 - (other.rect.x + other.rect.w) <= reg.rect.h * 1.1)
                            || (other.rect.x >= rx1 && other.rect.x - rx1 <= reg.rect.h * 1.1))
                });
            let in_cell = is_inside_status_cell(rgb, reg.rect);
            let conf_ok = reg.confidence.unwrap_or(0.0) >= 0.72;
            let quality_flag = norm_up == "BAD"
                && snapshot.iter().any(|other| {
                    matches!(other.kind, Kind::Value | Kind::Unit)
                        && ((other.rect.y + other.rect.h * 0.5) - cy).abs()
                            <= reg.rect.h.max(other.rect.h) * 0.9
                        && other.rect.x + other.rect.w <= rx0 + reg.rect.h * 0.25
                        && rx0 - other.rect.x - other.rect.w <= reg.rect.h * 3.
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
                                && [
                                    "PI-", "PDI-", "PIC-", "PDIC-", "TI-", "TIC-", "FI-", "FIC-",
                                    "FQI-", "LI-", "LIC-", "AI-", "AIC-", "PY-",
                                ]
                                .iter()
                                .any(|prefix| tag.text.starts_with(prefix))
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
                            | "MOS"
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
        let context_qualified = !in_top_chrome
            && !preceded_by_nav_or_header
            && !adjacent_to_pagination_arrow
            && (near_unit || near_tag || near_indicator_cue || in_level_table)
            && (!short_integer || numeric_row || in_value_pill || in_level_table)
            && !oversized_integer;
        // Cropped recognition has already run once as a batch before fusion.
        let conf_ok = reg.confidence.unwrap_or(0.0) >= 0.72;
        reg.remove =
            reg.numeric_only && reg.independently_confirmed && context_qualified && conf_ok;
        if reg.remove && in_level_table {
            // Page policy must retain the request even when engineering units
            // are supplied by the table heading rather than by each row.
            reg.removal_requested = true;
        }
    }

    // Promote faceplate-adjacent mode/limit/interlock flags (`B`, `L`, `H`, `LL`, `HH`, `M`, `M*`,
    // `SI`, `MOS`, `MSUO`) for removal, skipping letters inside red interlock squares and trimming
    // merged `Tag + MOS` boxes so protected tags never shield trailing `MOS` badges.
    let (img_w, img_h) = rgb.dimensions();
    let inside_red_badge = |rect: BoxN| -> bool {
        if img_w < 8 || img_h < 8 || !rect.valid() {
            return false;
        }
        let (x0, y0, x1, y1) = rect.to_pixel_rect(img_w, img_h);
        let mut total = 0usize;
        let mut red = 0usize;
        for py in y0..y1 {
            for px in x0..x1 {
                total += 1;
                if crate::cv::is_red(rgb.get_pixel(px, py).0) {
                    red += 1;
                }
            }
        }
        total > 0 && red * 100 >= total * 25
    };
    let flag_snapshot = regions.clone();
    for reg in &mut regions {
        if reg.kind != Kind::Label || reg.remove {
            continue;
        }
        let up = reg.text.trim().to_ascii_uppercase();
        let is_short_flag = matches!(up.as_str(), "B" | "M" | "M*" | "SI");
        let is_override_flag = matches!(up.as_str(), "MOS" | "ASUO" | "MSUO");
        if is_short_flag {
            if reg.rect.w > 0.032
                || reg.rect.h > 0.028
                || reg.confidence.unwrap_or(0.0) < 0.55
                || (matches!(up.as_str(), "L" | "H" | "LL" | "HH" | "M" | "B" | "SI")
                    && inside_red_badge(reg.rect))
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
                        && !(up == "MOS"
                            && other.text.trim().to_ascii_uppercase().ends_with("MOS"))))
                && !(is_override_flag
                    && other.text.len() == 4
                    && other.text.to_ascii_uppercase().ends_with("SUO")
                    && other.rect.iou(reg.rect) > 0.5)
                && overlaps(reg.rect, other.rect)
        });
        if adj_faceplate && !inside_multiword_label {
            reg.kind = Kind::Status;
            reg.remove = true;
            reg.independently_confirmed = true;
        }
    }

    // A second OCR tile/crop can read the final O of ASUO as numeric zero,
    // or produce a conflicting short spelling inside the same proven badge.
    let flags: Vec<_> = regions
        .iter()
        .filter(|r| r.kind == Kind::Status && r.remove && numeric::is_scada_mode_badge(&r.text))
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

    let removable_mos: Vec<BoxN> = regions
        .iter()
        .filter(|r| r.kind == Kind::Status && r.remove && r.text.trim().eq_ignore_ascii_case("MOS"))
        .map(|r| r.rect)
        .collect();
    for reg in &mut regions {
        if reg.kind != Kind::Tag {
            continue;
        }
        let trimmed = reg.text.trim_end();
        let upper = trimmed.to_ascii_uppercase();
        if !upper.ends_with("MOS") {
            continue;
        }
        if let Some(mos) = removable_mos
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
    crate::processing::normalize_mode_labels(&mut regions, rgb);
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
                && r.rect.x - v.rect.x - v.rect.w <= r.rect.h * 0.8
        });
        let (x0, y0, x1, y1) = r.rect.to_pixel_rect(rgb.width(), rgb.height());
        let mut samples = Vec::new();
        for y in y0..y1 {
            for x in [x0.saturating_sub(2), (x1 + 2).min(rgb.width() - 1)] {
                let p = rgb.get_pixel(x, y).0;
                if processing::px_sat(p) < 15 {
                    samples.push(processing::luma(p));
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
    prune_shadow_labels(&mut regions);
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
        let alerts = processing::SourceAlerts::capture(&rgb, &fused);
        let (patch, _) = alerts
            .numeric_patch(&rgb, reading.rect)
            .expect("Source-proved alert fragment");
        assert!(patch.pixels().all(|p| processing::px_sat(p.0) < 24));
        let no_context: Vec<_> = fused.into_iter().filter(|r| r.kind != Kind::Tag).collect();
        assert!(processing::SourceAlerts::capture(&rgb, &no_context)
            .numeric_patch(&rgb, reading.rect)
            .is_none());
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
            processing::split_number_unit_by_ink_projection(&source, bounds, 7, 4).unwrap();
        let glyph_x = regions[0].rect.h * 300. / 600.;
        assert!(
            wrong_unit.x < regions[1].rect.x - glyph_x * 0.5,
            "The fixture must exercise the misleading decimal gap"
        );
        let alerts = processing::SourceAlerts::capture(&source, &regions);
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
        let alerts = processing::SourceAlerts::capture(&rgb, &regions);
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
        let alerts = processing::SourceAlerts::capture(&rgb, &regions);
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
    fn a_punctuated_mode_shadow_needs_the_same_confirmed_removable_occurrence() {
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
            remove: true,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: true,
            review_choice: None,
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
                remove: false,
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
    fn retiring_a_mode_shadow_clears_its_badge_and_the_actual_adjacent_numeric_ink() {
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
            200,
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
        let mut number = make(Kind::Value, "-0.50", 200, 80);
        number.number_bbox = Some(number.rect);
        let status = make(Kind::Status, "ASUO", 285, 100);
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
        let before = processing::clean(&original, &page, &settings);
        assert!((140..176)
            .flat_map(|y| (258..385).map(move |x| (x, y)))
            .any(|(x, y)| before.get_pixel(x, y)[0] < 145));
        prune_shadow_labels(&mut page.regions);
        assert_eq!(page.regions, vec![number, status]);
        let after = processing::clean(&original, &page, &settings);
        assert_eq!(
            (140..176)
                .flat_map(|y| (200..385).map(move |x| (x, y)))
                .filter(|&(x, y)| after.get_pixel(x, y)[0] < 145)
                .count(),
            0,
            "Both real numeric ink and the mode badge clear"
        );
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
        let mut merged = vec![timer, badge.clone(), region(Kind::Label, "MSUO02:00:00")];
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
    fn overlapping_override_spelling_and_zero_do_not_shield_the_confirmed_status() {
        let rgb = RgbImage::from_pixel(1000, 500, image::Rgb([221; 3]));
        let flag = Detection {
            text: "MSUO".into(),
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
        let regions = fuse_detections_with_verifier(vec![flag, alias, zero, unit], &rgb, &[]);
        assert!(regions
            .iter()
            .any(|r| r.kind == Kind::Status && r.text == "MSUO" && r.remove));
        assert!(!regions.iter().any(|r| r.text == "ISUO" || r.text == "0"));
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
