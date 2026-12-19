use super::*;

/// Discard contradictory duplicate boxes, never independent static labels.
/// A detector can read the last zero as ')' and attach it to a known unit, or
/// include a neighboring border as '1' before a timer. The narrower semantic
/// detection remains the protection/removal reference for the same pixels.
pub(super) fn prune_shadow_labels(regions: &mut Vec<Region>) {
    let semantic = regions.clone();
    regions.retain(|r| {
        if r.kind != Kind::Label || r.manual || r.review_choice.is_some() {
            return true;
        }
        let text = r
            .text
            .trim_matches(|c: char| c.is_whitespace() || "()[]|:;".contains(c));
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
            (other.kind == Kind::Unit
                && numeric::is_known_unit(text)
                && other.text.trim().eq_ignore_ascii_case(text))
                || (timer && (numeric_prefix || proven_badge_prefix))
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
            "MMSCF" | "MMSCFD" | "SCF" | "SM3" | "M3"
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
        if chamber && totalizer && row {
            d.text = format!("0 {}", unit.trim());
        }
    }
}

fn repair_unit_boundaries(regions: &mut [Region], rgb: &RgbImage) {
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
                    && value.effective_numeric_rect().iou(u.rect) > 0.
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
        let Some((number, engineering)) = processing::split_number_unit_by_ink_projection(
            rgb,
            bounds,
            value.text.chars().filter(|c| !c.is_whitespace()).count(),
            unit.text.chars().filter(|c| !c.is_whitespace()).count(),
        ) else {
            continue;
        };
        if value.rect.contains_center(number)
            && unit.rect.iou(engineering) >= 0.5
            && (unit.rect.x - engineering.x).abs() <= value.rect.h * 0.5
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
    let mut expanded = Vec::new();
    for det in &detections {
        expanded.extend(expand_detection(det, rgb));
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
    for reg in &mut regions {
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
            reg.remove = conf_ok
                && !inline_prose
                && (long_state
                    || is_timer
                    || in_cell
                    || quality_flag
                    || reg.independently_confirmed);
            continue;
        }
        if reg.kind != Kind::Value || !reg.numeric_only {
            reg.remove = reg.kind == Kind::Alarm
                && crate::safety::semantic_kind(&reg.text) == Some(Kind::Alarm)
                && crate::safety::confirmed(reg);
            continue;
        }
        let cy = reg.rect.y + reg.rect.h * 0.5;
        let rx0 = reg.rect.x;
        let rx1 = reg.rect.x + reg.rect.w;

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
                (t.contains('<') || t.contains('>'))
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
            && (near_unit || near_tag || near_indicator_cue)
            && (!short_integer || numeric_row || in_value_pill)
            && !oversized_integer;
        // Cropped recognition has already run once as a batch before fusion.
        let conf_ok = reg.confidence.unwrap_or(0.0) >= 0.72;
        reg.remove =
            reg.numeric_only && reg.independently_confirmed && context_qualified && conf_ok;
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
    repair_unit_boundaries(&mut regions, rgb);
    prune_shadow_labels(&mut regions);
    regions
}

#[cfg(test)]
mod tests {
    use super::*;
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
        repair_unit_boundaries(&mut regions, &rgb);
        assert!(regions[1].rect.x < clipped.x);
        assert_eq!(regions[0].rect.iou(regions[1].rect), 0.);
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
            assert!(outside.remove);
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
