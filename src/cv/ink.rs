//! Ink projections shared by the OCR and the renderer.
use crate::model::BoxN;
use crate::pixel_ops::{color_dist, color_dist_f, luma};
use image::RgbImage;

/// Split `"28 DegC"` or `"-0.00 Bar"` into separate number and unit boxes ONLY when
/// image ink-column projection geometrically proves a clean background valley between them.
pub fn split_number_unit_by_ink_projection(
    img: &RgbImage,
    rect: BoxN,
    num_chars: usize,
    unit_chars: usize,
) -> Option<(BoxN, BoxN)> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 8 || h < 8 || !rect.valid() || num_chars == 0 || unit_chars == 0 {
        return None;
    }
    let x0 = (rect.x * w as f32).floor().clamp(0., (w - 1) as f32) as usize;
    let y0 = (rect.y * h as f32).floor().clamp(0., (h - 1) as f32) as usize;
    let x1 = ((rect.x + rect.w) * w as f32)
        .ceil()
        .clamp((x0 + 1) as f32, w as f32) as usize;
    let y1 = ((rect.y + rect.h) * h as f32)
        .ceil()
        .clamp((y0 + 1) as f32, h as f32) as usize;
    let bw = x1 - x0;
    let bh = y1 - y0;
    if bw < 6 || bh < 4 {
        return None;
    }

    // Identify background from flat interior columns (avoiding outer canvas and top/bottom frame borders)
    // and falling back to center-band per-channel median when no flat gap columns exist.
    let y_chk0 = if bh >= 24 { (bh / 5).clamp(2, 8) } else { 1 }.min(bh.saturating_sub(1));
    let y_chk1 = bh.saturating_sub(y_chk0).max(y_chk0 + 1);
    let cy_lo = bh / 4;
    let cy_hi = ((bh * 3) / 4).max(cy_lo + 1).min(bh);
    let mut flat_ch = [Vec::new(), Vec::new(), Vec::new()];
    let mut center_ch = [Vec::new(), Vec::new(), Vec::new()];
    let collect_flat = bh < 24;
    for dx in 0..bw {
        let mut min_c = [255u8; 3];
        let mut max_c = [0u8; 3];
        for dy in y_chk0..y_chk1 {
            let p = img.get_pixel((x0 + dx) as u32, (y0 + dy) as u32).0;
            for c in 0..3 {
                min_c[c] = min_c[c].min(p[c]);
                max_c[c] = max_c[c].max(p[c]);
                if dy >= cy_lo && dy < cy_hi {
                    center_ch[c].push(p[c]);
                }
            }
        }
        if collect_flat {
            let max_range = (0..3).map(|c| max_c[c] - min_c[c]).max().unwrap_or(0);
            if max_range <= 18 {
                for dy in cy_lo..cy_hi {
                    let p = img.get_pixel((x0 + dx) as u32, (y0 + dy) as u32).0;
                    for c in 0..3 {
                        flat_ch[c].push(p[c]);
                    }
                }
            }
        }
    }
    let min_flat = ((cy_hi - cy_lo) * 2).max(4);
    let use_flat = collect_flat && flat_ch[0].len() >= min_flat;
    let mut center_bg = [220.0_f32; 3];
    for c in 0..3 {
        let samples = if use_flat {
            &mut flat_ch[c]
        } else {
            &mut center_ch[c]
        };
        if !samples.is_empty() {
            samples.sort_unstable();
            center_bg[c] = samples[samples.len() / 2] as f32;
        }
    }

    // A tightly cropped percentage can contain more ink than background.
    // Its median then falls on an antialiased glyph instead of the canvas.
    // Prefer the surrounding surface only when that color is also present
    // inside the reading; an opposite-polarity faceplate must keep its fill.
    let tone = crate::cv::Tone::for_region(img, rect);
    let surface = tone.canvas();
    let center_luma = luma(center_bg.map(|v| v.round() as u8));
    let surface_luma = luma(surface);
    let ink_biased = if surface_luma >= 96 {
        center_luma.saturating_add(16) < surface_luma
    } else {
        center_luma > surface_luma.saturating_add(16)
    };
    if ink_biased {
        let mut support = 0;
        for dy in cy_lo..cy_hi {
            for dx in 0..bw {
                let p = img.get_pixel((x0 + dx) as u32, (y0 + dy) as u32).0;
                support += usize::from(color_dist(p, surface) <= 12.);
            }
        }
        if support >= 8 && support * 100 >= (cy_hi - cy_lo) * bw * 12 {
            center_bg = surface.map(f32::from);
        }
    }

    let mut deltas = vec![0.0_f32; bw * bh];
    let mut max_center_delta = 0.0_f32;
    for dy in 0..bh {
        let gy = y0 + dy;
        for dx in 0..bw {
            let gx = x0 + dx;
            let p = img.get_pixel(gx as u32, gy as u32).0;
            let d = color_dist_f(p, center_bg);
            deltas[dy * bw + dx] = d;
            if dy >= cy_lo && dy < cy_hi {
                max_center_delta = max_center_delta.max(d);
            }
        }
    }
    let core_thresh = (max_center_delta * 0.35).clamp(24.0, 64.0);

    // Try standard ink threshold first, then stricter threshold to break 1-px AA glyph bridges.
    let find_split_for_thresh = |ink_t: f32| -> Option<(usize, usize, usize, usize, bool)> {
        let mut raw_border = vec![false; bh];
        let mut border_row = vec![false; bh];
        for dy in 0..bh {
            let mut best_run = 0usize;
            let mut cur_run = 0usize;
            let mut gap = 0usize;
            let mut active_cols = 0usize;
            for dx in 0..bw {
                if deltas[dy * bw + dx] >= ink_t * 0.68 {
                    active_cols += 1;
                    cur_run += 1 + gap;
                    gap = 0;
                    best_run = best_run.max(cur_run);
                } else if cur_run > 0 && gap == 0 {
                    gap = 1;
                } else {
                    cur_run = 0;
                    gap = 0;
                }
            }
            if (dy < 2 || dy >= bh.saturating_sub(2)) && active_cols * 100 >= bw * 82 {
                border_row[dy] = true;
            }
            if best_run * 100 >= bw * 75 {
                raw_border[dy] = true;
            }
        }
        let mut dy = 0usize;
        while dy < bh {
            if !raw_border[dy] {
                dy += 1;
                continue;
            }
            let start = dy;
            while dy < bh && raw_border[dy] {
                dy += 1;
            }
            if (dy - start <= 5)
                || (start <= bh / 4 && dy <= (bh * 2) / 5)
                || (dy >= bh.saturating_sub(bh / 4) && start >= (bh * 3) / 5)
            {
                for r in &mut border_row[start..dy] {
                    *r = true;
                }
            }
        }

        let non_border_h = border_row.iter().filter(|&&b| !b).count().max(1);
        let mut first_ink_row: Option<usize> = None;
        let mut last_ink_row: Option<usize> = None;
        let mut col_ink = vec![0usize; bw];
        for (dx, slot) in col_ink.iter_mut().enumerate() {
            for dy in 0..bh {
                if !border_row[dy] && deltas[dy * bw + dx] >= ink_t {
                    *slot += 1;
                    first_ink_row = Some(first_ink_row.map_or(dy, |v| v.min(dy)));
                    last_ink_row = Some(last_ink_row.map_or(dy, |v| v.max(dy)));
                }
            }
        }
        // Subtract uniform residual horizontal border baseline when >= 15% of columns sit at min_ink.
        let min_ink = col_ink.iter().copied().min().unwrap_or(0);
        if min_ink > 0 && min_ink <= (bh / 4).max(4) {
            let floor_cols = col_ink.iter().filter(|&&c| c <= min_ink + 1).count();
            if floor_cols * 100 >= bw * 15 {
                for slot in &mut col_ink {
                    *slot = slot.saturating_sub(min_ink);
                }
            }
        }
        let ink_h = match (first_ink_row, last_ink_row) {
            (Some(r0), Some(r1)) if r1 >= r0 => r1 - r0 + 1,
            _ => bh,
        };

        let mut clusters: Vec<(usize, usize)> = Vec::new();
        let mut in_run = false;
        let mut run_start = 0usize;
        for (dx, &cnt) in col_ink.iter().enumerate() {
            if cnt > 0 && !in_run {
                in_run = true;
                run_start = dx;
            } else if cnt == 0 && in_run {
                in_run = false;
                clusters.push((run_start, dx));
            }
        }
        if in_run {
            clusters.push((run_start, bw));
        }

        // Drop clipped left/right pill walls (`<= 5px` wide spanning `>= 85%` of non-border height).
        let is_edge_wall = |c: (usize, usize)| -> bool {
            let cw = c.1 - c.0;
            let peak = col_ink[c.0..c.1].iter().copied().max().unwrap_or(0);
            cw <= 5 && peak * 100 >= non_border_h * 85
        };
        if clusters.len() >= 2
            && clusters
                .first()
                .is_some_and(|c| c.0 == 0 && is_edge_wall(*c))
        {
            clusters.remove(0);
        }
        if clusters.len() >= 2
            && clusters
                .last()
                .is_some_and(|c| c.1 == bw && is_edge_wall(*c))
        {
            clusters.pop();
        }

        // Truncate leading detached icon/badge (`[v]`, `[D]`) and trailing detached mode badges (`[M]`, `[L]`).
        let cluster_has_sat = |c: (usize, usize)| -> bool {
            for (dy, &is_b) in border_row.iter().enumerate().take(cy_hi).skip(cy_lo) {
                if is_b {
                    continue;
                }
                let gy = y0 + dy;
                for dx in c.0..c.1 {
                    let p = img.get_pixel((x0 + dx) as u32, gy as u32).0;
                    let s =
                        p.iter().copied().max().unwrap_or(0) - p.iter().copied().min().unwrap_or(0);
                    if s >= 35 {
                        return true;
                    }
                }
            }
            false
        };
        let cluster_min_lum = |c: (usize, usize)| -> u8 {
            let mut min_l = 255u8;
            for (dy, &is_b) in border_row.iter().enumerate().take(cy_hi).skip(cy_lo) {
                if is_b {
                    continue;
                }
                let gy = y0 + dy;
                for dx in c.0..c.1 {
                    let p = img.get_pixel((x0 + dx) as u32, gy as u32).0;
                    min_l = min_l.min(luma(p));
                }
            }
            min_l
        };

        let chasm_min = ((ink_h as f32) * 0.65).ceil().clamp(14.0, 22.0) as usize;
        while clusters.len() >= 3 {
            let mut all_gw: Vec<usize> = clusters
                .windows(2)
                .map(|p| p[1].0.saturating_sub(p[0].1))
                .collect();
            all_gw.sort_unstable();
            let p25 = all_gw[all_gw.len() / 4].max(1);
            let lead_gw = clusters[1].0.saturating_sub(clusters[0].1);
            let drop_sat_sliver =
                clusters[0].0 <= 2 && lead_gw >= 12 && cluster_has_sat(clusters[0]);
            let excess_prefix = clusters.len() > num_chars + unit_chars
                && lead_gw >= (chasm_min * 2 / 3).max(10)
                && lead_gw >= p25 * 4;
            if drop_sat_sliver || excess_prefix {
                clusters.remove(0);
            } else {
                break;
            }
        }
        if clusters.len() >= 3 {
            let mut all_gw: Vec<usize> = clusters
                .windows(2)
                .map(|p| p[1].0.saturating_sub(p[0].1))
                .collect();
            all_gw.sort_unstable();
            let p25 = all_gw[all_gw.len() / 4].max(1);
            for k in 1..clusters.len() - 1 {
                let gw = clusters[k + 1].0.saturating_sub(clusters[k].1);
                let is_big_chasm = gw >= chasm_min && gw >= p25 * 4;
                let is_excess_badge = clusters.len() > num_chars + unit_chars
                    && k >= (num_chars + unit_chars).saturating_sub(2)
                    && gw >= 9
                    && gw >= p25 * 4;
                let prev_min_lum = clusters[..=k]
                    .iter()
                    .map(|&c| cluster_min_lum(c))
                    .min()
                    .unwrap_or(255);
                let tail_min_lum = clusters[k + 1..]
                    .iter()
                    .map(|&c| cluster_min_lum(c))
                    .min()
                    .unwrap_or(255);
                let is_faint_badge = gw >= 12 && tail_min_lum >= 95 && prev_min_lum <= 65;
                // A wide number/unit space is part of the reading, even when
                // there is also a trailing mode badge. Only prune a tail once
                // the recognized numeric and unit glyphs have been retained.
                let reading_retained = k + 1 >= num_chars + unit_chars;
                if reading_retained
                    && ((is_big_chasm && clusters.len() > num_chars + unit_chars)
                        || is_excess_badge
                        || is_faint_badge)
                {
                    clusters.truncate(k + 1);
                    break;
                }
            }
        }
        if clusters.is_empty() {
            return None;
        }

        let first_col = clusters.first()?.0;
        let last_col = clusters.last()?.1;
        let ink_span = last_col.saturating_sub(first_col).max(1) as f32;
        let approx_frac = num_chars as f32 / (num_chars + unit_chars) as f32;

        let mut best_gap_opt: Option<(usize, usize, usize)> = None;
        if clusters.len() >= 2 {
            let mut gaps: Vec<(usize, usize, usize)> = Vec::new();
            for pair in clusters.windows(2) {
                let g0 = pair[0].1;
                let g1 = pair[1].0;
                if g1 > g0 {
                    gaps.push((g0, g1, g1 - g0));
                }
            }
            if !gaps.is_empty() {
                let mut widths: Vec<usize> = gaps.iter().map(|g| g.2).collect();
                widths.sort_unstable();
                let median_gap = widths[(widths.len() - 1) / 2];
                let max_gap = widths.last().copied().unwrap_or(0);
                let mut bal_widths: Vec<usize> = gaps
                    .iter()
                    .filter(|&&(g0, g1, _)| {
                        let mid = (g0 + g1) as f32 * 0.5;
                        let frac = (mid - first_col as f32) / ink_span;
                        g0 > first_col
                            && g1 < last_col
                            && (0.06..=0.92).contains(&frac)
                            && (frac - approx_frac).abs() <= 0.30
                    })
                    .map(|g| g.2)
                    .collect();
                bal_widths.sort_unstable();
                let bal_med = if bal_widths.is_empty() {
                    median_gap
                } else {
                    bal_widths[(bal_widths.len() - 1) / 2]
                };
                let bal_max = bal_widths.last().copied().unwrap_or(max_gap);

                // Exact projected glyph counts identify the numeric/unit
                // boundary more strongly than a wide inter-digit space.
                let exact_gap = (clusters.len() == num_chars + unit_chars
                    && num_chars <= gaps.len())
                .then(|| gaps[num_chars - 1]);
                best_gap_opt = exact_gap.or_else(|| {
                    gaps.iter()
                        .filter(|&&(g0, g1, gw)| {
                            let mid = (g0 + g1) as f32 * 0.5;
                            let frac = (mid - first_col as f32) / ink_span;
                            let left_ok = g0 > first_col;
                            let right_ok = g1 < last_col;
                            let balanced =
                                (0.06..=0.92).contains(&frac) && (frac - approx_frac).abs() <= 0.30;
                            let wide_space = gw
                                >= (bal_med + 2).max(((bal_med as f32) * 1.45).ceil() as usize)
                                || clusters.len() == 2
                                || (gw == bal_max
                                    && gw >= 2
                                    && gw > bal_med
                                    && (frac - approx_frac).abs() <= 0.28)
                                || (gw >= bal_med.max(3) && (frac - approx_frac).abs() <= 0.12);
                            left_ok && right_ok && balanced && wide_space
                        })
                        .max_by(|a, b| {
                            let fa = (((a.0 + a.1) as f32 * 0.5) - first_col as f32) / ink_span;
                            let fb = (((b.0 + b.1) as f32 * 0.5) - first_col as f32) / ink_span;
                            a.2.cmp(&b.2).then_with(|| {
                                (fb - approx_frac)
                                    .abs()
                                    .total_cmp(&(fa - approx_frac).abs())
                            })
                        })
                        .copied()
                });
            }
        }

        // Generalized saddle-column valley fallback for touching glyphs (any unit length >= 1).
        if best_gap_opt.is_none() && bw >= 10 {
            let span_u = last_col.saturating_sub(first_col);
            let est = first_col + ((span_u as f32) * approx_frac).round() as usize;
            let rad = (span_u / 4).max(3);
            let s0 = est.saturating_sub(rad).max(first_col + 2);
            let s1 = (est + rad + 1).min(last_col.saturating_sub(2));
            if s1 > s0 {
                if let Some((min_dx, min_cnt)) =
                    (s0..s1)
                        .map(|dx| (dx, col_ink[dx]))
                        .min_by(|&(dx1, c1), &(dx2, c2)| {
                            c1.cmp(&c2)
                                .then_with(|| dx1.abs_diff(est).cmp(&dx2.abs_diff(est)))
                        })
                {
                    let left_max = col_ink[first_col..min_dx]
                        .iter()
                        .copied()
                        .max()
                        .unwrap_or(0);
                    let right_max = col_ink[(min_dx + 1)..last_col]
                        .iter()
                        .copied()
                        .max()
                        .unwrap_or(0);
                    let max_saddle = if unit_chars == 1 {
                        (ink_h / 3).max(3)
                    } else {
                        (ink_h / 4).max(2)
                    };
                    if min_cnt <= max_saddle && min_cnt * 2 < left_max.min(right_max) {
                        best_gap_opt = Some((min_dx, min_dx + 1, 1));
                    }
                }
            }
        }

        best_gap_opt.map(|best_gap| {
            (
                first_col,
                best_gap.0,
                best_gap.1,
                last_col,
                clusters.len() == num_chars + unit_chars,
            )
        })
    };

    let strict_thresh = (core_thresh * 1.38).clamp(55.0, 96.0);
    let primary = find_split_for_thresh(core_thresh);
    let resolved = if primary.is_some_and(|result| result.4) {
        primary
    } else {
        let strict = (strict_thresh > core_thresh + 1.0)
            .then(|| find_split_for_thresh(strict_thresh))
            .flatten();
        if strict.is_some_and(|result| result.4) {
            strict
        } else {
            // A faint bridge within an engineering unit can hide one glyph.
            // Do not let a wide decimal-digit gap move the final digit into
            // the unit. A stronger pass may win only with exact glyph counts.
            let stronger_thresh = (core_thresh * 1.65).clamp(72., 120.);
            let stronger = (stronger_thresh > strict_thresh + 1.)
                .then(|| find_split_for_thresh(stronger_thresh))
                .flatten();
            if stronger.is_some_and(|result| result.4) {
                stronger
            } else {
                primary.or(strict)
            }
        }
    };
    let (first_col, gap_left, gap_right, last_col, _) = resolved?;

    let (box_y, box_h) = (rect.y, rect.h);
    let num_x0 = (x0 + first_col) as f32 / w as f32;
    let num_x1 = (x0 + gap_left) as f32 / w as f32;
    let unit_x0 = (x0 + gap_right) as f32 / w as f32;
    let unit_x1 = (x0 + last_col) as f32 / w as f32;

    let num_box = BoxN {
        x: num_x0,
        y: box_y,
        w: (num_x1 - num_x0).max(0.0005),
        h: box_h,
    };
    let unit_box = BoxN {
        x: unit_x0,
        y: box_y,
        w: (unit_x1 - unit_x0).max(0.0005),
        h: box_h,
    };
    if num_box.valid() && unit_box.valid() && num_box.x + num_box.w <= unit_box.x {
        Some((num_box, unit_box))
    } else {
        None
    }
}

/// Splits a merged detection like `"10.00MSUO"` where the numeric prefix has dark ink and the
/// SCADA mode badge (`MSUO`/`MOS`) is rendered in faint gray inside a light pill box.
pub fn find_dark_prefix_before_faint_suffix(img: &RgbImage, rect: BoxN) -> Option<(BoxN, BoxN)> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 10 || h < 10 || !rect.valid() {
        return None;
    }
    let x0 = (rect.x * w as f32).floor().clamp(0., (w - 1) as f32) as usize;
    let y0 = (rect.y * h as f32).floor().clamp(0., (h - 1) as f32) as usize;
    let x1 = ((rect.x + rect.w) * w as f32)
        .ceil()
        .clamp((x0 + 1) as f32, w as f32) as usize;
    let y1 = ((rect.y + rect.h) * h as f32)
        .ceil()
        .clamp((y0 + 1) as f32, h as f32) as usize;
    let bw = x1 - x0;
    let bh = y1 - y0;
    if bw < 14 || bh < 5 {
        return None;
    }
    let cy_lo = (bh / 5).min(bh.saturating_sub(1));
    let cy_hi = (bh - bh / 5).max(cy_lo + 1).min(bh);
    let mut first_dark: Option<usize> = None;
    let mut last_dark: Option<usize> = None;
    let mut left_min_lum = 255u8;
    for dx in 0..bw {
        let gx = x0 + dx;
        let mut dark_in_col = false;
        for dy in cy_lo..cy_hi {
            let gy = y0 + dy;
            let l = luma(img.get_pixel(gx as u32, gy as u32).0);
            if l <= 88 {
                dark_in_col = true;
                left_min_lum = left_min_lum.min(l);
            }
        }
        if dark_in_col {
            if first_dark.is_none() {
                first_dark = Some(dx);
            }
            last_dark = Some(dx);
        }
    }
    let (d0, d1) = (first_dark?, last_dark?);
    if left_min_lum > 75 || d1.saturating_sub(d0) + 1 < (bw / 6).max(5) || d1 + 6 >= bw {
        return None;
    }
    let right_start = d1 + 2;
    let mut right_min_lum = 255u8;
    let mut right_faint_cols = 0usize;
    for dx in right_start..bw {
        let gx = x0 + dx;
        let mut col_faint = false;
        for dy in cy_lo..cy_hi {
            let gy = y0 + dy;
            let l = luma(img.get_pixel(gx as u32, gy as u32).0);
            right_min_lum = right_min_lum.min(l);
            if l <= 176 {
                col_faint = true;
            }
        }
        if col_faint {
            right_faint_cols += 1;
        }
    }
    if right_min_lum < 100
        || right_min_lum < left_min_lum.saturating_add(30)
        || right_faint_cols < 4
    {
        return None;
    }
    let num_x0 = (x0 + d0) as f32 / w as f32;
    let num_x1 = (x0 + d1 + 1) as f32 / w as f32;
    let badge_x0 = (x0 + right_start) as f32 / w as f32;
    let badge_x1 = x1 as f32 / w as f32;
    let num_box = BoxN {
        x: num_x0,
        y: rect.y,
        w: (num_x1 - num_x0).max(0.0005),
        h: rect.h,
    };
    let badge_box = BoxN {
        x: badge_x0,
        y: rect.y,
        w: (badge_x1 - badge_x0).max(0.0005),
        h: rect.h,
    };
    if num_box.valid() && badge_box.valid() && num_box.x + num_box.w <= badge_box.x {
        Some((num_box, badge_box))
    } else {
        None
    }
}
