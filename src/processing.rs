use crate::model::{BoxN, Kind, Page, Settings};
mod segmentation;
use image::{
    imageops::{self, FilterType},
    DynamicImage, Rgb, RgbImage,
};

pub fn crop(img: &DynamicImage, b: BoxN) -> DynamicImage {
    let (iw, ih) = (img.width(), img.height());
    if iw == 0 || ih == 0 {
        return img.clone();
    }
    let bx = if b.x.is_finite() { b.x } else { 0. };
    let by = if b.y.is_finite() { b.y } else { 0. };
    let bw = if b.w.is_finite() { b.w } else { 1. };
    let bh = if b.h.is_finite() { b.h } else { 1. };
    let x = (bx * iw as f32).round().clamp(0., (iw - 1) as f32) as u32;
    let y = (by * ih as f32).round().clamp(0., (ih - 1) as f32) as u32;
    let w = (bw * iw as f32).round().max(1.) as u32;
    let h = (bh * ih as f32).round().max(1.) as u32;
    img.crop_imm(x, y, w.min(iw - x), h.min(ih - y))
}
pub fn dominant(img: &RgbImage) -> [u8; 3] {
    let mut bins = vec![0u32; 32768];
    let stride = ((img.width() as u64 * img.height() as u64 / 100000).max(1)) as usize;
    for p in img.pixels().step_by(stride) {
        let i = ((p[0] as usize >> 3) << 10) | ((p[1] as usize >> 3) << 5) | (p[2] as usize >> 3);
        bins[i] += 1;
    }
    let i = bins
        .iter()
        .enumerate()
        .max_by_key(|(_, v)| *v)
        .map(|(i, _)| i)
        .unwrap_or(0);
    let mut sums = [0u64; 3];
    let mut count = 0u64;
    for p in img.pixels().step_by(stride) {
        let index =
            ((p[0] as usize >> 3) << 10) | ((p[1] as usize >> 3) << 5) | (p[2] as usize >> 3);
        if index == i {
            for c in 0..3 {
                sums[c] += p[c] as u64;
            }
            count += 1;
        }
    }
    if count == 0 {
        return [255; 3];
    }
    sums.map(|sum| ((sum + count / 2) / count) as u8)
}
fn longest_run_bridged(flags: &[bool], max_gap: usize, min_len: usize) -> Option<(usize, usize)> {
    let n = flags.len();
    let mut best: Option<(usize, usize)> = None;
    let mut i = 0;
    while i < n {
        if !flags[i] {
            i += 1;
            continue;
        }
        let start = i;
        let mut end = i + 1;
        let mut gap = 0;
        let mut j = i + 1;
        while j < n {
            if flags[j] {
                end = j + 1;
                gap = 0;
            } else {
                gap += 1;
                if gap > max_gap {
                    break;
                }
            }
            j += 1;
        }
        if end - start >= min_len && best.is_none_or(|(bs, be)| end - start > be - bs) {
            best = Some((start, end));
        }
        i = j;
    }
    best
}

fn longest_run_f32(
    vals: &[f32],
    thresh: f32,
    max_gap: usize,
    min_len: usize,
) -> Option<(usize, usize)> {
    let flags: Vec<bool> = vals.iter().map(|&v| v > thresh).collect();
    longest_run_bridged(&flags, max_gap, min_len)
}

fn page_margin_color(rgb: &RgbImage) -> [u8; 3] {
    let (w, h) = rgb.dimensions();
    let wu = w as usize;
    let hu = h as usize;
    let strip_y = (hu / 50).max(2);
    let strip_x = (wu / 50).max(2);
    let step_x = (wu / 200).max(1);
    let step_y = (hu / 200).max(1);
    let mut r = Vec::new();
    let mut g = Vec::new();
    let mut b = Vec::new();
    for y in (0..hu).step_by(step_y) {
        for x in (0..wu).step_by(step_x) {
            if y < strip_y || y >= hu - strip_y || x < strip_x || x >= wu - strip_x {
                let p = rgb.get_pixel(x as u32, y as u32).0;
                r.push(p[0]);
                g.push(p[1]);
                b.push(p[2]);
            }
        }
    }
    if r.is_empty() {
        return [255; 3];
    }
    r.sort_unstable();
    g.sort_unstable();
    b.sort_unstable();
    let mid = r.len() / 2;
    [r[mid], g[mid], b[mid]]
}

fn is_margin_pixel(p: [u8; 3], page_bg: [u8; 3]) -> bool {
    if distance(p, page_bg) < 14 {
        return true;
    }
    let page_is_light = page_bg[0].min(page_bg[1]).min(page_bg[2]) >= 230;
    if page_is_light {
        let min_c = p[0].min(p[1]).min(p[2]);
        let max_c = p[0].max(p[1]).max(p[2]);
        if min_c >= 240 && (max_c - min_c) <= 12 {
            return true;
        }
    }
    false
}

fn row_non_margin_fraction(
    rgb: &RgbImage,
    page_bg: [u8; 3],
    y: usize,
    x0: usize,
    x1: usize,
) -> f32 {
    let span = x1.saturating_sub(x0);
    if span == 0 {
        return 0.;
    }
    let step = (span / 320).max(1);
    let mut non_margin = 0usize;
    let mut total = 0usize;
    for x in (x0..x1).step_by(step) {
        if !is_margin_pixel(rgb.get_pixel(x as u32, y as u32).0, page_bg) {
            non_margin += 1;
        }
        total += 1;
    }
    non_margin as f32 / total.max(1) as f32
}

fn col_non_margin_fraction(
    rgb: &RgbImage,
    page_bg: [u8; 3],
    x: usize,
    y0: usize,
    y1: usize,
) -> f32 {
    let span = y1.saturating_sub(y0);
    if span == 0 {
        return 0.;
    }
    let step = (span / 320).max(1);
    let mut non_margin = 0usize;
    let mut total = 0usize;
    for y in (y0..y1).step_by(step) {
        if !is_margin_pixel(rgb.get_pixel(x as u32, y as u32).0, page_bg) {
            non_margin += 1;
        }
        total += 1;
    }
    non_margin as f32 / total.max(1) as f32
}

fn interior_non_margin_fraction(
    rgb: &RgbImage,
    page_bg: [u8; 3],
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
) -> f32 {
    let w = x1.saturating_sub(x0);
    let h = y1.saturating_sub(y0);
    let ix0 = x0 + w / 5;
    let ix1 = x1.saturating_sub(w / 5);
    let iy0 = y0 + h / 5;
    let iy1 = y1.saturating_sub(h / 5);
    if ix1 <= ix0 || iy1 <= iy0 {
        return 0.;
    }
    let step_x = ((ix1 - ix0) / 48).max(1);
    let step_y = ((iy1 - iy0) / 48).max(1);
    let mut non_margin = 0usize;
    let mut total = 0usize;
    for y in (iy0..iy1).step_by(step_y) {
        for x in (ix0..ix1).step_by(step_x) {
            if !is_margin_pixel(rgb.get_pixel(x as u32, y as u32).0, page_bg) {
                non_margin += 1;
            }
            total += 1;
        }
    }
    non_margin as f32 / total.max(1) as f32
}

fn tighten_edges(
    rgb: &RgbImage,
    page_bg: [u8; 3],
    mut x0: usize,
    mut y0: usize,
    mut x1: usize,
    mut y1: usize,
) -> (usize, usize, usize, usize) {
    let wu = rgb.width() as usize;
    let hu = rgb.height() as usize;
    x0 = x0.min(wu.saturating_sub(1));
    y0 = y0.min(hu.saturating_sub(1));
    x1 = x1.clamp(x0 + 1, wu);
    y1 = y1.clamp(y0 + 1, hu);
    let min_w = (wu / 8).max(8).min(x1 - x0);
    let min_h = (hu / 10).max(8).min(y1 - y0);

    for _ in 0..4 {
        let (ox0, oy0, ox1, oy1) = (x0, y0, x1, y1);
        while y1 - y0 > min_h && row_non_margin_fraction(rgb, page_bg, y0, x0, x1) < 0.55 {
            y0 += 1;
        }
        while y1 - y0 > min_h && row_non_margin_fraction(rgb, page_bg, y1 - 1, x0, x1) < 0.55 {
            y1 -= 1;
        }
        while x1 - x0 > min_w && col_non_margin_fraction(rgb, page_bg, x0, y0, y1) < 0.55 {
            x0 += 1;
        }
        while x1 - x0 > min_w && col_non_margin_fraction(rgb, page_bg, x1 - 1, y0, y1) < 0.55 {
            x1 -= 1;
        }
        if (x0, y0, x1, y1) == (ox0, oy0, ox1, oy1) {
            break;
        }
    }

    if interior_non_margin_fraction(rgb, page_bg, x0, y0, x1, y1) >= 0.45 {
        for _ in 0..4 {
            if y1 - y0 > min_h && row_non_margin_fraction(rgb, page_bg, y0, x0, x1) < 0.78 {
                y0 += 1;
            } else {
                break;
            }
        }
        for _ in 0..4 {
            if y1 - y0 > min_h && row_non_margin_fraction(rgb, page_bg, y1 - 1, x0, x1) < 0.78 {
                y1 -= 1;
            } else {
                break;
            }
        }
        for _ in 0..4 {
            if x1 - x0 > min_w && col_non_margin_fraction(rgb, page_bg, x0, y0, y1) < 0.78 {
                x0 += 1;
            } else {
                break;
            }
        }
        for _ in 0..4 {
            if x1 - x0 > min_w && col_non_margin_fraction(rgb, page_bg, x1 - 1, y0, y1) < 0.78 {
                x1 -= 1;
            } else {
                break;
            }
        }
    }

    (x0, y0, x1, y1)
}

fn to_box_tightened(
    full_rgb: &RgbImage,
    page_bg: [u8; 3],
    (wu, hu): (usize, usize),
    [x0, y0, x1, y1]: [usize; 4],
) -> Option<BoxN> {
    let (fw, fh) = (full_rgb.width() as usize, full_rgb.height() as usize);
    let fx0 = (x0 * fw) / wu;
    let fy0 = (y0 * fh) / hu;
    let fx1 = ((x1 * fw).div_ceil(wu)).min(fw);
    let fy1 = ((y1 * fh).div_ceil(hu)).min(fh);
    let (tx0, ty0, tx1, ty1) = tighten_edges(full_rgb, page_bg, fx0, fy0, fx1, fy1);
    let b = BoxN {
        x: tx0 as f32 / fw as f32,
        y: ty0 as f32 / fh as f32,
        w: (tx1 - tx0) as f32 / fw as f32,
        h: (ty1 - ty0) as f32 / fh as f32,
    };
    let area = b.w * b.h;
    if b.valid() && b.w >= 0.15 && b.h >= 0.12 && (0.08..0.98).contains(&area) {
        Some(b)
    } else {
        None
    }
}

pub fn auto_crop(img: &DynamicImage) -> BoxN {
    let full_rgb = img.to_rgb8();
    let (fw, fh) = full_rgb.dimensions();
    if fw < 20 || fh < 20 {
        return BoxN::default();
    }
    let page_bg = page_margin_color(&full_rgb);
    let small = img.thumbnail(1200, 1200).to_rgb8();
    let (w, h) = small.dimensions();
    if w < 20 || h < 20 {
        return BoxN::default();
    }
    let wu = w as usize;
    let hu = h as usize;
    let mut mask = vec![false; wu * hu];
    for y in 0..hu {
        for x in 0..wu {
            let p = small.get_pixel(x as u32, y as u32).0;
            mask[y * wu + x] = !is_margin_pixel(p, page_bg);
        }
    }

    // Candidate A: Gutter-separated solid/shaded display block (includes SCADA toolbars,
    // stops cleanly at white gutters before headers, footers, title blocks, and vertical watermarks).
    let candidate_a = (|| -> Option<BoxN> {
        let max_h_gap = (wu / 120).clamp(4, 10);
        let min_row_w = (wu * 28 / 100).max(8);
        let active_rows: Vec<bool> = (0..hu)
            .map(|y| {
                longest_run_bridged(&mask[y * wu..(y + 1) * wu], max_h_gap, min_row_w).is_some()
            })
            .collect();
        let (y0_init, y1_init) = longest_run_bridged(&active_rows, 2, (hu / 6).max(8))?;
        let span_h = (y1_init - y0_init) as f32;
        let col_cov: Vec<f32> = (0..wu)
            .map(|cx| (y0_init..y1_init).filter(|&ry| mask[ry * wu + cx]).count() as f32 / span_h)
            .collect();
        let (x0, x1) = longest_run_f32(&col_cov, 0.35, 2, (wu / 4).max(8))?;
        let span_w = (x1 - x0) as f32;
        let row_cov: Vec<f32> = (0..hu)
            .map(|ry| (x0..x1).filter(|&cx| mask[ry * wu + cx]).count() as f32 / span_w)
            .collect();
        let (y0, y1) = longest_run_f32(&row_cov, 0.35, 2, (hu / 6).max(8))?;
        to_box_tightened(&full_rgb, page_bg, (wu, hu), [x0, y0, x1, y1])
    })();

    // Candidate B: Framed rectangular display (handles white-interior displays with dark borders).
    let candidate_b = (|| -> Option<BoxN> {
        let min_frame_w = (wu * 30 / 100).max(8);
        let min_frame_h = (hu / 6).max(8);
        let runs: Vec<Option<(usize, usize)>> = (0..hu)
            .map(|y| longest_run_bridged(&mask[y * wu..(y + 1) * wu], 2, min_frame_w))
            .collect();
        let tol = (wu / 50).max(8);
        let mut tops: Vec<usize> = Vec::new();
        let mut bots: Vec<usize> = Vec::new();
        let mut y = 0;
        while y < hu {
            if let Some(r0) = runs[y] {
                let band_start = y;
                let mut band_end = y;
                while band_end + 1 < hu {
                    if let Some(rn) = runs[band_end + 1] {
                        if r0.0.abs_diff(rn.0) <= tol && r0.1.abs_diff(rn.1) <= tol {
                            band_end += 1;
                            continue;
                        }
                    }
                    break;
                }
                for t in band_start..=(band_start + 1).min(band_end) {
                    tops.push(t);
                }
                for b in band_end.saturating_sub(1)..=band_end {
                    bots.push(b);
                }
                y = band_end + 1;
            } else {
                y += 1;
            }
        }
        let mut best_frame: Option<(usize, usize, usize, usize, usize)> = None;
        for &ty in tops.iter().take(64) {
            let Some((tx0, tx1)) = runs[ty] else {
                continue;
            };
            for &by in bots.iter().rev().take(64) {
                if by <= ty || by - ty + 1 < min_frame_h {
                    continue;
                }
                let Some((bx0, bx1)) = runs[by] else {
                    continue;
                };
                if tx0.abs_diff(bx0) > tol || tx1.abs_diff(bx1) > tol {
                    continue;
                }
                let x0 = tx0.max(bx0);
                let x1 = tx1.min(bx1);
                if x1 <= x0 || x1 - x0 < (wu / 4).max(8) {
                    continue;
                }
                if x0 <= 1 && ty <= 1 && x1 >= wu - 2 && by >= hu - 2 {
                    continue;
                }
                let span = by - ty + 1;
                let req = span.saturating_sub(4).max(span * 90 / 100);
                let has_edge = |cx: usize| {
                    let col_flags: Vec<bool> = (ty..=by).map(|ry| mask[ry * wu + cx]).collect();
                    longest_run_bridged(&col_flags, 4, req).is_some()
                };
                let left_ok = (x0.saturating_sub(2)..=(x0 + 2).min(wu - 1)).any(has_edge);
                let right_ok = (x1.saturating_sub(3)..=(x1 + 1).min(wu - 1)).any(has_edge);
                if left_ok && right_ok {
                    let area = (x1 - x0) * span;
                    if best_frame.is_none_or(|(_, _, _, _, ba)| area > ba) {
                        best_frame = Some((x0, ty, x1, by + 1, area));
                    }
                }
            }
        }
        let (x0, y0, x1, y1, _) = best_frame?;
        to_box_tightened(&full_rgb, page_bg, (wu, hu), [x0, y0, x1, y1])
    })();

    match (candidate_a, candidate_b) {
        (Some(a), Some(b)) => {
            if a.w * a.h >= b.w * b.h {
                a
            } else {
                b
            }
        }
        (Some(a), None) => a,
        (None, Some(b)) => b,
        (None, None) => BoxN::default(),
    }
}

pub fn trim_margin(img: &DynamicImage, base: BoxN) -> BoxN {
    if !base.valid() {
        return BoxN::default();
    }
    let full_rgb = img.to_rgb8();
    let (fw, fh) = (full_rgb.width() as usize, full_rgb.height() as usize);
    if fw < 20 || fh < 20 {
        return base;
    }
    let page_bg = page_margin_color(&full_rgb);
    let x0 = (base.x * fw as f32).floor().clamp(0., (fw - 1) as f32) as usize;
    let y0 = (base.y * fh as f32).floor().clamp(0., (fh - 1) as f32) as usize;
    let x1 = ((base.x + base.w) * fw as f32)
        .ceil()
        .clamp((x0 + 1) as f32, fw as f32) as usize;
    let y1 = ((base.y + base.h) * fh as f32)
        .ceil()
        .clamp((y0 + 1) as f32, fh as f32) as usize;
    let (tx0, ty0, tx1, ty1) = tighten_edges(&full_rgb, page_bg, x0, y0, x1, y1);
    let refined = BoxN {
        x: tx0 as f32 / fw as f32,
        y: ty0 as f32 / fh as f32,
        w: (tx1 - tx0) as f32 / fw as f32,
        h: (ty1 - ty0) as f32 / fh as f32,
    };
    if refined.valid() && refined.w >= base.w * 0.5 && refined.h >= base.h * 0.5 {
        refined
    } else {
        base
    }
}
fn distance(a: [u8; 3], b: [u8; 3]) -> i32 {
    (0..3)
        .map(|i| (a[i] as i32 - b[i] as i32).abs())
        .max()
        .unwrap()
}

fn suspect_duplicate_unit(region: &crate::model::Region, page: &Page) -> bool {
    if region.manual || region.kind != Kind::Unit {
        return false;
    }
    let reg_local = region.rect.local(page.crop);
    let cy = reg_local.y + reg_local.h * 0.5;
    let cx = reg_local.x + reg_local.w * 0.5;
    let tag_height = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Tag && r.confidence.unwrap_or(0.) >= 0.85)
        .filter_map(|r| {
            let rl = r.rect.local(page.crop);
            let dx = rl.x + rl.w * 0.5 - cx;
            let dy = rl.y + rl.h * 0.5 - cy;
            (dx.abs() <= 0.16 && dy.abs() <= 0.14).then_some((dx * dx + dy * dy, rl.h))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if tag_height.is_some_and(|(_, height)| reg_local.h > height * 2.2) {
        return true;
    }
    let value = page
        .regions
        .iter()
        .filter(|v| {
            let vl = v.rect.local(page.crop);
            let gap = reg_local.x - vl.x - vl.w;
            v.numeric_value()
                && gap >= -0.003
                && gap <= vl.h.max(reg_local.h) * 0.9
                && (vl.y + vl.h * 0.5 - cy).abs() <= vl.h.max(reg_local.h) * 0.75
        })
        .min_by(|a, b| {
            let al = a.rect.local(page.crop);
            let bl = b.rect.local(page.crop);
            (reg_local.x - al.x - al.w).total_cmp(&(reg_local.x - bl.x - bl.w))
        });
    value.is_some_and(|v| {
        let vl = v.rect.local(page.crop);
        page.regions.iter().any(|other| {
            let ol = other.rect.local(page.crop);
            other.kind == Kind::Unit
                && other.text == region.text
                && ol.x >= vl.x + vl.w - 0.001
                && ol.x < reg_local.x - 0.001
                && (ol.y + ol.h * 0.5 - cy).abs() <= vl.h.max(ol.h) * 0.75
        })
    })
}

fn region_is_removable(region: &crate::model::Region, page: &Page, settings: &Settings) -> bool {
    (settings.remove_values && region.authorized_for_removal())
        || (settings.remove_units
            && region.kind == Kind::Unit
            && !suspect_duplicate_unit(region, page))
        || (settings.remove_dynamic_status && region.kind == Kind::Status && region.remove)
}

fn region_is_hard_protected(region: &crate::model::Region, settings: &Settings) -> bool {
    match region.kind {
        Kind::Protect | Kind::Tag => true,
        Kind::Label => region.manual || region.confidence.unwrap_or(1.0) >= 0.50,
        Kind::Unit => false,
        Kind::Status => !(settings.remove_dynamic_status && region.remove),
        Kind::Value => {
            !(settings.remove_values && region.remove)
                && (region.manual || region.confidence.unwrap_or(1.0) >= 0.75)
        }
    }
}

fn is_valve_tag_text(text: &str) -> bool {
    let up = text.trim().to_ascii_uppercase();
    [
        "FV-", "PV-", "PDV-", "TV-", "LV-", "PCV-", "FCV-", "LCV-", "TCV-", "XV-", "SDV-", "BDV-",
        "MOV-", "HCV-",
    ]
    .iter()
    .any(|p| up.starts_with(p))
}

fn is_canvas_valve_percent_unit(
    unit_reg: &crate::model::Region,
    page: &Page,
    img: &RgbImage,
) -> bool {
    if unit_reg.kind != Kind::Unit || unit_reg.text.trim() != "%" {
        return false;
    }
    let (w_u32, h_u32) = img.dimensions();
    if w_u32 == 0 || h_u32 == 0 {
        return false;
    }
    let local = unit_reg.rect.local(page.crop);
    if !local.valid() {
        return false;
    }
    let ux0 = local.x;
    let ucx = local.x + local.w * 0.5;
    let ucy = local.y + local.h * 0.5;
    let has_removed_num = page.regions.iter().any(|v| {
        let vl = v.rect.local(page.crop);
        v.kind == Kind::Value
            && v.authorized_for_removal()
            && v.remove
            && (vl.y + vl.h * 0.5 - ucy).abs() <= local.h.max(vl.h) * 0.75
            && ux0 - (vl.x + vl.w) <= vl.h * 0.9
            && ux0 >= vl.x + vl.w * 0.4
            && local.h <= vl.h * 1.65
            // A second '%' farther right can be a valve actuator misread by OCR.
            // Never jump over the real unit immediately adjacent to the number.
            && !page.regions.iter().any(|other| {
                let ol = other.rect.local(page.crop);
                other.kind == Kind::Unit
                    && ol.x > vl.x + vl.w - 0.001
                    && ol.x < ux0 - 0.001
                    && (ol.y + ol.h * 0.5 - ucy).abs() <= vl.h.max(ol.h) * 0.75
            })
    });
    if !has_removed_num {
        return false;
    }
    let closest_valve_dist = page
        .regions
        .iter()
        .filter(|t| t.kind == Kind::Tag && is_valve_tag_text(&t.text))
        .filter_map(|t| {
            let tl = t.rect.local(page.crop);
            let tcx = tl.x + tl.w * 0.5;
            let tcy = tl.y + tl.h * 0.5;
            let dy = ucy - tcy;
            let dx = (tcx - ucx).abs();
            if dy > 0.0 && dy <= 0.085 && dx <= 0.075 {
                Some((dx * dx + dy * dy).sqrt())
            } else {
                None
            }
        })
        .min_by(|a, b| a.total_cmp(b));
    let Some(valve_dist) = closest_valve_dist else {
        return false;
    };
    let non_valve_closer = page.regions.iter().any(|t| {
        if t.kind != Kind::Tag || is_valve_tag_text(&t.text) {
            return false;
        }
        let tl = t.rect.local(page.crop);
        let tcx = tl.x + tl.w * 0.5;
        let tcy = tl.y + tl.h * 0.5;
        let dy = ucy - tcy;
        let dx = (tcx - ucx).abs();
        let d = (dx * dx + dy * dy).sqrt();
        (-0.008..=0.055).contains(&dy) && dx <= 0.075 && d < valve_dist
    });
    if non_valve_closer {
        return false;
    }
    let has_fo_fc = page.regions.iter().any(|l| {
        let ll = l.rect.local(page.crop);
        matches!(l.text.trim().to_ascii_uppercase().as_str(), "FO" | "FC")
            && ((ll.y + ll.h * 0.5) - ucy).abs() <= local.h * 1.4
            && ((ll.x + ll.w * 0.5) - ucx).abs() <= 0.08
    });
    if has_fo_fc {
        return false;
    }
    // Sample strictly inside the horizontal center band (never vertical padding that hits pill borders):
    // canvas valves sit on gray canvas (~192, med_lum <= 202), NOT inside light controller pills (>= 221).
    let w = w_u32 as usize;
    let (x0, y0, x1, y1) = local.to_pixel_rect(w_u32, h_u32);
    let (x0, y0, x1, y1) = (x0 as usize, y0 as usize, x1 as usize, y1 as usize);
    let bh = (y1 - y0).max(1);
    let band_y0 = (y0 + bh / 4).min(y1.saturating_sub(1));
    let band_y1 = y1.saturating_sub(bh / 4).max(band_y0 + 1);
    let sx0 = x0.saturating_sub(6);
    let sx1 = (x1 + 6).min(w);
    let mut lums = Vec::new();
    for yy in band_y0..band_y1 {
        for xx in sx0..sx1 {
            let p = img.get_pixel(xx as u32, yy as u32).0;
            let lum = luma(p);
            if lum >= 140 {
                lums.push(lum);
            }
        }
    }
    if lums.is_empty() {
        return false;
    }
    lums.sort_unstable();
    let med_lum = lums[lums.len() / 2];
    med_lum <= 202
}

#[cfg(test)]
pub fn clean(original: &DynamicImage, page: &Page, settings: &Settings) -> RgbImage {
    clean_with_geometry(original, page, settings, None).image
}

/// Optional local evidence for diagnosing the exact stage that changes a source pixel.
pub(crate) fn clean_with_trace(
    original: &DynamicImage,
    page: &Page,
    settings: &Settings,
    mut trace: impl FnMut(&str, &RgbImage),
) -> RgbImage {
    clean_with_geometry(original, page, settings, Some(&mut trace)).image
}

type TraceCallback<'a> = Option<&'a mut dyn FnMut(&str, &RgbImage)>;
fn emit_trace(trace: &mut TraceCallback<'_>, stage: &str, image: &RgbImage) {
    if let Some(callback) = trace.as_deref_mut() {
        callback(stage, image);
    }
}

pub(crate) struct Cleaned {
    pub image: RgbImage,
    pub trim: (u32, u32, u32, u32),
    pub rotation: f32,
    pub title_height: u32,
    pub onnx_seg_applied: bool,
}

impl Cleaned {
    pub(crate) fn fitted_title_end(&self, size: (u32, u32)) -> u32 {
        if self.title_height == 0 {
            return 0;
        }
        let scale = (size.0 as f64 / self.image.width() as f64)
            .min(size.1 as f64 / self.image.height() as f64);
        let content_height = (self.image.height() as f64 * scale)
            .round()
            .clamp(1., size.1 as f64) as u32;
        size.1.saturating_sub(content_height) / 2 + (self.title_height as f64 * scale).ceil() as u32
    }
}

pub(crate) fn clean_with_geometry(
    original: &DynamicImage,
    page: &Page,
    settings: &Settings,
    mut trace: TraceCallback<'_>,
) -> Cleaned {
    let mut img = crop(original, page.crop).to_rgb8();
    if img.width() == 0 || img.height() == 0 {
        return Cleaned {
            image: img,
            trim: (0, 0, 0, 0),
            rotation: 0.,
            title_height: 0,
            onnx_seg_applied: false,
        };
    }

    if settings.trim_system_chrome {
        crate::experion_theme::clean_popup_chrome(&mut img, page);
    }

    // The model sees only the detected process canvas; the retained process title
    // stays outside its inference area and keeps its existing comparison geometry.
    let mut seg_layer = segmentation::Layer::prepare(&img, page, settings);
    if let Some(layer) = seg_layer.as_ref().filter(|_| trace.is_some()) {
        emit_trace(
            &mut trace,
            "onnx_seg_mask",
            &layer.map.render_debug_overlay(&img),
        );
    }

    // Pipeline stage [Denoise Bilateral (se ativo)] runs right after crop and BEFORE OCR cleaning
    // so grain is reduced while preserving 1-px pipes, dashed lines (`- - -`), and glyph edges.
    if settings.denoise && settings.denoise_strength > 0 {
        img = denoise_edges_with_strength(&img, settings.denoise_strength);
        if let Some(layer) = seg_layer.as_mut() {
            layer.set_cleanup_source(&img);
        }
    }

    let canvas_valve_pct: Vec<bool> = page
        .regions
        .iter()
        .map(|r| {
            settings.remove_values
                && settings.remove_dynamic_status
                && is_canvas_valve_percent_unit(r, page, &img)
        })
        .collect();

    // Build hard-protected rectangles (Protect, Tag, Label, unselected Value/Status)
    // separately from soft Unit boxes so touching `0%` can erase `0` cleanly up to the `%` boundary.
    let hard_protected_boxes: Vec<BoxN> = page
        .regions
        .iter()
        .filter(|r| {
            if !region_is_hard_protected(r, settings) {
                return false;
            }
            if r.kind == Kind::Value && !r.manual && settings.remove_values {
                let overlapped_by_removable = page.regions.iter().any(|o| {
                    o.kind == Kind::Value
                        && o.authorized_for_removal()
                        && (r.rect.contains_center(o.rect) || r.rect.iou(o.rect) >= 0.05)
                });
                if overlapped_by_removable {
                    return false;
                }
            }
            true
        })
        .map(|r| r.rect.local(page.crop))
        .collect();
    // Single/2-char OCR tokens on pill alarm triangles (`V`, `A`, `D`, `∇`) must not block
    // `remove_in_pill_alarm_icons` from cleaning saturated alarm triangles; neutral `[D]`/`[M]`
    // badges stay untouched because triangle removal requires saturated pixels (`sat >= 32`).
    let pill_hard_protected_boxes: Vec<BoxN> = page
        .regions
        .iter()
        .filter(|r| {
            region_is_hard_protected(r, settings)
                && !(r.kind == Kind::Label && r.text.trim().chars().count() <= 2)
        })
        .map(|r| r.rect.local(page.crop))
        .collect();
    let soft_unit_boxes: Vec<BoxN> = page
        .regions
        .iter()
        .enumerate()
        .filter(|(idx, r)| {
            r.kind == Kind::Unit
                && (!settings.remove_units || suspect_duplicate_unit(r, page))
                && !canvas_valve_pct[*idx]
        })
        .map(|(_, r)| r.rect.local(page.crop))
        .collect();

    // Step 1: Pixel-accurate ink removal and local indicator background infill
    // BEFORE colored border cleanup, monochrome conversion, or global background transfer.
    for (idx, region) in page.regions.iter().enumerate() {
        let remove_this = region_is_removable(region, page, settings) || canvas_valve_pct[idx];
        if !remove_this {
            continue;
        }
        let target = if region.kind == Kind::Unit || region.kind == Kind::Status {
            region.rect.clipped_local(page.crop)
        } else {
            region.effective_numeric_rect().clipped_local(page.crop)
        };
        let Some(target) = target else {
            continue;
        };
        remove_ink_with_protection(
            &mut img,
            target,
            &hard_protected_boxes,
            &soft_unit_boxes,
            seg_layer.as_ref(),
        );
        if region.kind == Kind::Status {
            clean_status_badge_box(
                &mut img,
                target,
                &region.text,
                &hard_protected_boxes,
                &soft_unit_boxes,
                seg_layer.as_ref(),
            );
        }
        if settings.remove_values
            && settings.remove_dynamic_status
            && region.kind == Kind::Value
            && region.authorized_for_removal()
        {
            let before_alarm = seg_layer
                .as_ref()
                .map(|layer| layer.snapshot(&img, Some(target)));
            remove_in_pill_alarm_icons(
                &mut img,
                target,
                &pill_hard_protected_boxes,
                &soft_unit_boxes,
            );
            if let (Some(layer), Some(before)) = (seg_layer.as_mut(), before_alarm) {
                layer.confirm_snapshot(before, &img);
            }
        }
    }

    emit_trace(&mut trace, "numeric-masks", &img);
    let before_dynamic = seg_layer.as_ref().map(|layer| layer.snapshot(&img, None));
    if settings.remove_colored_borders {
        crate::experion_theme::remove_colored_borders(&mut img, page, settings);
    }

    emit_trace(&mut trace, "colored-borders", &img);
    if settings.remove_dynamic_status {
        crate::experion_theme::remove_warning_triangles(&mut img, page);
        crate::experion_theme::neutralize_red_active_states(&mut img, page);
        crate::experion_theme::clean_vessel_level_gauges(&mut img, page);
    }

    emit_trace(&mut trace, "dynamic-status", &img);
    if let (Some(layer), Some(before)) = (seg_layer.as_mut(), before_dynamic) {
        layer.confirm_snapshot(before, &img);
    }
    if settings.remove_values || settings.remove_dynamic_status {
        let before_faceplates = seg_layer.as_ref().map(|layer| layer.snapshot(&img, None));
        clean_faceplate_residuals(
            &mut img,
            page,
            settings,
            &hard_protected_boxes,
            &soft_unit_boxes,
            &canvas_valve_pct,
            seg_layer.as_ref(),
        );
        // Pipeline stage [Area Filter]: remove orphan specks (< 12 px) via connected-component
        // labelling around newly-cleaned OCR regions while preserving dashed lines & borders.
        emit_trace(&mut trace, "faceplate-residuals", &img);
        apply_area_filter(
            &mut img,
            page,
            settings,
            &hard_protected_boxes,
            &soft_unit_boxes,
            &canvas_valve_pct,
        );
        if let (Some(layer), Some(before)) = (seg_layer.as_mut(), before_faceplates) {
            layer.confirm_snapshot(before, &img);
        }
    }

    emit_trace(&mut trace, "area-filter", &img);
    let before_controls = seg_layer.as_ref().map(|layer| layer.snapshot(&img, None));
    if settings.clean_experion_controls {
        crate::experion_theme::clean_experion_top_right_controls(
            &mut img,
            page,
            &settings.interactive_controls,
        );
    }

    if settings.remove_alerts_and_levels {
        crate::experion_theme::remove_alerts_and_level_fills(&mut img, page, settings);
    }

    if let (Some(layer), Some(before)) = (seg_layer.as_mut(), before_controls) {
        layer.confirm_snapshot(before, &img);
    }

    if let Some(layer) = &seg_layer {
        layer.apply(&mut img, page, settings);
        emit_trace(&mut trace, "onnx_seg_cleanup", &img);
    }

    // Step 2: Experion ISA-101 monochrome palette conversion or optional global background transfer.
    if settings.experion_monochrome {
        crate::experion_theme::apply_experion_monochrome(&mut img, page, settings);
    }
    let old = dominant(&img);
    let eff_bg = if settings.experion_monochrome {
        old
    } else {
        settings.background.unwrap_or(old)
    };
    if !settings.experion_monochrome && settings.background.is_some() {
        let user_protect: Vec<BoxN> = page
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Protect)
            .map(|r| r.rect.local(page.crop))
            .collect();
        let (pw, ph) = (img.width() as usize, img.height() as usize);
        let old_lum = luma(old).max(1) as f32;
        let bg_lum = luma(eff_bg);
        let neutral =
            |color: [u8; 3]| color.iter().max().unwrap() - color.iter().min().unwrap() <= 10;
        for (idx, p) in img.pixels_mut().enumerate() {
            if !user_protect.is_empty() && pw > 0 && ph > 0 {
                let nx = (idx % pw) as f32 / pw as f32;
                let ny = (idx / pw) as f32 / ph as f32;
                if user_protect.iter().any(|b| b.contains(nx, ny)) {
                    continue;
                }
            }
            if neutral(old) && neutral(p.0) && old[0] > 100 {
                let p_lum = luma(p.0);
                if p_lum <= luma(old) {
                    let ink = (1. - p_lum as f32 / old_lum).clamp(0., 1.);
                    let foreground = if settings.contrast && bg_lum < 100 {
                        235.
                    } else {
                        0.
                    };
                    for c in 0..3 {
                        p[c] = (eff_bg[c] as f32 + (foreground - eff_bg[c] as f32) * ink)
                            .round()
                            .clamp(0., 255.) as u8;
                    }
                } else {
                    // Preserve bright faceplates (#DDDDDD / #FFFFFF) above canvas without negative ink.
                    let t = ((p_lum - luma(old)) as f32
                        / 255u8.saturating_sub(luma(old)).max(1) as f32)
                        .clamp(0., 1.);
                    let bright_cap = if settings.contrast && bg_lum < 100 {
                        (eff_bg[0].max(eff_bg[1]).max(eff_bg[2]) as f32 + 42.0).min(110.0)
                    } else {
                        255.0
                    };
                    for c in 0..3 {
                        p[c] = (eff_bg[c] as f32 + (bright_cap - eff_bg[c] as f32) * t)
                            .round()
                            .clamp(0., 255.) as u8;
                    }
                }
            } else if distance(p.0, old) <= 2 {
                *p = Rgb(eff_bg);
            }
        }
    }

    let rotation = if settings.deskew && page.angle.abs() > 0.05 {
        -page.angle
    } else {
        0.
    };
    if rotation != 0. {
        img = rotate(&img, rotation, eff_bg);
    }
    let mut trim = if settings.trim_system_chrome {
        crate::experion_theme::station_chrome_bounds(&img)
    } else {
        (0, 0, img.width(), img.height())
    };
    let canvas_top = trim.1;
    if trim.1 > 0 {
        // A process title is part of the display, not Experion navigation chrome.
        // Prefer the largest text line above the detected process canvas.
        let (fw, fh) = (img.width() as f32, img.height() as f32);
        let theta = rotation.to_radians();
        let (sin_t, cos_t) = (theta.sin(), theta.cos());
        let post_rot_y = |r: BoxN| -> f32 {
            if rotation == 0. {
                r.y
            } else {
                let dx = (r.x + r.w * 0.5 - 0.5) * fw;
                let dy = (r.y + r.h * 0.5 - 0.5) * fh;
                let cy_rot = 0.5 + (dx * sin_t + dy * cos_t) / fh;
                (cy_rot - r.h * 0.5).clamp(0., 1.)
            }
        };
        let title = page
            .regions
            .iter()
            .filter_map(|region| {
                let r = region.rect.local(page.crop);
                let ry = post_rot_y(r);
                let center_x = r.x + r.w * 0.5;
                (matches!(region.kind, Kind::Label | Kind::Tag)
                    && region.confidence.unwrap_or(1.) >= 0.5
                    && region.text.chars().filter(|c| c.is_alphabetic()).count() >= 4
                    && r.w >= 0.10
                    && (0.10..=0.90).contains(&center_x)
                    && ry >= 0.
                    && (ry * fh) < trim.1 as f32
                    && r.h * fh >= 12.)
                    .then_some((r, ry))
            })
            .max_by(|a, b| a.0.h.total_cmp(&b.0.h));
        if let Some((title, ry)) = title {
            let old_bottom = trim.1 + trim.3;
            let title_top = ((ry - title.h * 0.25).max(0.) * fh).floor() as u32;
            trim.1 = trim.1.min(title_top);
            trim.3 = old_bottom - trim.1;
        }
    }
    let (x, y, w, h) = trim;
    if trim != (0, 0, img.width(), img.height()) {
        img = imageops::crop_imm(&img, x, y, w, h).to_image();
    }
    Cleaned {
        image: img,
        trim,
        rotation,
        title_height: canvas_top.saturating_sub(trim.1),
        onnx_seg_applied: seg_layer.is_some(),
    }
}

fn color_dist(a: [u8; 3], b: [u8; 3]) -> f32 {
    let dr = a[0] as f32 - b[0] as f32;
    let dg = a[1] as f32 - b[1] as f32;
    let db = a[2] as f32 - b[2] as f32;
    (dr * dr + dg * dg + db * db).sqrt()
}

fn color_dist_f(a: [u8; 3], b: [f32; 3]) -> f32 {
    let dr = a[0] as f32 - b[0];
    let dg = a[1] as f32 - b[1];
    let db = a[2] as f32 - b[2];
    (dr * dr + dg * dg + db * db).sqrt()
}

#[derive(Clone, Copy)]
struct BgPlane {
    cx: f32,
    cy: f32,
    mean: [f32; 3],
    gx: [f32; 3],
    gy: [f32; 3],
}

impl BgPlane {
    fn eval(self, x: f32, y: f32) -> [f32; 3] {
        let dx = x - self.cx;
        let dy = y - self.cy;
        [
            (self.mean[0] + self.gx[0] * dx + self.gy[0] * dy).clamp(0., 255.),
            (self.mean[1] + self.gx[1] * dx + self.gy[1] * dy).clamp(0., 255.),
            (self.mean[2] + self.gx[2] * dx + self.gy[2] * dy).clamp(0., 255.),
        ]
    }
    fn eval_u8(self, x: u32, y: u32) -> [u8; 3] {
        let f = self.eval(x as f32, y as f32);
        [f[0].round() as u8, f[1].round() as u8, f[2].round() as u8]
    }
}

fn fit_plane(samples: &[(f32, f32, [u8; 3])], fallback: [u8; 3]) -> BgPlane {
    if samples.len() < 6 {
        return BgPlane {
            cx: 0.,
            cy: 0.,
            mean: fallback.map(|c| c as f32),
            gx: [0.; 3],
            gy: [0.; 3],
        };
    }
    let n = samples.len() as f64;
    let cx = samples.iter().map(|s| s.0 as f64).sum::<f64>() / n;
    let cy = samples.iter().map(|s| s.1 as f64).sum::<f64>() / n;
    let mut sxx = 0.0_f64;
    let mut syy = 0.0_f64;
    let mut sxy = 0.0_f64;
    let mut mean = [0.0_f64; 3];
    for &(x, y, rgb) in samples {
        let dx = x as f64 - cx;
        let dy = y as f64 - cy;
        sxx += dx * dx;
        syy += dy * dy;
        sxy += dx * dy;
        for c in 0..3 {
            mean[c] += rgb[c] as f64;
        }
    }
    for m in &mut mean {
        *m /= n;
    }
    let det = sxx * syy - sxy * sxy;
    let mut gx = [0.0_f32; 3];
    let mut gy = [0.0_f32; 3];
    if det.abs() > 1e-3 {
        for c in 0..3 {
            let mut sxz = 0.0_f64;
            let mut syz = 0.0_f64;
            for &(x, y, rgb) in samples {
                let dx = x as f64 - cx;
                let dy = y as f64 - cy;
                let dz = rgb[c] as f64 - mean[c];
                sxz += dx * dz;
                syz += dy * dz;
            }
            gx[c] = ((sxz * syy - syz * sxy) / det).clamp(-6.0, 6.0) as f32;
            gy[c] = ((sxx * syz - sxy * sxz) / det).clamp(-6.0, 6.0) as f32;
        }
    }
    BgPlane {
        cx: cx as f32,
        cy: cy as f32,
        mean: mean.map(|v| v as f32),
        gx,
        gy,
    }
}

fn estimate_local_bg_plane(
    img: &RgbImage,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    protected_boxes: &[BoxN],
) -> (BgPlane, f32) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let rx0 = x0.min(w.saturating_sub(1));
    let ry0 = y0.min(h.saturating_sub(1));
    let rx1 = x1.min(w).max(rx0 + 1);
    let ry1 = y1.min(h).max(ry0 + 1);

    // Build 5-bit quantized histogram to find dominant local background color cluster.
    let mut bins = vec![0u32; 32768];
    let mut all_samples = Vec::new();
    for y in ry0..ry1 {
        for x in rx0..rx1 {
            let nx = (x as f32 + 0.5) / w as f32;
            let ny = (y as f32 + 0.5) / h as f32;
            if protected_boxes.iter().any(|b| b.contains(nx, ny)) {
                continue;
            }
            let p = img.get_pixel(x as u32, y as u32).0;
            let key =
                ((p[0] as usize >> 3) << 10) | ((p[1] as usize >> 3) << 5) | (p[2] as usize >> 3);
            bins[key] += 1;
            all_samples.push((x as f32, y as f32, p));
        }
    }
    if all_samples.is_empty() {
        let p = img.get_pixel(rx0 as u32, ry0 as u32).0;
        return (
            BgPlane {
                cx: x0 as f32,
                cy: y0 as f32,
                mean: p.map(|v| v as f32),
                gx: [0.; 3],
                gy: [0.; 3],
            },
            4.0,
        );
    }
    let best_bin = bins
        .iter()
        .enumerate()
        .max_by_key(|(_, &c)| c)
        .map(|(i, _)| i)
        .unwrap_or(0);
    let mut mode_sums = [0u64; 3];
    let mut mode_cnt = 0u64;
    for &(_, _, p) in &all_samples {
        let key = ((p[0] as usize >> 3) << 10) | ((p[1] as usize >> 3) << 5) | (p[2] as usize >> 3);
        if key == best_bin {
            for c in 0..3 {
                mode_sums[c] += p[c] as u64;
            }
            mode_cnt += 1;
        }
    }
    let mode_rgb = if mode_cnt > 0 {
        mode_sums.map(|s| ((s + mode_cnt / 2) / mode_cnt) as u8)
    } else {
        [217, 217, 217]
    };

    // Two-pass robust inlier plane fit to model smooth gradients across the indicator box.
    let pass1_inliers: Vec<_> = all_samples
        .iter()
        .copied()
        .filter(|&(_, _, p)| color_dist(p, mode_rgb) <= 34.0)
        .collect();
    let plane1 = fit_plane(&pass1_inliers, mode_rgb);
    let pass2_inliers: Vec<_> = all_samples
        .iter()
        .copied()
        .filter(|&(x, y, p)| color_dist_f(p, plane1.eval(x, y)) <= 22.0)
        .collect();
    let plane2 = if pass2_inliers.len() >= 12 {
        fit_plane(&pass2_inliers, mode_rgb)
    } else {
        plane1
    };

    let active = if pass2_inliers.len() >= 6 {
        &pass2_inliers
    } else {
        &pass1_inliers
    };
    let noise_sigma = if active.is_empty() {
        4.0
    } else {
        let sq: f32 = active
            .iter()
            .map(|&(x, y, p)| {
                let d = color_dist_f(p, plane2.eval(x, y));
                d * d
            })
            .sum();
        (sq / active.len() as f32).sqrt().clamp(2.0, 12.0)
    };
    (plane2, noise_sigma)
}

fn mark_long_lines(
    img: &RgbImage,
    bg_plane: BgPlane,
    ink_thresh: f32,
    (sx0, sy0, sx1, sy1): (usize, usize, usize, usize),
    (core_w, core_h): (usize, usize),
) -> Vec<bool> {
    let sw = sx1 - sx0;
    let sh = sy1 - sy0;
    let mut line_protected = vec![false; sw * sh];
    let (w, h) = (img.width() as usize, img.height() as usize);

    let is_line_stroke = |x: usize, y: usize| -> bool {
        let p = img.get_pixel(x as u32, y as u32).0;
        let d_bg = color_dist_f(p, bg_plane.eval(x as f32, y as f32));
        if d_bg >= ink_thresh * 0.72 {
            return true;
        }
        // Also detect borders along color transitions where bg differs on the other side.
        let left = img.get_pixel(x.saturating_sub(2) as u32, y as u32).0;
        let right = img.get_pixel((x + 2).min(w - 1) as u32, y as u32).0;
        let up = img.get_pixel(x as u32, y.saturating_sub(2) as u32).0;
        let down = img.get_pixel(x as u32, (y + 2).min(h - 1) as u32).0;
        (color_dist(p, up) >= 24.0 && color_dist(p, down) >= 24.0)
            || (color_dist(p, left) >= 24.0 && color_dist(p, right) >= 24.0)
    };

    // Extended scan margins to see long indicator frames and process pipes continuing past the number.
    let ext_x0 = sx0.saturating_sub(core_w.max(core_h * 3));
    let ext_x1 = (sx1 + core_w.max(core_h * 3)).min(w);
    let min_hline = (core_w + (core_h * 3 / 4).max(4))
        .max(core_h * 2 + 6)
        .max(20);

    for y in sy0..sy1 {
        let mut x = ext_x0;
        while x < ext_x1 {
            if !is_line_stroke(x, y) {
                x += 1;
                continue;
            }
            let r0 = x;
            let mut r1 = x + 1;
            let mut gap = 0usize;
            let mut j = x + 1;
            while j < ext_x1 {
                if is_line_stroke(j, y) {
                    r1 = j + 1;
                    gap = 0;
                } else {
                    gap += 1;
                    if gap > 1 {
                        break;
                    }
                }
                j += 1;
            }
            if r1 - r0 >= min_hline {
                // Verify thin line profile (<= 4 rows thick on median columns inside search box).
                let c0 = r0.max(sx0);
                let c1 = r1.min(sx1);
                let mut thin_cols = 0usize;
                let mut total_cols = 0usize;
                for cx in c0..c1 {
                    total_cols += 1;
                    let p_ref = img.get_pixel(cx as u32, y as u32).0;
                    let mut span = 1usize;
                    for dy in 1..=4 {
                        if y >= dy
                            && is_line_stroke(cx, y - dy)
                            && color_dist(p_ref, img.get_pixel(cx as u32, (y - dy) as u32).0)
                                <= 28.0
                        {
                            span += 1;
                        } else {
                            break;
                        }
                    }
                    for dy in 1..=4 {
                        if y + dy < h
                            && is_line_stroke(cx, y + dy)
                            && color_dist(p_ref, img.get_pixel(cx as u32, (y + dy) as u32).0)
                                <= 28.0
                        {
                            span += 1;
                        } else {
                            break;
                        }
                    }
                    if span <= 4 {
                        thin_cols += 1;
                    }
                }
                if total_cols > 0 && thin_cols * 4 >= total_cols * 3 {
                    for cx in c0..c1 {
                        line_protected[(y - sy0) * sw + (cx - sx0)] = true;
                    }
                }
            }
            x = j;
        }
    }

    let ext_y0 = sy0.saturating_sub((core_h * 2).max(16));
    let ext_y1 = (sy1 + (core_h * 2).max(16)).min(h);
    let min_vline = ((core_h as f32 * 1.45).round() as usize).max(18);
    // A one-row gap between a heading and its value must not join their glyphs into a
    // protected "pipe". Sample actual ink here, not color transitions across that gap.
    let vertical_ink = |x: usize, y: usize| {
        color_dist_f(
            img.get_pixel(x as u32, y as u32).0,
            bg_plane.eval(x as f32, y as f32),
        ) >= ink_thresh * 0.72
    };

    for x in sx0..sx1 {
        let mut y = ext_y0;
        while y < ext_y1 {
            if !vertical_ink(x, y) {
                y += 1;
                continue;
            }
            let r0 = y;
            let mut r1 = y + 1;
            let mut gap = 0usize;
            let mut j = y + 1;
            while j < ext_y1 {
                if vertical_ink(x, j) {
                    r1 = j + 1;
                    gap = 0;
                } else {
                    gap += 1;
                    if gap > 0 {
                        break;
                    }
                }
                j += 1;
            }
            if r1 - r0 >= min_vline {
                let c0 = r0.max(sy0);
                let c1 = r1.min(sy1);
                let mut thin_rows = 0usize;
                let mut total_rows = 0usize;
                for cy in c0..c1 {
                    total_rows += 1;
                    let p_ref = img.get_pixel(x as u32, cy as u32).0;
                    let mut span = 1usize;
                    for dx in 1..=4 {
                        if x >= dx
                            && is_line_stroke(x - dx, cy)
                            && color_dist(p_ref, img.get_pixel((x - dx) as u32, cy as u32).0)
                                <= 28.0
                        {
                            span += 1;
                        } else {
                            break;
                        }
                    }
                    for dx in 1..=4 {
                        if x + dx < w
                            && is_line_stroke(x + dx, cy)
                            && color_dist(p_ref, img.get_pixel((x + dx) as u32, cy as u32).0)
                                <= 28.0
                        {
                            span += 1;
                        } else {
                            break;
                        }
                    }
                    if span <= 4 {
                        thin_rows += 1;
                    }
                }
                if total_rows > 0 && thin_rows * 4 >= total_rows * 3 {
                    for cy in c0..c1 {
                        line_protected[(cy - sy0) * sw + (x - sx0)] = true;
                    }
                }
            }
            y = j;
        }
    }

    line_protected
}

fn remove_ink_with_protection(
    img: &mut RgbImage,
    local_rect: BoxN,
    hard_protected_boxes: &[BoxN],
    soft_unit_boxes: &[BoxN],
    seg: Option<&segmentation::Layer>,
) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w == 0 || h == 0 || !local_rect.valid() {
        return;
    }

    let cx0 = (local_rect.x * w as f32).floor().clamp(0., (w - 1) as f32) as usize;
    let cy0 = (local_rect.y * h as f32).floor().clamp(0., (h - 1) as f32) as usize;
    let cx1 = ((local_rect.x + local_rect.w) * w as f32)
        .ceil()
        .clamp((cx0 + 1) as f32, w as f32) as usize;
    let cy1 = ((local_rect.y + local_rect.h) * h as f32)
        .ceil()
        .clamp((cy0 + 1) as f32, h as f32) as usize;

    let core_w = (cx1 - cx0).max(1);
    let core_h = (cy1 - cy0).max(1);

    // Height-proportional padding recovers clipped boundary digits without crossing into adjacent units/tags.
    let pad_x = ((core_h as f32) * 0.35).round().clamp(3.0, 16.0) as usize;
    let pad_y = ((core_h as f32) * 0.22).round().clamp(2.0, 10.0) as usize;

    let sx0 = cx0.saturating_sub(pad_x);
    let sy0 = cy0.saturating_sub(pad_y);
    let sx1 = (cx1 + pad_x).min(w);
    let sy1 = (cy1 + pad_y).min(h);

    if sx1 <= sx0 || sy1 <= sy0 {
        return;
    }

    let sw = sx1 - sx0;
    let sh = sy1 - sy0;

    // Estimate initial background strictly inside the vertical middle band of the glyph core
    // so outer SCADA canvas above/below oversized OCR boxes never outweighs pill interiors.
    let init_x0 = cx0.saturating_sub(2).max(sx0);
    let init_x1 = (cx1 + 2).min(sx1);
    let init_y0 = if core_h >= 12 {
        (cy0 + core_h / 4).min(cy1.saturating_sub(1))
    } else {
        cy0
    };
    let init_y1 = if core_h >= 12 {
        cy1.saturating_sub(core_h / 4).max(init_y0 + 1)
    } else {
        cy1
    };
    let all_init_prot: Vec<BoxN> = hard_protected_boxes
        .iter()
        .chain(soft_unit_boxes.iter())
        .copied()
        .collect();
    let (init_bg_plane, init_noise_sigma) = if (init_x1 - init_x0) * (init_y1 - init_y0) >= 16 {
        estimate_local_bg_plane(img, init_x0, init_y0, init_x1, init_y1, &all_init_prot)
    } else {
        estimate_local_bg_plane(img, sx0, sy0, sx1, sy1, &all_init_prot)
    };
    let init_ink_thresh = (init_noise_sigma * 3.5).clamp(22.0, 48.0);

    let mut line_protected = mark_long_lines(
        img,
        init_bg_plane,
        init_ink_thresh,
        (sx0, sy0, sx1, sy1),
        (core_w, core_h),
    );

    // Seal the indicator interior chamber at detected horizontal/vertical frame lines so outer canvas pixels
    // cannot contaminate either background fitting or Laplace reconstruction.
    let lcx0 = (cx0 - sx0).min(sw.saturating_sub(1));
    let lcy0 = (cy0 - sy0).min(sh.saturating_sub(1));
    let lcx1 = (cx1 - sx0).min(sw).max(lcx0 + 1);
    let lcy1 = (cy1 - sy0).min(sh).max(lcy0 + 1);
    let mid_lx = (lcx0 + lcx1) / 2;
    let mid_ly = (lcy0 + lcy1) / 2;

    let h_wall_req = ((sw * 55) / 100).max(14);
    let mut ch_y0 = 0usize;
    for ly in (0..mid_ly).rev() {
        let wall_px = (0..sw).filter(|&lx| line_protected[ly * sw + lx]).count();
        if wall_px >= h_wall_req {
            ch_y0 = (ly + 1).min(mid_ly);
            break;
        }
    }
    let mut ch_y1 = sh;
    for ly in (mid_ly + 1)..sh {
        let wall_px = (0..sw).filter(|&lx| line_protected[ly * sw + lx]).count();
        if wall_px >= h_wall_req {
            ch_y1 = ly.max(mid_ly + 1);
            break;
        }
    }

    // Inside a horizontally sealed SCADA indicator pill, external dashed signal lines touching
    // the top/bottom pill border must not protect interior digit strokes (`0` in `0.0`).
    if ch_y0 > 0 && ch_y1 < sh && ch_y1 > ch_y0 + 4 {
        let ch_h = ch_y1 - ch_y0;
        let orig_lp = line_protected.clone();
        for lx in lcx0..lcx1 {
            let v_count = (ch_y0..ch_y1).filter(|&ly| orig_lp[ly * sw + lx]).count();
            if v_count > 0 && v_count * 100 < ch_h * 85 {
                for ly in ch_y0..ch_y1 {
                    if orig_lp[ly * sw + lx] {
                        let has_horiz_nbr = (lx > 0 && orig_lp[ly * sw + (lx - 1)])
                            || (lx + 1 < sw && orig_lp[ly * sw + (lx + 1)]);
                        if !has_horiz_nbr {
                            line_protected[ly * sw + lx] = false;
                        }
                    }
                }
            }
        }
    }

    let v_span_y0 = lcy0.max(ch_y0).min(mid_ly);
    let v_span_y1 = lcy1.min(ch_y1).max(v_span_y0 + 1);
    let v_wall_req = ((v_span_y1 - v_span_y0) / 2).max(3);
    let mut ch_x0 = 0usize;
    for lx in (0..mid_lx).rev() {
        let wall_px = (v_span_y0..v_span_y1)
            .filter(|&ly| line_protected[ly * sw + lx])
            .count();
        if wall_px >= v_wall_req {
            ch_x0 = (lx + 1).min(mid_lx);
            break;
        }
    }
    let mut ch_x1 = sw;
    for lx in (mid_lx + 1)..sw {
        let wall_px = (v_span_y0..v_span_y1)
            .filter(|&ly| line_protected[ly * sw + lx])
            .count();
        if wall_px >= v_wall_req {
            ch_x1 = lx.max(mid_lx + 1);
            break;
        }
    }

    if ch_y0 > 0 && ch_y1 < sh && ch_x1 > ch_x0 + 4 {
        let ch_w = ch_x1 - ch_x0;
        let orig_lp_h = line_protected.clone();
        for ly in lcy0..lcy1 {
            let h_count = (ch_x0..ch_x1).filter(|&lx| orig_lp_h[ly * sw + lx]).count();
            if h_count > 0 && h_count * 100 < ch_w * 60 {
                for lx in lcx0..lcx1 {
                    if orig_lp_h[ly * sw + lx] {
                        let has_vert_nbr = (ly > 0 && orig_lp_h[(ly - 1) * sw + lx])
                            || (ly + 1 < sh && orig_lp_h[(ly + 1) * sw + lx]);
                        if !has_vert_nbr {
                            line_protected[ly * sw + lx] = false;
                        }
                    }
                }
            }
        }
    }

    // Mark pixels outside the sealed indicator chamber in `line_protected` (NOT `protected_mask`)
    // so outer borders/canvas are untouchable without causing adjacent digits to be skipped.
    for ly in 0..sh {
        for lx in 0..sw {
            if lx < ch_x0 || lx >= ch_x1 || ly < ch_y0 || ly >= ch_y1 {
                line_protected[ly * sw + lx] = true;
            }
        }
    }

    // Only apply protected_boxes that live inside the same sealed chamber, and trim adjacent-row
    // boxes whose vertical OCR padding grazes the edge of our indicator text line.
    let filter_chamber = |boxes: &[BoxN]| -> Vec<BoxN> {
        boxes
            .iter()
            .copied()
            .filter_map(|mut pb| {
                let pb_y0 = pb.y * h as f32;
                let pb_y1 = (pb.y + pb.h) * h as f32;
                let pb_cx = (pb.x + pb.w * 0.5) * w as f32;
                let pb_cy = (pb_y0 + pb_y1) * 0.5;
                let across_wall = (ch_y0 > 0 && pb_cy < (sy0 + ch_y0) as f32)
                    || (ch_y1 < sh && pb_cy >= (sy0 + ch_y1) as f32)
                    || (ch_x0 > 0 && pb_cx < (sx0 + ch_x0) as f32)
                    || (ch_x1 < sw && pb_cx >= (sx0 + ch_x1) as f32);
                if across_wall {
                    return None;
                }
                let pb_h = (pb_y1 - pb_y0).max(1.0);
                let overlap_y = (pb_y1.min(cy1 as f32) - pb_y0.max(cy0 as f32)).max(0.0);
                let min_h = (core_h as f32).min(pb_h);
                if pb_cy >= cy1 as f32 && overlap_y < min_h * 0.45 {
                    let ny0 = cy1 as f32 / h as f32;
                    let ny1 = pb.y + pb.h;
                    if ny1 <= ny0 {
                        return None;
                    }
                    pb.y = ny0;
                    pb.h = ny1 - ny0;
                } else if pb_cy < cy0 as f32 && overlap_y < min_h * 0.45 {
                    let ny1 = cy0 as f32 / h as f32;
                    if ny1 <= pb.y {
                        return None;
                    }
                    pb.h = ny1 - pb.y;
                }
                Some(pb)
            })
            .collect()
    };
    let chamber_hard = filter_chamber(hard_protected_boxes);
    let chamber_soft = filter_chamber(soft_unit_boxes);
    let chamber_all: Vec<BoxN> = chamber_hard
        .iter()
        .chain(chamber_soft.iter())
        .copied()
        .collect();

    let mut hard_mask = vec![false; sw * sh];
    let mut soft_mask = vec![false; sw * sh];
    for ly in 0..sh {
        let py = (sy0 + ly) as f32 + 0.5;
        let ny = py / h as f32;
        for lx in 0..sw {
            let px = (sx0 + lx) as f32 + 0.5;
            let nx = px / w as f32;
            if chamber_hard.iter().any(|b| b.contains(nx, ny))
                || seg.is_some_and(|layer| layer.protects(sx0 + lx, sy0 + ly))
            {
                hard_mask[ly * sw + lx] = true;
            }
            if chamber_soft.iter().any(|b| b.contains(nx, ny)) {
                soft_mask[ly * sw + lx] = true;
            }
        }
    }

    // Fit final local background strictly inside the indicator chamber (clipped vertically to core unless no borders exist).
    let fit_x0 = (sx0 + ch_x0).max(cx0.saturating_sub(3));
    let fit_x1 = (sx0 + ch_x1).min(cx1 + 3);
    let fit_y0 = cy0.max(sy0 + ch_y0);
    let fit_y1 = cy1.min(sy0 + ch_y1);
    let (bg_plane, noise_sigma) =
        if fit_x1 > fit_x0 && fit_y1 > fit_y0 && (fit_x1 - fit_x0) * (fit_y1 - fit_y0) >= 16 {
            estimate_local_bg_plane(img, fit_x0, fit_y0, fit_x1, fit_y1, &chamber_all)
        } else {
            (init_bg_plane, init_noise_sigma)
        };
    let ink_thresh = (noise_sigma * 3.5).clamp(22.0, 48.0);
    let aa_thresh = (ink_thresh * 0.40).clamp(9.0, 20.0);

    let mut delta_grid = vec![0.0_f32; sw * sh];
    let mut cand = vec![false; sw * sh];
    for ly in 0..sh {
        for lx in 0..sw {
            let idx = ly * sw + lx;
            let p = img.get_pixel((sx0 + lx) as u32, (sy0 + ly) as u32).0;
            let d = color_dist_f(p, bg_plane.eval((sx0 + lx) as f32, (sy0 + ly) as f32));
            delta_grid[idx] = d;
        }
    }

    // Seed from character ink, not from the lower-contrast transition between a bright
    // readout and the surrounding gray canvas. Otherwise an oversized OCR box becomes
    // an opaque rectangular patch. AA is recovered locally from these seeds below.
    let mut peak = ink_thresh;
    for gy in cy0..cy1 {
        for gx in cx0..cx1 {
            let i = (gy - sy0) * sw + gx - sx0;
            if !hard_mask[i] && !soft_mask[i] && !line_protected[i] {
                peak = peak.max(delta_grid[i]);
            }
        }
    }
    let seed_thresh = (peak * 0.45).max(ink_thresh);
    for i in 0..cand.len() {
        cand[i] =
            delta_grid[i] >= seed_thresh && !line_protected[i] && !hard_mask[i] && !soft_mask[i];
    }

    // Extract 8-connected components of high-contrast candidate ink pixels.
    #[derive(Clone)]
    struct Comp {
        min_x: usize,
        min_y: usize,
        max_x: usize,
        max_y: usize,
        pixels: Vec<(usize, usize)>,
        mean_rgb: [f32; 3],
        core_count: usize,
        intersects_core: bool,
        touches_hard: bool,
        touches_soft: bool,
    }

    let mut labels = vec![u32::MAX; sw * sh];
    let mut comps = Vec::<Comp>::new();
    let mut queue = std::collections::VecDeque::new();

    for sy in 0..sh {
        for sx in 0..sw {
            let start = sy * sw + sx;
            if !cand[start] || labels[start] != u32::MAX {
                continue;
            }
            let comp_id = comps.len() as u32;
            labels[start] = comp_id;
            queue.push_back((sx, sy));

            let mut pixels = Vec::new();
            let mut min_x = sx;
            let mut max_x = sx;
            let mut min_y = sy;
            let mut max_y = sy;
            let mut rgb_sum = [0u64; 3];
            let mut core_count = 0usize;
            let mut intersects_core = false;
            let mut touches_hard = false;
            let mut touches_soft = false;

            while let Some((px, py)) = queue.pop_front() {
                pixels.push((px, py));
                min_x = min_x.min(px);
                max_x = max_x.max(px);
                min_y = min_y.min(py);
                max_y = max_y.max(py);
                let gx = sx0 + px;
                let gy = sy0 + py;
                if gx >= cx0 && gx < cx1 && gy >= cy0 && gy < cy1 {
                    intersects_core = true;
                    core_count += 1;
                }
                let p = img.get_pixel(gx as u32, gy as u32).0;
                for c in 0..3 {
                    rgb_sum[c] += p[c] as u64;
                }
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = px as i32 + dx;
                        let ny = py as i32 + dy;
                        if nx >= 0 && ny >= 0 && (nx as usize) < sw && (ny as usize) < sh {
                            let nidx = ny as usize * sw + nx as usize;
                            if delta_grid[nidx] >= ink_thresh {
                                if hard_mask[nidx] {
                                    touches_hard = true;
                                }
                                if soft_mask[nidx] {
                                    touches_soft = true;
                                }
                            }
                            if cand[nidx] && labels[nidx] == u32::MAX {
                                labels[nidx] = comp_id;
                                queue.push_back((nx as usize, ny as usize));
                            }
                        }
                    }
                }
            }

            let count = pixels.len().max(1) as f32;
            comps.push(Comp {
                min_x,
                min_y,
                max_x,
                max_y,
                pixels,
                mean_rgb: rgb_sum.map(|s| s as f32 / count),
                core_count,
                intersects_core,
                touches_hard,
                touches_soft,
            });
        }
    }

    if comps.is_empty() {
        return;
    }

    let max_comp_h = ((core_h as f32) * 1.65).ceil().max(12.0) as usize;
    let max_comp_w = ((core_w as f32) * 1.6 + (core_h as f32) * 2.5)
        .ceil()
        .max(24.0) as usize;

    let comp_protected = |c: &Comp| -> bool {
        if c.touches_hard {
            return true;
        }
        if c.touches_soft {
            // Allow digits touching an adjacent preserved unit boundary across AA bridge
            // ONLY when the component is predominantly inside our numeric core (never crossing into the unit).
            let mostly_in_core = c.core_count * 100 >= c.pixels.len() * 75 && c.max_x <= lcx1 + 1;
            return !mostly_in_core;
        }
        false
    };

    let mut selected = vec![false; comps.len()];
    let mut ink_sum = [0.0_f32; 3];
    let mut ink_weight = 0.0_f32;

    for (idx, c) in comps.iter().enumerate() {
        let cw = c.max_x - c.min_x + 1;
        let ch = c.max_y - c.min_y + 1;
        if c.intersects_core && !comp_protected(c) && ch <= max_comp_h && cw <= max_comp_w {
            selected[idx] = true;
            let wgt = c.pixels.len() as f32;
            for (chn, slot) in ink_sum.iter_mut().enumerate() {
                *slot += c.mean_rgb[chn] * wgt;
            }
            ink_weight += wgt;
        }
    }

    if ink_weight == 0.0 {
        return;
    }
    let mean_ink = ink_sum.map(|s| s / ink_weight);
    let max_gap = ((core_h as f32) * 0.48).round().clamp(3.0, 12.0) as usize;

    // Iteratively absorb complete digits slightly extending outside core OCR bounds (e.g. final `0` in `-0.00`).
    loop {
        let mut changed = false;
        for idx in 0..comps.len() {
            if selected[idx] {
                continue;
            }
            let c = &comps[idx];
            if comp_protected(c) {
                continue;
            }
            let cw = c.max_x - c.min_x + 1;
            let ch = c.max_y - c.min_y + 1;
            if ch > max_comp_h || cw > max_comp_w {
                continue;
            }
            let c_cy = sy0 + (c.min_y + c.max_y) / 2;
            if c_cy + 2 < cy0 || c_cy > cy1 + 2 {
                continue;
            }
            let ink_diff = color_dist_f(
                mean_ink.map(|v| v.round().clamp(0., 255.) as u8),
                c.mean_rgb,
            );
            if ink_diff > 90.0 {
                continue;
            }
            let close_to_selected = comps.iter().enumerate().any(|(j, s)| {
                if !selected[j] {
                    return false;
                }
                let h_gap = if c.min_x > s.max_x {
                    c.min_x - s.max_x
                } else {
                    s.min_x.saturating_sub(c.max_x)
                };
                h_gap <= max_gap
            });
            if close_to_selected {
                selected[idx] = true;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    let mut remove_mask = vec![false; sw * sh];
    for (idx, c) in comps.iter().enumerate() {
        if selected[idx] {
            for &(px, py) in &c.pixels {
                remove_mask[py * sw + px] = true;
            }
        }
    }

    // Expand removal mask over antialiasing fringe pixels immediately bordering removed character ink.
    let aa_radius = if core_h >= 22 { 3i32 } else { 2i32 };
    let base_mask = remove_mask.clone();
    for ly in 0..sh {
        for lx in 0..sw {
            if !base_mask[ly * sw + lx] {
                continue;
            }
            for dy in -aa_radius..=aa_radius {
                for dx in -aa_radius..=aa_radius {
                    let nx = lx as i32 + dx;
                    let ny = ly as i32 + dy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < sw && (ny as usize) < sh {
                        let nidx = ny as usize * sw + nx as usize;
                        if !hard_mask[nidx]
                            && !soft_mask[nidx]
                            && !line_protected[nidx]
                            && delta_grid[nidx] >= aa_thresh
                        {
                            remove_mask[nidx] = true;
                        }
                    }
                }
            }
        }
    }

    if !remove_mask.iter().any(|&v| v) {
        return;
    }

    // Reconstruct background ONLY inside `remove_mask` using local harmonic interpolation + plane prior.
    let mut recon = vec![[0.0_f32; 3]; sw * sh];
    let mut safe_sample = vec![true; sw * sh];
    for ly in 0..sh {
        for lx in 0..sw {
            let idx = ly * sw + lx;
            let gx = sx0 + lx;
            let gy = sy0 + ly;
            if remove_mask[idx] {
                recon[idx] = bg_plane.eval(gx as f32, gy as f32);
                safe_sample[idx] = true;
            } else {
                let p = img.get_pixel(gx as u32, gy as u32).0;
                recon[idx] = p.map(|c| c as f32);
                // Prevent protected borders/pipes/adjacent characters from bleeding into restored pixels.
                safe_sample[idx] = !line_protected[idx]
                    && !hard_mask[idx]
                    && !soft_mask[idx]
                    && delta_grid[idx] < ink_thresh * 0.8;
            }
        }
    }

    for _ in 0..16 {
        for ly in 0..sh {
            for lx in 0..sw {
                let idx = ly * sw + lx;
                if !remove_mask[idx] {
                    continue;
                }
                let plane_val = bg_plane.eval((sx0 + lx) as f32, (sy0 + ly) as f32);
                let mut sum = [0.0_f32; 3];
                let mut cnt = 0.0_f32;
                for (dx, dy) in [(-1i32, 0), (1, 0), (0, -1), (0, 1)] {
                    let nx = lx as i32 + dx;
                    let ny = ly as i32 + dy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < sw && (ny as usize) < sh {
                        let nidx = ny as usize * sw + nx as usize;
                        let sample = if safe_sample[nidx] {
                            recon[nidx]
                        } else {
                            plane_val
                        };
                        for c in 0..3 {
                            sum[c] += sample[c];
                        }
                        cnt += 1.0;
                    }
                }
                if cnt > 0.0 {
                    for c in 0..3 {
                        let lap = sum[c] / cnt;
                        recon[idx][c] = (0.85 * lap + 0.15 * plane_val[c]).clamp(0.0, 255.0);
                    }
                }
            }
        }
    }

    for ly in 0..sh {
        for lx in 0..sw {
            let idx = ly * sw + lx;
            if remove_mask[idx] {
                let gx = (sx0 + lx) as u32;
                let gy = (sy0 + ly) as u32;
                let p = recon[idx].map(|v| v.round().clamp(0.0, 255.0) as u8);
                img.put_pixel(gx, gy, Rgb(p));
            }
        }
    }
}

/// Remove colored alarm triangle icons (`[v]` cyan, `[!]` yellow/red/amber) sitting inside bright
/// indicator value pills immediately to the left of a removed numeric reading, preserving outer
/// colored pill borders and neutral gray badges (`[D]`, `[M]`).
fn remove_in_pill_alarm_icons(
    img: &mut RgbImage,
    local_rect: BoxN,
    hard_protected_boxes: &[BoxN],
    soft_unit_boxes: &[BoxN],
) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 16 || h < 16 || !local_rect.valid() {
        return;
    }
    let cx0 = (local_rect.x * w as f32).floor().clamp(0., (w - 1) as f32) as usize;
    let cy0 = (local_rect.y * h as f32).floor().clamp(0., (h - 1) as f32) as usize;
    let cx1 = ((local_rect.x + local_rect.w) * w as f32)
        .ceil()
        .clamp((cx0 + 1) as f32, w as f32) as usize;
    let cy1 = ((local_rect.y + local_rect.h) * h as f32)
        .ceil()
        .clamp((cy0 + 1) as f32, h as f32) as usize;
    let core_h = (cy1 - cy0).max(4);

    let pad_y = ((core_h as f32) * 0.70).round().clamp(8.0, 28.0) as usize;
    let search_left = (core_h * 7).clamp(40, 240);
    let sx0 = cx0.saturating_sub(search_left);
    let sy0 = cy0.saturating_sub(pad_y);
    let sy1 = (cy1 + pad_y).min(h);
    if cx0 <= sx0 + 6 || sy1 <= sy0 + 6 {
        return;
    }

    let all_prot: Vec<BoxN> = hard_protected_boxes
        .iter()
        .chain(soft_unit_boxes.iter())
        .copied()
        .collect();
    // Sample interior background strictly from the vertical center band of the already-cleaned
    // numeric slot so outer SCADA canvas / colored top borders never darken `mean_lum`.
    let band_y0 = (cy0 + core_h / 4).min(cy1.saturating_sub(1));
    let band_y1 = (cy1.saturating_sub(core_h / 4)).max(band_y0 + 1);
    let (bg_plane, noise_sigma) =
        estimate_local_bg_plane(img, cx0, band_y0, cx1.min(w), band_y1.min(h), &all_prot);
    let mean_lum = luma(bg_plane.mean.map(|v| v.round().clamp(0., 255.) as u8));
    if mean_lum < 200 {
        return;
    }
    let thresh = (noise_sigma * 3.5).clamp(24.0, 48.0);
    let mid_gy = (band_y0 + band_y1) / 2;
    let span_x0 = cx0;
    let span_x1 = cx1.min(w).max(span_x0 + 1);
    let req_h = (((span_x1 - span_x0) * 60) / 100).max(3);
    let is_border_row = |gy: usize| -> bool {
        let cnt = (span_x0..span_x1)
            .filter(|&gx| {
                let p = img.get_pixel(gx as u32, gy as u32).0;
                let s = p.iter().copied().max().unwrap_or(0) - p.iter().copied().min().unwrap_or(0);
                color_dist_f(p, bg_plane.eval(gx as f32, gy as f32)) >= thresh * 0.72
                    || s >= 35
                    || luma(p) <= 170
            })
            .count();
        cnt >= req_h
    };

    // Must be bounded top and bottom by horizontal pill walls within pad_y.
    let mut top_wall = None;
    for gy in (sy0..mid_gy).rev() {
        if is_border_row(gy) {
            top_wall = Some(gy);
            break;
        }
    }
    let mut bot_wall = None;
    for gy in (mid_gy + 1)..sy1 {
        if is_border_row(gy) {
            bot_wall = Some(gy);
            break;
        }
    }
    let (Some(tw), Some(bw_wall)) = (top_wall, bot_wall) else {
        return;
    };
    let inner_y0 = tw + 2;
    let inner_y1 = bw_wall.saturating_sub(1);
    if inner_y1 <= inner_y0 + 5 {
        return;
    }

    // Find left pill border wall spanning `[tw..=bw_wall]` height; abort rather than spilling
    // onto outer canvas if no closed left wall is found.
    let full_span = bw_wall - tw + 1;
    let inner_h = inner_y1 - inner_y0;
    let min_wall_px = full_span.saturating_sub(2);
    let mut left_wall: Option<usize> = None;
    let mut canvas_streak = 0usize;
    for gx in (sx0..cx0).rev() {
        let mut full_px = 0usize;
        let mut sat_px = 0usize;
        for gy in tw..=bw_wall {
            let p = img.get_pixel(gx as u32, gy as u32).0;
            let s = p.iter().copied().max().unwrap_or(0) - p.iter().copied().min().unwrap_or(0);
            if (inner_y0..inner_y1).contains(&gy) && s >= 35 {
                sat_px += 1;
            }
            if color_dist_f(p, bg_plane.eval(gx as f32, gy as f32)) >= thresh * 0.72
                || s >= 35
                || luma(p) <= 170
            {
                full_px += 1;
            }
        }
        let out_gx = gx.saturating_sub(3);
        let mut outside_non_bg = 0usize;
        let mut outer_canvas_px = 0usize;
        for gy in inner_y0..inner_y1 {
            let p = img.get_pixel(out_gx as u32, gy as u32).0;
            if color_dist_f(p, bg_plane.eval(out_gx as f32, gy as f32)) >= 12.0 {
                outside_non_bg += 1;
            }
            let s = p.iter().copied().max().unwrap_or(0) - p.iter().copied().min().unwrap_or(0);
            let l = luma(p);
            if s < 22 && l >= 140 && l <= mean_lum.saturating_sub(14) {
                outer_canvas_px += 1;
            }
        }
        if full_px >= min_wall_px && sat_px <= 1 && (gx <= sx0 + 2 || outside_non_bg * 2 > inner_h)
        {
            left_wall = Some(gx + 1);
            break;
        }
        if outer_canvas_px * 10 >= inner_h * 8 {
            canvas_streak += 1;
            if canvas_streak >= 4 {
                return;
            }
        } else {
            canvas_streak = 0;
        }
    }
    let Some(left_wall) = left_wall else {
        return;
    };
    let ix0 = left_wall + 1;
    let ix1 = cx0.saturating_sub(1);
    if ix1 <= ix0 + 4 {
        return;
    }

    let iw = ix1 - ix0;
    let ih = inner_y1 - inner_y0;
    let mut mask = vec![false; iw * ih];
    let mut sat_flag = vec![false; iw * ih];
    let mut deltas = vec![0.0_f32; iw * ih];
    for ly in 0..ih {
        let gy = inner_y0 + ly;
        for lx in 0..iw {
            let gx = ix0 + lx;
            let nx = (gx as f32 + 0.5) / w as f32;
            let ny = (gy as f32 + 0.5) / h as f32;
            if all_prot.iter().any(|b| b.contains(nx, ny)) {
                continue;
            }
            let p = img.get_pixel(gx as u32, gy as u32).0;
            let d = color_dist_f(p, bg_plane.eval(gx as f32, gy as f32));
            let s = p.iter().copied().max().unwrap_or(0) - p.iter().copied().min().unwrap_or(0);
            deltas[ly * iw + lx] = d;
            mask[ly * iw + lx] = d >= thresh * 0.85;
            sat_flag[ly * iw + lx] = s >= 32;
        }
    }

    struct CompInfo {
        bx0: usize,
        by0: usize,
        bx1: usize,
        by1: usize,
        pts: Vec<(usize, usize)>,
        sat_cnt: usize,
    }
    let mut comps = Vec::<CompInfo>::new();
    let mut vis = vec![false; iw * ih];
    let mut rm = vec![false; iw * ih];
    let mut q = std::collections::VecDeque::new();
    for ly in 0..ih {
        for lx in 0..iw {
            let idx = ly * iw + lx;
            if !mask[idx] || vis[idx] {
                continue;
            }
            vis[idx] = true;
            q.push_back((lx, ly));
            let mut pts = Vec::new();
            let (mut bx0, mut bx1, mut by0, mut by1) = (lx, lx, ly, ly);
            let mut sat_cnt = 0usize;
            while let Some((px, py)) = q.pop_front() {
                let p_idx = py * iw + px;
                pts.push((px, py));
                if sat_flag[p_idx] {
                    sat_cnt += 1;
                }
                bx0 = bx0.min(px);
                bx1 = bx1.max(px);
                by0 = by0.min(py);
                by1 = by1.max(py);
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = px as i32 + dx;
                        let ny = py as i32 + dy;
                        if nx >= 0 && ny >= 0 && (nx as usize) < iw && (ny as usize) < ih {
                            let nidx = ny as usize * iw + nx as usize;
                            if mask[nidx] && !vis[nidx] {
                                vis[nidx] = true;
                                q.push_back((nx as usize, ny as usize));
                            }
                        }
                    }
                }
            }
            comps.push(CompInfo {
                bx0,
                by0,
                bx1,
                by1,
                pts,
                sat_cnt,
            });
        }
    }

    let mut chosen_boxes = Vec::new();
    for c in &comps {
        let cw = c.bx1 - c.bx0 + 1;
        let ch = c.by1 - c.by0 + 1;
        if (5..=(ih * 2 + 2)).contains(&cw)
            && (5..=ih).contains(&ch)
            && c.sat_cnt >= 3
            && c.sat_cnt * 100 >= c.pts.len() * 12
        {
            chosen_boxes.push((c.bx0, c.by0, c.bx1, c.by1));
            for &(px, py) in &c.pts {
                rm[py * iw + px] = true;
            }
        }
    }
    // Absorb detached dark outline fragments immediately surrounding a selected alarm triangle.
    for c in &comps {
        let near_chosen = chosen_boxes.iter().any(|&(ax0, ay0, ax1, ay1)| {
            c.bx0 <= ax1 + 5 && c.bx1 + 5 >= ax0 && c.by0 <= ay1 + 5 && c.by1 + 5 >= ay0
        });
        if near_chosen && (c.by1 - c.by0 + 1) <= ih && (c.bx1 - c.bx0 + 1) <= ih * 2 {
            for &(px, py) in &c.pts {
                rm[py * iw + px] = true;
            }
        }
    }

    if !rm.iter().any(|&v| v) {
        return;
    }
    let aa_t = (thresh * 0.38).clamp(8.0, 20.0);
    let base_rm = rm.clone();
    for ly in 0..ih {
        for lx in 0..iw {
            if !base_rm[ly * iw + lx] {
                continue;
            }
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let nx = lx as i32 + dx;
                    let ny = ly as i32 + dy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < iw && (ny as usize) < ih {
                        let nidx = ny as usize * iw + nx as usize;
                        if deltas[nidx] >= aa_t {
                            rm[nidx] = true;
                        }
                    }
                }
            }
        }
    }
    let mut background_samples = Vec::new();
    for gy in inner_y0..inner_y1 {
        for gx in ix0..cx1.min(w) {
            let p = img.get_pixel(gx as u32, gy as u32).0;
            if px_sat(p) <= 8 && (200..=245).contains(&luma(p)) {
                background_samples.push(p);
            }
        }
    }
    let median = median_rgb_of(&background_samples, [221; 3]);
    let flat_background = background_samples.len() >= 16
        && background_samples
            .iter()
            .filter(|p| color_dist(**p, median) <= 6.)
            .count()
            * 100
            >= background_samples.len() * 80;
    for ly in 0..ih {
        let gy = (inner_y0 + ly) as u32;
        for lx in 0..iw {
            if rm[ly * iw + lx] {
                let gx = (ix0 + lx) as u32;
                let bg_rgb = if flat_background {
                    median
                } else {
                    bg_plane.eval_u8(gx, gy)
                };
                img.put_pixel(gx, gy, Rgb(bg_rgb));
            }
        }
    }
}

fn px_protected(
    gx: usize,
    gy: usize,
    w: usize,
    h: usize,
    hard_protected: &[BoxN],
    soft_units: &[BoxN],
) -> bool {
    let nx = (gx as f32 + 0.5) / w as f32;
    let ny = (gy as f32 + 0.5) / h as f32;
    if hard_protected.iter().any(|b| b.contains(nx, ny)) {
        return true;
    }
    let dx = 1.0 / w as f32;
    let dy = 1.0 / h as f32;
    soft_units
        .iter()
        .any(|b| nx >= b.x - dx && nx <= b.x + b.w + dx && ny >= b.y - dy && ny <= b.y + b.h + dy)
}

pub(crate) fn px_sat(p: [u8; 3]) -> u8 {
    p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2])
}

pub(crate) fn median_rgb_of(samples: &[[u8; 3]], fallback: [u8; 3]) -> [u8; 3] {
    if samples.is_empty() {
        return fallback;
    }
    let mut c0: Vec<u8> = samples.iter().map(|p| p[0]).collect();
    let mut c1: Vec<u8> = samples.iter().map(|p| p[1]).collect();
    let mut c2: Vec<u8> = samples.iter().map(|p| p[2]).collect();
    c0.sort_unstable();
    c1.sort_unstable();
    c2.sort_unstable();
    [c0[c0.len() / 2], c1[c1.len() / 2], c2[c2.len() / 2]]
}

/// Remove solid dark-gray mode squares (`[M]`, `[M*]`) inside bright faceplates as well as thin
/// outline boxes around dynamic canvas badges (`MOS`, `MSUO`, `[B]`, `LL`, `HH`, `SI`) without
/// erasing crossing process pipes or protected labels/units.
fn px_cleanup_protected(
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    hard: &[BoxN],
    soft: &[BoxN],
    seg: Option<&segmentation::Layer>,
) -> bool {
    px_protected(x, y, w, h, hard, soft) || seg.is_some_and(|layer| layer.protects(x, y))
}

fn clean_status_badge_box(
    img: &mut RgbImage,
    local_rect: BoxN,
    text: &str,
    hard_protected: &[BoxN],
    soft_units: &[BoxN],
    seg: Option<&segmentation::Layer>,
) {
    let up = text.trim().to_ascii_uppercase();
    let is_flag = matches!(
        up.as_str(),
        "M" | "M*" | "B" | "L" | "H" | "LL" | "HH" | "SI" | "MOS" | "MSUO"
    );
    if !is_flag || !local_rect.valid() {
        return;
    }
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 16 || h < 16 {
        return;
    }
    let cx0 = (local_rect.x * w as f32).floor().clamp(0., (w - 1) as f32) as usize;
    let cy0 = (local_rect.y * h as f32).floor().clamp(0., (h - 1) as f32) as usize;
    let cx1 = ((local_rect.x + local_rect.w) * w as f32)
        .ceil()
        .clamp((cx0 + 1) as f32, w as f32) as usize;
    let cy1 = ((local_rect.y + local_rect.h) * h as f32)
        .ceil()
        .clamp((cy0 + 1) as f32, h as f32) as usize;

    // 1. Dark-gray `[M]` / `[M*]` square sitting inside a bright faceplate pill (`luma >= 200` to left).
    if matches!(up.as_str(), "M" | "M*" | "L" | "H" | "B") {
        let mut left_samples = Vec::new();
        let lx0 = cx0.saturating_sub(28);
        let lx1 = cx0.saturating_sub(4);
        for gy in cy0..cy1 {
            for gx in lx0..lx1 {
                let p = img.get_pixel(gx as u32, gy as u32).0;
                if luma(p) >= 200 && px_sat(p) <= 16 {
                    left_samples.push(p);
                }
            }
        }
        if left_samples.len() >= 12 {
            let faceplate_bg = median_rgb_of(&left_samples, [221, 221, 221]);
            let sx0 = cx0.saturating_sub(6);
            let sy0 = cy0.saturating_sub(5);
            let sx1 = (cx1 + 6).min(w);
            let sy1 = (cy1 + 5).min(h);
            let mut dark_pts = Vec::new();
            for gy in sy0..sy1 {
                for gx in sx0..sx1 {
                    let p = img.get_pixel(gx as u32, gy as u32).0;
                    let lum = luma(p);
                    if (75..=165).contains(&lum) && px_sat(p) <= 18 {
                        dark_pts.push((gx, gy));
                    }
                }
            }
            if dark_pts.len() >= 36 {
                let minx = dark_pts.iter().map(|&(x, _)| x).min().unwrap_or(cx0);
                let maxx = dark_pts.iter().map(|&(x, _)| x).max().unwrap_or(cx1 - 1);
                let miny = dark_pts.iter().map(|&(_, y)| y).min().unwrap_or(cy0);
                let maxy = dark_pts.iter().map(|&(_, y)| y).max().unwrap_or(cy1 - 1);
                let sq_w = maxx - minx + 1;
                let sq_h = maxy - miny + 1;
                if (7..=28).contains(&sq_w) && (7..=28).contains(&sq_h) {
                    // Trim outer 1px if it touches top/bottom bright-to-gray faceplate frame.
                    for gy in miny..=maxy {
                        for gx in minx..=maxx {
                            if !px_cleanup_protected(gx, gy, w, h, hard_protected, soft_units, seg)
                            {
                                img.put_pixel(gx as u32, gy as u32, Rgb(faceplate_bg));
                            }
                        }
                    }
                    return;
                }
            }
        }
    }

    // 2. Boxed dynamic badges on neutral canvas (`MOS`, `MSUO`, `B`, `LL`, `HH`, `SI`).
    if !matches!(up.as_str(), "MOS" | "MSUO" | "B" | "LL" | "HH" | "SI") {
        return;
    }
    let rx0 = cx0.saturating_sub(5);
    let ry0 = cy0.saturating_sub(5);
    let rx1 = (cx1 + 5).min(w);
    let ry1 = (cy1 + 5).min(h);
    let ox0 = cx0.saturating_sub(11);
    let oy0 = cy0.saturating_sub(11);
    let ox1 = (cx1 + 11).min(w);
    let oy1 = (cy1 + 11).min(h);
    let mut ring_samples = Vec::new();
    for gy in oy0..oy1 {
        for gx in ox0..ox1 {
            if gx >= rx0 && gx < rx1 && gy >= ry0 && gy < ry1 {
                continue;
            }
            let p = img.get_pixel(gx as u32, gy as u32).0;
            if px_sat(p) <= 16 && luma(p) >= 155 {
                ring_samples.push(p);
            }
        }
    }
    if ring_samples.len() < 20 {
        return;
    }
    let canvas_bg = median_rgb_of(&ring_samples, [192, 192, 192]);
    let canvas_lum = luma(canvas_bg);
    if !(155..=215).contains(&canvas_lum) {
        return;
    }
    let bw = cx1 - cx0;
    let bh = cy1 - cy0;
    let max_h_span = bw + 14;
    let max_v_span = bh + 14;
    let is_outline_px = |gx: usize, gy: usize| -> bool {
        let p = img.get_pixel(gx as u32, gy as u32).0;
        color_dist(p, canvas_bg) >= 18.0 && px_sat(p) <= 24
    };
    let mut to_clear = Vec::new();
    for gy in ry0..ry1 {
        for gx in rx0..rx1 {
            if px_cleanup_protected(gx, gy, w, h, hard_protected, soft_units, seg)
                || !is_outline_px(gx, gy)
            {
                continue;
            }
            let mut h_span = 1usize;
            for step in 1..=max_h_span {
                if gx >= step && is_outline_px(gx - step, gy) {
                    h_span += 1;
                } else {
                    break;
                }
            }
            for step in 1..=max_h_span {
                if gx + step < w && is_outline_px(gx + step, gy) {
                    h_span += 1;
                } else {
                    break;
                }
            }
            let mut v_span = 1usize;
            for step in 1..=max_v_span {
                if gy >= step && is_outline_px(gx, gy - step) {
                    v_span += 1;
                } else {
                    break;
                }
            }
            for step in 1..=max_v_span {
                if gy + step < h && is_outline_px(gx, gy + step) {
                    v_span += 1;
                } else {
                    break;
                }
            }
            if h_span < max_h_span && v_span < max_v_span {
                to_clear.push((gx, gy));
            }
        }
    }
    for (gx, gy) in to_clear {
        img.put_pixel(gx as u32, gy as u32, Rgb(canvas_bg));
    }
}

/// Clean remaining residues tied to framed instrument faceplates:
/// 1) Isolated dark strokes/dots left of units inside the faceplate (`..` before `MMSCFD`, `~` before `MMSCF`)
/// 2) Embedded dark `[M]` squares and OCR-missed right-edge flags (`L`, `H`, `B`) outside the faceplate wall
/// 3) Disconnected micro-artifacts (`area < 15 px`) on the canvas near faceplates (e.g., risquinho below `LI-1131-06`)
fn clean_faceplate_residuals(
    img: &mut RgbImage,
    page: &Page,
    settings: &Settings,
    hard_protected: &[BoxN],
    soft_units: &[BoxN],
    canvas_valve_pct: &[bool],
    seg: Option<&segmentation::Layer>,
) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 32 || h < 32 {
        return;
    }

    let canvas_dominant = dominant(img);
    if luma(canvas_dominant) >= 245 && px_sat(canvas_dominant) <= 10 {
        // Uniform white page/test fixture with no shaded SCADA canvas framing.
        return;
    }

    let mut visited_micro = vec![false; w * h];
    let mut visited_right = vec![false; w * h];

    for (idx, reg) in page.regions.iter().enumerate() {
        if reg.kind != Kind::Unit
            || suspect_duplicate_unit(reg, page)
            || canvas_valve_pct.get(idx).copied().unwrap_or(false)
        {
            continue;
        }
        let ur = reg.rect.local(page.crop);
        if !ur.valid() {
            continue;
        }
        let ux0 = (ur.x * w as f32).floor().clamp(0., (w - 1) as f32) as usize;
        let uy0 = (ur.y * h as f32).floor().clamp(0., (h - 1) as f32) as usize;
        let ux1 = ((ur.x + ur.w) * w as f32)
            .ceil()
            .clamp((ux0 + 1) as f32, w as f32) as usize;
        let uy1 = ((ur.y + ur.h) * h as f32)
            .ceil()
            .clamp((uy0 + 1) as f32, h as f32) as usize;
        let uh = (uy1 - uy0).max(4);
        let mid_y = (uy0 + uy1) / 2;

        // Sample faceplate interior bright background near the unit (`luma >= 200, sat <= 16`).
        let mut bright_samples = Vec::new();
        let band_y0 = uy0 + uh / 5;
        let band_y1 = uy1.saturating_sub(uh / 5).max(band_y0 + 1);
        for gy in band_y0..band_y1 {
            for gx in ux0.saturating_sub(24)..(ux1 + 4).min(w) {
                let p = img.get_pixel(gx as u32, gy as u32).0;
                if luma(p) >= 200 && px_sat(p) <= 16 {
                    bright_samples.push(p);
                }
            }
        }
        if bright_samples.len() < 12 {
            continue;
        }
        let faceplate_bg = median_rgb_of(&bright_samples, [221, 221, 221]);
        if luma(faceplate_bg) < 208 {
            continue;
        }

        // Locate horizontal top & bottom frame borders strictly outside the unit glyph rows.
        let v_lim = (uh * 3 + 8).clamp(14, 48);
        let span_x0 = ux0.saturating_sub(6);
        let span_x1 = (ux1 + 6).min(w).max(span_x0 + 4);
        let req_row = ((span_x1 - span_x0) * 55 / 100).max(2);
        let is_frame_row = |gy: usize| -> bool {
            let dark_or_edge = (span_x0..span_x1)
                .filter(|&gx| {
                    let p = img.get_pixel(gx as u32, gy as u32).0;
                    luma(p) <= 198 || color_dist(p, faceplate_bg) >= 20.0
                })
                .count();
            dark_or_edge >= req_row
        };
        let top_search_hi = uy0.min(mid_y);
        let mut top_wall = None;
        for gy in (mid_y.saturating_sub(v_lim)..=top_search_hi).rev() {
            if is_frame_row(gy) {
                top_wall = Some(gy);
                break;
            }
        }
        let bot_search_lo = (uy1.saturating_sub(1)).max(mid_y + 1);
        let mut bot_wall = None;
        for gy in bot_search_lo..(mid_y + v_lim).min(h) {
            if is_frame_row(gy) {
                bot_wall = Some(gy);
                break;
            }
        }
        let (Some(top_w), Some(bot_w)) = (top_wall, bot_wall) else {
            continue;
        };
        let row_y0 = top_w + 2;
        let row_y1 = bot_w.saturating_sub(1);
        if row_y1 <= row_y0 + 4 || row_y1 - row_y0 > uh * 4 + 16 {
            continue;
        }
        let row_h = row_y1 - row_y0;

        // Walk left from `ux0` to find faceplate left wall (`luma <= 185` or canvas transition).
        let left_lim = (uh * 16).clamp(90, 360);
        let mut left_wall: Option<usize> = None;
        for gx in (ux0.saturating_sub(left_lim)..ux0).rev() {
            let dark_hits = (row_y0..row_y1)
                .filter(|&gy| luma(img.get_pixel(gx as u32, gy as u32).0) <= 185)
                .count();
            let canvas_hits = (row_y0..row_y1)
                .filter(|&gy| luma(img.get_pixel(gx as u32, gy as u32).0) < 198)
                .count();
            if dark_hits * 100 >= row_h * 55 || canvas_hits * 100 >= row_h * 60 {
                left_wall = Some(gx);
                break;
            }
        }

        // Walk right from `ux1` to find faceplate outer right wall (skipping embedded `[M]` squares
        // by verifying outer canvas `165..198` sits 2..=4 px beyond the wall).
        let right_lim = (uh * 6).clamp(40, 140);
        let mut right_wall: Option<usize> = None;
        for gx in ux1..(ux1 + right_lim).min(w) {
            let dark_hits = (row_y0..row_y1)
                .filter(|&gy| luma(img.get_pixel(gx as u32, gy as u32).0) <= 185)
                .count();
            let canvas_hits = (row_y0..row_y1)
                .filter(|&gy| luma(img.get_pixel(gx as u32, gy as u32).0) < 198)
                .count();
            let probe1 = (gx + 2).min(w - 1);
            let probe2 = (gx + 4).min(w - 1);
            let outer_canvas = (row_y0..row_y1)
                .filter(|&gy| {
                    let p1 = luma(img.get_pixel(probe1 as u32, gy as u32).0);
                    let p2 = luma(img.get_pixel(probe2 as u32, gy as u32).0);
                    (165..198).contains(&p1) && (165..198).contains(&p2)
                })
                .count();
            if (dark_hits * 100 >= row_h * 55 || canvas_hits * 100 >= row_h * 65)
                && outer_canvas * 100 >= row_h * 55
            {
                right_wall = Some(gx);
                break;
            }
        }

        // (a) Remove leftover dark fragments/dots left of engineering units inside the faceplate.
        if settings.remove_values {
            if let Some(lw) = left_wall.filter(|&lw| ux0 > lw + 3) {
                let sx0 = lw + 1;
                let sx1 = ux0.saturating_sub(1);
                let sy0 = row_y0.max(uy0.saturating_sub(4));
                let sy1 = row_y1.min(uy1 + 4);
                if sx1 > sx0 + 1 && sy1 > sy0 + 2 {
                    let sw = sx1 - sx0;
                    let sh = sy1 - sy0;
                    let mut mask = vec![false; sw * sh];
                    let mut vis = vec![false; sw * sh];
                    for ly in 0..sh {
                        let gy = sy0 + ly;
                        for lx in 0..sw {
                            let gx = sx0 + lx;
                            // Keep semantic protection in the paint decision, not in
                            // component connectivity. Splitting a frame at protected
                            // pixels makes its remaining end look like an orphan glyph.
                            if px_protected(gx, gy, w, h, hard_protected, soft_units) {
                                continue;
                            }
                            let p = img.get_pixel(gx as u32, gy as u32).0;
                            // A darker canvas next to an oversized unit box is a surface,
                            // not residual text. Seed only from actual dark character ink.
                            if luma(p).saturating_add(40) < luma(faceplate_bg)
                                && color_dist(p, faceplate_bg) >= 22.0
                            {
                                mask[ly * sw + lx] = true;
                            }
                        }
                    }
                    let mut q = std::collections::VecDeque::new();
                    let mut clear_mask = vec![false; sw * sh];
                    for ly in 0..sh {
                        for lx in 0..sw {
                            let si = ly * sw + lx;
                            if !mask[si] || vis[si] {
                                continue;
                            }
                            vis[si] = true;
                            q.clear();
                            q.push_back((lx, ly));
                            let mut pts = Vec::new();
                            let (mut bx0, mut bx1, mut by0, mut by1) = (lx, lx, ly, ly);
                            while let Some((px, py)) = q.pop_front() {
                                pts.push((px, py));
                                bx0 = bx0.min(px);
                                bx1 = bx1.max(px);
                                by0 = by0.min(py);
                                by1 = by1.max(py);
                                for dy in -1i32..=1 {
                                    for dx in -1i32..=1 {
                                        if dx == 0 && dy == 0 {
                                            continue;
                                        }
                                        let nx = px as i32 + dx;
                                        let ny = py as i32 + dy;
                                        if nx >= 0
                                            && ny >= 0
                                            && (nx as usize) < sw
                                            && (ny as usize) < sh
                                        {
                                            let ni = ny as usize * sw + nx as usize;
                                            if mask[ni] && !vis[ni] {
                                                vis[ni] = true;
                                                q.push_back((nx as usize, ny as usize));
                                            }
                                        }
                                    }
                                }
                            }
                            let cw = bx1 - bx0 + 1;
                            let ch = by1 - by0 + 1;
                            let max_cw = (uh * 3).max(30);
                            let max_ch = uh + 6;
                            let max_area = (uh * uh * 2).max(260);
                            // A frame or signal line clipped by this search window is not
                            // an orphan glyph. It must never be repainted as faceplate fill.
                            let touches_edge =
                                bx0 == 0 || by0 == 0 || bx1 + 1 == sw || by1 + 1 == sh;
                            let thin_line = (cw >= uh * 2 && ch <= 4) || (ch >= uh && cw <= 2);
                            if !touches_edge
                                && !thin_line
                                && cw <= max_cw
                                && ch <= max_ch
                                && pts.len() <= max_area
                            {
                                for &(px, py) in &pts {
                                    clear_mask[py * sw + px] = true;
                                }
                            }
                        }
                    }
                    let base_clear = clear_mask.clone();
                    for ly in 0..sh {
                        for lx in 0..sw {
                            if !base_clear[ly * sw + lx] {
                                continue;
                            }
                            for dy in -1i32..=1 {
                                for dx in -1i32..=1 {
                                    let nx = lx as i32 + dx;
                                    let ny = ly as i32 + dy;
                                    if nx >= 0
                                        && ny >= 0
                                        && (nx as usize) < sw
                                        && (ny as usize) < sh
                                    {
                                        let (ulx, uly) = (nx as usize, ny as usize);
                                        let (gx, gy) = (sx0 + ulx, sy0 + uly);
                                        if !px_cleanup_protected(
                                            gx,
                                            gy,
                                            w,
                                            h,
                                            hard_protected,
                                            soft_units,
                                            seg,
                                        ) {
                                            let p = img.get_pixel(gx as u32, gy as u32).0;
                                            if color_dist(p, faceplate_bg) >= 10.0 {
                                                clear_mask[uly * sw + ulx] = true;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    for ly in 0..sh {
                        for lx in 0..sw {
                            if clear_mask[ly * sw + lx]
                                && !px_cleanup_protected(
                                    sx0 + lx,
                                    sy0 + ly,
                                    w,
                                    h,
                                    hard_protected,
                                    soft_units,
                                    seg,
                                )
                            {
                                img.put_pixel(
                                    (sx0 + lx) as u32,
                                    (sy0 + ly) as u32,
                                    Rgb(faceplate_bg),
                                );
                            }
                        }
                    }
                }
            }
        }

        if !settings.remove_dynamic_status {
            continue;
        }

        // (b1) Embedded dark-gray `[M]` square inside the right end of the faceplate.
        if let Some(rw_found) = right_wall.filter(|&rw| rw > ux1 + 4) {
            let mx0 = ux1 + 1;
            let mx1 = rw_found;
            let my0 = row_y0;
            let my1 = row_y1;
            let mw = mx1 - mx0;
            let mh = my1 - my0;
            if mw >= 8 && mh >= 7 {
                let mut m_vis = vec![false; mw * mh];
                let mut mq = std::collections::VecDeque::new();
                for ly in 0..mh {
                    for lx in 0..mw {
                        if m_vis[ly * mw + lx] {
                            continue;
                        }
                        let (gx, gy) = (mx0 + lx, my0 + ly);
                        if px_protected(gx, gy, w, h, hard_protected, soft_units) {
                            continue;
                        }
                        let p = img.get_pixel(gx as u32, gy as u32).0;
                        let lum = luma(p);
                        if !(75..=168).contains(&lum) || px_sat(p) > 20 {
                            continue;
                        }
                        m_vis[ly * mw + lx] = true;
                        mq.clear();
                        mq.push_back((lx, ly));
                        let (mut bx0, mut bx1, mut by0, mut by1) = (lx, lx, ly, ly);
                        let mut area = 0usize;
                        while let Some((px, py)) = mq.pop_front() {
                            area += 1;
                            bx0 = bx0.min(px);
                            bx1 = bx1.max(px);
                            by0 = by0.min(py);
                            by1 = by1.max(py);
                            for (dx, dy) in [(-1i32, 0), (1, 0), (0, -1), (0, 1)] {
                                let nx = px as i32 + dx;
                                let ny = py as i32 + dy;
                                if nx >= 0 && ny >= 0 && (nx as usize) < mw && (ny as usize) < mh {
                                    let (ulx, uly) = (nx as usize, ny as usize);
                                    if !m_vis[uly * mw + ulx] {
                                        let np =
                                            img.get_pixel((mx0 + ulx) as u32, (my0 + uly) as u32).0;
                                        let nl = luma(np);
                                        if (75..=168).contains(&nl) && px_sat(np) <= 20 {
                                            m_vis[uly * mw + ulx] = true;
                                            mq.push_back((ulx, uly));
                                        }
                                    }
                                }
                            }
                        }
                        let sbw = bx1 - bx0 + 1;
                        let sbh = by1 - by0 + 1;
                        if (8..=28).contains(&sbw) && (7..=28).contains(&sbh) && area >= 30 {
                            for py in by0..=by1 {
                                for px in bx0..=bx1 {
                                    let (fgx, fgy) = (mx0 + px, my0 + py);
                                    if !px_protected(fgx, fgy, w, h, hard_protected, soft_units) {
                                        img.put_pixel(fgx as u32, fgy as u32, Rgb(faceplate_bg));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // (b2) OCR-missed standalone right-edge mode/limit letters (`L`, `H`, `SI`) immediately right of `right_wall`.
        if let Some(right_wall_x) = right_wall {
            let rx0 = (right_wall_x + 2).min(w);
            let rx1 = (right_wall_x + (uh * 2 + 12).clamp(22, 48)).min(w);
            let ry0 = top_w.saturating_sub(3);
            let ry1 = (bot_w + 4).min(h);
            if rx1 > rx0 + 4 && ry1 > ry0 + 6 {
                let rw = rx1 - rx0;
                let rh = ry1 - ry0;
                let mut r_vis = vec![false; rw * rh];
                let mut rq = std::collections::VecDeque::new();
                for ly in 0..rh {
                    for lx in 0..rw {
                        let gx = rx0 + lx;
                        let gy = ry0 + ly;
                        if r_vis[ly * rw + lx]
                            || visited_right[gy * w + gx]
                            || px_protected(gx, gy, w, h, hard_protected, soft_units)
                        {
                            continue;
                        }
                        let p = img.get_pixel(gx as u32, gy as u32).0;
                        if luma(p) > 145 || px_sat(p) > 25 {
                            continue;
                        }
                        r_vis[ly * rw + lx] = true;
                        rq.clear();
                        rq.push_back((lx, ly));
                        let mut pts = Vec::new();
                        let (mut bx0, mut bx1, mut by0, mut by1) = (lx, lx, ly, ly);
                        while let Some((px, py)) = rq.pop_front() {
                            pts.push((px, py));
                            bx0 = bx0.min(px);
                            bx1 = bx1.max(px);
                            by0 = by0.min(py);
                            by1 = by1.max(py);
                            for dy in -1i32..=1 {
                                for dx in -1i32..=1 {
                                    if dx == 0 && dy == 0 {
                                        continue;
                                    }
                                    let nx = px as i32 + dx;
                                    let ny = py as i32 + dy;
                                    if nx >= 0
                                        && ny >= 0
                                        && (nx as usize) < rw
                                        && (ny as usize) < rh
                                    {
                                        let (ulx, uly) = (nx as usize, ny as usize);
                                        let (ngx, ngy) = (rx0 + ulx, ry0 + uly);
                                        if !r_vis[uly * rw + ulx]
                                            && !px_protected(
                                                ngx,
                                                ngy,
                                                w,
                                                h,
                                                hard_protected,
                                                soft_units,
                                            )
                                        {
                                            let np = img.get_pixel(ngx as u32, ngy as u32).0;
                                            if luma(np) <= 145 && px_sat(np) <= 25 {
                                                r_vis[uly * rw + ulx] = true;
                                                rq.push_back((ulx, uly));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        let sbw = bx1 - bx0 + 1;
                        let sbh = by1 - by0 + 1;
                        if bx0 == 0
                            || bx1 + 2 >= rw
                            || by0 == 0
                            || by1 + 1 >= rh
                            || !(3..=16).contains(&sbw)
                            || !(7..=22).contains(&sbh)
                            || !(10..=190).contains(&pts.len())
                        {
                            continue;
                        }
                        let gbx0 = rx0 + bx0;
                        let gbx1 = rx0 + bx1;
                        let gby0 = ry0 + by0;
                        let gby1 = ry0 + by1;
                        let mut ring = Vec::new();
                        let mut ring_total = 0usize;
                        for gy in gby0.saturating_sub(5)..=(gby1 + 5).min(h - 1) {
                            for gx in gbx0.saturating_sub(5)..=(gbx1 + 5).min(w - 1) {
                                if gx + 1 >= gbx0
                                    && gx <= gbx1 + 1
                                    && gy + 1 >= gby0
                                    && gy <= gby1 + 1
                                {
                                    continue;
                                }
                                ring_total += 1;
                                let np = img.get_pixel(gx as u32, gy as u32).0;
                                if px_sat(np) <= 16 && (160..=215).contains(&luma(np)) {
                                    ring.push(np);
                                }
                            }
                        }
                        if ring_total == 0 || ring.len() * 100 < ring_total * 75 {
                            continue;
                        }
                        // Skip dashes aligned along horizontal or vertical dashed instrument lines.
                        let gcy = (gby0 + gby1) / 2;
                        let gcx = (gbx0 + gbx1) / 2;
                        let collinear_h = (gbx1 + 3..=(gbx1 + 12).min(w - 1))
                            .any(|gx| luma(img.get_pixel(gx as u32, gcy as u32).0) <= 145);
                        let collinear_v = (gby0.saturating_sub(12)..gby0.saturating_sub(2))
                            .chain((gby1 + 3)..=(gby1 + 12).min(h - 1))
                            .any(|gy| luma(img.get_pixel(gcx as u32, gy as u32).0) <= 145);
                        if collinear_h || collinear_v {
                            continue;
                        }
                        let bg = median_rgb_of(&ring, [192, 192, 192]);
                        for &(px, py) in &pts {
                            let gx = rx0 + px;
                            let gy = ry0 + py;
                            visited_right[gy * w + gx] = true;
                            for dy in -1i32..=1 {
                                for dx in -1i32..=1 {
                                    let nx = gx as i32 + dx;
                                    let ny = gy as i32 + dy;
                                    if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h
                                    {
                                        let (ugx, ugy) = (nx as usize, ny as usize);
                                        if !px_protected(ugx, ugy, w, h, hard_protected, soft_units)
                                        {
                                            let np = img.get_pixel(ugx as u32, ugy as u32).0;
                                            if color_dist(np, bg) >= 12.0 && luma(np) < luma(bg) {
                                                img.put_pixel(ugx as u32, ugy as u32, Rgb(bg));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // (c) Micro-artifact sweep (`area < 15 px`) on `#C0C0C0` canvas around faceplates
        //     without disturbing dashed process signal lines.
        let lw_bound = left_wall.unwrap_or(ux0);
        let rw_bound = right_wall.unwrap_or(ux1).max(ux1);
        let mx0 = lw_bound.saturating_sub(14);
        let mx1 = (rw_bound + 48).min(w);
        let my0 = top_w.saturating_sub(26);
        let my1 = (bot_w + 30).min(h);
        let canvas_lum = luma(canvas_dominant);
        if mx1 > mx0 + 8 && my1 > my0 + 8 {
            let mw = mx1 - mx0;
            let mh = my1 - my0;
            let mut s_vis = vec![false; mw * mh];
            let mut sq = std::collections::VecDeque::new();
            for ly in 1..mh.saturating_sub(1) {
                for lx in 1..mw.saturating_sub(1) {
                    let gx = mx0 + lx;
                    let gy = my0 + ly;
                    if s_vis[ly * mw + lx] || visited_micro[gy * w + gx] {
                        continue;
                    }
                    if gx + 1 >= lw_bound
                        && gx <= rw_bound + 1
                        && gy + 1 >= top_w
                        && gy <= bot_w + 1
                    {
                        continue;
                    }
                    if px_cleanup_protected(gx, gy, w, h, hard_protected, soft_units, seg) {
                        continue;
                    }
                    let p = img.get_pixel(gx as u32, gy as u32).0;
                    if px_sat(p) > 25 || luma(p).abs_diff(canvas_lum) < 24 {
                        continue;
                    }
                    s_vis[ly * mw + lx] = true;
                    sq.clear();
                    sq.push_back((lx, ly));
                    let mut pts = Vec::new();
                    let (mut bx0, mut bx1, mut by0, mut by1) = (lx, lx, ly, ly);
                    let mut hit_boundary = false;
                    while let Some((px, py)) = sq.pop_front() {
                        pts.push((px, py));
                        bx0 = bx0.min(px);
                        bx1 = bx1.max(px);
                        by0 = by0.min(py);
                        by1 = by1.max(py);
                        if px == 0 || py == 0 || px + 1 >= mw || py + 1 >= mh {
                            hit_boundary = true;
                        }
                        for dy in -1i32..=1 {
                            for dx in -1i32..=1 {
                                if dx == 0 && dy == 0 {
                                    continue;
                                }
                                let nx = px as i32 + dx;
                                let ny = py as i32 + dy;
                                if nx >= 0 && ny >= 0 && (nx as usize) < mw && (ny as usize) < mh {
                                    let (ulx, uly) = (nx as usize, ny as usize);
                                    let (ngx, ngy) = (mx0 + ulx, my0 + uly);
                                    if !s_vis[uly * mw + ulx] {
                                        let np = img.get_pixel(ngx as u32, ngy as u32).0;
                                        if px_sat(np) <= 25 && luma(np).abs_diff(canvas_lum) >= 24 {
                                            s_vis[uly * mw + ulx] = true;
                                            sq.push_back((ulx, uly));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    let sbw = bx1 - bx0 + 1;
                    let sbh = by1 - by0 + 1;
                    if hit_boundary || pts.len() >= 15 || sbw > 10 || sbh > 10 {
                        continue;
                    }
                    let gbx0 = mx0 + bx0;
                    let gbx1 = mx0 + bx1;
                    let gby0 = my0 + by0;
                    let gby1 = my0 + by1;
                    let touches_prot_or_frame = (gbx0.saturating_sub(2)..=(gbx1 + 2).min(w - 1))
                        .any(|gx| {
                            (gby0.saturating_sub(2)..=(gby1 + 2).min(h - 1)).any(|gy| {
                                px_cleanup_protected(gx, gy, w, h, hard_protected, soft_units, seg)
                                    || (gx >= lw_bound
                                        && gx <= rw_bound
                                        && gy >= top_w
                                        && gy <= bot_w)
                            })
                        });
                    if touches_prot_or_frame {
                        continue;
                    }
                    let gcx = (gbx0 + gbx1) / 2;
                    let gcy = (gby0 + gby1) / 2;
                    let in_faceplate_frame = |gx: usize, gy: usize| -> bool {
                        gx >= lw_bound && gx <= rw_bound && gy >= top_w && gy <= bot_w
                    };
                    let is_dark_non_frame = |gx: usize, gy: usize| -> bool {
                        !in_faceplate_frame(gx, gy)
                            && luma(img.get_pixel(gx as u32, gy as u32).0).abs_diff(canvas_lum)
                                >= 24
                    };
                    let dash_h = (gbx0.saturating_sub(14)..gbx0.saturating_sub(2))
                        .chain((gbx1 + 3)..=(gbx1 + 14).min(w - 1))
                        .any(|gx| {
                            (gcy.saturating_sub(1)..=(gcy + 1).min(h - 1)).any(|gy| {
                                is_dark_non_frame(gx, gy)
                                    && (1..=3).any(|d| !is_dark_non_frame(gx, gy.saturating_sub(d)))
                                    && (1..=3)
                                        .any(|d| gy + d >= h || !is_dark_non_frame(gx, gy + d))
                            })
                        });
                    let dash_v = (gby0.saturating_sub(14)..gby0.saturating_sub(2))
                        .chain((gby1 + 3)..=(gby1 + 14).min(h - 1))
                        .any(|gy| {
                            (gcx.saturating_sub(1)..=(gcx + 1).min(w - 1)).any(|gx| {
                                is_dark_non_frame(gx, gy)
                                    && (1..=3).any(|d| !is_dark_non_frame(gx.saturating_sub(d), gy))
                                    && (1..=3)
                                        .any(|d| gx + d >= w || !is_dark_non_frame(gx + d, gy))
                            })
                        });
                    if dash_h || dash_v {
                        continue;
                    }
                    let mut ring = Vec::new();
                    let mut ring_total = 0usize;
                    for gy in gby0.saturating_sub(4)..=(gby1 + 4).min(h - 1) {
                        for gx in gbx0.saturating_sub(4)..=(gbx1 + 4).min(w - 1) {
                            if gx + 1 >= gbx0 && gx <= gbx1 + 1 && gy + 1 >= gby0 && gy <= gby1 + 1
                            {
                                continue;
                            }
                            ring_total += 1;
                            let np = img.get_pixel(gx as u32, gy as u32).0;
                            if px_sat(np) <= 16 && luma(np).abs_diff(canvas_lum) <= 14 {
                                ring.push(np);
                            }
                        }
                    }
                    if ring_total == 0 || ring.len() * 100 < ring_total * 80 {
                        continue;
                    }
                    let bg = median_rgb_of(&ring, canvas_dominant);
                    for &(px, py) in &pts {
                        let gx = mx0 + px;
                        let gy = my0 + py;
                        visited_micro[gy * w + gx] = true;
                        for dy in -1i32..=1 {
                            for dx in -1i32..=1 {
                                let nx = gx as i32 + dx;
                                let ny = gy as i32 + dy;
                                if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                                    let (ugx, ugy) = (nx as usize, ny as usize);
                                    if !px_cleanup_protected(
                                        ugx,
                                        ugy,
                                        w,
                                        h,
                                        hard_protected,
                                        soft_units,
                                        seg,
                                    ) {
                                        let np = img.get_pixel(ugx as u32, ugy as u32).0;
                                        if color_dist(np, bg) >= 10.0 {
                                            img.put_pixel(ugx as u32, ugy as u32, Rgb(bg));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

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
    let find_split_for_thresh = |ink_t: f32| -> Option<(usize, usize, usize, usize)> {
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
            if drop_sat_sliver || (lead_gw >= (chasm_min * 2 / 3).max(10) && lead_gw >= p25 * 4) {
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
                if is_big_chasm || is_excess_badge || is_faint_badge {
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

                best_gap_opt = gaps
                    .iter()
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
                    .or_else(|| {
                        if clusters.len() == num_chars + unit_chars && num_chars <= gaps.len() {
                            Some(gaps[num_chars - 1])
                        } else {
                            None
                        }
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

        best_gap_opt.map(|best_gap| (first_col, best_gap.0, best_gap.1, last_col))
    };

    let strict_thresh = (core_thresh * 1.38).clamp(55.0, 96.0);
    let (first_col, gap_left, gap_right, last_col) =
        find_split_for_thresh(core_thresh).or_else(|| {
            (strict_thresh > core_thresh + 1.0)
                .then(|| find_split_for_thresh(strict_thresh))
                .flatten()
        })?;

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
pub(crate) fn denoise_edges_with_strength(img: &RgbImage, strength: u8) -> RgbImage {
    if strength == 0 || img.width() == 0 || img.height() == 0 {
        return img.clone();
    }
    use imageproc::filter::bilateral::{bilateral_filter, GaussianEuclideanColorDistance};
    let factor = strength.min(100) as f32 / 100.0;
    let sigma_spatial = 0.8 + factor * 0.8;
    let sigma_color = 6.0 + factor * 14.0;
    bilateral_filter(
        img,
        1,
        sigma_spatial,
        GaussianEuclideanColorDistance::new(sigma_color),
    )
}

#[cfg(test)]
pub fn denoise_edges(img: &RgbImage) -> RgbImage {
    denoise_edges_with_strength(img, 40)
}

pub fn rotate(img: &RgbImage, degrees: f32, bg: [u8; 3]) -> RgbImage {
    use imageproc::geometric_transformations::{rotate_about_center, Border, Interpolation};
    if degrees.abs() < 0.001 || img.width() == 0 || img.height() == 0 {
        return img.clone();
    }
    rotate_about_center(
        img,
        degrees.to_radians(),
        Interpolation::Bicubic,
        Border::Constant(Rgb(bg)),
    )
}

pub(crate) fn luma(pixel: [u8; 3]) -> u8 {
    ((54 * pixel[0] as u32 + 183 * pixel[1] as u32 + 19 * pixel[2] as u32 + 128) >> 8) as u8
}

/// Automatic Area Filter: remove orphan micro-specks (`area < 12 px`) around newly-cleaned OCR
/// regions using `imageproc::region_labelling::connected_components`, preserving protected regions,
/// outer frame edges, and collinear dashed control lines (`- - -`).
pub(crate) fn apply_area_filter(
    img: &mut RgbImage,
    page: &Page,
    settings: &Settings,
    hard_protected: &[BoxN],
    soft_units: &[BoxN],
    canvas_valve_pct: &[bool],
) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 16 || h < 16 {
        return;
    }
    let dom = dominant(img);
    if luma(dom) >= 245 && px_sat(dom) <= 10 {
        return;
    }

    for (idx, reg) in page.regions.iter().enumerate() {
        let rm = region_is_removable(reg, page, settings)
            || canvas_valve_pct.get(idx).copied().unwrap_or(false);
        if !rm {
            continue;
        }
        let lr = if reg.kind == Kind::Unit || reg.kind == Kind::Status {
            reg.rect.local(page.crop)
        } else {
            reg.effective_numeric_rect().local(page.crop)
        };
        if !lr.valid() {
            continue;
        }
        let px0 = ((lr.x * w as f32).floor() as usize).saturating_sub(5);
        let py0 = ((lr.y * h as f32).floor() as usize).saturating_sub(5);
        let px1 = (((lr.x + lr.w) * w as f32).ceil() as usize + 5).min(w);
        let py1 = (((lr.y + lr.h) * h as f32).ceil() as usize + 5).min(h);
        let pw = px1.saturating_sub(px0);
        let ph = py1.saturating_sub(py0);
        if pw < 5 || ph < 5 {
            continue;
        }

        // Compute median neutral background inside patch.
        let mut bg_samples = Vec::new();
        for gy in py0..py1 {
            for gx in px0..px1 {
                if px_protected(gx, gy, w, h, hard_protected, soft_units) {
                    continue;
                }
                let p = img.get_pixel(gx as u32, gy as u32).0;
                if px_sat(p) <= 18 && luma(p) >= 165 {
                    bg_samples.push(p);
                }
            }
        }
        if bg_samples.len() < 12 {
            continue;
        }
        let local_bg = median_rgb_of(&bg_samples, dom);
        let mask = image::GrayImage::from_fn(pw as u32, ph as u32, |lx, ly| {
            let gx = px0 + lx as usize;
            let gy = py0 + ly as usize;
            if px_protected(gx, gy, w, h, hard_protected, soft_units) {
                return image::Luma([0]);
            }
            let p = img.get_pixel(gx as u32, gy as u32).0;
            if color_dist(p, local_bg) >= 24.0 {
                image::Luma([255])
            } else {
                image::Luma([0])
            }
        });
        let labels = imageproc::region_labelling::connected_components(
            &mask,
            imageproc::region_labelling::Connectivity::Eight,
            image::Luma([0u8]),
        );
        let max_label = labels.pixels().map(|p| p.0[0]).max().unwrap_or(0);
        if max_label == 0 {
            continue;
        }

        struct CompBox {
            area: usize,
            minx: usize,
            miny: usize,
            maxx: usize,
            maxy: usize,
            touches_edge: bool,
        }
        let mut stats: Vec<CompBox> = (0..=max_label as usize)
            .map(|_| CompBox {
                area: 0,
                minx: pw,
                miny: ph,
                maxx: 0,
                maxy: 0,
                touches_edge: false,
            })
            .collect();
        for (lx, ly, lp) in labels.enumerate_pixels() {
            let lbl = lp.0[0] as usize;
            if lbl == 0 {
                continue;
            }
            let st = &mut stats[lbl];
            st.area += 1;
            let (ux, uy) = (lx as usize, ly as usize);
            st.minx = st.minx.min(ux);
            st.miny = st.miny.min(uy);
            st.maxx = st.maxx.max(ux);
            st.maxy = st.maxy.max(uy);
            if ux == 0 || uy == 0 || ux + 1 == pw || uy + 1 == ph {
                st.touches_edge = true;
            }
        }

        let mut erase_lbl = vec![false; stats.len()];
        for (lbl, st) in stats.iter().enumerate().skip(1) {
            if st.area == 0 || st.area >= 12 || st.touches_edge {
                continue;
            }
            let gbx0 = px0 + st.minx;
            let gbx1 = px0 + st.maxx;
            let gby0 = py0 + st.miny;
            let gby1 = py0 + st.maxy;
            let touches_prot = (gbx0.saturating_sub(1)..=(gbx1 + 1).min(w - 1)).any(|gx| {
                (gby0.saturating_sub(1)..=(gby1 + 1).min(h - 1))
                    .any(|gy| px_protected(gx, gy, w, h, hard_protected, soft_units))
            });
            if touches_prot {
                continue;
            }
            let gcx = (gbx0 + gbx1) / 2;
            let gcy = (gby0 + gby1) / 2;
            let collinear_h = (gbx0.saturating_sub(12)..gbx0.saturating_sub(2))
                .chain((gbx1 + 3)..=(gbx1 + 12).min(w - 1))
                .any(|gx| color_dist(img.get_pixel(gx as u32, gcy as u32).0, local_bg) >= 24.0);
            let collinear_v = (gby0.saturating_sub(12)..gby0.saturating_sub(2))
                .chain((gby1 + 3)..=(gby1 + 12).min(h - 1))
                .any(|gy| color_dist(img.get_pixel(gcx as u32, gy as u32).0, local_bg) >= 24.0);
            if !collinear_h && !collinear_v {
                erase_lbl[lbl] = true;
            }
        }

        for (lx, ly, lp) in labels.enumerate_pixels() {
            let lbl = lp.0[0] as usize;
            if lbl != 0 && erase_lbl[lbl] {
                img.put_pixel((px0 as u32) + lx, (py0 as u32) + ly, Rgb(local_bg));
            }
        }
    }
}

/// Optional neural 4× Real-ESRGAN super-resolution using `ort` when `realesrgan_x4.onnx` is present
/// in the local models folder (`Auto` activates for crops narrower than `1400 px`, `ForceOn` always
/// activates when available). Falls back cleanly (`None`) to `Lanczos3` when not bundled.
pub(crate) fn try_realesrgan_4x(
    img: &RgbImage,
    mode: crate::model::SuperResMode,
) -> Option<RgbImage> {
    use crate::model::SuperResMode;
    match mode {
        SuperResMode::Off => return None,
        SuperResMode::Auto if img.width() >= 1400 => return None,
        _ => {}
    }
    let models = crate::ocr::models_dir()?;
    let model_path = models.join("realesrgan_x4.onnx");
    if !model_path.is_file() {
        return None;
    }

    static SR_SESSION: std::sync::OnceLock<Option<std::sync::Mutex<ort::session::Session>>> =
        std::sync::OnceLock::new();
    let session_mutex = SR_SESSION
        .get_or_init(|| {
            let env = crate::ocr::shared_ort_environment(&models).ok()?;
            let session = ort::session::Session::builder(&env)
                .ok()?
                .commit_from_file(&model_path)
                .ok()?;
            Some(std::sync::Mutex::new(session))
        })
        .as_ref()?;

    let (w, h) = (img.width() as usize, img.height() as usize);
    if w == 0 || h == 0 {
        return None;
    }
    let scale = 4usize;
    let out_w = w.saturating_mul(scale);
    let out_h = h.saturating_mul(scale);
    let out_pixels = out_w.saturating_mul(out_h);
    if out_pixels == 0 || out_pixels > 36_000_000 {
        return None;
    }
    let mut accum = vec![0.0_f32; out_pixels * 3];
    let mut weight = vec![0.0_f32; out_pixels];

    let tile_size = 256usize;
    let overlap = 16usize;
    let step = tile_size - overlap;
    let mut session = session_mutex.lock().ok()?;

    let mut y_starts: Vec<usize> = (0..h).step_by(step).collect();
    if y_starts.is_empty() {
        y_starts.push(0);
    }
    let mut x_starts: Vec<usize> = (0..w).step_by(step).collect();
    if x_starts.is_empty() {
        x_starts.push(0);
    }

    let feather_span = (overlap * scale) as f32;
    for &ty0 in &y_starts {
        let ty1 = (ty0 + tile_size).min(h);
        let sy0 = ty1.saturating_sub(tile_size).min(ty0);
        let th = ty1 - sy0;
        let has_top = sy0 > 0;
        let has_bottom = sy0 + th < h;
        for &tx0 in &x_starts {
            let tx1 = (tx0 + tile_size).min(w);
            let sx0 = tx1.saturating_sub(tile_size).min(tx0);
            let tw = tx1 - sx0;
            let has_left = sx0 > 0;
            let has_right = sx0 + tw < w;
            let mut input = vec![0.0_f32; 3 * th * tw];
            for ly in 0..th {
                for lx in 0..tw {
                    let p = img.get_pixel((sx0 + lx) as u32, (sy0 + ly) as u32).0;
                    let idx = ly * tw + lx;
                    input[idx] = p[0] as f32 / 255.0;
                    input[th * tw + idx] = p[1] as f32 / 255.0;
                    input[2 * th * tw + idx] = p[2] as f32 / 255.0;
                }
            }
            let tensor = ort::value::Tensor::from_array(([1usize, 3, th, tw], input)).ok()?;
            let outputs = session.run(ort::inputs![tensor]).ok()?;
            let (shape, out_data) = outputs[0].try_extract_tensor::<f32>().ok()?;
            if shape.len() != 4 {
                return None;
            }
            let oh = shape[2] as usize;
            let ow = shape[3] as usize;
            if oh != th * scale || ow != tw * scale || out_data.len() < 3 * oh * ow {
                return None;
            }
            let ox0 = sx0 * scale;
            let oy0 = sy0 * scale;
            for oy in 0..oh {
                let wy = if has_top && (oy as f32) < feather_span {
                    (oy as f32 + 0.5) / feather_span
                } else if has_bottom && ((oh - 1 - oy) as f32) < feather_span {
                    ((oh - 1 - oy) as f32 + 0.5) / feather_span
                } else {
                    1.0
                };
                for ox in 0..ow {
                    let wx = if has_left && (ox as f32) < feather_span {
                        (ox as f32 + 0.5) / feather_span
                    } else if has_right && ((ow - 1 - ox) as f32) < feather_span {
                        ((ow - 1 - ox) as f32 + 0.5) / feather_span
                    } else {
                        1.0
                    };
                    let w_px = (wx * wy).clamp(1e-4, 1.0);
                    let gi = (oy0 + oy) * out_w + (ox0 + ox);
                    let li = oy * ow + ox;
                    let safe01 = |v: f32| {
                        if v.is_finite() {
                            v.clamp(0.0, 1.0)
                        } else {
                            0.0
                        }
                    };
                    accum[gi * 3] += safe01(out_data[li]) * w_px;
                    accum[gi * 3 + 1] += safe01(out_data[oh * ow + li]) * w_px;
                    accum[gi * 3 + 2] += safe01(out_data[2 * oh * ow + li]) * w_px;
                    weight[gi] += w_px;
                }
            }
            if tx1 == w {
                break;
            }
        }
        if ty1 == h {
            break;
        }
    }

    let mut out_img = RgbImage::new(out_w as u32, out_h as u32);
    for y in 0..out_h {
        for x in 0..out_w {
            let idx = y * out_w + x;
            let w_val = weight[idx].max(1e-4);
            out_img.put_pixel(
                x as u32,
                y as u32,
                Rgb([
                    ((accum[idx * 3] / w_val) * 255.0).round().clamp(0.0, 255.0) as u8,
                    ((accum[idx * 3 + 1] / w_val) * 255.0)
                        .round()
                        .clamp(0.0, 255.0) as u8,
                    ((accum[idx * 3 + 2] / w_val) * 255.0)
                        .round()
                        .clamp(0.0, 255.0) as u8,
                ]),
            );
        }
    }
    Some(out_img)
}

/// Pipeline stage [Background Snap]: clamp pixels within `±4` of the target canvas palette
/// (`#C0C0C0` or chosen background) exactly to `target_bg` to eliminate compression noise.
pub(crate) fn apply_background_snap(img: &mut RgbImage, target_bg: [u8; 3]) {
    for px in img.pixels_mut() {
        let [r, g, b] = px.0;
        if r.abs_diff(target_bg[0]) <= 4
            && g.abs_diff(target_bg[1]) <= 4
            && b.abs_diff(target_bg[2]) <= 4
        {
            px.0 = target_bg;
        }
    }
}

/// Pipeline stage [Dark-Boost]: smoothly deepens pixels with `luma < 110` (`strength` 0..=100%)
/// so tags, valves, and lines gain contrast without affecting `#C0C0C0` canvas or `#DDDDDD` faceplates.
pub(crate) fn apply_dark_boost(img: &mut RgbImage, strength: u8) {
    if strength == 0 {
        return;
    }
    let gain = strength.min(100) as f32 / 100.0;
    for px in img.pixels_mut() {
        let l = luma(px.0);
        if l >= 110 {
            continue;
        }
        let t = ((110.0 - l as f32) / 110.0).clamp(0.0, 1.0);
        let smooth = t * t * (3.0 - 2.0 * t);
        let scale = 1.0 - gain * 0.42 * smooth;
        for c in &mut px.0 {
            *c = (*c as f32 * scale).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// Pipeline stage [Unsharp Mask]: applies halo-capped `image::imageops::unsharpen` automatically after
/// upscaling (`sigma ~ 1.1`, `threshold = 4`) and respects manual strength/radius sliders.
pub(crate) fn apply_unsharp_mask(img: &mut RgbImage, settings: &Settings, was_upscaled: bool) {
    let active_strength = if settings.sharpness {
        settings.detail.min(100)
    } else if was_upscaled {
        25
    } else {
        0
    };
    if active_strength == 0 || img.width() < 4 || img.height() < 4 {
        return;
    }
    let raw_radius = if settings.unsharp_radius.is_finite() {
        settings.unsharp_radius
    } else {
        1.1
    };
    let sigma = raw_radius.clamp(0.5, 2.0);
    let gain = active_strength as f32 / 100.0;
    let cap = (6.0 + 12.0 * gain).round() as i16;
    let raw_sharp = imageops::unsharpen(img, sigma, 4);
    for (dst, sharp) in img.pixels_mut().zip(raw_sharp.pixels()) {
        for c in 0..3 {
            let delta = ((sharp.0[c] as i16 - dst.0[c] as i16) as f32 * gain)
                .round()
                .clamp(-cap as f32, cap as f32) as i16;
            dst.0[c] = (dst.0[c] as i16 + delta).clamp(0, 255) as u8;
        }
    }
}

/// Pipeline stage [Grayscale Guard]: convert low/medium anti-aliasing saturation fringe (`sat in 4..=45`)
/// into neutral grayscale `[l, l, l]` after badge/alarm removal.
pub(crate) fn apply_grayscale_guard(img: &mut RgbImage) {
    for px in img.pixels_mut() {
        let s = px_sat(px.0);
        if (4..=45).contains(&s) {
            let l = luma(px.0);
            px.0 = [l, l, l];
        }
    }
}

/// Shared post-resize filter chain for both preview proxies and final export canvases.
fn apply_post_filters_chain(
    img: &mut RgbImage,
    bg: [u8; 3],
    settings: &Settings,
    was_upscaled: bool,
) -> [u8; 3] {
    apply_background_snap(img, bg);
    apply_dark_boost(img, settings.dark_boost);
    apply_unsharp_mask(img, settings, was_upscaled);
    let neutral_bg = px_sat(bg) <= 4;
    if neutral_bg {
        apply_grayscale_guard(img);
    }
    let mut letterbox_px = RgbImage::from_pixel(1, 1, Rgb(bg));
    apply_dark_boost(&mut letterbox_px, settings.dark_boost);
    if neutral_bg {
        apply_grayscale_guard(&mut letterbox_px);
    }
    letterbox_px.get_pixel(0, 0).0
}

#[derive(Clone, Debug, Default)]
pub struct PostProcessReport {
    #[cfg(test)]
    pub upscaled: bool,
    #[cfg(test)]
    pub esrgan_used: bool,
    pub filters_applied: Vec<String>,
}

pub fn apply_post_filters_proxy(
    img: &mut RgbImage,
    bg: [u8; 3],
    settings: &Settings,
    was_upscaled: bool,
) -> PostProcessReport {
    apply_post_filters_chain(img, bg, settings, was_upscaled);
    PostProcessReport {
        #[cfg(test)]
        upscaled: was_upscaled,
        #[cfg(test)]
        esrgan_used: false,
        filters_applied: settings.applied_filters_summary(was_upscaled, false),
    }
}

#[cfg(test)]
pub fn enhance_detail(image: &mut RgbImage, amount: u8) {
    if amount == 0 {
        return;
    }
    let s = Settings {
        sharpness: true,
        detail: amount,
        unsharp_radius: 0.9,
        ..Settings::default()
    };
    apply_unsharp_mask(image, &s, false);
}

pub fn fit_with_report(
    img: &RgbImage,
    size: (u32, u32),
    bg: [u8; 3],
    settings: &Settings,
) -> (RgbImage, PostProcessReport) {
    let out_w = size.0.max(1);
    let out_h = size.1.max(1);
    if img.width() == 0 || img.height() == 0 {
        let canvas = RgbImage::from_pixel(out_w, out_h, Rgb(bg));
        return (
            canvas,
            PostProcessReport {
                #[cfg(test)]
                upscaled: false,
                #[cfg(test)]
                esrgan_used: false,
                filters_applied: settings.applied_filters_summary(false, false),
            },
        );
    }
    let target_scale = (out_w as f64 / img.width() as f64).min(out_h as f64 / img.height() as f64);
    let w = (img.width() as f64 * target_scale)
        .round()
        .clamp(1., out_w as f64) as u32;
    let h = (img.height() as f64 * target_scale)
        .round()
        .clamp(1., out_h as f64) as u32;
    let upscaled = w > img.width() || h > img.height();

    let esrgan_img = if upscaled || settings.super_res == crate::model::SuperResMode::ForceOn {
        try_realesrgan_4x(img, settings.super_res)
    } else {
        None
    };
    let esrgan_used = esrgan_img.is_some();
    let src_ref = esrgan_img.as_ref().unwrap_or(img);

    let mut resized = if src_ref.dimensions() == (w, h) {
        src_ref.clone()
    } else {
        let mut destination = RgbImage::new(w, h);
        let options = fast_image_resize::ResizeOptions::new().resize_alg(
            fast_image_resize::ResizeAlg::Convolution(fast_image_resize::FilterType::Lanczos3),
        );
        if fast_image_resize::Resizer::new()
            .resize(src_ref, &mut destination, &options)
            .is_err()
        {
            destination = imageops::resize(src_ref, w, h, FilterType::Lanczos3);
        }
        destination
    };

    // Exact post-resize sequence: Background Snap -> Dark-Boost -> Unsharp Mask -> Grayscale Guard
    let letterbox_bg = apply_post_filters_chain(&mut resized, bg, settings, upscaled);

    let mut canvas = RgbImage::from_pixel(out_w, out_h, Rgb(letterbox_bg));
    imageops::replace(
        &mut canvas,
        &resized,
        (out_w.saturating_sub(w) / 2) as i64,
        (out_h.saturating_sub(h) / 2) as i64,
    );
    let report = PostProcessReport {
        #[cfg(test)]
        upscaled,
        #[cfg(test)]
        esrgan_used,
        filters_applied: settings.applied_filters_summary(upscaled, esrgan_used),
    };
    (canvas, report)
}

#[cfg(test)]
pub(crate) fn fit(img: &RgbImage, size: (u32, u32), bg: [u8; 3], settings: &Settings) -> RgbImage {
    fit_with_report(img, size, bg, settings).0
}

#[cfg(test)]
mod tests {
    use super::*;
    fn heuristic_settings() -> Settings {
        Settings {
            onnx_seg_mode: crate::model::OnnxSegMode::Off,
            ..Settings::default()
        }
    }

    #[test]
    fn canvas_percent_cleanup_does_not_jump_past_the_real_unit_into_a_valve() {
        let img = RgbImage::from_pixel(800, 600, Rgb([192; 3]));
        let mut page = Page::new(0, "valve".into(), Source::Image("fixture".into()));
        for (kind, text, x, y, w, h) in [
            (Kind::Tag, "TV-2200-09", 0.17785, 0.45718, 0.03125, 0.01194),
            (Kind::Value, "40", 0.16129, 0.47707, 0.00625, 0.01370),
            (Kind::Unit, "%", 0.16785, 0.47707, 0.00750, 0.01370),
            (Kind::Unit, "%", 0.18223, 0.47221, 0.00875, 0.02387),
        ] {
            page.regions.push(Region {
                manual: false,
                remove: kind == Kind::Value,
                numeric_only: kind == Kind::Value,
                number_bbox: None,
                confidence: Some(0.99),
                engines_agreed: true,
                kind,
                text: text.into(),
                rect: BoxN { x, y, w, h },
            });
        }
        assert!(is_canvas_valve_percent_unit(&page.regions[2], &page, &img));
        assert!(!is_canvas_valve_percent_unit(&page.regions[3], &page, &img));
        let settings = Settings {
            remove_units: true,
            ..heuristic_settings()
        };
        assert!(region_is_removable(&page.regions[2], &page, &settings));
        assert!(!region_is_removable(&page.regions[3], &page, &settings));
        let mut oversized = page.regions[3].clone();
        oversized.rect.x = 0.20;
        oversized.rect.h = 0.04;
        assert!(suspect_duplicate_unit(&oversized, &page));
    }
    #[test]
    fn oversized_numeric_box_does_not_paint_over_indicator_or_canvas() {
        let mut img = RgbImage::from_pixel(400, 160, Rgb([192, 192, 192]));
        for y in 70..96 {
            for x in 100..240 {
                img.put_pixel(x, y, Rgb([220, 220, 220]));
            }
        }
        for x in 100..240 {
            img.put_pixel(x, 70, Rgb([127, 127, 127]));
            img.put_pixel(x, 95, Rgb([127, 127, 127]));
        }
        for y in 75..90 {
            for x in 145..157 {
                if !(148..154).contains(&x) || !(78..87).contains(&y) {
                    img.put_pixel(x, y, Rgb([24, 24, 24]));
                }
            }
        }
        let rect = BoxN {
            x: 140. / 400.,
            y: 60. / 160.,
            w: 30. / 400.,
            h: 45. / 160.,
        };
        remove_ink_with_protection(&mut img, rect, &[], &[], None);
        assert_eq!(
            img.get_pixel(150, 64).0,
            [192, 192, 192],
            "Outer canvas became a bright patch"
        );
        assert_eq!(
            img.get_pixel(150, 70).0,
            [127, 127, 127],
            "Indicator frame was erased"
        );
        assert_eq!(
            img.get_pixel(146, 82).0,
            [220, 220, 220],
            "Numeric ink was not removed"
        );
    }
    #[test]
    fn aligned_heading_and_number_do_not_leave_false_vertical_pipe_strokes() {
        let mut img = RgbImage::from_pixel(400, 160, Rgb([217, 217, 217]));
        // Heading stem, then a one-pixel blank row, then a numeric zero on the same columns.
        for y in 40..69 {
            for x in 110..113 {
                img.put_pixel(x, y, Rgb([24, 24, 24]));
            }
        }
        for y in 70..90 {
            for x in 110..123 {
                if !(113..120).contains(&x) || !(73..87).contains(&y) {
                    img.put_pixel(x, y, Rgb([24, 24, 24]));
                }
            }
        }
        let number = BoxN {
            x: 0.25,
            y: 70. / 160.,
            w: 0.15,
            h: 20. / 160.,
        };
        let heading = BoxN {
            x: 0.25,
            y: 40. / 160.,
            w: 0.15,
            h: 29. / 160.,
        };
        remove_ink_with_protection(&mut img, number, &[heading], &[], None);
        for y in 70..90 {
            for x in 110..123 {
                assert_eq!(
                    img.get_pixel(x, y).0,
                    [217, 217, 217],
                    "Digit residue at {x},{y}"
                );
            }
        }
        assert_eq!(img.get_pixel(111, 50).0, [24, 24, 24]);
    }
    use crate::model::{Region, Source};
    #[test]
    fn background_transfer_preserves_faint_gray_lines() {
        let mut image = RgbImage::from_pixel(50, 50, Rgb([217; 3]));
        for x in 5..45 {
            image.put_pixel(x, 25, Rgb([195; 3]));
        }
        let page = Page::new(0, "line".into(), Source::Image("fixture".into()));
        let settings = Settings {
            sharpness: false,
            ..heuristic_settings()
        };
        let output = clean(&DynamicImage::ImageRgb8(image.clone()), &page, &settings);
        assert_eq!(output.get_pixel(20, 25).0, [195; 3]);
        assert_eq!(output.get_pixel(20, 20).0, [217; 3]);
        let dark = clean(
            &DynamicImage::ImageRgb8(image),
            &page,
            &Settings {
                background: Some([30; 3]),
                ..settings
            },
        );
        assert!(dark.get_pixel(20, 25)[0] > 40);
        assert_eq!(dark.get_pixel(20, 20).0, [30; 3]);
    }
    #[test]
    fn bilateral_preserves_single_pixel_pipes_and_reduces_flat_noise() {
        let mut image = RgbImage::from_fn(41, 41, |x, y| {
            Rgb([if (x + y) % 2 == 0 { 210 } else { 220 }; 3])
        });
        for y in 2..39 {
            image.put_pixel(20, y, Rgb([30; 3]));
        }
        let output = denoise_edges(&image);
        for y in 3..38 {
            assert!(
                output.get_pixel(20, y)[0] < 35,
                "one-pixel pipe must survive"
            );
        }
        let source_deviation: i32 = (5..15)
            .map(|x| (image.get_pixel(x, 10)[0] as i32 - 215).abs())
            .sum();
        let output_deviation: i32 = (5..15)
            .map(|x| (output.get_pixel(x, 10)[0] as i32 - 215).abs())
            .sum();
        assert!(output_deviation < source_deviation);
    }
    #[test]
    fn adaptive_detail_leaves_flat_colors_unchanged_and_caps_halos() {
        let mut flat = RgbImage::from_pixel(32, 32, Rgb([70, 120, 180]));
        let reference = flat.clone();
        enhance_detail(&mut flat, 100);
        assert_eq!(flat, reference);
        let mut edge = RgbImage::from_fn(32, 32, |x, _| Rgb([if x < 16 { 80 } else { 180 }; 3]));
        let before = edge.clone();
        enhance_detail(&mut edge, 100);
        assert!(edge.get_pixel(15, 16)[0] < before.get_pixel(15, 16)[0]);
        for (a, b) in edge.pixels().zip(before.pixels()) {
            for c in 0..3 {
                assert!((a[c] as i16 - b[c] as i16).abs() <= 18);
            }
        }
    }
    #[test]
    fn units_preserved_by_default_and_removed_when_remove_units_enabled() {
        let mut input = RgbImage::from_pixel(100, 100, Rgb([255, 255, 255]));
        for (x, y) in [(20, 20), (60, 60), (85, 85)] {
            input.put_pixel(x, y, Rgb([200, 0, 0]));
        }
        let original = DynamicImage::ImageRgb8(input);
        let mut p = Page::new(0, "p".into(), Source::Image("x".into()));
        p.regions = vec![
            Region {
                manual: false,
                remove: true,
                numeric_only: true,
                number_bbox: None,
                confidence: Some(0.95),
                engines_agreed: true,
                text: "14".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 0.1,
                    y: 0.1,
                    w: 0.2,
                    h: 0.2,
                },
            },
            Region {
                manual: false,
                remove: true,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.95),
                engines_agreed: true,
                text: "bar".into(),
                kind: Kind::Unit,
                rect: BoxN {
                    x: 0.5,
                    y: 0.5,
                    w: 0.2,
                    h: 0.2,
                },
            },
        ];
        let mut s = Settings {
            background: Some([30, 30, 30]),
            ..heuristic_settings()
        };
        let a = clean(&original, &p, &s);
        // Default keeps engineering units intact while removing numeric values.
        assert_eq!(a.get_pixel(20, 20).0, [30, 30, 30]);
        assert_eq!(a.get_pixel(60, 60).0, [200, 0, 0]);
        assert_eq!(a.get_pixel(85, 85).0, [200, 0, 0]);

        // Enabling `remove_units` cleans Unit glyph ink too, without touching unrelated elements.
        s.remove_units = true;
        let b = clean(&original, &p, &s);
        assert_eq!(b.get_pixel(20, 20).0, [30, 30, 30]);
        assert_eq!(b.get_pixel(60, 60).0, [30, 30, 30]);
        assert_eq!(b.get_pixel(85, 85).0, [200, 0, 0]);

        // Disabling `remove_values` preserves numeric values even when checked in page regions.
        s.remove_values = false;
        s.remove_units = false;
        let c = clean(&original, &p, &s);
        assert_eq!(c.get_pixel(20, 20).0, [200, 0, 0]);
        assert_eq!(c.get_pixel(60, 60).0, [200, 0, 0]);

        p.regions.push(Region {
            manual: false,
            remove: true,
            numeric_only: false,
            number_bbox: None,
            confidence: None,
            engines_agreed: false,
            text: "protegido".into(),
            kind: Kind::Protect,
            rect: BoxN {
                x: 0.15,
                y: 0.15,
                w: 0.1,
                h: 0.1,
            },
        });
        s.remove_values = true;
        let protected = clean(&original, &p, &s);
        assert_eq!(protected.get_pixel(20, 20).0, [200, 0, 0]);
    }

    #[test]
    fn split_number_unit_handles_residual_horizontal_border_and_right_wall() {
        let mut img = RgbImage::from_pixel(140, 34, Rgb([221, 221, 221]));
        // Residual 2px horizontal line spanning full width near top inside crop (y=4..=5)
        for x in 0..140 {
            img.put_pixel(x, 4, Rgb([153, 153, 153]));
            img.put_pixel(x, 5, Rgb([153, 153, 153]));
        }
        // Clipped right vertical pill wall (x=136..138, y=4..29)
        for y in 4..29 {
            for x in 136..139 {
                img.put_pixel(x, y, Rgb([153, 153, 153]));
            }
        }
        // Dark glyphs: "0.33" around x=20..52, gap x=52..57, "Barg" around x=57..96
        for (gx0, gx1) in [(20, 27), (30, 32), (34, 41), (44, 52)] {
            for y in 11..23 {
                for x in gx0..gx1 {
                    img.put_pixel(x, y, Rgb([25, 25, 25]));
                }
            }
        }
        for (gx0, gx1) in [(57, 65), (67, 75), (77, 83), (85, 95)] {
            for y in 11..23 {
                for x in gx0..gx1 {
                    img.put_pixel(x, y, Rgb([25, 25, 25]));
                }
            }
        }
        let rect = BoxN {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        };
        let split = split_number_unit_by_ink_projection(&img, rect, 4, 4)
            .expect("must split cleanly despite residual border and right pill wall");
        let (nb, ub) = split;
        assert!(nb.x * 140.0 >= 18.0 && (nb.x + nb.w) * 140.0 <= 54.0);
        assert!(ub.x * 140.0 >= 55.0 && (ub.x + ub.w) * 140.0 <= 98.0);
    }

    #[test]
    fn remove_in_pill_alarm_icons_aborts_without_spilling_when_left_wall_missing() {
        let mut img = RgbImage::from_pixel(220, 50, Rgb([192, 192, 192]));
        // Draw bright pill on right half ONLY without closed left wall (open at x=90 into canvas #C0C0C0)
        for y in 14..=36 {
            for x in 90..200 {
                if y == 14 || y == 36 || x == 199 {
                    img.put_pixel(x, y, Rgb([153, 153, 153]));
                } else {
                    img.put_pixel(x, y, Rgb([221, 221, 221]));
                }
            }
        }
        let target = BoxN {
            x: 130.0 / 220.0,
            y: 18.0 / 50.0,
            w: 40.0 / 220.0,
            h: 14.0 / 50.0,
        };
        remove_in_pill_alarm_icons(&mut img, target, &[], &[]);
        // Outer gray canvas to the left must NEVER be painted #DDDDDD!
        assert_eq!(img.get_pixel(50, 25).0, [192, 192, 192]);
        assert_eq!(img.get_pixel(85, 25).0, [192, 192, 192]);
    }
    #[test]
    fn letterbox_preserves_aspect() {
        let input = RgbImage::from_pixel(100, 100, Rgb([200, 0, 0]));
        let out = fit(
            &input,
            (160, 90),
            [30, 30, 30],
            &Settings {
                sharpness: false,
                ..heuristic_settings()
            },
        );
        assert_eq!(out.get_pixel(0, 45).0, [30, 30, 30]);
        assert_eq!(out.get_pixel(80, 45).0, [200, 0, 0]);
    }
    #[test]
    fn manual_keep_with_low_ocr_confidence_wins_over_an_overlapping_removal() {
        let mut source = RgbImage::from_pixel(300, 80, Rgb([217; 3]));
        for y in 30..45 {
            for x in (110..120).chain(138..148) {
                source.put_pixel(x, y, Rgb([25; 3]));
            }
        }
        let mut page = Page::new(0, "overlap".into(), Source::Image("fixture".into()));
        let removal = Region {
            manual: false,
            remove: true,
            numeric_only: true,
            number_bbox: None,
            confidence: Some(0.99),
            engines_agreed: true,
            text: "28".into(),
            kind: Kind::Value,
            rect: BoxN {
                x: 108. / 300.,
                y: 28. / 80.,
                w: 42. / 300.,
                h: 19. / 80.,
            },
        };
        let mut keep = removal.clone();
        keep.rect.w = 14. / 300.;
        keep.text = "2".into();
        keep.manual = true;
        keep.remove = false;
        keep.confidence = Some(0.4);
        keep.engines_agreed = false;
        page.regions = vec![removal, keep];
        let settings = Settings {
            background: None,
            deskew: false,
            denoise: false,
            sharpness: false,
            trim_system_chrome: false,
            ..heuristic_settings()
        };
        let output = clean(&DynamicImage::ImageRgb8(source), &page, &settings);
        assert_eq!(output.get_pixel(114, 36).0, [25; 3]);
        assert_eq!(output.get_pixel(142, 36).0, [217; 3]);
    }
    #[test]
    fn only_checked_values_are_removed_with_crop_and_overlapping_masks() {
        let mut source = RgbImage::from_pixel(100, 100, Rgb([255, 255, 255]));
        source.put_pixel(25, 40, Rgb([200, 0, 0]));
        source.put_pixel(55, 40, Rgb([200, 0, 0]));
        let original = DynamicImage::ImageRgb8(source);
        let mut page = Page::new(0, "source".into(), Source::Image("source.jpg".into()));
        page.crop = BoxN {
            x: 0.1,
            y: 0.2,
            w: 0.8,
            h: 0.6,
        };
        page.regions = vec![
            Region {
                manual: true,
                remove: true,
                numeric_only: true,
                number_bbox: None,
                confidence: None,
                engines_agreed: false,
                text: "14.85".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 0.2,
                    y: 0.35,
                    w: 0.1,
                    h: 0.1,
                },
            },
            Region {
                manual: true,
                remove: false,
                numeric_only: true,
                number_bbox: None,
                confidence: None,
                engines_agreed: false,
                text: "68.2".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 0.5,
                    y: 0.35,
                    w: 0.1,
                    h: 0.1,
                },
            },
            Region {
                manual: false,
                remove: true,
                numeric_only: false,
                number_bbox: None,
                confidence: None,
                engines_agreed: false,
                text: "overlap".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 0.48,
                    y: 0.33,
                    w: 0.15,
                    h: 0.15,
                },
            },
        ];
        let settings = Settings {
            background: None,
            deskew: false,
            denoise: false,
            sharpness: false,
            ..Default::default()
        };
        let result = clean(&original, &page, &settings);
        assert_eq!(result.dimensions(), (80, 60));
        assert_eq!(result.get_pixel(15, 20).0, [255, 255, 255]);
        assert_eq!(result.get_pixel(45, 20).0, [200, 0, 0]);
        assert_eq!(original.to_rgb8().get_pixel(25, 40).0, [200, 0, 0]);
        page.regions[0].remove = false;
        assert_eq!(
            clean(&original, &page, &settings).get_pixel(15, 20).0,
            [200, 0, 0]
        );
        page.regions[1].remove = true;
        assert_eq!(
            clean(&original, &page, &settings).get_pixel(45, 20).0,
            [255, 255, 255]
        );
    }
    #[test]
    fn detects_large_display_without_footer() {
        let mut img = RgbImage::from_pixel(1000, 1000, Rgb([255, 255, 255]));
        for y in 200..700 {
            for x in 100..900 {
                img.put_pixel(x, y, Rgb([30, 30, 30]));
            }
        }
        let b = auto_crop(&DynamicImage::ImageRgb8(img));
        assert!((b.x - 0.1).abs() < 0.01);
        assert!((b.y - 0.2).abs() < 0.01);
        assert!((b.h - 0.5).abs() < 0.01);
    }

    #[test]
    fn detects_isa101_light_gray_display_ignoring_header_and_footer() {
        let mut img = RgbImage::from_pixel(1000, 1000, Rgb([255, 255, 255]));
        // Simulated sparse header/footer text lines
        for x in (80..500).step_by(6) {
            for y in 40..55 {
                img.put_pixel(x, y, Rgb([40, 40, 40]));
            }
            for y in 930..945 {
                img.put_pixel(x, y, Rgb([40, 40, 40]));
            }
        }
        // ISA-101 light gray (#E0E0E0) display block
        for y in 180..760 {
            for x in 120..920 {
                img.put_pixel(x, y, Rgb([224, 224, 224]));
            }
        }
        let b = auto_crop(&DynamicImage::ImageRgb8(img));
        assert!((b.x - 0.12).abs() < 0.01, "b={b:?}");
        assert!((b.y - 0.18).abs() < 0.01, "b={b:?}");
        assert!((b.w - 0.80).abs() < 0.01, "b={b:?}");
        assert!((b.h - 0.58).abs() < 0.01, "b={b:?}");
    }

    #[test]
    fn detects_framed_white_display_on_white_page() {
        let mut img = RgbImage::from_pixel(1000, 1000, Rgb([255, 255, 255]));
        for y in 150..750 {
            for x in 100..900 {
                if !(152..748).contains(&y) || !(102..898).contains(&x) {
                    img.put_pixel(x, y, Rgb([35, 45, 50]));
                }
            }
        }
        let b = auto_crop(&DynamicImage::ImageRgb8(img));
        assert!((b.x - 0.10).abs() < 0.01, "b={b:?}");
        assert!((b.y - 0.15).abs() < 0.01, "b={b:?}");
        assert!((b.w - 0.80).abs() < 0.01, "b={b:?}");
        assert!((b.h - 0.60).abs() < 0.01, "b={b:?}");
    }

    #[test]
    fn stray_margin_line_does_not_stretch_display_crop() {
        let mut img = RgbImage::from_pixel(1000, 1000, Rgb([255, 255, 255]));
        // Stray 2px vertical margin line at x=20..22
        for y in 50..950 {
            img.put_pixel(20, y, Rgb([30, 30, 30]));
            img.put_pixel(21, y, Rgb([30, 30, 30]));
        }
        // Actual display block at x=150..900, y=200..750
        for y in 200..750 {
            for x in 150..900 {
                img.put_pixel(x, y, Rgb([210, 210, 210]));
            }
        }
        let b = auto_crop(&DynamicImage::ImageRgb8(img));
        assert!((b.x - 0.15).abs() < 0.01, "b={b:?}");
        assert!((b.w - 0.75).abs() < 0.01, "b={b:?}");
    }

    #[test]
    fn detects_scada_with_toolbar_and_excludes_vertical_watermark_and_title_block() {
        let mut img = RgbImage::from_pixel(1200, 900, Rgb([255, 255, 255]));
        // Header logos + red divider line at top
        for x in 100..1000 {
            for y in 40..90 {
                if x % 30 < 12 {
                    img.put_pixel(x, y, Rgb([20, 40, 80]));
                }
            }
            img.put_pixel(x, 96, Rgb([200, 30, 30]));
        }
        // SCADA toolbar (y = 220..260) with small white icon/tab gaps, and body (y = 260..760)
        // Exact bounds: x in 120..960, y in 220..760
        for y in 220..260 {
            for x in 120..960 {
                let is_gap = (x / 18) % 5 == 0 && y > 226 && y < 252;
                let color = if is_gap {
                    [255, 255, 255]
                } else {
                    [198, 206, 212]
                };
                img.put_pixel(x, y, Rgb(color));
            }
        }
        for y in 260..760 {
            for x in 120..960 {
                img.put_pixel(x, y, Rgb([206, 206, 206]));
            }
        }
        // Right-margin vertical red watermark across white gutter (x = 985..1005)
        for y in 240..740 {
            for x in 985..1005 {
                if (y / 8) % 2 == 0 {
                    img.put_pixel(x, y, Rgb([210, 40, 40]));
                }
            }
        }
        // Bottom title block table (y = 810..870)
        for x in 120..960 {
            img.put_pixel(x, 810, Rgb([30, 30, 30]));
            img.put_pixel(x, 870, Rgb([30, 30, 30]));
        }
        for y in 810..=870 {
            img.put_pixel(120, y, Rgb([30, 30, 30]));
            img.put_pixel(959, y, Rgb([30, 30, 30]));
        }
        let b = auto_crop(&DynamicImage::ImageRgb8(img));
        assert!((b.x - 120.0 / 1200.0).abs() < 0.005, "x={}", b.x);
        assert!((b.y - 220.0 / 900.0).abs() < 0.005, "y={}", b.y);
        assert!(
            (b.x + b.w - 960.0 / 1200.0).abs() < 0.005,
            "right={}",
            b.x + b.w
        );
        assert!(
            (b.y + b.h - 760.0 / 900.0).abs() < 0.005,
            "bottom={}",
            b.y + b.h
        );
    }

    #[test]
    fn trim_margin_strips_one_sided_white_and_offwhite_borders() {
        let mut img = RgbImage::from_pixel(1000, 800, Rgb([255, 255, 255]));
        // Real display content occupies x=120..880, y=150..680
        for y in 150..680 {
            for x in 120..880 {
                img.put_pixel(x, y, Rgb([214, 214, 214]));
            }
        }
        // Off-white anti-aliased fringe just outside right and bottom
        for y in 150..684 {
            for x in 880..884 {
                img.put_pixel(x, y, Rgb([246, 246, 246]));
            }
        }
        // Base box starts tightly on top/left, with extra white padding on right/bottom
        let base = BoxN {
            x: 0.12,
            y: 0.1875,
            w: 0.84,
            h: 0.72,
        };
        let trimmed = trim_margin(&DynamicImage::ImageRgb8(img), base);
        assert!((trimmed.x - 0.12).abs() < 0.005, "trimmed={trimmed:?}");
        assert!((trimmed.y - 0.1875).abs() < 0.005, "trimmed={trimmed:?}");
        assert!(
            (trimmed.x + trimmed.w - 0.88).abs() < 0.005,
            "trimmed={trimmed:?}"
        );
        assert!(
            (trimmed.y + trimmed.h - 0.85).abs() < 0.005,
            "trimmed={trimmed:?}"
        );
    }

    #[test]
    fn pixel_mask_preserves_gradient_indicator_background_and_touching_borders() {
        // Outer white canvas, shaded gradient indicator box (x=40..240, y=40..100) with dark 1px border.
        let mut img = RgbImage::from_pixel(300, 160, Rgb([235, 235, 235]));
        let grad = |x: u32, y: u32| -> [u8; 3] {
            let r = (165 + (x - 40) / 8).min(255) as u8;
            let g = (180 + (y - 40) / 2).min(255) as u8;
            let b = (195 + (x - 40) / 10).min(255) as u8;
            [r, g, b]
        };
        for y in 40..100 {
            for x in 40..240 {
                img.put_pixel(x, y, Rgb(grad(x, y)));
            }
        }
        // Dark 1px indicator border around box.
        for x in 40..240 {
            img.put_pixel(x, 40, Rgb([20, 25, 30]));
            img.put_pixel(x, 99, Rgb([20, 25, 30]));
        }
        for y in 40..100 {
            img.put_pixel(40, y, Rgb([20, 25, 30]));
            img.put_pixel(239, y, Rgb([20, 25, 30]));
        }
        // Draw numeric stroke starting at y=41 (touching dark border y=40 without erasing it),
        // core OCR clips last column at x=121..125, plus adjacent unit glyph `Bar` at x=142..165.
        for y in 41..64 {
            for x in 80..=125 {
                if x < 92 || (x > 116 && y >= 50) {
                    img.put_pixel(x, y, Rgb([15, 65, 160]));
                }
            }
        }
        for y in 48..64 {
            for x in 142..165 {
                img.put_pixel(x, y, Rgb([30, 30, 30]));
            }
        }
        let mut page = Page::new(0, "grad".into(), Source::Image("grad.png".into()));
        page.regions = vec![
            Region {
                manual: false,
                remove: true,
                numeric_only: true,
                number_bbox: None,
                confidence: Some(0.95),
                engines_agreed: true,
                text: "-0.00".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 80.0 / 300.0,
                    y: 48.0 / 160.0,
                    w: 41.0 / 300.0, // clips right edge of second component at x=121..125
                    h: 16.0 / 160.0,
                },
            },
            Region {
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.95),
                engines_agreed: true,
                text: "Bar".into(),
                kind: Kind::Unit,
                rect: BoxN {
                    x: 142.0 / 300.0,
                    y: 48.0 / 160.0,
                    w: 24.0 / 300.0,
                    h: 16.0 / 160.0,
                },
            },
        ];
        let out = clean(&DynamicImage::ImageRgb8(img), &page, &heuristic_settings());
        // Core and clipped right digit pixels removed and reconstructed close to local gradient.
        for &(px, py) in &[(85, 55), (123, 55)] {
            let got = out.get_pixel(px, py).0;
            let expected = grad(px, py);
            for c in 0..3 {
                assert!(
                    (got[c] as i32 - expected[c] as i32).abs() <= 12,
                    "({px},{py}) got={got:?} expected={expected:?}"
                );
            }
        }
        // Top border line touching the digit survived intact.
        for x in 42..238 {
            assert_eq!(
                out.get_pixel(x, 40).0,
                [20, 25, 30],
                "border damaged at x={x}"
            );
        }
        // Adjacent unit `Bar` survived untouched.
        assert_eq!(out.get_pixel(150, 55).0, [30, 30, 30]);
        // Indicator gradient outside ink mask survived untouched (not replaced by global canvas color).
        assert_eq!(out.get_pixel(200, 80).0, grad(200, 80));
    }

    #[test]
    fn pixel_mask_cleans_antialiasing_and_ignores_unconfirmed_legacy_masks() {
        let mut img = RgbImage::from_pixel(160, 100, Rgb([217, 217, 217]));
        // Confirmed digit stroke + 1px antialiasing fringe
        for y in 30..45 {
            img.put_pixel(40, y, Rgb([20, 20, 20]));
            img.put_pixel(41, y, Rgb([140, 140, 140]));
        }
        // Legacy unconfirmed mask area with `numeric_only: false`
        img.put_pixel(110, 35, Rgb([200, 0, 0]));
        let mut page = Page::new(0, "aa".into(), Source::Image("aa.png".into()));
        page.regions = vec![
            Region {
                manual: false,
                remove: true,
                numeric_only: true,
                number_bbox: None,
                confidence: Some(0.95),
                engines_agreed: true,
                text: "1".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 38.0 / 160.0,
                    y: 29.0 / 100.0,
                    w: 6.0 / 160.0,
                    h: 17.0 / 100.0,
                },
            },
            Region {
                manual: true,
                remove: true,
                numeric_only: false,
                number_bbox: None,
                confidence: None,
                engines_agreed: false,
                text: "legacy".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 100.0 / 160.0,
                    y: 25.0 / 100.0,
                    w: 20.0 / 160.0,
                    h: 20.0 / 100.0,
                },
            },
        ];
        let out = clean(&DynamicImage::ImageRgb8(img), &page, &heuristic_settings());
        assert_eq!(out.get_pixel(40, 37).0, [217, 217, 217]);
        assert!(
            out.get_pixel(41, 37).0[0] >= 210,
            "AA fringe not cleaned: {:?}",
            out.get_pixel(41, 37).0
        );
        // Unconfirmed legacy mask must NEVER erase pixels.
        assert_eq!(out.get_pixel(110, 35).0, [200, 0, 0]);
    }

    #[test]
    fn ink_projection_splits_separated_number_and_unit_but_rejects_touching_ink() {
        let mut img = RgbImage::from_pixel(200, 60, Rgb([217, 217, 217]));
        // Draw `28` at x=20..42 and `DegC` at x=54..100 (wide clear valley 42..54)
        for y in 20..36 {
            for x in 20..28 {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
            for x in 32..42 {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
            for x in 54..66 {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
            for x in 69..78 {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
            for x in 81..90 {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
            for x in 93..102 {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
        }
        let rect = BoxN {
            x: 18.0 / 200.0,
            y: 18.0 / 60.0,
            w: 88.0 / 200.0,
            h: 20.0 / 60.0,
        };
        let (nb, ub) = split_number_unit_by_ink_projection(&img, rect, 2, 4).unwrap();
        assert!(nb.x + nb.w <= 46.0 / 200.0, "nb={nb:?}");
        assert!(ub.x >= 50.0 / 200.0, "ub={ub:?}");

        // Solid unsplit touching ink -> must refuse proportional guesswork and return None
        let mut solid = RgbImage::from_pixel(200, 60, Rgb([217, 217, 217]));
        for y in 20..36 {
            for x in 20..102 {
                solid.put_pixel(x, y, Rgb([20, 20, 20]));
            }
        }
        assert!(split_number_unit_by_ink_projection(&solid, rect, 2, 4).is_none());

        // Single-digit number + wide unit ("5 m3/hr" / "0 MMSCF" -> ~10% frac, 2px gap vs 1px intra-unit gaps)
        let mut narrow_num = RgbImage::from_pixel(160, 40, Rgb([217, 217, 217]));
        for y in 12..24 {
            // Digit `0` at x=12..18
            for x in 12..18 {
                narrow_num.put_pixel(x, y, Rgb([20, 20, 20]));
            }
            // 2px space (18..20), then `MMSCF` with 1px letter gaps
            for &(gx0, gx1) in &[(20, 27), (28, 35), (36, 42), (43, 49), (50, 56)] {
                for x in gx0..gx1 {
                    narrow_num.put_pixel(x, y, Rgb([20, 20, 20]));
                }
            }
        }
        let nrect = BoxN {
            x: 11.0 / 160.0,
            y: 10.0 / 40.0,
            w: 47.0 / 160.0,
            h: 16.0 / 40.0,
        };
        let (nb1, ub1) = split_number_unit_by_ink_projection(&narrow_num, nrect, 1, 5).unwrap();
        assert!(nb1.x + nb1.w <= 19.0 / 160.0, "nb1={nb1:?}");
        assert!(ub1.x >= 19.5 / 160.0, "ub1={ub1:?}");
    }

    #[test]
    fn adjacent_zero_gap_unit_box_does_not_block_digit_removal() {
        let mut img = RgbImage::from_pixel(120, 60, Rgb([221, 221, 221]));
        // Draw realistic glyph strokes for `5` at x=30..44, y=20..36 and `%` at x=50..62
        for x in 31..43 {
            for dy in [20u32, 21, 27, 28, 34, 35] {
                img.put_pixel(x, dy, Rgb([20, 20, 20]));
            }
        }
        for y in 20..28 {
            img.put_pixel(31, y, Rgb([20, 20, 20]));
            img.put_pixel(32, y, Rgb([20, 20, 20]));
        }
        for y in 27..36 {
            img.put_pixel(41, y, Rgb([20, 20, 20]));
            img.put_pixel(42, y, Rgb([20, 20, 20]));
        }
        for y in 20..36 {
            for x in 51..54 {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
        }
        let mut page = Page::new(0, "adj".into(), Source::Image("adj.png".into()));
        page.regions = vec![
            Region {
                manual: false,
                remove: true,
                numeric_only: true,
                number_bbox: None,
                confidence: Some(0.99),
                engines_agreed: true,
                text: "5".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 28.0 / 120.0,
                    y: 18.0 / 60.0,
                    w: 19.0 / 120.0, // ends at x=47.0
                    h: 20.0 / 60.0,
                },
            },
            Region {
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.99),
                engines_agreed: false,
                text: "%".into(),
                kind: Kind::Unit,
                rect: BoxN {
                    x: 47.0 / 120.0, // starts immediately at 47.0 (zero gap)
                    y: 18.0 / 60.0,
                    w: 17.0 / 120.0,
                    h: 20.0 / 60.0,
                },
            },
        ];
        let out = clean(&DynamicImage::ImageRgb8(img), &page, &heuristic_settings());
        assert_eq!(out.get_pixel(36, 20).0, [221, 221, 221]);
        assert_eq!(out.get_pixel(41, 31).0, [221, 221, 221]);
        assert_eq!(out.get_pixel(52, 28).0, [20, 20, 20]);
    }

    #[test]
    fn ink_projection_splits_indicator_pill_with_border_and_trailing_badge() {
        // Dark outer SCADA canvas [192,192,192], yellow borders at top/bottom,
        // light pill [221,221,221] inside containing "0.28" + "Barg" + 35px chasm + "[M]".
        let mut img = RgbImage::from_pixel(260, 50, Rgb([192, 192, 192]));
        for y in 8..42 {
            for x in 10..250 {
                img.put_pixel(x, y, Rgb([221, 221, 221]));
            }
        }
        for x in 10..250 {
            img.put_pixel(x, 8, Rgb([200, 170, 0]));
            img.put_pixel(x, 41, Rgb([200, 170, 0]));
        }
        for y in 16..34 {
            // "0.28" at x=30..72
            for &(x0, x1) in &[(30, 38), (41, 44), (47, 57), (60, 72)] {
                for x in x0..x1 {
                    img.put_pixel(x, y, Rgb([20, 20, 20]));
                }
            }
            // 6px space (72..78), then "Barg" at x=78..126
            for &(x0, x1) in &[(78, 89), (92, 102), (105, 113), (116, 126)] {
                for x in x0..x1 {
                    img.put_pixel(x, y, Rgb([20, 20, 20]));
                }
            }
            // 36px chasm (126..162), then "[M]" badge at x=162..190
            for x in 162..190 {
                img.put_pixel(x, y, Rgb([150, 150, 150]));
            }
        }
        let rect = BoxN {
            x: 8.0 / 260.0,
            y: 6.0 / 50.0,
            w: 200.0 / 260.0,
            h: 38.0 / 50.0,
        };
        let (nb, ub) = split_number_unit_by_ink_projection(&img, rect, 4, 4).unwrap();
        assert!(nb.x + nb.w <= 75.0 / 260.0, "nb={nb:?}");
        assert!(
            ub.x >= 76.0 / 260.0 && ub.x + ub.w <= 130.0 / 260.0,
            "ub={ub:?}"
        );
    }

    #[test]
    fn removes_pill_alarm_triangle_and_dark_status_off_preserving_borders_and_gray_badge() {
        let mut img = RgbImage::from_pixel(300, 140, Rgb([192, 192, 192]));
        // White pill at y=16..42, x=20..220 with cyan border and cyan `[v]` triangle at x=26..38
        for y in 16..42 {
            for x in 20..220 {
                img.put_pixel(x, y, Rgb([236, 236, 236]));
            }
        }
        for x in 20..220 {
            img.put_pixel(x, 16, Rgb([0, 165, 185]));
            img.put_pixel(x, 41, Rgb([0, 165, 185]));
        }
        for y in 16..42 {
            img.put_pixel(20, y, Rgb([0, 165, 185]));
            img.put_pixel(219, y, Rgb([0, 165, 185]));
        }
        for y in 23..35 {
            for x in 26..37 {
                img.put_pixel(x, y, Rgb([0, 175, 195]));
            }
        }
        // `1.24` strokes at x=90..130
        for y in 22..36 {
            for x in 95..100 {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
        }
        // Neutral gray `[D]` badge inside white pill at y=58..82, x=20..220 -> must NOT be removed
        for y in 58..82 {
            for x in 20..220 {
                img.put_pixel(x, y, Rgb([236, 236, 236]));
            }
        }
        for x in 20..220 {
            img.put_pixel(x, 58, Rgb([130, 130, 130]));
            img.put_pixel(x, 81, Rgb([130, 130, 130]));
        }
        for y in 64..76 {
            for x in 26..37 {
                img.put_pixel(x, y, Rgb([95, 95, 95]));
            }
            for x in 95..100 {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
        }
        // Dark gray status cell `[ OFF ]` at y=96..126, x=20..120
        for y in 96..126 {
            for x in 20..120 {
                img.put_pixel(x, y, Rgb([125, 125, 125]));
            }
        }
        for x in 20..120 {
            img.put_pixel(x, 96, Rgb([30, 30, 30]));
            img.put_pixel(x, 125, Rgb([30, 30, 30]));
        }
        // Draw realistic thin strokes for `O F F` inside dark gray status cell
        for y in 104..118 {
            img.put_pixel(56, y, Rgb([20, 20, 20]));
            img.put_pixel(62, y, Rgb([20, 20, 20]));
            img.put_pixel(68, y, Rgb([20, 20, 20]));
            img.put_pixel(78, y, Rgb([20, 20, 20]));
        }
        for x in 56..63 {
            img.put_pixel(x, 104, Rgb([20, 20, 20]));
            img.put_pixel(x, 117, Rgb([20, 20, 20]));
        }
        for x in 68..74 {
            img.put_pixel(x, 104, Rgb([20, 20, 20]));
            img.put_pixel(x, 110, Rgb([20, 20, 20]));
        }
        for x in 78..84 {
            img.put_pixel(x, 104, Rgb([20, 20, 20]));
            img.put_pixel(x, 110, Rgb([20, 20, 20]));
        }

        let mut page = Page::new(0, "status".into(), Source::Image("s.png".into()));
        page.regions = vec![
            Region {
                manual: false,
                remove: true,
                numeric_only: true,
                number_bbox: None,
                confidence: Some(0.95),
                engines_agreed: true,
                text: "1.24".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 88.0 / 300.0,
                    y: 20.0 / 140.0,
                    w: 45.0 / 300.0,
                    h: 18.0 / 140.0,
                },
            },
            Region {
                manual: false,
                remove: true,
                numeric_only: true,
                number_bbox: None,
                confidence: Some(0.95),
                engines_agreed: true,
                text: "0.0".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 88.0 / 300.0,
                    y: 62.0 / 140.0,
                    w: 45.0 / 300.0,
                    h: 16.0 / 140.0,
                },
            },
            Region {
                manual: false,
                remove: true,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.95),
                engines_agreed: true,
                text: "OFF".into(),
                kind: Kind::Status,
                rect: BoxN {
                    x: 50.0 / 300.0,
                    y: 102.0 / 140.0,
                    w: 40.0 / 300.0,
                    h: 18.0 / 140.0,
                },
            },
        ];

        // With `remove_colored_borders: false`, cyan pill border is preserved intact.
        let out_keep_borders = clean(
            &DynamicImage::ImageRgb8(img.clone()),
            &page,
            &Settings {
                remove_colored_borders: false,
                ..heuristic_settings()
            },
        );
        assert!(
            out_keep_borders.get_pixel(31, 28).0[0] > 215,
            "cyan alarm triangle must be erased"
        );
        assert_eq!(out_keep_borders.get_pixel(100, 16).0, [0, 165, 185]);

        // With default settings (`remove_colored_borders: true`), cyan border is ALSO removed
        // back to neutral canvas while neutral borders and [D] badge remain intact.
        let out = clean(&DynamicImage::ImageRgb8(img), &page, &heuristic_settings());
        assert!(
            out.get_pixel(31, 28).0[0] > 215,
            "cyan alarm triangle must be erased"
        );
        assert_eq!(out.get_pixel(100, 16).0, [192, 192, 192]);
        // Neutral gray [D] badge intact
        assert_eq!(out.get_pixel(31, 70).0, [95, 95, 95]);
        // Dark gray OFF status erased, cell border intact
        assert!(out.get_pixel(56, 111).0[0] > 100, "OFF text must be erased");
        assert!(out.get_pixel(68, 111).0[0] > 100, "OFF F1 must be erased");
        assert!(out.get_pixel(78, 111).0[0] > 100, "OFF F2 must be erased");
        assert_eq!(out.get_pixel(70, 96).0, [30, 30, 30]);
    }

    #[test]
    fn split_number_unit_truncates_leading_saturated_sliver_and_trailing_faint_badge() {
        let mut img = RgbImage::from_pixel(300, 120, Rgb([221, 221, 221]));
        let draw_block = |im: &mut RgbImage, x0: u32, x1: u32, y0: u32, y1: u32, c: [u8; 3]| {
            for y in y0..y1 {
                for x in x0..x1 {
                    im.put_pixel(x, y, Rgb(c));
                }
            }
        };

        // Case (a): leading cyan triangle sliver (x=20..24) + 26px gap + "1.17 Barg" (x=50..103)
        draw_block(&mut img, 20, 115, 21, 23, [0, 165, 185]);
        draw_block(&mut img, 20, 115, 47, 49, [0, 165, 185]);
        draw_block(&mut img, 20, 24, 28, 42, [0, 165, 185]);
        for &(x0, x1) in &[(50, 54), (56, 58), (60, 64), (66, 71)] {
            draw_block(&mut img, x0, x1, 27, 41, [15, 15, 15]);
        }
        for &(x0, x1) in &[(76, 82), (84, 89), (91, 96), (98, 103)] {
            draw_block(&mut img, x0, x1, 27, 41, [15, 15, 15]);
        }
        let rect_a = BoxN {
            x: 20.0 / 300.0,
            y: 20.0 / 120.0,
            w: 100.0 / 300.0,
            h: 30.0 / 120.0,
        };
        let (num_a, unit_a) = split_number_unit_by_ink_projection(&img, rect_a, 4, 4)
            .expect("must trim leading cyan sliver and split '1.17' vs 'Barg'");
        assert!(
            num_a.x >= 49.0 / 300.0 && num_a.x + num_a.w <= 75.5 / 300.0,
            "num_a={num_a:?} should cover '1.17' without sliver or 'Barg'"
        );
        assert!(
            unit_a.x >= 75.0 / 300.0 && unit_a.x <= 77.0 / 300.0,
            "unit_a={unit_a:?} should start cleanly at 'Barg'"
        );

        // Case (b): "28 DegC" (x=25..80) + 28px gap + faint gray [M] badge (x=108..124)
        for &(x0, x1) in &[(25, 31), (33, 39)] {
            draw_block(&mut img, x0, x1, 68, 84, [15, 15, 15]);
        }
        for &(x0, x1) in &[(44, 52), (54, 61), (63, 70), (72, 80)] {
            draw_block(&mut img, x0, x1, 68, 84, [15, 15, 15]);
        }
        draw_block(&mut img, 108, 124, 68, 84, [125, 125, 125]);
        let rect_b = BoxN {
            x: 20.0 / 300.0,
            y: 60.0 / 120.0,
            w: 115.0 / 300.0,
            h: 34.0 / 120.0,
        };
        let (num_b, unit_b) = split_number_unit_by_ink_projection(&img, rect_b, 2, 4)
            .expect("must truncate trailing faint [M] badge and split '28' vs 'DegC'");
        assert!(
            num_b.x + num_b.w <= 43.5 / 300.0,
            "num_b={num_b:?} must not intrude on 'D' of DegC"
        );
        assert!(
            unit_b.x >= 43.0 / 300.0 && unit_b.x + unit_b.w <= 82.0 / 300.0,
            "unit_b={unit_b:?} must cover 'DegC' without trailing [M]"
        );
    }

    #[test]
    fn clean_faceplate_residuals_erases_stray_dots_right_l_flag_and_micro_speck_preserving_units_and_dashes(
    ) {
        let mut img = RgbImage::from_pixel(320, 140, Rgb([192, 192, 192]));
        // Draw faceplate frame x=40..=210, y=40..=72 with bright interior #DDDDDD
        for y in 40..=72 {
            for x in 40..=210 {
                let is_border = x == 40 || x == 210 || y == 40 || y == 72;
                img.put_pixel(
                    x,
                    y,
                    Rgb(if is_border {
                        [130, 130, 130]
                    } else {
                        [221, 221, 221]
                    }),
                );
            }
        }
        // Protected "DAY" at x=46..72, y=48..62
        for y in 48..62 {
            for x in 46..72 {
                img.put_pixel(x, y, Rgb([45, 45, 45]));
            }
        }
        // Stray ".." dark fragments left of unit at x=96..102, y=58..61
        // Canvas exposed beside an irregular/oversized OCR readout must not be painted
        // with the brighter faceplate background during residual cleanup.
        for y in 46..65 {
            for x in 78..91 {
                img.put_pixel(x, y, Rgb([192, 192, 192]));
            }
        }
        // A thin frame fragment reaching the search window edge is protected geometry.
        for x in 41..90 {
            img.put_pixel(x, 44, Rgb([130, 130, 130]));
        }
        for y in 58..61 {
            for x in [96, 97, 100, 101] {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
        }
        // Engineering unit "MMSCFD" at x=122..182, y=48..63
        for y in 48..63 {
            for x in 122..182 {
                img.put_pixel(x, y, Rgb([18, 18, 18]));
            }
        }
        // Embedded dark-gray [M] square inside faceplate right end at x=190..=204, y=46..=66
        for y in 46..=66 {
            for x in 190..=204 {
                let is_letter = (194..=200).contains(&x) && (50..=62).contains(&y);
                img.put_pixel(
                    x,
                    y,
                    Rgb(if is_letter {
                        [245, 245, 245]
                    } else {
                        [115, 115, 115]
                    }),
                );
            }
        }
        // OCR-missed right-edge "L" flag outside faceplate at x=218..=226, y=50..=65
        for y in 50..=65 {
            img.put_pixel(219, y, Rgb([20, 20, 20]));
            img.put_pixel(220, y, Rgb([20, 20, 20]));
        }
        for x in 219..=226 {
            img.put_pixel(x, 64, Rgb([20, 20, 20]));
            img.put_pixel(x, 65, Rgb([20, 20, 20]));
        }
        // Isolated micro-artifact (2x3 = 6 px) below faceplate on #C0C0C0 at x=110..112, y=84..87
        for y in 84..87 {
            for x in 110..112 {
                img.put_pixel(x, y, Rgb([25, 25, 25]));
            }
        }
        // Dashed signal line above faceplate at y=24 (5px dashes separated by 4px gaps) -> preserved!
        for base_x in [60u32, 69, 78, 87] {
            for x in base_x..(base_x + 5) {
                img.put_pixel(x, 24, Rgb([45, 45, 45]));
            }
        }

        let mut page = Page::new(0, "fp".into(), Source::Image("fp.png".into()));
        page.regions = vec![
            Region {
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.99),
                engines_agreed: false,
                text: "DAY".into(),
                kind: Kind::Label,
                rect: BoxN {
                    x: 45.0 / 320.0,
                    y: 47.0 / 140.0,
                    w: 28.0 / 320.0,
                    h: 16.0 / 140.0,
                },
            },
            Region {
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.99),
                engines_agreed: false,
                text: "MMSCFD".into(),
                kind: Kind::Unit,
                rect: BoxN {
                    x: 122.0 / 320.0,
                    y: 48.0 / 140.0,
                    w: 60.0 / 320.0,
                    h: 15.0 / 140.0,
                },
            },
        ];
        let hard_prot = vec![page.regions[0].rect];
        let soft_units = vec![page.regions[1].rect];
        let settings = Settings {
            sharpness: false,
            deskew: false,
            ..heuristic_settings()
        };
        let source_for_seg = img.clone();
        // Semantic protection covering one end must not split a connected frame
        // into a short fragment that the residual cleaner then mistakes for ink.
        let mut connected_frame = source_for_seg.clone();
        for x in 41..111 {
            connected_frame.put_pixel(x, 52, Rgb([130; 3]));
        }
        let mut no_model = connected_frame.clone();
        clean_faceplate_residuals(
            &mut no_model,
            &page,
            &settings,
            &hard_prot,
            &soft_units,
            &[false, false],
            None,
        );
        let partial_static = segmentation::Layer::static_test_prediction(
            &connected_frame,
            BoxN {
                x: 40. / 320.,
                y: 48. / 140.,
                w: 60. / 320.,
                h: 9. / 140.,
            },
        );
        clean_faceplate_residuals(
            &mut connected_frame,
            &page,
            &settings,
            &hard_prot,
            &soft_units,
            &[false, false],
            Some(&partial_static),
        );
        assert_eq!(no_model.get_pixel(105, 52).0, [130; 3]);
        assert_eq!(connected_frame.get_pixel(105, 52).0, [130; 3]);
        clean_faceplate_residuals(
            &mut img,
            &page,
            &settings,
            &hard_prot,
            &soft_units,
            &[false, false],
            None,
        );

        let mut collaborative = source_for_seg.clone();
        let mut layer = segmentation::Layer::static_test_prediction(
            &source_for_seg,
            BoxN {
                x: 210. / 320.,
                y: 45. / 140.,
                w: 28. / 320.,
                h: 28. / 140.,
            },
        );
        let before = layer.snapshot(&collaborative, None);
        clean_faceplate_residuals(
            &mut collaborative,
            &page,
            &settings,
            &hard_prot,
            &soft_units,
            &[false, false],
            Some(&layer),
        );
        layer.confirm_snapshot(before, &collaborative);
        layer.apply(&mut collaborative, &page, &settings);
        assert_eq!(
            collaborative.get_pixel(220, 56).0,
            [192; 3],
            "Validated right-edge flags must not reappear as static text"
        );
        assert_eq!(collaborative.get_pixel(150, 55).0, [18; 3]);
        assert_eq!(collaborative.get_pixel(71, 24).0, [45; 3]);

        // Stray ".." erased, embedded [M] erased, right-edge "L" erased, micro-speck erased
        assert_eq!(img.get_pixel(97, 59).0, [221, 221, 221]);
        assert_eq!(img.get_pixel(196, 55).0, [221, 221, 221]);
        assert_eq!(img.get_pixel(220, 56).0, [192, 192, 192]);
        assert_eq!(img.get_pixel(111, 85).0, [192, 192, 192]);
        assert_eq!(img.get_pixel(84, 55).0, [192, 192, 192]);
        assert_eq!(img.get_pixel(80, 44).0, [130, 130, 130]);
        // Protected DAY, unit MMSCFD, and dashed signal line preserved
        assert_eq!(img.get_pixel(58, 55).0, [45, 45, 45]);
        assert_eq!(img.get_pixel(150, 55).0, [18, 18, 18]);
        assert_eq!(img.get_pixel(71, 24).0, [45, 45, 45]);
    }

    #[test]
    fn background_snap_clamps_near_target_preserving_faint_lines() {
        let mut img = RgbImage::from_pixel(24, 24, Rgb([190, 195, 191]));
        for x in 2..22 {
            img.put_pixel(x, 12, Rgb([180, 180, 180]));
        }
        apply_background_snap(&mut img, [192, 192, 192]);
        assert_eq!(img.get_pixel(5, 5).0, [192, 192, 192]);
        assert_eq!(img.get_pixel(10, 12).0, [180, 180, 180]);
    }

    #[test]
    fn area_filter_removes_orphan_specks_under_12px_preserving_dashes() {
        let mut img = RgbImage::from_pixel(160, 80, Rgb([192, 192, 192]));
        // Orphan 2x3 speck inside a removed Value region at x=50..52, y=35..38
        for y in 35..38 {
            for x in 50..52 {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
        }
        // Horizontal dashed line inside region at y=55 (5px dashes every 9px)
        for bx in [35u32, 44, 53, 62] {
            for x in bx..(bx + 5) {
                img.put_pixel(x, 55, Rgb([25, 25, 25]));
            }
        }
        let mut page = Page::new(0, "area".into(), Source::Image("a.png".into()));
        page.regions.push(Region {
            manual: false,
            remove: true,
            numeric_only: true,
            number_bbox: None,
            confidence: Some(0.95),
            engines_agreed: true,
            text: "12.5".into(),
            kind: Kind::Value,
            rect: BoxN {
                x: 30.0 / 160.0,
                y: 25.0 / 80.0,
                w: 50.0 / 160.0,
                h: 40.0 / 80.0,
            },
        });
        apply_area_filter(&mut img, &page, &heuristic_settings(), &[], &[], &[false]);
        assert_eq!(img.get_pixel(51, 36).0, [192, 192, 192]);
        assert_eq!(img.get_pixel(46, 55).0, [25, 25, 25]);
    }

    #[test]
    fn dark_boost_only_darkens_below_luma_110_preserving_canvas_and_faceplates() {
        let mut img = RgbImage::from_pixel(20, 20, Rgb([192, 192, 192]));
        img.put_pixel(5, 5, Rgb([221, 221, 221]));
        img.put_pixel(10, 10, Rgb([50, 50, 50]));
        apply_dark_boost(&mut img, 80);
        assert_eq!(img.get_pixel(2, 2).0, [192, 192, 192]);
        assert_eq!(img.get_pixel(5, 5).0, [221, 221, 221]);
        assert!(img.get_pixel(10, 10).0[0] < 45);
    }

    #[test]
    fn grayscale_guard_neutralizes_low_saturation_fringe_preserving_strong_colors() {
        let mut img = RgbImage::from_pixel(20, 20, Rgb([192, 192, 192]));
        img.put_pixel(5, 5, Rgb([180, 150, 150])); // sat = 30 -> neutralized
        img.put_pixel(10, 10, Rgb([220, 40, 40])); // sat = 180 -> kept
        apply_grayscale_guard(&mut img);
        let g = img.get_pixel(5, 5).0;
        assert_eq!(g[0], g[1]);
        assert_eq!(g[1], g[2]);
        assert_eq!(img.get_pixel(10, 10).0, [220, 40, 40]);
    }

    #[test]
    fn post_processing_pipeline_unsharp_preserves_1px_lines_without_halos() {
        let img = RgbImage::from_fn(60, 60, |x, _| Rgb([if x == 30 { 35 } else { 192 }; 3]));
        let settings = Settings {
            dark_boost: 30,
            sharpness: true,
            detail: 45,
            unsharp_radius: 1.1,
            super_res: crate::model::SuperResMode::Off,
            ..heuristic_settings()
        };
        let (out, rep) = fit_with_report(&img, (120, 120), [192, 192, 192], &settings);
        assert!(rep.upscaled);
        assert!(!rep.esrgan_used);
        assert!(!rep.filters_applied.is_empty());
        // Vertical line at center stays dark and crisp, distant background snapped to #C0C0C0
        assert!(out.get_pixel(60, 60).0[0] < 60);
        assert_eq!(out.get_pixel(10, 10).0, [192, 192, 192]);
    }

    #[test]
    fn zero_dimension_crop_and_fit_never_panic() {
        let empty = DynamicImage::ImageRgb8(RgbImage::new(0, 0));
        let cropped = crop(&empty, BoxN::default());
        assert_eq!(cropped.width(), 0);
        let (out, _rep) = fit_with_report(
            &RgbImage::new(0, 0),
            (0, 0),
            [192, 192, 192],
            &heuristic_settings(),
        );
        assert_eq!(out.dimensions(), (1, 1));
    }

    #[test]
    fn post_filters_guard_nan_radius_and_preserve_tinted_background() {
        let settings = Settings {
            sharpness: true,
            detail: 50,
            unsharp_radius: f32::NAN,
            ..heuristic_settings()
        };
        let mut tinted = RgbImage::from_pixel(32, 32, Rgb([40, 80, 140]));
        apply_post_filters_proxy(&mut tinted, [40, 80, 140], &settings, false);
        assert_eq!(tinted.get_pixel(16, 16).0, [40, 80, 140]);

        let mut neutral = RgbImage::from_pixel(32, 32, Rgb([192, 192, 192]));
        neutral.put_pixel(10, 10, Rgb([180, 150, 150]));
        apply_post_filters_proxy(&mut neutral, [192, 192, 192], &settings, false);
        let p = neutral.get_pixel(10, 10).0;
        assert_eq!(p[0], p[1]);
        assert_eq!(p[1], p[2]);
    }
}
