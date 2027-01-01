use crate::{
    model::{BoxN, Kind, Page, Settings},
    pixel_ops::{luma, median_rgb_of, px_sat as sat},
};
mod borders;
mod gauges;
mod palette;
mod qa_locations;
pub(crate) fn station_button_bounds(img: &RgbImage, page: &Page) -> Vec<BoxN> {
    station_controls::rows(img, page)
        .into_iter()
        .flat_map(|r| r.buttons)
        .collect()
}
mod station_controls;
pub(crate) use station_controls::navigation_name;
mod title_pagination;
mod title_toolbar;
pub(crate) mod triangle_text;
#[cfg(test)]
pub use borders::remove_colored_borders;
pub(crate) use borders::Reference as BorderReference;
use image::{Rgb, RgbImage};
pub use palette::apply_experion_monochrome;
use std::collections::VecDeque;
pub(crate) use title_toolbar::{clean_title_toolbar, navigation, navigation_alarm_fragment};

fn collect_protect_boxes(page: &Page) -> Vec<BoxN> {
    page.regions
        .iter()
        .filter(|r| {
            r.kind == Kind::Protect || (r.manual && !r.remove) || crate::safety::is_safety(r)
        })
        .map(|r| r.rect.local(page.crop))
        .collect()
}

fn is_protected_pixel(x: usize, y: usize, w: usize, h: usize, protected_boxes: &[BoxN]) -> bool {
    let nx = (x as f32 + 0.5) / w as f32;
    let ny = (y as f32 + 0.5) / h as f32;
    protected_boxes.iter().any(|b| b.contains(nx, ny))
}

pub fn clean_popup_chrome(img: &mut RgbImage, page: &Page) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let scale = crate::cv::Scale::for_page(w, h, page);
    let tone = crate::cv::Tone::new(img);
    if w < 80 || h < 80 {
        return;
    }
    let protect_boxes = collect_protect_boxes(page);
    // Check if image looks like a framed dialog (title bar band ~18..46 px at top with `[X]` button near top-right).
    let mut title_h = 0usize;
    let mid_x0 = w / 4;
    let mid_x1 = (w * 3) / 4;
    let mut row_luma = vec![0u32; scale.pixels(56.).min(h / 4)];
    for (y, slot) in row_luma.iter_mut().enumerate() {
        let sum: u32 = (mid_x0..mid_x1)
            .map(|x| tone.luma(img.get_pixel(x as u32, y as u32).0) as u32)
            .sum();
        *slot = sum / (mid_x1 - mid_x0).max(1) as u32;
    }
    // Detect transition from darker/blue title bar (<155) across a coherent multi-row band to lighter body (>=175).
    let first_dark = row_luma.first().copied().unwrap_or(200) < 155;
    if first_dark {
        for (y, &lum) in row_luma.iter().enumerate().skip(scale.pixels(14.)) {
            if lum >= 175 {
                let dark_rows = row_luma[..y].iter().filter(|&&l| l < 160).count();
                if dark_rows * 100 >= y * 70 {
                    title_h = y;
                }
                break;
            }
        }
    }
    if (scale.pixels(16.)..=scale.pixels(48.)).contains(&title_h) {
        // Sample clean title-bar middle fill color using median across rows/cols so text glyphs never poison it.
        let mut samples = Vec::new();
        for y in scale.pixels(2.)..title_h.saturating_sub(scale.pixels(2.)) {
            let mut x = w / 3;
            while x < (w * 2) / 3 {
                let p = img.get_pixel(x as u32, y as u32).0;
                if tone.luma(p) < 170 {
                    samples.push(p);
                }
                x += scale.pixels(3.);
            }
        }
        let fill_rgb = median_rgb_of(
            &samples,
            img.get_pixel((w / 2) as u32, (title_h / 2) as u32).0,
        );
        let x_left_end = (title_h + scale.pixels(6.)).min(w / 6);
        let x_right_start = w
            .saturating_sub(title_h + scale.pixels(10.))
            .max((w * 5) / 6);
        for y in scale.pixels(2.)..title_h.saturating_sub(scale.pixels(2.)) {
            for x in scale.pixels(2.)..x_left_end {
                if !is_protected_pixel(x, y, w, h, &protect_boxes) {
                    img.put_pixel(x as u32, y as u32, Rgb(fill_rgb));
                }
            }
            for x in x_right_start..w.saturating_sub(scale.pixels(2.)) {
                if !is_protected_pixel(x, y, w, h, &protect_boxes) {
                    img.put_pixel(x as u32, y as u32, Rgb(fill_rgb));
                }
            }
        }
    }
}

/// Optionally trim dark/saturated HMI system header banner or bottom navigation strip.
fn system_banner_bounds(img: &RgbImage) -> (u32, u32) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let scale = crate::cv::Scale::for_viewport(w, h);
    let canvas_lum = luma(crate::pixel_ops::dominant(img));
    if w < 100 || h < 120 {
        return (0, img.height());
    }
    let row_stats = |y: usize| -> (u8, u8) {
        let mut lum_sum = 0u32;
        let mut sat_sum = 0u32;
        let step = (w / 120).max(1);
        let mut cnt = 0u32;
        let mut x = 0usize;
        while x < w {
            let p = img.get_pixel(x as u32, y as u32).0;
            lum_sum += luma(p) as u32;
            sat_sum += sat(p) as u32;
            cnt += 1;
            x += step;
        }
        ((lum_sum / cnt.max(1)) as u8, (sat_sum / cnt.max(1)) as u8)
    };
    let is_dark_banner = |y: usize| {
        let (lum, s) = row_stats(y);
        (lum <= 105 || (s >= 38 && lum <= 145)) && (lum.abs_diff(canvas_lum) >= 15 || s >= 38)
    };

    let max_trim_top = (h * 14 / 100).max(scale.pixels(20.));
    let mut y0 = 0usize;
    if is_dark_banner(0) {
        while y0 < max_trim_top && is_dark_banner(y0) {
            y0 += 1;
        }
        if y0 == max_trim_top || y0 < (h * 3 / 100).max(scale.pixels(12.)) {
            y0 = 0;
        }
    }

    let min_trim_bot = h.saturating_sub((h * 12 / 100).max(scale.pixels(16.)));
    let mut y1 = h;
    if is_dark_banner(h - 1) {
        while y1 > min_trim_bot && is_dark_banner(y1 - 1) {
            y1 -= 1;
        }
        if y1 == min_trim_bot || h - y1 < (h * 3 / 100).max(scale.pixels(12.)) {
            y1 = h;
        }
    }

    if y0 == 0 && y1 == h {
        return (0, img.height());
    }
    (y0 as u32, y1.max(y0 + 1) as u32)
}

/// Detect the Y row where Experion Station top chrome (tabs, title banner, toolbar, pagination
/// `<< < 1 > >>`) transitions into the dominant process canvas (`>80%` pixels within
/// `±3` of its RGB channels immediately after the title banner). Returns `0` when absent.
pub fn detect_experion_chrome_top(img: &RgbImage) -> usize {
    detect_experion_chrome_top_from(img, 0)
}

// Large pale panels can dominate a synoptic without being its canvas. Station
// bands meet the display edges, so sample the neutral outer process margins.
// Keep this local to chrome; other image operations retain their own palettes.
fn station_canvas(img: &RgbImage) -> [u8; 3] {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 32 || h < 32 {
        return crate::pixel_ops::dominant(img);
    }
    let scale = crate::cv::Scale::for_viewport(w, h);
    let inset = scale.pixels(2.).max(2).min(w / 8);
    let band = scale.pixels(3.).max(1).min(w / 8);
    let mut bins = [[0u64; 4]; 32];
    for y in (h / 5..h * 9 / 10).step_by((h / 200).max(1)) {
        for x in (inset..inset + band).step_by((band / 6).max(1)) {
            for x in [x, w - 1 - x] {
                let p = img.get_pixel(x as u32, y as u32).0;
                if sat(p) <= 24 {
                    let bin = &mut bins[(luma(p) / 8) as usize];
                    for (sum, value) in bin.iter_mut().zip(p) {
                        *sum += u64::from(value);
                    }
                    bin[3] += 1;
                }
            }
        }
    }
    let bin = bins.iter().max_by_key(|bin| bin[3]).unwrap();
    if bin[3] < 8 {
        return crate::pixel_ops::dominant(img);
    }
    [0, 1, 2].map(|channel| ((bin[channel] + bin[3] / 2) / bin[3]) as u8)
}

fn detect_experion_chrome_top_from(img: &RgbImage, y_offset: usize) -> usize {
    let top = scan_experion_chrome_top(img, y_offset, false);
    if top > 0 || y_offset > 0 {
        top
    } else {
        // A full Station window places its process banner below the menus and
        // tabs. Only the complete pagination pattern can justify a deeper cut.
        scan_experion_chrome_top(img, y_offset, true)
    }
}

fn scan_experion_chrome_top(img: &RgbImage, y_offset: usize, extended: bool) -> usize {
    let w = img.width() as usize;
    let canvas = station_canvas(img);
    let h = (img.height() as usize).saturating_sub(y_offset);
    if w < 200 || h < 200 {
        return 0;
    }
    let scale = crate::cv::Scale::for_viewport(w, h);
    let scan_h = (h * if extended { 25 } else { 16 } / 100).min(h);
    let step_x = (w / 320).max(1);
    let mut c0_frac = vec![0.0_f32; scan_h];
    let mut banner_frac = vec![0.0_f32; scan_h];
    let mut banner_edges = vec![false; scan_h];
    let edge_width = (w * 3 / 100).max(1);

    for y in 0..scan_h {
        let mut total = 0usize;
        let mut c0 = 0usize;
        let mut ban = 0usize;
        let mut edges = [[0usize; 2]; 2];
        let mut x = 0usize;
        while x < w {
            let p = img.get_pixel(x as u32, (y_offset + y) as u32).0;
            total += 1;
            if p[0].abs_diff(canvas[0]) <= 3
                && p[1].abs_diff(canvas[1]) <= 3
                && p[2].abs_diff(canvas[2]) <= 3
            {
                c0 += 1;
            }
            let lum = luma(p);
            let light = sat(p) <= 12 && (204..=240).contains(&lum);
            if light {
                ban += 1;
            }
            for (side, is_edge) in [x < edge_width, x >= w - edge_width]
                .into_iter()
                .enumerate()
            {
                if is_edge {
                    edges[side][0] += 1;
                    edges[side][1] += usize::from(light);
                }
            }
            x += step_x;
        }
        let denom = total.max(1) as f32;
        c0_frac[y] = c0 as f32 / denom;
        banner_frac[y] = ban as f32 / denom;
        banner_edges[y] = edges
            .iter()
            .all(|counts| counts[1] * 100 >= counts[0].max(1) * 55);
    }

    let min_banner_h = (h * 22 / 1000).max(scale.pixels(16.));
    let start_lo = h * 2 / 100;
    let start_hi = (h * if extended { 22 } else { 13 } / 100).min(scan_h);
    let mut y = start_lo;
    while y < start_hi {
        if banner_frac[y] >= 0.55 && c0_frac[y] < 0.80 {
            let b_start = y;
            while y < scan_h && banner_frac[y] >= 0.45 && c0_frac[y] < 0.80 {
                y += 1;
            }
            // Toolbar glyphs can interrupt either edge for a few rows. The
            // coherent band must reach both display margins on most rows;
            // an internal process table cannot supply that evidence.
            let supported = banner_edges[b_start..y].iter().filter(|&&v| v).count();
            if y - b_start >= min_banner_h && supported * 100 >= (y - b_start) * 70 {
                for cand_y in y..scan_h {
                    if c0_frac[cand_y] >= 0.80 {
                        let check_end = (cand_y + scale.pixels(6.)).min(scan_h);
                        let steady = c0_frac[cand_y..check_end]
                            .iter()
                            .filter(|&&f| f >= 0.70)
                            .count();
                        if steady >= scale.pixels(4.)
                            && (!extended
                                || title_toolbar::navigation(img, (y_offset + cand_y) as u32)
                                    .is_some_and(|nav| {
                                        nav.top >= (y_offset + b_start) as u32
                                            && nav.bottom <= (y_offset + cand_y) as u32
                                    }))
                        {
                            return cand_y;
                        }
                    }
                }
            }
        } else {
            y += 1;
        }
    }
    0
}

/// Exact source-pixel rectangle shared by both comparison layers.
pub(crate) fn station_chrome_bounds(img: &RgbImage) -> (u32, u32, u32, u32) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let scale = crate::cv::Scale::for_viewport(w, h);
    let canvas = station_canvas(img);
    if w < 100 || h < 120 {
        return (0, 0, img.width(), img.height());
    }
    let y0 = detect_experion_chrome_top(img);
    let (base_top, base_bottom) = if y0 > 0 && y0 + scale.pixels(80.) < h {
        (y0 as u32, h as u32)
    } else if h >= 900 {
        system_banner_bounds(img)
    } else {
        (0, h as u32)
    };
    let bw = w;
    let bh = base_bottom.saturating_sub(base_top) as usize;
    if bw < 32 || bh < 32 {
        return (0, base_top, w as u32, bh as u32);
    }
    let is_edge_artifact = |p: [u8; 3]| -> bool {
        let s = sat(p);
        let l = luma(p);
        s <= 12 && (l >= 242 || l <= 24) && p.iter().zip(canvas).any(|(a, b)| a.abs_diff(b) > 12)
    };
    let row_artifact = |yy: usize| -> bool {
        let step = (bw / 240).max(1);
        let mut tot = 0usize;
        let mut hit = 0usize;
        let mut xx = 0usize;
        while xx < bw {
            tot += 1;
            if is_edge_artifact(img.get_pixel(xx as u32, base_top + yy as u32).0) {
                hit += 1;
            }
            xx += step;
        }
        hit * 10 >= tot.max(1) * 8
    };
    let col_artifact = |xx: usize| -> bool {
        let step = (bh / 240).max(1);
        let mut tot = 0usize;
        let mut hit = 0usize;
        let mut yy = 0usize;
        while yy < bh {
            tot += 1;
            if is_edge_artifact(img.get_pixel(xx as u32, base_top + yy as u32).0) {
                hit += 1;
            }
            yy += step;
        }
        hit * 10 >= tot.max(1) * 8
    };

    let mut top = 0usize;
    if y0 == 0 {
        while top < scale.pixels(3.) && top + scale.pixels(16.) < bh && row_artifact(top) {
            top += 1;
        }
    }
    let mut bot = bh;
    let mut trimmed_bot = 0usize;
    while trimmed_bot < scale.pixels(3.) && bot > top + scale.pixels(16.) && row_artifact(bot - 1) {
        bot -= 1;
        trimmed_bot += 1;
    }
    let mut left = 0usize;
    while left < scale.pixels(3.) && left + scale.pixels(16.) < bw && col_artifact(left) {
        left += 1;
    }
    let mut right = bw;
    let mut trimmed_right = 0usize;
    while trimmed_right < scale.pixels(3.)
        && right > left + scale.pixels(16.)
        && col_artifact(right - 1)
    {
        right -= 1;
        trimmed_right += 1;
    }

    if top == 0 && bot == bh && left == 0 && right == bw {
        return (0, base_top, bw as u32, bh as u32);
    }
    (
        left as u32,
        base_top + top as u32,
        (right - left) as u32,
        (bot - top) as u32,
    )
}

fn hue_bucket(p: [u8; 3]) -> u8 {
    let (r, g, b) = (p[0], p[1], p[2]);
    if (b >= r.saturating_add(15) && g >= r.saturating_add(10))
        || (b >= r.saturating_add(20) && b >= g.saturating_add(10))
    {
        3 // cyan / blue
    } else if r >= b.saturating_add(15) && g >= b.saturating_add(10) && r.abs_diff(g) <= 75 {
        1 // yellow / amber
    } else if r >= g.saturating_add(25) && r >= b.saturating_add(25) {
        0 // red / orange
    } else if g >= r.saturating_add(20) && g >= b.saturating_add(15) {
        2 // green
    } else {
        4 // magenta / other
    }
}

/// Remove both upward (`▲`) and downward (`▼`) yellow or green/cyan SCADA warning triangles
/// with interior `!` using RGB color masks and a glyph-scaled outline mask, restoring neutral
/// local background (`#C0C0C0` canvas or `#DDDDDD` box) without damaging adjacent valve/pipe lines
/// or `Kind::Protect` regions.
pub fn remove_warning_triangles(img: &mut RgbImage, page: &Page) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let tone = crate::cv::Tone::new(img);
    let scale = crate::cv::Scale::for_page(w, h, page);
    if w < 24 || h < 24 {
        return;
    }
    let protection: Vec<_> = page
        .regions
        .iter()
        .filter(|r| {
            matches!(r.kind, Kind::Protect | Kind::Tag | Kind::Unit)
                || (r.manual && !r.remove)
                || crate::safety::is_safety(r)
                || (r.kind == Kind::Label
                    && r.text.chars().filter(|c| c.is_alphabetic()).count() >= 3)
        })
        .map(|r| {
            (
                r.rect.local(page.crop),
                r.kind == Kind::Tag
                    && !r.manual
                    && r.review_choice.is_none()
                    && r.confidence.unwrap_or(0.) >= 0.85
                    && !crate::safety::is_safety(r),
            )
        })
        .collect();
    let protect_boxes: Vec<_> = protection.iter().map(|&(rect, _)| rect).collect();
    let fixed_protect_boxes: Vec<_> = protection
        .iter()
        .filter_map(|&(rect, automatic_tag)| (!automatic_tag).then_some(rect))
        .collect();

    let src = img.clone();
    let mut bucket = vec![0u8; w * h];
    for (idx, px) in src.pixels().enumerate() {
        let p = px.0;
        let [r, g, b] = p;
        let s = sat(p);
        let is_yellow = (r > 160 && g > 130 && b < 95)
            || (s >= 42
                && r >= 135
                && g >= 100
                && b <= 130
                && r >= b.saturating_add(55)
                && g >= b.saturating_add(38)
                && (r as i16 - g as i16).abs() <= 95);
        let is_cyan_green = (g > 100 && b > 100 && r < 90 && g > r.saturating_add(25))
            || (s >= 38 && g >= 95 && g >= r.saturating_add(25) && g >= b && r <= 140);
        if is_yellow {
            bucket[idx] = 1;
        } else if is_cyan_green {
            bucket[idx] = 2;
        }
    }

    let mut vis = vec![false; w * h];
    let mut fill = crate::cv::components::FloodFill::default();
    let max_dim = (w.max(h) / 24).clamp(scale.pixels(48.), scale.pixels(120.));

    for sy in 0..h {
        for sx in 0..w {
            let s_idx = sy * w + sx;
            let c_bucket = bucket[s_idx];
            if c_bucket == 0 || vis[s_idx] {
                continue;
            }
            let component = fill.take((w, h), (sx, sy), &mut vis, 2, |nx, ny, _, _| {
                bucket[ny * w + nx] == c_bucket
            });
            let (minx, miny, maxx, maxy) = component.bounds;
            let pts = component.points;

            let bw = maxx - minx + 1;
            let bh = maxy - miny + 1;
            if bw < scale.pixels(4.)
                || bh < scale.pixels(5.)
                || bw > max_dim
                || bh > max_dim
                || pts.len() < scale.area(18.)
                || bw * 100 < bh * 68
                || bw * 100 > bh * 160
            {
                continue;
            }
            let cx = (minx + maxx) / 2;
            let cy = (miny + maxy) / 2;
            if is_protected_pixel(cx, cy, w, h, &protect_boxes) {
                continue;
            }

            // Symmetric triangle geometry check: either upward (`▲`) OR downward (`▼`).
            let mid_y = miny + bh / 2;
            let mut top_px = 0usize;
            let mut bot_px = 0usize;
            let third = (bh / 3).max(2);
            let top_end = (miny + third).min(maxy + 1);
            let bot_start = maxy.saturating_add(1).saturating_sub(third).max(miny);
            let mut top_minx = bw;
            let mut top_maxx = 0usize;
            let mut bot_minx = bw;
            let mut bot_maxx = 0usize;
            let mut row_bounds = vec![(usize::MAX, 0usize); bh];

            for &(px, py) in &pts {
                if py < mid_y {
                    top_px += 1;
                } else {
                    bot_px += 1;
                }
                let ry = py - miny;
                row_bounds[ry].0 = row_bounds[ry].0.min(px);
                row_bounds[ry].1 = row_bounds[ry].1.max(px);
                if py < top_end {
                    top_minx = top_minx.min(px - minx);
                    top_maxx = top_maxx.max(px - minx);
                }
                if py >= bot_start {
                    bot_minx = bot_minx.min(px - minx);
                    bot_maxx = bot_maxx.max(px - minx);
                }
            }
            if top_minx > top_maxx || bot_minx > bot_maxx {
                continue;
            }
            let top_span = top_maxx - top_minx + 1;
            let bot_span = bot_maxx - bot_minx + 1;
            let top_cx = minx + (top_minx + top_maxx) / 2;
            let bot_cx = minx + (bot_minx + bot_maxx) / 2;
            if top_cx.abs_diff(bot_cx) * 100 > bw * 30 {
                continue;
            }
            let is_upward = top_px > 0
                && bot_px * 100 >= top_px * 125
                && bot_span >= 6
                && top_span * 100 <= bot_span * 80;
            let is_downward = bot_px > 0
                && top_px * 100 >= bot_px * 125
                && top_span >= 6
                && bot_span * 100 <= top_span * 80;
            if !is_upward && !is_downward {
                continue;
            }

            let mut tri_area = 0usize;
            for py in miny..=maxy {
                for px in minx..=maxx {
                    let p = src.get_pixel(px as u32, py as u32).0;
                    if bucket[py * w + px] == c_bucket || (tone.luma(p) <= 125 && sat(p) < 45) {
                        tri_area += 1;
                    }
                }
            }
            if tri_area * 100 < bw * bh * 25 || tri_area * 100 > bw * bh * 95 {
                continue;
            }

            // Require an interior dark `!` stroke centered inside the colored triangle.
            let excl_y0 = miny + (bh * 10) / 100;
            let excl_y1 = (miny + (bh * 90) / 100).min(maxy);
            let center_rad = ((bw * 24) / 100).max(2);
            let mut excl_px = 0usize;
            for py in excl_y0..=excl_y1 {
                let (rl, rr) = row_bounds[py - miny];
                if rl == usize::MAX || rr <= rl + 1 {
                    continue;
                }
                let x_lo = (rl + 1).max(cx.saturating_sub(center_rad));
                let x_hi = rr.min(cx.saturating_add(center_rad) + 1);
                for px in x_lo..x_hi {
                    let p = src.get_pixel(px as u32, py as u32).0;
                    if tone.luma(p) <= 125 && sat(p) < 45 {
                        excl_px += 1;
                    }
                }
            }
            if excl_px < 2 {
                continue;
            }

            // PDF renderings have several pixels of dark outline and AA beyond
            // the colored core. Fixed three-pixel masks leave a dotted triangle.
            let halo = ((bw.min(bh) as f32 * 0.20).ceil() as usize)
                .clamp(3, scale.pixels(4.).max(3))
                .min(32);
            let outer = halo + scale.pixels(4.);
            let r_in_x0 = minx.saturating_sub(halo);
            let r_in_y0 = miny.saturating_sub(halo);
            let r_in_x1 = (maxx + halo).min(w - 1);
            let r_in_y1 = (maxy + halo).min(h - 1);
            let r_out_x0 = minx.saturating_sub(outer);
            let r_out_y0 = miny.saturating_sub(outer);
            let r_out_x1 = (maxx + outer).min(w - 1);
            let r_out_y1 = (maxy + outer).min(h - 1);
            let mut bg_ch = [Vec::new(), Vec::new(), Vec::new()];
            for py in r_out_y0..=r_out_y1 {
                for px in r_out_x0..=r_out_x1 {
                    if px >= r_in_x0 && px <= r_in_x1 && py >= r_in_y0 && py <= r_in_y1 {
                        continue;
                    }
                    let p = src.get_pixel(px as u32, py as u32).0;
                    if sat(p) <= 18 && tone.luma(p) >= 145 {
                        for c in 0..3 {
                            bg_ch[c].push(p[c]);
                        }
                    }
                }
            }
            // Icons can sit at either end of a field. Sample the quiet corners
            // of their own bounding box, where the triangular silhouette leaves
            // the actual underlying surface visible, instead of favoring a side.
            let mut interior_ch = [Vec::new(), Vec::new(), Vec::new()];
            for y in miny..=maxy {
                for x in minx..=maxx {
                    let p = src.get_pixel(x as u32, y as u32).0;
                    let flat = [
                        (x.saturating_sub(1), y),
                        ((x + 1).min(w - 1), y),
                        (x, y.saturating_sub(1)),
                        (x, (y + 1).min(h - 1)),
                    ]
                    .iter()
                    .all(|&(xx, yy)| {
                        p.iter()
                            .zip(src.get_pixel(xx as u32, yy as u32).0)
                            .all(|(a, b)| a.abs_diff(b) <= 3)
                    });
                    if flat && sat(p) <= 18 && (145..=248).contains(&tone.luma(p)) {
                        for c in 0..3 {
                            interior_ch[c].push(p[c]);
                        }
                    }
                }
            }
            if interior_ch[0].len() >= scale.area(2.) {
                bg_ch = interior_ch;
            }
            let bg_rgb = if bg_ch[0].is_empty() {
                tone.canvas()
            } else {
                for v in &mut bg_ch {
                    v.sort_unstable();
                }
                [
                    bg_ch[0][bg_ch[0].len() / 2],
                    bg_ch[1][bg_ch[1].len() / 2],
                    bg_ch[2][bg_ch[2].len() / 2],
                ]
            };

            // Only connected outline pixels enter the expansion. Long neutral
            // frames/pipes are excluded even when they touch the icon's fringe.
            let px0 = minx.saturating_sub(halo);
            let px1 = (maxx + halo).min(w - 1);
            let py0 = miny.saturating_sub(halo);
            let py1 = (maxy + halo).min(h - 1);
            let pw = px1 - px0 + 1;
            let ph = py1 - py0 + 1;
            let mut local_mask = image::GrayImage::new(pw as u32, ph as u32);
            let mut dist = vec![u8::MAX; pw * ph];
            let mut eq: VecDeque<(usize, usize)> = VecDeque::new();

            let mut seed_px = |gx: usize, gy: usize| {
                if gx < px0 || gx > px1 || gy < py0 || gy > py1 {
                    return;
                }
                let lx = gx - px0;
                let ly = gy - py0;
                let li = ly * pw + lx;
                local_mask.put_pixel(lx as u32, ly as u32, image::Luma([255]));
                if dist[li] > 0 {
                    dist[li] = 0;
                    eq.push_back((gx, gy));
                }
            };
            for &(gx, gy) in &pts {
                seed_px(gx, gy);
            }
            for (ry, &(rl, rr)) in row_bounds.iter().enumerate() {
                if rl == usize::MAX || rr < rl {
                    continue;
                }
                let gy = miny + ry;
                for gx in rl..=rr {
                    seed_px(gx, gy);
                }
            }

            let dilated = imageproc::morphology::dilate(
                &local_mask,
                imageproc::distance_transform::Norm::LInf,
                halo as u8,
            );

            // OCR can include the left rim of a separate warning in a broad
            // automatic Tag box. Release only the source component joined to
            // this proven colored core, and only when it is wholly isolated
            // inside the bounded warning halo. Typography, punctuation and
            // pipes joined to anything outside that halo retain protection.
            let warning_box = BoxN {
                x: px0 as f32 / w as f32,
                y: py0 as f32 / h as f32,
                w: pw as f32 / w as f32,
                h: ph as f32 / h as f32,
            };
            let mut isolated_rim = vec![false; pw * ph];
            if protection
                .iter()
                .any(|&(rect, automatic_tag)| automatic_tag && rect.iou(warning_box) > 0.)
            {
                let mut connected = vec![false; pw * ph];
                let mut queue = VecDeque::new();
                let (sx, sy) = (pts[0].0 - px0, pts[0].1 - py0);
                connected[sy * pw + sx] = true;
                queue.push_back((sx, sy));
                let mut isolated = true;
                while let Some((x, y)) = queue.pop_front() {
                    if x == 0 || y == 0 || x + 1 == pw || y + 1 == ph {
                        isolated = false;
                        break;
                    }
                    for dy in -1i32..=1 {
                        for dx in -1i32..=1 {
                            let (xx, yy) = ((x as i32 + dx) as usize, (y as i32 + dy) as usize);
                            let index = yy * pw + xx;
                            if connected[index] {
                                continue;
                            }
                            let p = src.get_pixel((px0 + xx) as u32, (py0 + yy) as u32).0;
                            let difference = p
                                .iter()
                                .zip(bg_rgb)
                                .map(|(a, b)| a.abs_diff(b))
                                .max()
                                .unwrap_or(0);
                            if difference >= 4 {
                                connected[index] = true;
                                queue.push_back((xx, yy));
                            }
                        }
                    }
                }
                if isolated
                    && pts
                        .iter()
                        .all(|&(x, y)| connected[(y - py0) * pw + x - px0])
                {
                    isolated_rim = connected;
                }
            }

            while let Some((gx, gy)) = eq.pop_front() {
                let d = dist[(gy - py0) * pw + (gx - px0)];
                if d >= halo as u8 {
                    continue;
                }
                for dy in -1i32..=1 {
                    let ny = gy as i32 + dy;
                    if ny < py0 as i32 || ny > py1 as i32 {
                        continue;
                    }
                    for dx in -1i32..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = gx as i32 + dx;
                        if nx < px0 as i32 || nx > px1 as i32 {
                            continue;
                        }
                        let ux = nx as usize;
                        let uy = ny as usize;
                        let li = (uy - py0) * pw + (ux - px0);
                        if dist[li] <= d + 1 {
                            continue;
                        }
                        let p = src.get_pixel(ux as u32, uy as u32).0;
                        let diff = p[0]
                            .abs_diff(bg_rgb[0])
                            .max(p[1].abs_diff(bg_rgb[1]))
                            .max(p[2].abs_diff(bg_rgb[2]));
                        if diff >= 4 {
                            dist[li] = d + 1;
                            eq.push_back((ux, uy));
                        }
                    }
                }
            }

            // Keep the complete glyph above a proven flat rim. The same
            // boundary is used for recognition and final alarm cleanup.
            let baseline = if top_span > bot_span {
                triangle_text::percent_baseline(&src, cx, miny, bw)
            } else {
                None
            };
            for ly in 0..ph {
                if baseline.is_some_and(|base| py0 + ly < base) {
                    continue;
                }
                for lx in 0..pw {
                    let li = ly * pw + lx;
                    let is_seed = local_mask.get_pixel(lx as u32, ly as u32)[0] == 255;
                    let in_dilated = dilated.get_pixel(lx as u32, ly as u32)[0] == 255;
                    let in_connected_rim = dist[li] <= halo as u8;
                    let gx = px0 + lx;
                    let gy = py0 + ly;
                    let neutral_ink = |x: usize, y: usize| {
                        let p = src.get_pixel(x as u32, y as u32).0;
                        sat(p) <= 24 && tone.luma(p) <= tone.luma(bg_rgb).saturating_sub(6)
                    };
                    let static_line = if neutral_ink(gx, gy) {
                        let horizontal = (gx.saturating_sub(bw * 2)..gx)
                            .rev()
                            .take_while(|&x| neutral_ink(x, gy))
                            .count()
                            + (gx..(gx + bw * 2).min(w))
                                .take_while(|&x| neutral_ink(x, gy))
                                .count();
                        let vertical = (gy.saturating_sub(bh * 2)..gy)
                            .rev()
                            .take_while(|&y| neutral_ink(gx, y))
                            .count()
                            + (gy..(gy + bh * 2).min(h))
                                .take_while(|&y| neutral_ink(gx, y))
                                .count();
                        horizontal >= bw * 2 || vertical * 2 >= bh * 3
                    } else {
                        false
                    };
                    let protected = is_protected_pixel(gx, gy, w, h, &protect_boxes);
                    let isolated_automatic_tag_rim =
                        isolated_rim[li] && !is_protected_pixel(gx, gy, w, h, &fixed_protect_boxes);
                    if (is_seed || (in_dilated && in_connected_rim))
                        && !static_line
                        && (!protected || isolated_automatic_tag_rim)
                    {
                        img.put_pixel((px0 + lx) as u32, (py0 + ly) as u32, Rgb(bg_rgb));
                    }
                }
            }
        }
    }
}

/// Detect tall narrow vessel level-gauge columns (`MBD-*`, `MBK-*`), clear dynamic dark/gray
/// interior fill bars and protruding black level pointers (`▸`), while preserving the static gauge
/// walls, background median inside the vessel, and short 1–2 px static graduation ticks.
pub fn clean_vessel_level_gauges(img: &mut RgbImage, page: &Page) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let tone = crate::cv::Tone::new(img);
    let scale = crate::cv::Scale::for_page(w, h, page);
    if w < 48 || h < 80 {
        return;
    }
    let protect_boxes: Vec<BoxN> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Protect || (r.manual && !r.remove))
        .map(|r| r.rect.local(page.crop))
        .collect();

    let src = img.clone();
    let mut seeds = gauges::wall_seeds(img, page);
    let mut bright = vec![false; w * h];
    for (idx, px) in src.pixels().enumerate() {
        let p = px.0;
        bright[idx] = tone.luma(p) >= tone.surface_min(198) && sat(p) <= 14;
    }

    let mut vis = vec![false; w * h];
    let mut q: VecDeque<(usize, usize)> = VecDeque::new();
    for sy in 0..h {
        for sx in 0..w {
            let s_idx = sy * w + sx;
            if !bright[s_idx] || vis[s_idx] {
                continue;
            }
            vis[s_idx] = true;
            q.clear();
            q.push_back((sx, sy));
            let mut minx = sx;
            let mut maxx = sx;
            let mut miny = sy;
            let mut maxy = sy;
            let mut cnt = 0usize;
            while let Some((x, y)) = q.pop_front() {
                cnt += 1;
                minx = minx.min(x);
                maxx = maxx.max(x);
                miny = miny.min(y);
                maxy = maxy.max(y);
                for (dx, dy) in [(-1i32, 0), (1, 0), (0, -1), (0, 1)] {
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                        let ux = nx as usize;
                        let uy = ny as usize;
                        let ni = uy * w + ux;
                        if bright[ni] && !vis[ni] {
                            vis[ni] = true;
                            q.push_back((ux, uy));
                        }
                    }
                }
            }

            seeds.push(gauges::Seed {
                minx,
                miny,
                maxx,
                maxy,
                count: cnt,
            });
        }
    }
    for gauges::Seed {
        minx,
        miny,
        maxx,
        maxy,
        count: cnt,
    } in seeds
    {
        let bw = maxx - minx + 1;
        let bh = maxy - miny + 1;
        if bh < scale.pixels(25.)
            || !(3..=scale.pixels(26.)).contains(&bw)
            || bh < bw * 2
            || cnt < bh * 2
            || is_protected_pixel((minx + maxx) / 2, (miny + maxy) / 2, w, h, &protect_boxes)
        {
            continue;
        }

        // Locate innermost dark left & right vertical gauge walls along >=70% of bright seed height.
        let left_wall_x = (1..=scale.pixels(2.))
            .map(|offset| minx.saturating_sub(offset))
            .find(|&wx| {
                wx < minx && {
                    let hits = (miny..=maxy)
                        .filter(|&y| tone.luma(src.get_pixel(wx as u32, y as u32).0) <= 145)
                        .count();
                    hits * 100 >= bh * 70
                }
            });
        let right_wall_x = (1..=scale.pixels(2.))
            .map(|offset| (maxx + offset).min(w - 1))
            .find(|&wx| {
                wx > maxx && {
                    let hits = (miny..=maxy)
                        .filter(|&y| tone.luma(src.get_pixel(wx as u32, y as u32).0) <= 145)
                        .count();
                    hits * 100 >= bh * 70
                }
            });
        let (Some(gx0), Some(gx1)) = (left_wall_x, right_wall_x) else {
            continue;
        };

        // Extend vertical bounds downward/upward through any dark/gray interior bar bounded by walls.
        let mut gy0 = miny.saturating_sub(1);
        let mut gy1 = (maxy + 1).min(h - 1);
        while gy1 + 1 < h
            && gy1 - maxy < scale.pixels(400.)
            && tone.luma(src.get_pixel(gx0 as u32, (gy1 + 1) as u32).0) <= 155
            && tone.luma(src.get_pixel(gx1 as u32, (gy1 + 1) as u32).0) <= 155
        {
            gy1 += 1;
        }
        while gy0 > 0
            && miny - gy0 < scale.pixels(400.)
            && tone.luma(src.get_pixel(gx0 as u32, (gy0 - 1) as u32).0) <= 155
            && tone.luma(src.get_pixel(gx1 as u32, (gy0 - 1) as u32).0) <= 155
        {
            gy0 -= 1;
        }
        // Trim trailing dark cap beyond bottom horizontal gauge wall.
        for y in (maxy + 2..=gy1).rev() {
            let inner_lum_sum: u32 = ((gx0 + 2)..gx1)
                .map(|x| tone.luma(src.get_pixel(x as u32, y as u32).0) as u32)
                .sum();
            let inner_cnt = gx1.saturating_sub(gx0 + 2).max(1) as u32;
            if inner_lum_sum / inner_cnt <= 95 {
                gy1 = y;
                break;
            }
        }
        let total_h = gy1.saturating_sub(gy0) + 1;
        if total_h < scale.pixels(55.) || total_h < bw * 4 {
            continue;
        }

        // Sample vessel interior fill median from 14..=24px outside left & right gauge walls.
        let mut samples = Vec::new();
        for y in gy0..=gy1 {
            for dx in scale.pixels(14.)..=scale.pixels(24.) {
                for px in [gx0.checked_sub(dx), (gx1 + dx < w).then_some(gx1 + dx)]
                    .into_iter()
                    .flatten()
                {
                    let p = src.get_pixel(px as u32, y as u32).0;
                    if sat(p) <= 14 && tone.luma(p) >= 175 {
                        samples.push(p);
                    }
                }
            }
        }
        let vessel_bg = median_rgb_of(&samples, tone.native([210; 3]));

        samples.clear();
        for y in miny..=maxy {
            for x in (minx + 1)..maxx {
                let p = src.get_pixel(x as u32, y as u32).0;
                if tone.luma(p) >= tone.surface_min(195) && sat(p) <= 14 {
                    samples.push(p);
                }
            }
        }
        let gauge_bg = median_rgb_of(&samples, vessel_bg);
        let gauge_lum = tone.luma(gauge_bg);
        let light_gauge = if sat(gauge_bg) <= 18 && luma(gauge_bg) >= 180 {
            gauge_bg
        } else {
            crate::pixel_ops::light_surface(
                &src,
                (gx0 as u32, gy0 as u32, gx1 as u32 + 1, gy1 as u32 + 1),
                gauge_bg,
            )
        };

        // Clear dynamic dark/gray interior bar fills (runs >= 3 rows) while preserving 1-2px ticks.
        let in_x0 = gx0 + 1;
        let in_x1 = gx1;
        if in_x1 > in_x0 && gy1 > gy0 + scale.pixels(6.) {
            let in_w = in_x1 - in_x0;
            let mut wall_levels: Vec<_> = (miny..=maxy)
                .flat_map(|y| {
                    [
                        tone.luma(src.get_pixel(gx0 as u32, y as u32).0),
                        tone.luma(src.get_pixel(gx1 as u32, y as u32).0),
                    ]
                })
                .collect();
            wall_levels.sort_unstable();
            let wall_level = wall_levels[wall_levels.len() / 2];
            // The outer contour can be several pixels thick after PDF
            // rasterization. Measure both rails independently over the full
            // chamber so a local tick cannot become a vertical wall.
            let rail = |x: usize| {
                (miny..=maxy).all(|y| {
                    let p = src.get_pixel(x as u32, y as u32).0;
                    sat(p) <= 12 && tone.luma(p).abs_diff(wall_level) <= 3
                })
            };
            let depth = (in_w / 4).min(12);
            let in_x0 = in_x0 + (in_x0..in_x0 + depth).take_while(|&x| rail(x)).count();
            let in_x1 = in_x1
                - (in_x1 - depth..in_x1)
                    .rev()
                    .take_while(|&x| rail(x))
                    .count();
            let in_w = in_x1 - in_x0;
            let cap_row = |y: usize| {
                (in_x0..in_x1)
                    .filter(|&x| {
                        let p = src.get_pixel(x as u32, y as u32).0;
                        sat(p) <= 24 && tone.luma(p).abs_diff(wall_level) <= 3
                    })
                    .count()
                    * 100
                    >= in_w * 85
            };
            let probe = (bw / 2).max(scale.pixels(4.)).min(total_h / 4);
            let cap_depth = |from_top: bool| {
                (0..probe).find(|&depth| !cap_row(if from_top { gy0 + depth } else { gy1 - depth }))
            };
            let top_depth = cap_depth(true).filter(|&d| d > 0);
            let bottom_depth = cap_depth(false).filter(|&d| d > 0);
            let (Some(top_depth), Some(bottom_depth)) = (top_depth, bottom_depth) else {
                // A black bar joined to a cap does not reveal that cap's
                // thickness. The opposite cap can be asymmetric, so its depth
                // cannot authorize erasing this ambiguous part of the raster.
                continue;
            };
            // An empty dark source chamber is still a dark surface. Lift its
            // known flat background too, while leaving ticks and rails alone.
            if light_gauge != gauge_bg {
                for y in gy0 + top_depth..=gy1.saturating_sub(bottom_depth) {
                    for x in in_x0..in_x1 {
                        let p = src.get_pixel(x as u32, y as u32).0;
                        if p.iter().zip(gauge_bg).all(|(a, b)| a.abs_diff(b) <= 4)
                            && !is_protected_pixel(x, y, w, h, &protect_boxes)
                        {
                            img.put_pixel(x as u32, y as u32, Rgb(light_gauge));
                        }
                    }
                }
            }
            let mut dark_row = vec![false; gy1 - gy0 + 1];
            for y in (gy0 + top_depth)..=gy1.saturating_sub(bottom_depth) {
                let dark_px = (in_x0..in_x1)
                    .filter(|&x| {
                        tone.luma(src.get_pixel(x as u32, y as u32).0)
                            <= gauge_lum.saturating_sub(25)
                    })
                    .count();
                dark_row[y - gy0] = dark_px * 100 >= in_w * 60;
            }
            let mut ry = 0usize;
            while ry < dark_row.len() {
                if !dark_row[ry] {
                    ry += 1;
                    continue;
                }
                let rs = ry;
                while ry < dark_row.len() && dark_row[ry] {
                    ry += 1;
                }
                if ry - rs >= scale.pixels(3.) {
                    for r in rs..ry {
                        let y = gy0 + r;
                        for x in in_x0..in_x1 {
                            if !is_protected_pixel(x, y, w, h, &protect_boxes) {
                                img.put_pixel(x as u32, y as u32, Rgb(light_gauge));
                            }
                        }
                    }
                }
            }
        }

        // Detect and erase protruding black pointer (`▸`) strictly left of the outer static gauge wall.
        let mut wall_x0 = gx0;
        while wall_x0 > 0 && gx0 - wall_x0 < scale.pixels(3.) {
            let col_dark = (miny..=maxy)
                .filter(|&y| tone.luma(src.get_pixel((wall_x0 - 1) as u32, y as u32).0) <= 145)
                .count();
            if col_dark * 100 >= bh * 60 {
                wall_x0 -= 1;
            } else {
                break;
            }
        }
        let scan_x0 = wall_x0.saturating_sub(scale.pixels(26.));
        let scan_x1 = wall_x0;
        if scan_x1 > scan_x0 {
            let sw_p = scan_x1 - scan_x0;
            let pointer_y0 = gy0.saturating_sub(scale.pixels(3.));
            let pointer_y1 = (gy1 + scale.pixels(3.)).min(h - 1);
            let sh_p = pointer_y1 - pointer_y0 + 1;
            // A level pointer can touch a vessel's horizontal wall. Separate that
            // long thin wall before finding the pointer, and preserve its AA fringe.
            let line_x0 = wall_x0.saturating_sub(scale.pixels(42.));
            let line_span = wall_x0.saturating_sub(line_x0).max(1);
            let mut static_rows = vec![false; sh_p];
            // Near a curved vessel end, a bottom wall may start just left of
            // the pointer. Its continuation to the right is still static ink.
            let right = (gx1 + scale.pixels(4.)).min(w)..(gx1 + scale.pixels(24.)).min(w);
            for y in pointer_y0..=pointer_y1 {
                let length = right.len();
                let hits = right
                    .clone()
                    .filter(|&x| {
                        tone.luma(src.get_pixel(x as u32, y as u32).0)
                            < tone.luma(vessel_bg).saturating_sub(8)
                    })
                    .count();
                if length > 0 && hits * 100 >= length * 85 {
                    static_rows[y - pointer_y0] = true;
                }
            }
            for y in pointer_y0..=pointer_y1 {
                let hits = (line_x0..wall_x0)
                    .filter(|&x| tone.luma(src.get_pixel(x as u32, y as u32).0) <= 145)
                    .count();
                if hits * 100 >= line_span * 85 {
                    for yy in y.saturating_sub(scale.pixels(2.)).max(pointer_y0)
                        ..=(y + scale.pixels(2.)).min(pointer_y1)
                    {
                        // Preserve only rows where the wall continues beyond the
                        // pointer, not blank rows occupied by the pointer itself.
                        let reference = if scan_x0 > line_x0 {
                            line_x0..scan_x0
                        } else {
                            (gx1 + scale.pixels(4.)).min(w)..(gx1 + scale.pixels(24.)).min(w)
                        };
                        let count = reference.len();
                        let wall_pixels = if count > 0 {
                            reference
                                .filter(|&x| {
                                    tone.luma(src.get_pixel(x as u32, yy as u32).0)
                                        < tone.luma(vessel_bg).saturating_sub(8)
                                })
                                .count()
                        } else {
                            0
                        };
                        if count > 0 && wall_pixels * 100 >= count * 85 {
                            static_rows[yy - pointer_y0] = true;
                        }
                    }
                }
            }
            let mut p_vis = vec![false; sw_p * sh_p];
            let mut pq: VecDeque<(usize, usize)> = VecDeque::new();
            let mut bottom_pointer_span = None;
            for py in 0..sh_p {
                for px in 0..sw_p {
                    let pi = py * sw_p + px;
                    if p_vis[pi] || static_rows[py] {
                        continue;
                    }
                    let p = src
                        .get_pixel((scan_x0 + px) as u32, (pointer_y0 + py) as u32)
                        .0;
                    if tone.luma(p) > 80 || sat(p) > 20 {
                        continue;
                    }
                    p_vis[pi] = true;
                    pq.clear();
                    pq.push_back((px, py));
                    let mut cpts = Vec::new();
                    let mut pminx = px;
                    let mut pmaxx = px;
                    let mut pminy = py;
                    let mut pmaxy = py;
                    while let Some((cx, cy)) = pq.pop_front() {
                        cpts.push((cx, cy));
                        pminx = pminx.min(cx);
                        pmaxx = pmaxx.max(cx);
                        pminy = pminy.min(cy);
                        pmaxy = pmaxy.max(cy);
                        for dy in -1i32..=1 {
                            for dx in -1i32..=1 {
                                if dx == 0 && dy == 0 {
                                    continue;
                                }
                                let nx = cx as i32 + dx;
                                let ny = cy as i32 + dy;
                                if nx >= 0
                                    && ny >= 0
                                    && (nx as usize) < sw_p
                                    && (ny as usize) < sh_p
                                {
                                    let ux = nx as usize;
                                    let uy = ny as usize;
                                    let ni = uy * sw_p + ux;
                                    if !p_vis[ni] && !static_rows[uy] {
                                        let np = src
                                            .get_pixel(
                                                (scan_x0 + ux) as u32,
                                                (pointer_y0 + uy) as u32,
                                            )
                                            .0;
                                        if tone.luma(np) <= 80 && sat(np) <= 20 {
                                            p_vis[ni] = true;
                                            pq.push_back((ux, uy));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    let pw_c = pmaxx - pminx + 1;
                    let ph_c = pmaxy - pminy + 1;
                    // At zero level the pointer is flattened against the bottom
                    // cap. It is wider and shorter than a mid-scale triangle.
                    let bottom_pointer = (pointer_y0 + pmaxy).abs_diff(gy1) <= scale.pixels(6.)
                        && pw_c * 2 >= ph_c * 3;
                    // Some zero pointers have a detached, short underline below
                    // the cap. Its shape alone is not proof: require a pointer
                    // already removed immediately above it in the same column.
                    let bottom_fringe = bottom_pointer_span.is_some_and(|(left, right)| {
                        pointer_y0 + pminy > gy1
                            && pointer_y0 + pmaxy <= gy1 + scale.pixels(3.)
                            && ph_c <= scale.pixels(2.)
                            && pminx + scale.pixels(1.) >= left
                            && pmaxx <= right + scale.pixels(1.)
                    });
                    let min_height = scale.pixels(if bottom_pointer { 2. } else { 5. });
                    let min_area = scale.area(if bottom_pointer { 6. } else { 20. });
                    if ((min_height..=scale.pixels(26.)).contains(&ph_c) || bottom_fringe)
                        && (scale.pixels(4.)..=scale.pixels(20.)).contains(&pw_c)
                        && (cpts.len() >= min_area || bottom_fringe)
                        && pminx > 0
                        && pmaxx + scale.pixels(2.) >= sw_p
                        && cpts.len() * 100 >= pw_c * ph_c * 30
                        && pw_c * 100 >= ph_c * 60
                    {
                        if bottom_pointer && !bottom_fringe {
                            bottom_pointer_span = Some((pminx, pmaxx));
                        }
                        for &(cx, cy) in &cpts {
                            for dy in -(scale.pixels(3.) as i32)..=scale.pixels(3.) as i32 {
                                for dx in -(scale.pixels(3.) as i32)..=scale.pixels(3.) as i32 {
                                    let nx = cx as i32 + dx;
                                    let ny = cy as i32 + dy;
                                    if nx >= 0
                                        && ny >= 0
                                        && (nx as usize) < sw_p
                                        && (ny as usize) < sh_p
                                    {
                                        let ux = scan_x0 + nx as usize;
                                        let uy = pointer_y0 + ny as usize;
                                        let p = src.get_pixel(ux as u32, uy as u32).0;
                                        if !static_rows[ny as usize]
                                            && tone.luma(p)
                                                <= tone.luma(vessel_bg).saturating_sub(6)
                                            && sat(p) <= 20
                                            && !is_protected_pixel(ux, uy, w, h, &protect_boxes)
                                        {
                                            img.put_pixel(ux as u32, uy as u32, Rgb(vessel_bg));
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

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct QualityFinding {
    pub reason: String,
    pub region_uid: Option<u64>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct PixelFinding {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub component: Option<[u8; 32]>,
    pub reason: String,
    /// Original source coordinates, before crop, rotation and letterbox.
    pub rect: BoxN,
    pub pixels: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OccurrenceResult {
    Cleared,
    Preserved,
    /// A composite graphic was verified. Its spurious OCR text cannot
    /// satisfy a reference for a real unit.
    VerifiedSymbol,
    /// Pixel identity of an unresolved graphic, without confirming the OCR text.
    UnchangedFragment,
    Protected,
    Inconclusive,
    Residual,
    LostUnit,
    LostAlarm,
}
pub(crate) const ALARM_STROKE_LOSS: &str = "O limite de alarme perdeu traços na imagem final";
#[derive(Clone, Debug, serde::Serialize)]
pub struct OccurrenceCheck {
    pub region_uid: u64,
    pub kind: crate::model::Kind,
    pub result: OccurrenceResult,
    /// Secondary evidence when fixed dark-ink counts do not identify the glyph.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<OccurrenceEvidence>,
    pub source_ink: usize,
    pub retained_ink: usize,
    pub overlapping_labels: Vec<u64>,
}
#[derive(Clone, Debug, serde::Serialize)]
pub struct OccurrenceEvidence {
    pub method: &'static str,
    pub samples: usize,
    pub matched: usize,
}
#[derive(Clone, Debug, serde::Serialize)]
pub struct QaGateReport {
    pub inferred_state_fields: Vec<u64>,
    pub occurrences: Vec<OccurrenceCheck>,
    pub restored_protected_pixels: usize,
    pub station_candidates: Vec<u64>,
    pub passed: bool,
    pub dimensions: (u32, u32),
    pub expected_dimensions: (u32, u32),
    pub red_pixels: usize,
    pub yellow_pixels: usize,
    pub cyan_pixels: usize,
    pub magenta_pixels: usize,
    pub experion_chrome_detected: bool,
    pub residual_toolbar_pixels: usize,
    pub static_edge_pixels_checked: usize,
    pub damaged_static_edge_pixels: usize,
    pub remaining_numeric_regions: usize,
    pub remaining_dynamic_regions: usize,
    pub unreviewed_numeric_regions: usize,
    pub numeric_labels_for_review: usize,
    pub cleanup_audit_limited: bool,
    pub protected_pixels_checked: usize,
    pub damaged_protected_pixels: usize,
    pub review_regions: Vec<usize>,
    pub reasons: Vec<String>,
    pub findings: Vec<QualityFinding>,
    pub pixel_findings: Vec<PixelFinding>,
}

/// A proven loss is fatal for the whole package, even during a best-effort
/// batch. Ordinary warnings and missing proof are handled separately.
#[derive(Debug)]
pub(crate) struct IntegrityViolation(pub &'static str);
impl std::fmt::Display for IntegrityViolation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for IntegrityViolation {}

impl QaGateReport {
    pub(crate) fn integrity_violation(&self) -> Option<&'static str> {
        if self.damaged_protected_pixels > 0 {
            Some("pixels explicitamente protegidos alterados")
        } else if self.damaged_static_edge_pixels > 0 {
            Some("pixels de contorno estático alterados")
        } else if self
            .occurrences
            .iter()
            .any(|o| o.result == OccurrenceResult::LostAlarm)
        {
            Some(ALARM_STROKE_LOSS)
        } else {
            self.occurrences
                .iter()
                .find(|o| o.result == OccurrenceResult::LostUnit)
                .map(|o| {
                    if o.retained_ink == 0 {
                        "A unidade desapareceu da imagem final"
                    } else {
                        "A unidade perdeu traços na imagem final"
                    }
                })
        }
    }

    pub(crate) fn check_integrity(&self) -> Result<(), IntegrityViolation> {
        match self.integrity_violation() {
            Some(reason) => Err(IntegrityViolation(reason)),
            None => Ok(()),
        }
    }
}

pub(crate) fn is_residual_magenta([r, g, b]: [u8; 3]) -> bool {
    r > 135 && b > 135 && g.saturating_add(55) < r.min(b)
}

/// Validate normalized output dimensions, residual saturated pixels, and
/// absence of Experion Station top chrome.
#[cfg(test)]
pub fn run_qa_gate(img: &RgbImage, expected_size: (u32, u32), title_height: u32) -> QaGateReport {
    run_qa_gate_with_protect(img, &[], expected_size, title_height)
}

#[cfg(test)]
pub(crate) fn run_qa_gate_for_page(
    img: &RgbImage,
    page: &Page,
    expected_size: (u32, u32),
    title_height: u32,
) -> QaGateReport {
    let geometry = crate::image_geometry::ImageGeometry::new(
        expected_size,
        (0, 0, expected_size.0, expected_size.1),
        0.,
        expected_size,
    );
    run_qa_gate_for_geometry(img, page, &geometry, title_height)
}

#[cfg(test)]
pub(crate) fn run_qa_gate_for_geometry(
    img: &RgbImage,
    page: &Page,
    geometry: &crate::image_geometry::ImageGeometry,
    title_height: u32,
) -> QaGateReport {
    let protect: Vec<_> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Protect || crate::safety::is_safety(r))
        .filter_map(|r| geometry.map_rect(r.rect))
        .collect();
    run_qa_gate_with_protect(img, &protect, geometry.output_size, title_height)
}

pub(crate) fn run_qa_gate_for_settings(
    img: &RgbImage,
    page: &Page,
    geometry: &crate::image_geometry::ImageGeometry,
    title_height: u32,
    settings: &Settings,
    semantic_mask: Option<&image::GrayImage>,
    source_controls: &[u64],
) -> QaGateReport {
    let protect: Vec<_> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Protect || crate::safety::is_safety(r))
        .filter_map(|r| geometry.map_rect(r.rect))
        .collect();
    let mut report = run_qa_gate_with_mask(
        img,
        &protect,
        geometry.output_size,
        title_height,
        semantic_mask,
        Some(
            settings
                .background
                .unwrap_or_else(|| crate::pixel_ops::dominant(img)),
        ),
    );
    report.pixel_findings = qa_locations::locate(
        img,
        &report,
        geometry,
        &protect,
        semantic_mask,
        title_height,
        settings
            .background
            .unwrap_or_else(|| crate::pixel_ops::dominant(img)),
    );
    if settings.clean_experion_controls {
        let mut mapped = page.clone();
        mapped.crop = BoxN::default();
        let mut source_indices = Vec::new();
        mapped.regions = page
            .regions
            .iter()
            .enumerate()
            .filter_map(|(index, region)| {
                let rect = geometry.map_rect(region.rect)?;
                let mut region = region.clone();
                region.rect = rect;
                source_indices.push(index);
                Some(region)
            })
            .collect();
        let residuals = station_controls::evidence(
            img,
            &mapped,
            &settings.interactive_controls,
            source_controls,
        );
        if !residuals.is_empty() {
            let reason = "controles da estação ainda detectados";
            report.experion_chrome_detected = true;
            if !report.reasons.iter().any(|r| r == reason) {
                report.reasons.push(reason.into());
            }
            for (index, rect, pixels) in residuals {
                let source = source_indices[index];
                let uid = page.regions[source].uid;
                report.findings.push(QualityFinding {
                    reason: reason.into(),
                    region_uid: Some(uid),
                });
                if !report.review_regions.contains(&source) {
                    report.review_regions.push(source);
                }
                if let Some(rect) = geometry.unmap_rect(rect) {
                    report.pixel_findings.push(PixelFinding {
                        component: None,
                        reason: reason.into(),
                        rect,
                        pixels,
                    });
                }
            }
        }
    }
    // Kept colors and navigation are intentional in the Original preset.
    // Keep their counts visible without reporting a requested preservation as failure.
    if !settings.remove_dynamic_status && !settings.experion_monochrome {
        report
            .reasons
            .retain(|reason| !reason.starts_with("pixels "));
    }
    if !settings.trim_system_chrome {
        report
            .reasons
            .retain(|reason| reason != "barra superior do Experion ainda detectada");
    }
    report.passed = report.reasons.is_empty();
    if !report.passed && report.red_pixels + report.yellow_pixels + report.cyan_pixels > 0 {
        let bg = settings
            .background
            .unwrap_or_else(|| crate::pixel_ops::dominant(img));
        for (index, region) in page.regions.iter().enumerate().filter(|(_, r)| {
            !crate::safety::is_safety(r) && r.kind != Kind::Protect && r.kind != Kind::Tag
        }) {
            let Some(rect) = geometry.map_rect(region.rect) else {
                continue;
            };
            let (x0, y0, x1, y1) = rect.to_pixel_rect(img.width(), img.height());
            let mut hits = [0usize; 3];
            for y in y0..y1 {
                for x in x0..x1 {
                    if semantic_mask.is_some_and(|m| m.get_pixel(x, y)[0] > 8) {
                        continue;
                    }
                    let p = img.get_pixel(x, y).0;
                    let [r, g, b] = p;
                    if matches_canvas(p, bg) {
                        continue;
                    }
                    if crate::cv::is_red(p) {
                        hits[0] += 1;
                    } else if r > 160 && g > 130 && b < 95 {
                        hits[1] += 1;
                    } else if g > 100 && b > 100 && r < 90 && g > r.saturating_add(25) {
                        hits[2] += 1;
                    }
                }
            }
            for (count, label) in hits.into_iter().zip([
                "pixels vermelhos residuais",
                "pixels amarelos residuais",
                "pixels ciano residuais",
            ]) {
                if count >= 3 && report.reasons.iter().any(|r| r.starts_with(label)) {
                    report.findings.push(QualityFinding {
                        reason: label.into(),
                        region_uid: Some(region.uid),
                    });
                    if !report.review_regions.contains(&index) {
                        report.review_regions.push(index);
                    }
                }
            }
        }
    }
    report
}

#[cfg(test)]
fn run_qa_gate_with_protect(
    img: &RgbImage,
    protect_boxes: &[BoxN],
    expected_size: (u32, u32),
    title_height: u32,
) -> QaGateReport {
    run_qa_gate_with_mask(img, protect_boxes, expected_size, title_height, None, None)
}
fn run_qa_gate_with_mask(
    img: &RgbImage,
    protect_boxes: &[BoxN],
    expected_size: (u32, u32),
    title_height: u32,
    semantic_mask: Option<&image::GrayImage>,
    intentional_background: Option<[u8; 3]>,
) -> QaGateReport {
    let dimensions = img.dimensions();
    let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
    let mut red_pixels = 0usize;
    let mut yellow_pixels = 0usize;
    let mut cyan_pixels = 0usize;
    let mut magenta_pixels = 0usize;

    for (idx, px) in img.pixels().enumerate() {
        let (x, y) = (idx % w.max(1), idx / w.max(1));
        if y < title_height as usize
            || semantic_mask.is_some_and(|mask| {
                mask.dimensions() == img.dimensions() && mask.get_pixel(x as u32, y as u32)[0] > 8
            })
        {
            continue;
        }
        if !protect_boxes.is_empty() && w > 0 && h > 0 {
            let x = idx % w;
            let y = idx / w;
            if is_protected_pixel(x, y, w, h, protect_boxes) {
                continue;
            }
        }
        if intentional_background.is_some_and(|bg| matches_canvas(px.0, bg)) {
            continue;
        }
        let [r, g, b] = px.0;
        if crate::cv::is_red(px.0) {
            red_pixels += 1;
        } else if r > 160 && g > 130 && b < 95 {
            yellow_pixels += 1;
        } else if g > 100 && b > 100 && r < 90 && g > r.saturating_add(25) {
            cyan_pixels += 1;
        } else if is_residual_magenta(px.0) {
            // Blocking depends on the pre-palette component audit, not on a
            // new threshold for isolated or intentionally preserved pixels.
            magenta_pixels += 1;
        }
    }

    // Geometry identifies the intentionally retained process title. Inspect the canvas
    // below it for leftover navigation chrome without copying the image.
    let y_off = if title_height > 0 && title_height < img.height() {
        title_height as usize
    } else {
        0
    };
    let residual_toolbar_pixels =
        title_toolbar::residual_title_toolbar_pixels(img, title_height, protect_boxes)
            .max(title_pagination::residue(img, title_height, protect_boxes));
    let experion_chrome_detected =
        detect_experion_chrome_top_from(img, y_off) > 0 || residual_toolbar_pixels > 6;
    let mut reasons = Vec::new();
    if dimensions != expected_size {
        reasons.push(format!(
            "dimensões {}x{} diferem do alvo {}x{}",
            dimensions.0, dimensions.1, expected_size.0, expected_size.1
        ));
    }
    let max_sat_residual = ((w as f64 * h as f64) * 25.0 / (1920.0 * 1080.0))
        .round()
        .max(1.0) as usize;
    if red_pixels > max_sat_residual {
        reasons.push(format!("pixels vermelhos residuais: {red_pixels}"));
    }
    if yellow_pixels > max_sat_residual {
        reasons.push(format!("pixels amarelos residuais: {yellow_pixels}"));
    }
    if cyan_pixels > max_sat_residual {
        reasons.push(format!("pixels ciano residuais: {cyan_pixels}"));
    }
    if experion_chrome_detected {
        reasons.push("barra superior do Experion ainda detectada".into());
    }

    QaGateReport {
        inferred_state_fields: Vec::new(),
        occurrences: Vec::new(),
        restored_protected_pixels: 0,
        station_candidates: Vec::new(),
        passed: reasons.is_empty(),
        dimensions,
        expected_dimensions: expected_size,
        red_pixels,
        yellow_pixels,
        cyan_pixels,
        magenta_pixels,
        experion_chrome_detected,
        residual_toolbar_pixels,
        static_edge_pixels_checked: 0,
        damaged_static_edge_pixels: 0,
        remaining_numeric_regions: 0,
        remaining_dynamic_regions: 0,
        unreviewed_numeric_regions: 0,
        numeric_labels_for_review: 0,
        cleanup_audit_limited: false,
        protected_pixels_checked: 0,
        damaged_protected_pixels: 0,
        review_regions: Vec::new(),
        reasons,
        findings: Vec::new(),
        pixel_findings: Vec::new(),
    }
}

// Exact canvas tone, allowing quantization only; resampling fringes of protected
// objects are handled separately by their support-aware provenance mask.
fn matches_canvas(pixel: [u8; 3], canvas: [u8; 3]) -> bool {
    pixel.iter().zip(canvas).all(|(a, b)| a.abs_diff(b) <= 2)
}

/// Remove Experion Station interactive top-right controls (`SHOW STATUS`, `CTRL : LOCAL | REMOTE`) and
/// their active dark-gray selected state/bevel borders while strictly preserving nearby static
/// labels (`MODULE 4P`, `MODULE 3P`), tags, and protected regions.
fn enclosing_control_frame(
    img: &RgbImage,
    text: (usize, usize, usize, usize),
    canvas: [u8; 3],
) -> Option<(usize, usize, usize, usize)> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let (x0, y0, x1, y1) = text;
    if x1 <= x0 || y1 <= y0 || x1 > w || y1 > h {
        return None;
    }
    let glyph = (y1 - y0).max(4);
    let (left, right) = (x0.saturating_sub(glyph * 6), (x1 + glyph * 6).min(w));
    let ink = |x: usize, y: usize| {
        img.get_pixel(x as u32, y as u32)
            .0
            .iter()
            .zip(canvas)
            .any(|(a, b)| a.abs_diff(b) >= 10)
    };
    let span = |y: usize| {
        let center = (x0 + x1) / 2;
        if !ink(center, y) {
            return None;
        }
        let mut a = center;
        while a > left && ink(a - 1, y) {
            a -= 1;
        }
        let mut b = center + 1;
        while b < right && ink(b, y) {
            b += 1;
        }
        (a > left && b < right && a <= x0 && b >= x1 && b - a >= x1 - x0 + 2).then_some((a, b))
    };
    let tops: Vec<_> = (y0.saturating_sub(glyph * 2)..y0)
        .filter_map(|y| span(y).map(|(a, b)| (y, a, b)))
        .collect();
    let bottoms: Vec<_> = (y1..(y1 + glyph * 2).min(h))
        .filter_map(|y| span(y).map(|(a, b)| (y, a, b)))
        .collect();
    tops.iter()
        .flat_map(|&(top, a, b)| {
            bottoms.iter().filter_map(move |&(bottom, c, d)| {
                if bottom - top > glyph * 3 || a.abs_diff(c) > 2 || b.abs_diff(d) > 2 {
                    return None;
                }
                Some((a.min(c), top, b.max(d), bottom + 1))
            })
        })
        .filter(|&(a, top, b, bottom)| {
            [a, b - 1].into_iter().all(|x| {
                (top..bottom)
                    .filter(|&y| (x.saturating_sub(1)..=(x + 1).min(w - 1)).any(|xx| ink(xx, y)))
                    .count()
                    * 100
                    >= (bottom - top) * 80
            })
        })
        .max_by_key(|&(a, top, b, bottom)| (b - a) * (bottom - top))
}

/// Project rules are exact text or a nonempty prefix with one trailing `*`.
/// Reject the entire list on failure: never execute a truncated subset.
pub(crate) fn validate_control_rules(text: &str) -> Result<Vec<String>, &'static str> {
    if text.chars().count() > 4096 {
        return Err("Limite de 4.096 caracteres excedido.");
    }
    let rules: Vec<_> = text
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    if rules.len() > 64 {
        return Err("Limite de 64 regras excedido.");
    }
    if rules
        .iter()
        .any(|r| r == "*" || r.strip_suffix('*').unwrap_or(r).contains('*'))
    {
        return Err("Use texto exato ou um prefixo seguido de um único asterisco final.");
    }
    Ok(rules)
}

pub(crate) fn control_frame(
    img: &RgbImage,
    text: (usize, usize, usize, usize),
    canvas: [u8; 3],
) -> Option<(usize, usize, usize, usize)> {
    let (x0, y0, x1, y1) = text;
    // OCR sometimes includes a bevel in its box. Reuse the same proof for
    // candidate detection and complete erasure, including low-contrast AA ink.
    enclosing_control_frame(img, text, canvas).or_else(|| {
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let inset = ((y1 - y0).max(4) / 4).min((x1 - x0) / 4).max(1);
        if x1 - x0 <= inset * 2 || y1 - y0 <= inset * 2 {
            return None;
        }
        enclosing_control_frame(
            img,
            (x0 + inset, y0 + inset, x1 - inset, y1 - inset),
            canvas,
        )
    })
}

pub(crate) fn station_control_candidates(
    img: &RgbImage,
    page: &Page,
    patterns: &[String],
) -> Vec<(usize, BoxN)> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 64 || h < 64 {
        return Vec::new();
    }

    if validate_control_rules(&patterns.join("\n")).is_err() {
        return Vec::new();
    }
    let canvas = station_canvas(img);
    let raster_rows = station_controls::rows(img, page);

    // OCR may merge CTRL and a short button name, then also return a partial
    // prefix of that name. Their observed text must agree; the partial reading
    // only anchors a source-proved frame and never estimates character bounds.
    let composed_controls: Vec<_> = page
        .regions
        .iter()
        .enumerate()
        .filter_map(|(index, r)| {
            let rect = r.rect.clipped_local(page.crop)?;
            let text = r
                .text
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
                .to_ascii_uppercase();
            let (prefix, button) = text.split_once(':')?;
            if prefix != "CTRL"
                || !(3..=8).contains(&button.len())
                || !button.chars().all(|c| c.is_ascii_uppercase())
                || rect.x < 0.70
                || rect.y > 0.30
            {
                return None;
            }
            let mut button_region = r.clone();
            button_region.kind = Kind::Label;
            button_region.text = button.to_owned();
            let blocked = r.kind != Kind::Label
                || r.manual
                || r.review_choice == Some(crate::model::ReviewChoice::Keep)
                || crate::safety::is_safety(&button_region)
                || button == "SIS"
                || station_controls::command_name(button)
                || page.regions.iter().enumerate().any(|(other_index, other)| {
                    other_index != index
                        && (matches!(other.kind, Kind::Protect | Kind::Tag | Kind::Unit)
                            || crate::safety::is_safety(other)
                            || other.text.trim().eq_ignore_ascii_case("SIS")
                            || other.manual
                            || other.review_choice == Some(crate::model::ReviewChoice::Keep))
                        && other
                            .rect
                            .clipped_local(page.crop)
                            .is_some_and(|other| other.iou(rect) > 0.)
                });
            (blocked || r.confidence.unwrap_or(0.) >= 0.85).then_some((
                index,
                rect,
                button.to_owned(),
                blocked,
            ))
        })
        .collect();

    // Paired station selectors may have either a module caption or a CTRL:
    // caption on the same row. Never match installation-specific button names.
    let framed_navigation: Vec<_> = page
        .regions
        .iter()
        .enumerate()
        .filter_map(|(index, r)| {
            let text = r.text.trim();
            let rect = r.rect.clipped_local(page.crop)?;
            if r.kind != Kind::Label
                || (r.manual && !r.remove)
                || r.review_choice == Some(crate::model::ReviewChoice::Keep)
                || crate::safety::is_safety(r)
                || text.eq_ignore_ascii_case("SIS")
                || station_controls::command_name(text)
                || r.confidence.unwrap_or(0.) < 0.8
                || rect.x < 0.70
                || rect.y > 0.30
            {
                return None;
            }
            let (x0, y0, x1, y1) = rect.to_pixel_rect(w as u32, h as u32);
            let contains_reading = |full: BoxN| {
                let (a, b, c, d) = full.to_pixel_rect(w as u32, h as u32);
                x0 + 1 >= a && y0 + 1 >= b && x1 <= c.saturating_add(1) && y1 <= d.saturating_add(1)
            };
            if composed_controls
                .iter()
                .any(|(_, full, _, blocked)| *blocked && contains_reading(*full))
            {
                return None;
            }
            let partial = text.to_ascii_uppercase();
            let shadow_compound = (!r.manual
                && partial.len() >= 2
                && partial.chars().all(|c| c.is_ascii_uppercase()))
            .then(|| {
                composed_controls
                    .iter()
                    .find_map(|(index, full, button, _)| {
                        let (a, b, c, d) = full.to_pixel_rect(w as u32, h as u32);
                        // A full button reading is valid too. A partial one
                        // requires at least two letters and a strictly longer
                        // observed suffix with the identical leading text.
                        ((button == &partial
                            || (partial.len() < button.len()
                                && button.starts_with(partial.as_str())))
                            && contains_reading(*full)
                            && d - b <= (y1 - y0).max(4) * 2)
                            .then_some((*index, (a, b, c, d)))
                    })
            })
            .flatten();
            if shadow_compound.is_none()
                && composed_controls
                    .iter()
                    .any(|(_, full, _, _)| contains_reading(*full))
            {
                return None;
            }
            if shadow_compound.is_none()
                && (!(3..=4).contains(&text.len()) || !text.chars().all(|c| c.is_ascii_uppercase()))
            {
                return None;
            }
            let module = page.regions.iter().any(|m| {
                m.text.trim().to_ascii_uppercase().starts_with("MODULE")
                    && m.rect.clipped_local(page.crop).is_some_and(|m| {
                        (m.x - rect.x).abs() < 0.12 && (m.y - rect.y).abs() < m.h.max(rect.h) * 5.
                    })
            });
            let selector = page.regions.iter().any(|m| {
                m.kind == Kind::Label
                    && m.text
                        .chars()
                        .filter(|c| !c.is_whitespace())
                        .collect::<String>()
                        .to_ascii_uppercase()
                        .split(':')
                        .next()
                        .is_some_and(|prefix| prefix == "CTRL")
                    && m.rect.clipped_local(page.crop).is_some_and(|m| {
                        m.x < rect.x
                            && (rect.x - m.x - m.w).max(0.) < 0.12
                            && (m.y - rect.y).abs() < m.h.max(rect.h)
                    })
            });
            if !module && !selector {
                return None;
            }
            let frame = control_frame(
                img,
                (x0 as usize, y0 as usize, x1 as usize, y1 as usize),
                canvas,
            )?;
            if let Some((_, (a, b, c, d))) = shadow_compound {
                let glyph = (y1 - y0).max(4) as usize;
                // These are observed source edges, never a character-ratio
                // estimate of where a button starts in the merged reading.
                if frame.0 < a as usize
                    || frame.0 >= c as usize
                    || frame.2 > c as usize + glyph
                    || frame.1 + glyph < b as usize
                    || frame.3 > d as usize + glyph
                {
                    return None;
                }
            }
            let frame_rect = BoxN {
                x: frame.0 as f32 / w as f32,
                y: frame.1 as f32 / h as f32,
                w: (frame.2 - frame.0) as f32 / w as f32,
                h: (frame.3 - frame.1) as f32 / h as f32,
            };
            if page.regions.iter().any(|r| {
                (matches!(r.kind, Kind::Protect | Kind::Tag | Kind::Unit)
                    || crate::safety::is_safety(r)
                    || r.text.trim().eq_ignore_ascii_case("SIS")
                    || (r.manual && (!r.remove || shadow_compound.is_some()))
                    || r.review_choice == Some(crate::model::ReviewChoice::Keep))
                    && r.rect
                        .clipped_local(page.crop)
                        .is_some_and(|r| r.iou(frame_rect) > 0.)
            }) {
                return None;
            }
            Some((index, rect, frame, shadow_compound.map(|(index, _)| index)))
        })
        .collect();
    let mut navigation: Vec<_> = framed_navigation
        .iter()
        .filter(|(i, a, fa, shadow)| {
            framed_navigation.iter().any(|(j, b, fb, other_shadow)| {
                let shadow_pair = if shadow.is_some() {
                    other_shadow.is_none() && !page.regions[*j].manual
                } else if other_shadow.is_some() {
                    !page.regions[*i].manual
                } else {
                    true
                };
                let gap = if fa.2 <= fb.0 {
                    fb.0 - fa.2
                } else if fb.2 <= fa.0 {
                    fa.0 - fb.2
                } else {
                    usize::MAX
                };
                i != j
                    && shadow_pair
                    && ((shadow.is_none() && other_shadow.is_none())
                        || gap <= (fa.3 - fa.1).max(fb.3 - fb.1))
                    && (fa.2 <= fb.0 || fb.2 <= fa.0)
                    && (a.y - b.y).abs() < a.h.max(b.h)
                    && (a.x - b.x).abs() < 0.12
            })
        })
        .map(|&(i, r, _, _)| (i, r))
        .collect();
    // These are actual closed source frames, rather than fabricated OCR
    // occurrences. The caption remains the only public candidate when OCR
    // missed both button names.
    for row in &raster_rows {
        navigation.extend(row.buttons.map(|rect| (row.prefix_index, rect)));
    }
    let proved_compounds: Vec<_> = framed_navigation
        .iter()
        .filter(|(index, _, _, _)| navigation.iter().any(|(i, _)| i == index))
        .filter_map(|(_, _, _, compound)| *compound)
        .collect();
    // OCR can drop ':' or read one dot as '1'. Bare CTRL is station chrome
    // only when two separate source-framed buttons prove the selector row.
    let controller_prefixes: Vec<_> = page
        .regions
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let text = r
                .text
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
                .to_ascii_uppercase();
            let rect = r.rect.clipped_local(page.crop)?;
            (r.kind == Kind::Label
                && !(r.manual && !r.remove)
                && r.confidence.unwrap_or(0.) >= 0.85
                && (text.trim_end_matches(':') == "CTRL" || proved_compounds.contains(&i))
                && ((rect.x >= 0.70 && rect.y <= 0.30)
                    || raster_rows.iter().any(|row| row.prefix_index == i))
                && navigation.iter().any(|(_, n)| {
                    (n.y + n.h * 0.5 - rect.y - rect.h * 0.5).abs() <= rect.h.max(n.h)
                        && n.x >= rect.x + rect.w
                        && n.x - rect.x - rect.w <= rect.h * h as f32 / w as f32 * 3.
                }))
            .then_some((i, rect))
        })
        .collect();
    let is_control_text = |raw: &str| -> bool {
        let up = raw
            .trim()
            .to_ascii_uppercase()
            .replace(" :", ":")
            .replace(": ", ":");
        if up.contains("MODULE") {
            return false;
        }
        patterns.iter().any(|pattern| {
            let pattern = pattern.trim().to_ascii_uppercase();
            pattern
                .strip_suffix('*')
                .map_or(up == pattern, |prefix| up.starts_with(prefix))
        })
    };

    let candidates: Vec<(usize, BoxN)> = page
        .regions
        .iter()
        .enumerate()
        .filter_map(|(idx, r)| {
            if matches!(r.kind, Kind::Protect | Kind::Tag | Kind::Unit)
                || crate::safety::is_safety(r)
                || r.text.trim().eq_ignore_ascii_case("SIS")
                || (r.manual && !r.remove)
                || r.review_choice == Some(crate::model::ReviewChoice::Keep)
            {
                return None;
            }
            let lr = r.rect.local(page.crop);
            if composed_controls
                .iter()
                .any(|(_, full, _, blocked)| *blocked && full.iou(lr) > 0.)
            {
                return None;
            }
            let hull_caption = r.kind == Kind::Label
                && r.text.trim().eq_ignore_ascii_case("HULL")
                && controller_prefixes.iter().any(|(_, p)| {
                    lr.x + lr.w <= p.x
                        && p.x - lr.x - lr.w <= 0.08
                        && (lr.y + lr.h * 0.5 - p.y - p.h * 0.5).abs() <= p.h
                });
            let controller_prefix = controller_prefixes.iter().any(|(i, _)| *i == idx);
            let delimiter = (r.kind == Kind::Label
                || r.kind == Kind::Value && !r.independently_confirmed)
                && matches!(r.text.trim(), ":" | "1" | "I" | "|")
                && controller_prefixes.iter().any(|(_, p)| {
                    lr.h <= p.h * 0.5
                        && lr.w * w as f32 <= p.h * h as f32 * 0.4
                        && lr.y >= p.y
                        && lr.y + lr.h <= p.y + p.h
                        && lr.x >= p.x + p.w - p.h * h as f32 / w as f32 * 0.1
                        && navigation.iter().any(|(_, n)| {
                            n.x >= lr.x + lr.w
                                && n.x - lr.x - lr.w <= p.h * h as f32 / w as f32 * 3.
                                && (n.y - p.y).abs() <= p.h
                        })
                });
            let navigation_button = navigation.iter().any(|(i, _)| *i == idx);
            let caption_shadow = controller_prefixes.iter().any(|(index, caption)| {
                station_controls::colon_shadow(
                    &page.regions[*index],
                    *caption,
                    r,
                    lr,
                    (w as u32, h as u32),
                )
            }) || raster_rows.iter().any(|row| {
                station_controls::row_shadow(
                    &page.regions[row.prefix_index],
                    row.buttons,
                    page,
                    r,
                    lr,
                    (w as u32, h as u32),
                )
            });
            let geometric_button = r.kind == Kind::Label
                && !r.manual
                && r.review_choice != Some(crate::model::ReviewChoice::Keep)
                && raster_rows.iter().any(|row| {
                    row.owns_label(&page.regions[row.prefix_index], r, lr, img.dimensions())
                        || row.duplicate_label(page, r, lr, img.dimensions())
                });
            // LOCAL and REMOTE also appear inside process readouts and as
            // adjacent row labels. A keyword in the top-right quadrant is
            // insufficient to join them across the walls of two panels.
            let mode_name = matches!(
                r.text.trim().to_ascii_uppercase().as_str(),
                "REMOTE" | "LOCAL"
            );
            let station_mode = !mode_name
                || (r.kind == Kind::Label
                    && (geometric_button
                        || navigation_button
                        || controller_prefixes.iter().any(|(_, p)| {
                            lr.x >= p.x + p.w * 0.8
                                && lr.x - p.x - p.w <= 0.1
                                && (lr.y + lr.h * 0.5 - p.y - p.h * 0.5).abs() <= p.h * 0.75
                        })
                        || composed_controls.iter().any(|(_, p, _, blocked)| {
                            !*blocked
                                && lr.x >= p.x + p.w * 0.8
                                && lr.x - p.x - p.w <= 0.06
                                && (lr.y + lr.h * 0.5 - p.y - p.h * 0.5).abs() <= p.h * 0.75
                        })));
            if station_mode
                && lr.valid()
                && ((lr.x >= 0.70 && lr.y <= 0.30)
                    || raster_rows.iter().any(|row| row.prefix_index == idx)
                    || geometric_button
                    || caption_shadow)
                && (is_control_text(&r.text)
                    || navigation_button
                    || geometric_button
                    || controller_prefix
                    || delimiter
                    || caption_shadow
                    || hull_caption)
            {
                Some((idx, lr))
            } else {
                None
            }
        })
        .collect();

    candidates
}

#[cfg(test)]
pub fn clean_experion_top_right_controls(img: &mut RgbImage, page: &Page, patterns: &[String]) {
    let candidates = station_control_candidates(img, page, patterns);
    apply_station_candidates(img, page, &candidates);
}
pub(crate) fn apply_station_candidates(
    img: &mut RgbImage,
    page: &Page,
    candidates: &[(usize, BoxN)],
) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let scale = crate::cv::Scale::for_page(w, h, page);
    if candidates.is_empty() {
        return;
    }
    let canvas_bg = station_canvas(img);
    let raster_rows = station_controls::rows(img, page);

    // Group horizontally adjacent control tokens on the same row (e.g. `CTRL:LOCAL` + `REMOTE`).
    let mut matched_indices = vec![false; page.regions.len()];
    for &(idx, _) in candidates {
        matched_indices[idx] = true;
    }
    let neighbors: Vec<_> = page
        .regions
        .iter()
        .enumerate()
        .filter(|&(idx, _)| !matched_indices[idx])
        .map(|(_, r)| {
            let (x0, y0, x1, y1) = r.rect.local(page.crop).to_pixel_rect(w as u32, h as u32);
            (r, (x0 as usize, y0 as usize, x1 as usize, y1 as usize))
        })
        .collect();

    let mut used = vec![false; candidates.len()];
    for i in 0..candidates.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut group_boxes = vec![candidates[i].1];
        let mut group_regions = vec![candidates[i].0];
        // Merge overlapping OCR and adjacent tokens transitively. A fused
        // A fused prefix starts farther left than either button, so comparing only
        // its left edge would incorrectly split the other button into a one-frame group.
        loop {
            let mut added = false;
            for j in 0..candidates.len() {
                if used[j] {
                    continue;
                }
                let b = candidates[j].1;
                let joins = group_boxes.iter().any(|a| {
                    let dy = ((a.y + a.h * 0.5) - (b.y + b.h * 0.5)).abs();
                    let gap = (a.x - b.x - b.w).max(b.x - a.x - a.w).max(0.);
                    dy <= a.h.max(b.h) * 1.1
                        && ((a.x - b.x).abs() <= 0.14
                            || gap <= a.h.max(b.h) * h as f32 / w as f32 * 3.)
                });
                if joins {
                    used[j] = true;
                    group_boxes.push(b);
                    group_regions.push(candidates[j].0);
                    added = true;
                }
            }
            if !added {
                break;
            }
        }

        let mut sx0 = w;
        let mut sy0 = h;
        let mut sx1 = 0usize;
        let mut sy1 = 0usize;
        for b in &group_boxes {
            let (x0, y0, x1, y1) = b.to_pixel_rect(w as u32, h as u32);
            sx0 = sx0.min(x0 as usize);
            sy0 = sy0.min(y0 as usize);
            sx1 = sx1.max(x1 as usize);
            sy1 = sy1.max(y1 as usize);
        }
        if sx1 <= sx0 || sy1 <= sy0 {
            continue;
        }
        let mut frames: Vec<_> = group_boxes
            .iter()
            .filter_map(|rect| {
                let (a, b, c, d) = rect.to_pixel_rect(w as u32, h as u32);
                control_frame(
                    img,
                    (a as usize, b as usize, c as usize, d as usize),
                    canvas_bg,
                )
                .map(|(a, b, c, d)| {
                    (
                        a.saturating_sub(1),
                        b.saturating_sub(1),
                        (c + 1).min(w),
                        (d + 1).min(h),
                    )
                })
            })
            .collect();
        let raster_group: Vec<_> = raster_rows
            .iter()
            .filter(|row| group_regions.contains(&row.prefix_index))
            .collect();
        for row in &raster_group {
            for button in row.buttons {
                let (a, b, c, d) = button.to_pixel_rect(w as u32, h as u32);
                frames.push((
                    (a as usize).saturating_sub(1),
                    (b as usize).saturating_sub(1),
                    (c as usize + 1).min(w),
                    (d as usize + 1).min(h),
                ));
            }
        }
        let proved_row = frames.iter().any(|a| {
            frames.iter().any(|b| {
                (a.2 <= b.0 || b.2 <= a.0)
                    && (a.1 + a.3).abs_diff(b.1 + b.3) <= (a.3 - a.1).max(b.3 - b.1)
            })
        });
        // A two-frame station row proves the matching CTRL prefix as well as
        // its buttons. Clear its OCR bounds completely, including faint AA
        // that is below the ordinary ink threshold. Protected neighbors still
        // veto every individual pixel; no prefix is widened or split by text.
        let mut proved_prefixes: Vec<_> = if proved_row {
            group_regions
                .iter()
                .zip(&group_boxes)
                .filter_map(|(&index, rect)| {
                    let text = page.regions[index]
                        .text
                        .chars()
                        .filter(|c| !c.is_whitespace())
                        .collect::<String>()
                        .to_ascii_uppercase();
                    (text == "CTRL" || text.starts_with("CTRL:"))
                        .then(|| rect.to_pixel_rect(w as u32, h as u32))
                })
                .collect()
        } else {
            Vec::new()
        };
        proved_prefixes.extend(
            raster_group
                .iter()
                .map(|row| row.caption.to_pixel_rect(w as u32, h as u32)),
        );
        let protect_boxes: Vec<_> = neighbors
            .iter()
            .map(|&(r, bounds)| {
                station_controls::module_guard(img, r, bounds, &proved_prefixes, canvas_bg)
            })
            .collect();

        let mut wx0 = sx0.saturating_sub(scale.pixels(28.));
        let mut wy0 = sy0.saturating_sub(scale.pixels(10.));
        let mut wx1 = (sx1 + scale.pixels(28.)).min(w);
        let mut wy1 = (sy1 + scale.pixels(10.)).min(h);
        // Follow a closed bevel/frame, rather than clipping a wide control to
        // an arbitrary margin around its text. Neighbors remain outside it.
        if let Some((a, b, c, d)) = enclosing_control_frame(img, (sx0, sy0, sx1, sy1), canvas_bg) {
            (wx0, wy0, wx1, wy1) = (a, b, c, d);
        }
        for &(a, b, c, d) in &frames {
            wx0 = wx0.min(a);
            wy0 = wy0.min(b);
            wx1 = wx1.max(c);
            wy1 = wy1.max(d);
        }
        for &(a, b, c, d) in &proved_prefixes {
            wx0 = wx0.min(a as usize);
            wy0 = wy0.min(b as usize);
            wx1 = wx1.max(c as usize);
            wy1 = wy1.max(d as usize);
        }
        // With a proved button pair, never seed a flood fill in the
        // neighbouring process panel. Its rails need not have OCR boxes.
        if !raster_group.is_empty() || !proved_prefixes.is_empty() {
            wx0 = wx0.max(sx0.saturating_sub(1));
        }
        // Clip window against any non-matching nearby label/tag (`MODULE 4P`, pipes below, etc.).
        // Use the same native-pixel guard as is_protected_pt below: a glyph-scaled
        // gap can cut through a proved button's bevel before a nearby caption.
        for &(px0, py0, px1, py1) in &protect_boxes {
            let x_overlap = px0 < wx1 && px1 > wx0;
            let y_overlap = py0 < wy1 && py1 > wy0;
            if !x_overlap || !y_overlap {
                continue;
            }
            if py0 >= sy1.saturating_sub(scale.pixels(2.)) {
                wy1 = wy1.min(py0.saturating_sub(1));
            } else if py1 <= sy0 + scale.pixels(2.) {
                wy0 = wy0.max(py1 + 1);
            } else if px1 <= sx0 + scale.pixels(2.) {
                wx0 = wx0.max(px1 + 1);
            } else if px0 >= sx1.saturating_sub(scale.pixels(2.)) {
                wx1 = wx1.min(px0.saturating_sub(1));
            }
        }
        if wx1 <= wx0 + scale.pixels(4.) || wy1 <= wy0 + scale.pixels(4.) {
            continue;
        }

        // Station controls sit on the canvas. A neighboring destination arrow
        // has a cream surface and must never determine the erased area's fill.
        let bg_lum = luma(canvas_bg);

        let is_protected_pt = |gx: usize, gy: usize| -> bool {
            protect_boxes.iter().any(|&(px0, py0, px1, py1)| {
                gx + 1 >= px0 && gx <= px1 && gy + 1 >= py0 && gy <= py1
            })
        };

        let ww = wx1 - wx0;
        let wh = wy1 - wy0;
        let mut fg = vec![false; ww * wh];
        let mut mask = image::GrayImage::new(ww as u32, wh as u32);
        let mut q = VecDeque::new();
        for gy in wy0..wy1 {
            for gx in wx0..wx1 {
                if is_protected_pt(gx, gy) {
                    continue;
                }
                let p = img.get_pixel(gx as u32, gy as u32).0;
                if luma(p).abs_diff(bg_lum) >= 14 || sat(p) >= 12 {
                    let li = (gy - wy0) * ww + (gx - wx0);
                    fg[li] = true;
                    // Seed flood-fill from the entire horizontally aligned button/selector row inside
                    // the clipped window so separated outer bevel edges and `CTRL :` prefixes clear cleanly.
                    if gy >= sy0.saturating_sub(3) && gy < (sy1 + 3).min(wy1) {
                        let lx = (gx - wx0) as u32;
                        let ly = (gy - wy0) as u32;
                        if mask.get_pixel(lx, ly)[0] == 0 {
                            mask.put_pixel(lx, ly, image::Luma([255]));
                            q.push_back((gx - wx0, gy - wy0));
                        }
                    }
                }
            }
        }
        // Bridge small bevel gaps up to ±5px horizontally and ±2px vertically within the clipped window.
        while let Some((lx, ly)) = q.pop_front() {
            for dy in -2i32..=2 {
                for dx in -5i32..=5 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let nx = lx as i32 + dx;
                    let ny = ly as i32 + dy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < ww && (ny as usize) < wh {
                        let (ux, uy) = (nx as usize, ny as usize);
                        if fg[uy * ww + ux] && mask.get_pixel(ux as u32, uy as u32)[0] == 0 {
                            mask.put_pixel(ux as u32, uy as u32, image::Luma([255]));
                            q.push_back((ux, uy));
                        }
                    }
                }
            }
        }
        let dilated =
            imageproc::morphology::dilate(&mask, imageproc::distance_transform::Norm::LInf, 1);
        for ly in 0..wh {
            for lx in 0..ww {
                let gx = wx0 + lx;
                let gy = wy0 + ly;
                // A closed control surface is proved geometrically. Its weak
                // glyph AA must clear even when it never seeded the ink flood.
                let framed = frames
                    .iter()
                    .any(|&(a, b, c, d)| (a..c).contains(&gx) && (b..d).contains(&gy));
                let prefix = proved_prefixes.iter().any(|&(a, b, c, d)| {
                    (a as usize..c as usize).contains(&gx) && (b as usize..d as usize).contains(&gy)
                });
                if (framed || prefix || dilated.get_pixel(lx as u32, ly as u32)[0] == 255)
                    && !is_protected_pt(gx, gy)
                {
                    img.put_pixel(gx as u32, gy as u32, Rgb(canvas_bg));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn navigation_label_for_audit(
        text: &str,
        [x, y, w, h]: [u32; 4],
        size: (u32, u32),
    ) -> crate::model::Region {
        crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Label,
            text: text.into(),
            rect: BoxN {
                x: x as f32 / size.0 as f32,
                y: y as f32 / size.1 as f32,
                w: w as f32 / size.0 as f32,
                h: h as f32 / size.1 as f32,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        }
    }

    #[test]
    fn station_selector_without_module_caption_is_removed_but_single_labels_and_keeps_survive() {
        let size = (1000, 500);
        let mut source = RgbImage::from_pixel(size.0, size.1, Rgb([192; 3]));
        for left in [820, 900] {
            for y in 60..86 {
                for x in left..left + 70 {
                    source.put_pixel(
                        x,
                        y,
                        Rgb([if x == left || x == left + 69 || y == 60 || y == 85 {
                            60
                        } else if left == 820 {
                            128
                        } else {
                            192
                        }; 3]),
                    );
                }
            }
        }
        // A low-contrast letter edge can be disconnected from the bevel and
        // below the ordinary flood threshold, even on an unselected button.
        for y in 68..78 {
            for x in 930..934 {
                source.put_pixel(x, y, Rgb([187; 3]));
            }
        }
        // The title, nearby static label and process contour are unrelated.
        for (x, y) in [(500, 40), (850, 110), (750, 175)] {
            source.put_pixel(x, y, Rgb([30; 3]));
        }
        let mut page = Page::new(
            0,
            "station selector".into(),
            Source::Image("unused.png".into()),
        );
        page.regions = vec![
            navigation_label_for_audit("AREA", [825, 64, 60, 18], size),
            navigation_label_for_audit("SITE", [905, 64, 60, 18], size),
            navigation_label_for_audit("PROCESS OVERVIEW", [400, 30, 220, 20], size),
            navigation_label_for_audit("STATIC", [840, 105, 90, 15], size),
            navigation_label_for_audit("CTRL :", [790, 64, 25, 18], size),
        ];
        let mut cleaned = source.clone();
        clean_experion_top_right_controls(&mut cleaned, &page, &[]);
        for left in [820, 900] {
            for y in 60..86 {
                for x in left..left + 70 {
                    assert_eq!(cleaned.get_pixel(x, y).0, [192; 3], "selector {x},{y}");
                }
            }
        }
        for (x, y) in [(500, 40), (850, 110), (750, 175)] {
            assert_eq!(cleaned.get_pixel(x, y), source.get_pixel(x, y));
        }
        let selector = page.regions.pop().unwrap();
        let mut no_caption = source.clone();
        clean_experion_top_right_controls(&mut no_caption, &page, &[]);
        assert_eq!(
            no_caption, source,
            "Two process labels without station context are not controls"
        );
        page.regions.push(selector);
        page.regions[1].choose(crate::model::ReviewChoice::Keep);
        cleaned = source.clone();
        clean_experion_top_right_controls(&mut cleaned, &page, &[]);
        assert_eq!(cleaned, source, "Explicit protection breaks the pair proof");
        page.regions.remove(1);
        let mut one_frame = source.clone();
        for y in 60..86 {
            for x in 900..970 {
                one_frame.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        cleaned = one_frame.clone();
        clean_experion_top_right_controls(&mut cleaned, &page, &[]);
        assert_eq!(
            cleaned, one_frame,
            "One physical frame does not prove a pair"
        );
    }

    #[test]
    fn bare_ctrl_and_a_colon_misread_as_one_require_a_paired_station_selector() {
        let size = (1000, 500);
        let mut source = RgbImage::from_pixel(1000, 500, Rgb([192; 3]));
        for a in [820, 900] {
            for y in 60..86 {
                for x in a..a + 70 {
                    source.put_pixel(
                        x,
                        y,
                        Rgb([if x == a || x == a + 69 || y == 60 || y == 85 {
                            60
                        } else {
                            128
                        }; 3]),
                    );
                }
            }
        }
        for (x, y) in [
            (780, 70),
            (815, 68),
            (815, 76),
            (720, 70),
            (500, 40),
            (850, 110),
        ] {
            source.put_pixel(x, y, Rgb([30; 3]));
        }
        let mut p = Page::new(
            0,
            "selector punctuation".into(),
            Source::Image("unused".into()),
        );
        let mut colon = navigation_label_for_audit("1", [813, 71, 3, 3], size);
        colon.kind = Kind::Value;
        colon.confidence = Some(0.74);
        p.regions = vec![
            navigation_label_for_audit("AREA", [825, 64, 60, 18], size),
            navigation_label_for_audit("SITE", [905, 64, 60, 18], size),
            navigation_label_for_audit("CTRL", [768, 64, 44, 18], size),
            colon,
            navigation_label_for_audit("HULL", [700, 64, 40, 18], size),
            navigation_label_for_audit("TITLE", [490, 30, 60, 18], size),
            navigation_label_for_audit("SW OUTLET", [840, 105, 90, 18], size),
        ];
        let mut out = source.clone();
        clean_experion_top_right_controls(&mut out, &p, &[]);
        for (x, y) in [
            (780, 70),
            (815, 68),
            (815, 76),
            (720, 70),
            (840, 70),
            (925, 70),
        ] {
            assert_eq!(out.get_pixel(x, y).0, [192; 3], "station remnant at{x},{y}");
        }
        for (x, y) in [(500, 40), (850, 110)] {
            assert_eq!(out.get_pixel(x, y), source.get_pixel(x, y));
        }
        p.regions.remove(2);
        let mut no_ctrl = source.clone();
        clean_experion_top_right_controls(&mut no_ctrl, &p, &[]);
        assert_eq!(no_ctrl, source);
    }

    #[test]
    fn merged_station_reading_retires_only_its_proved_partial_shadow_and_physical_pair() {
        let size = (1000, 500);
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        let mut source = RgbImage::from_pixel(size.0, size.1, Rgb([192; 3]));
        for left in [820, 900] {
            for y in 60..86 {
                for x in left..left + 70 {
                    let border = x == left || x == left + 69 || y == 60 || y == 85;
                    source.put_pixel(
                        x,
                        y,
                        Rgb([if border {
                            60
                        } else if left == 820 {
                            128
                        } else {
                            192
                        }; 3]),
                    );
                }
            }
        }
        for (text, x, y, color) in [
            ("CTRL:", 754, 64, 0),
            ("MAIN", 828, 64, 255),
            ("SIDE", 905, 64, 0),
            ("MODULE 1", 850, 92, 140),
            ("PI-1234-01", 735, 115, 40),
            ("Barg", 930, 115, 40),
        ] {
            imageproc::drawing::draw_text_mut(&mut source, Rgb([color; 3]), x, y, 16., &font, text);
        }
        for x in 720..980 {
            source.put_pixel(x, 145, Rgb([30; 3]));
        }
        let mut page = Page::new(
            0,
            "merged station reading".into(),
            Source::Image("unused.png".into()),
        );
        page.regions = vec![
            navigation_label_for_audit("CTRL :MAIN", [748, 64, 138, 18], size),
            navigation_label_for_audit("CTRL :", [748, 64, 68, 18], size),
            navigation_label_for_audit("MA", [828, 64, 24, 18], size),
            navigation_label_for_audit("SIDE", [905, 64, 60, 18], size),
            navigation_label_for_audit("MODULE 1", [850, 92, 110, 20], size),
            navigation_label_for_audit("PI-1234-01", [730, 112, 110, 20], size),
            navigation_label_for_audit("Barg", [925, 112, 60, 20], size),
        ];
        page.regions[5].kind = Kind::Tag;
        page.regions[6].kind = Kind::Unit;
        let candidates = station_control_candidates(&source, &page, &[]);
        assert_eq!(
            candidates.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
            vec![0, 1, 2, 3]
        );
        let mut merged = page.clone();
        merged.regions = vec![page.regions[0].clone(), page.regions[3].clone()];
        let pair = station_control_candidates(&source, &merged, &[]);
        assert_eq!(
            pair.len(),
            2,
            "merged CTRL plus a framed peer needs no duplicate OCR token"
        );
        let mut after = source.clone();
        for y in 60..86 {
            for x in 748..890 {
                after.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        assert!(station_controls::evidence(&after, &merged, &[], &[])
            .iter()
            .any(|r| r.0 == 1));
        apply_station_candidates(&mut after, &merged, &pair);
        assert!(station_controls::evidence(&after, &merged, &[], &[]).is_empty());
        merged.regions[1].manual = true;
        assert!(station_control_candidates(&source, &merged, &[]).is_empty());
        // The duplicated CTRL may precede its peer while the compound and partial
        // appear later. Source proof and complete erasure cannot depend on
        // OCR result ordering; every pixel outside the controls stays exact.
        for order in [[0, 1, 2, 3], [1, 3, 0, 2]] {
            let reordered: Vec<_> = order.into_iter().map(|index| candidates[index]).collect();
            let mut cleaned = source.clone();
            apply_station_candidates(&mut cleaned, &page, &reordered);
            for (x, y, before) in source.enumerate_pixels() {
                let control = ((748..816).contains(&x) && (60..86).contains(&y))
                    || ((820..890).contains(&x) && (60..86).contains(&y))
                    || ((900..970).contains(&x) && (60..86).contains(&y));
                assert_eq!(
                    cleaned.get_pixel(x, y).0,
                    if control { [192; 3] } else { before.0 },
                    "merged station at{x},{y}, control={control}, order={order:?}"
                );
            }
        }

        let unchanged = |source: &RgbImage, page: &Page| {
            let mut output = source.clone();
            clean_experion_top_right_controls(&mut output, page, &[]);
            assert_eq!(output, *source);
        };
        for index in [0, 2] {
            for kind in [Kind::Tag, Kind::Unit, Kind::Interlock, Kind::Protect] {
                let mut protected = page.clone();
                protected.regions[index].kind = kind;
                unchanged(&source, &protected);
            }
        }
        for index in [0, 2, 3] {
            for (manual, remove, choice) in [
                (true, false, None),
                (true, true, None),
                (false, false, Some(crate::model::ReviewChoice::Keep)),
            ] {
                let mut protected = page.clone();
                protected.regions[index].manual = manual;
                protected.regions[index].remove = remove;
                protected.regions[index].review_choice = choice;
                unchanged(&source, &protected);
            }
        }
        // A second recognized protected object inside the same frame also
        // prevents using the partial reading as evidence, rather than merely
        // sparing its glyphs.
        for kind in [Kind::Tag, Kind::Unit, Kind::Protect, Kind::Interlock] {
            let mut protected = page.clone();
            let mut veto = navigation_label_for_audit("STATIC", [855, 64, 20, 18], size);
            veto.kind = kind;
            protected.regions.push(veto);
            unchanged(&source, &protected);
        }
        let mut safety = page.clone();
        safety
            .regions
            .push(navigation_label_for_audit("PSD", [855, 64, 20, 18], size));
        unchanged(&source, &safety);
        // Safety text on the other button also vetoes the entire physical
        // pair, even if an automatic duplicate supplies a harmless name.
        let mut counterpart_safety = page.clone();
        counterpart_safety
            .regions
            .push(navigation_label_for_audit("SIS", [915, 64, 20, 18], size));
        unchanged(&source, &counterpart_safety);
        for rect in [[748, 64, 68, 18], [100, 64, 786, 18], [748, 200, 138, 18]] {
            let mut outside = page.clone();
            outside.regions[0] = navigation_label_for_audit("CTRL:MAIN", rect, size);
            unchanged(&source, &outside);
        }
        let mut incomplete = page.clone();
        incomplete.regions[0].text = "CTRL:MA".into();
        unchanged(&source, &incomplete);
        for partial in ["M", "MZ", "ZZZ", "MAINS"] {
            let mut mismatch = page.clone();
            mismatch.regions[2].text = partial.into();
            unchanged(&source, &mismatch);
        }
        for name in ["PSD", "ESD", "HIPPS", "SIS", "MOS", "UCP", "LCP"] {
            let mut safety_name = page.clone();
            safety_name.regions[0].text = format!("CTRL:{name}");
            safety_name.regions[2].text = name[..2].into();
            unchanged(&source, &safety_name);
            let mut output = source.clone();
            clean_experion_top_right_controls(&mut output, &safety_name, &["CTRL:*".into()]);
            assert_eq!(output, source, "Safety name survives even the prefix rule");
        }
        for kind in [Kind::Tag, Kind::Unit, Kind::Protect, Kind::Interlock] {
            let mut protected_prefix = page.clone();
            let mut veto = navigation_label_for_audit("STATIC", [760, 64, 20, 18], size);
            veto.kind = kind;
            protected_prefix.regions.push(veto);
            unchanged(&source, &protected_prefix);
        }
        let mut kept_compound = page.clone();
        kept_compound.regions[0].choose(crate::model::ReviewChoice::Keep);
        unchanged(&source, &kept_compound);
        let mut same_frame = page.clone();
        same_frame.regions[3] = navigation_label_for_audit("SIDE", [833, 64, 38, 18], size);
        unchanged(&source, &same_frame);
        let mut no_second_frame = source.clone();
        for y in 60..86 {
            for x in 900..970 {
                no_second_frame.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        unchanged(&no_second_frame, &page);
    }

    #[test]
    fn station_cleanup_uses_canvas_gray_when_neighboring_surfaces_are_cream() {
        let size = (1000, 500);
        let mut source = RgbImage::from_pixel(1000, 500, Rgb([192; 3]));
        for y in 38..109 {
            for x in 775..1000 {
                source.put_pixel(x, y, Rgb([216, 212, 204]));
            }
        }
        for y in 50..95 {
            for x in 790..990 {
                source.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        for a in [820, 900] {
            for y in 60..86 {
                for x in a..a + 70 {
                    source.put_pixel(
                        x,
                        y,
                        Rgb([if x == a || x == a + 69 || y == 60 || y == 85 {
                            60
                        } else {
                            128
                        }; 3]),
                    );
                }
            }
        }
        let mut page = Page::new(0, "neighbor surface".into(), Source::Image("unused".into()));
        page.regions = vec![
            navigation_label_for_audit("AREA", [825, 64, 60, 18], size),
            navigation_label_for_audit("SITE", [905, 64, 60, 18], size),
            navigation_label_for_audit("CTRL :", [790, 64, 25, 18], size),
        ];
        let mut cleaned = source.clone();
        clean_experion_top_right_controls(&mut cleaned, &page, &[]);
        assert_eq!(cleaned.get_pixel(840, 70).0, [192; 3]);
        assert_eq!(cleaned.get_pixel(925, 70).0, [192; 3]);
        assert_eq!(cleaned.get_pixel(995, 105), source.get_pixel(995, 105));
    }

    #[test]
    fn duplicate_ocr_on_one_frame_does_not_prove_paired_station_controls() {
        let mut source = RgbImage::from_pixel(1000, 500, Rgb([192; 3]));
        for y in 100..126 {
            for x in 820..890 {
                source.put_pixel(
                    x,
                    y,
                    Rgb([if x == 820 || x == 889 || y == 100 || y == 125 {
                        60
                    } else {
                        128
                    }; 3]),
                );
            }
        }
        for x in 750..980 {
            source.put_pixel(x, 175, Rgb([30; 3]));
        }
        for duplicate in [[820, 100, 70, 26], [821, 101, 68, 24]] {
            let mut page = Page::new(
                0,
                "one physical frame".into(),
                Source::Image("unused.png".into()),
            );
            page.regions = vec![
                navigation_label_for_audit("AREA", [820, 100, 70, 26], (1000, 500)),
                navigation_label_for_audit("AREA", duplicate, (1000, 500)),
                navigation_label_for_audit("MODULE 1", [850, 132, 100, 15], (1000, 500)),
            ];
            let mut cleaned = source.clone();
            clean_experion_top_right_controls(&mut cleaned, &page, &[]);
            assert_eq!(
                cleaned, source,
                "Duplicate OCR boxes cannot replace a second physical frame: {duplicate:?}"
            );
        }
    }

    #[test]
    fn one_and_two_pixel_navigation_boxes_leave_the_source_intact() {
        let mut source = RgbImage::from_pixel(100, 100, Rgb([192; 3]));
        source.put_pixel(12, 80, Rgb([20, 90, 210]));
        for x in 10..60 {
            source.put_pixel(x, 85, Rgb([40; 3]));
        }
        for (width, height) in [(10, 1), (10, 2), (1, 10), (2, 10), (1, 1), (2, 2)] {
            let mut page = Page::new(
                0,
                "small OCR box".into(),
                Source::Image("unused.png".into()),
            );
            page.regions = vec![
                navigation_label_for_audit("AREA", [80, 10, width, height], (100, 100)),
                navigation_label_for_audit("SITE", [90, 10, width, height], (100, 100)),
                navigation_label_for_audit("MODULE 1", [80, 13, 18, 1], (100, 100)),
            ];
            let mut cleaned = source.clone();
            clean_experion_top_right_controls(&mut cleaned, &page, &[]);
            assert_eq!(cleaned, source, "Small OCR box {width}x{height}");
        }
        for invalid in [
            (80, 11, 89, 10),
            (81, 10, 80, 20),
            (80, 10, 80, 20),
            (80, 10, 90, 10),
        ] {
            assert!(enclosing_control_frame(&source, invalid, [192; 3]).is_none());
        }
    }

    #[test]
    fn paired_station_buttons_are_removed_when_ocr_includes_their_bevels() {
        let mut source = RgbImage::from_pixel(1000, 500, Rgb([192; 3]));
        for left in [820, 900] {
            for y in 100..126 {
                for x in left..left + 70 {
                    source.put_pixel(
                        x,
                        y,
                        Rgb(if x == left || x == left + 69 || y == 100 || y == 125 {
                            [60; 3]
                        } else {
                            [128; 3]
                        }),
                    );
                }
            }
        }
        for x in 750..980 {
            source.put_pixel(x, 175, Rgb([30; 3]));
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(
            &mut source,
            Rgb([140; 3]),
            850,
            132,
            16.,
            &font,
            "MODULE 1",
        );
        let mut page = Page::new(0, "navigation".into(), Source::Image("unused.png".into()));
        for (text, x, y, w, h) in [
            ("AREA", 820., 100., 70., 26.),
            ("SITE", 900., 100., 70., 26.),
            ("MODULE 1", 850., 132., 100., 15.),
        ] {
            page.regions.push(crate::model::Region {
                uid: crate::model::new_region_id(),
                kind: Kind::Label,
                text: text.into(),
                rect: BoxN {
                    x: x / 1000.,
                    y: y / 500.,
                    w: w / 1000.,
                    h: h / 500.,
                },
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.99),
                independently_confirmed: true,
                removal_requested: false,
                review_choice: None,
            });
        }
        let mut cleaned = source.clone();
        clean_experion_top_right_controls(&mut cleaned, &page, &[]);
        for left in [820, 900] {
            for y in 100..126 {
                for x in left..left + 70 {
                    assert_eq!(cleaned.get_pixel(x, y).0, [192; 3], "navigation at {x},{y}");
                }
            }
        }
        for x in 750..980 {
            assert_eq!(cleaned.get_pixel(x, 175), source.get_pixel(x, 175));
        }
        for y in 130..151 {
            for x in 845..955 {
                assert_eq!(
                    cleaned.get_pixel(x, y),
                    source.get_pixel(x, y),
                    "Module caption at {x},{y}"
                );
            }
        }
        page.regions[0].choose(crate::model::ReviewChoice::Keep);
        let mut kept = source.clone();
        clean_experion_top_right_controls(&mut kept, &page, &[]);
        assert_eq!(
            kept, source,
            "A manually preserved button breaks the pair proof"
        );
    }
    #[test]
    fn station_bevel_next_to_module_clears_at_native_scale_without_changing_neighbors() {
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        for factor in [1, 3] {
            let size = (1000 * factor, 500 * factor);
            let mut source = RgbImage::from_pixel(size.0, size.1, Rgb([192; 3]));
            let mut page = Page::new(
                0,
                "station bevel".into(),
                Source::Image("unused.png".into()),
            );
            for (text, left) in [("AREA", 820 * factor), ("SITE", 900 * factor)] {
                let (top, right, bottom) = (100 * factor, left + 70 * factor, 126 * factor);
                for y in top..bottom {
                    for x in left..right {
                        let border = x == left || x + 1 == right || y == top || y + 1 == bottom;
                        source.put_pixel(x, y, Rgb(if border { [60; 3] } else { [128; 3] }));
                    }
                }
                page.regions.push(navigation_label_for_audit(
                    text,
                    [left, top, right - left, bottom - top],
                    size,
                ));
            }
            // A five-native-pixel gap matches the tightly stacked station
            // controls and MODULE caption in a high-resolution PDF raster.
            let module_top = 126 * factor + 5;
            for (text, x, y, width, height, font_size) in [
                (
                    "MODULE 1",
                    850 * factor,
                    module_top,
                    110 * factor,
                    20 * factor,
                    16.,
                ),
                (
                    "ATMOSPHERIC VENT",
                    790 * factor,
                    module_top + 22 * factor,
                    180 * factor,
                    16 * factor,
                    12.,
                ),
            ] {
                imageproc::drawing::draw_text_mut(
                    &mut source,
                    Rgb([140; 3]),
                    x as i32,
                    y as i32,
                    font_size * factor as f32,
                    &font,
                    text,
                );
                page.regions.push(navigation_label_for_audit(
                    text,
                    [x, y, width, height],
                    size,
                ));
            }
            // The identical guard applies above and beside the button row.
            // Static tags on those sides must survive without truncating any
            // of the source-proved frame edges.
            for (text, x, y, width) in [
                ("PI-1234-01", 710 * factor - 5, 103 * factor, 110 * factor),
                ("PI-1", 970 * factor + 5, 103 * factor, 25 * factor),
                ("PI-1234-02", 840 * factor, 80 * factor - 5, 110 * factor),
            ] {
                imageproc::drawing::draw_text_mut(
                    &mut source,
                    Rgb([140; 3]),
                    x as i32,
                    y as i32,
                    12. * factor as f32,
                    &font,
                    text,
                );
                let mut tag = navigation_label_for_audit(text, [x, y, width, 20 * factor], size);
                tag.kind = Kind::Tag;
                page.regions.push(tag);
            }
            for x in 750 * factor..980 * factor {
                source.put_pixel(x, 190 * factor, Rgb([30; 3]));
            }
            for y in 155 * factor..191 * factor {
                source.put_pixel(975 * factor, y, Rgb([30; 3]));
            }

            let candidates = station_control_candidates(&source, &page, &[]);
            assert_eq!(
                candidates.iter().map(|(idx, _)| *idx).collect::<Vec<_>>(),
                vec![0, 1],
                "MODULE and neighboring labels are never removal candidates"
            );
            let mut cleaned = source.clone();
            apply_station_candidates(&mut cleaned, &page, &candidates);
            for (x, y, before) in source.enumerate_pixels() {
                let in_button = (100 * factor..126 * factor).contains(&y)
                    && [(820 * factor..890 * factor), (900 * factor..970 * factor)]
                        .iter()
                        .any(|range| range.contains(&x));
                assert_eq!(
                    cleaned.get_pixel(x, y).0,
                    if in_button { [192; 3] } else { before.0 },
                    "factor={factor}, pixel={x},{y}, button={in_button}"
                );
            }
        }
    }
    #[test]
    fn zero_level_pointer_and_detached_underline_at_native_scale_leave_no_ghost() {
        let mut image = RgbImage::from_pixel(900, 720, Rgb([210; 3]));
        for y in 210..=540 {
            image.put_pixel(360, y, Rgb([0; 3]));
            image.put_pixel(390, y, Rgb([0; 3]));
        }
        for x in 345..=390 {
            image.put_pixel(x, 210, Rgb([0; 3]));
        }
        for x in 360..=390 {
            image.put_pixel(x, 540, Rgb([0; 3]));
        }
        for y in [270, 330, 390, 450, 510] {
            for x in 345..360 {
                image.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        // A nearby detached static signal does not belong to the pointer.
        for x in 300..321 {
            image.put_pixel(x, 545, Rgb([0; 3]));
        }
        let original = image.clone();
        for y in 527..=540 {
            let width = (6 + (y - 527) / 4 * 7).min(26);
            for x in 334..334 + width {
                image.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        for y in 544..547 {
            for x in 344..360 {
                image.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        image.put_pixel(333, 530, Rgb([160; 3]));
        let mut page = Page::new(0, "gauge".into(), Source::Image("unused.png".into()));
        page.regions.push(crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Tag,
            text: "MBD-1001".into(),
            rect: BoxN {
                x: 0.6,
                y: 0.1,
                w: 0.2,
                h: 42. / 720.,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        });
        clean_vessel_level_gauges(&mut image, &page);
        assert!(
            image == original,
            "Pointer cleanup changed the static gauge or left dynamic ink"
        );
    }
    #[test]
    fn flattened_zero_level_pointer_is_removed_without_erasing_rails_ticks_or_vessel_wall() {
        let mut image = RgbImage::from_pixel(300, 240, Rgb([210; 3]));
        for x in 10..290 {
            for y in [50, 200] {
                image.put_pixel(x, y, Rgb([20; 3]));
            }
        }
        for y in 70..181 {
            for x in 121..130 {
                image.put_pixel(x, y, Rgb([220; 3]));
            }
            image.put_pixel(120, y, Rgb([20; 3]));
            image.put_pixel(130, y, Rgb([20; 3]));
        }
        for x in 115..=130 {
            image.put_pixel(x, 70, Rgb([20; 3]));
        }
        for x in 120..=130 {
            image.put_pixel(x, 180, Rgb([20; 3]));
        }
        for y in [90, 110, 130, 150, 170] {
            for x in 115..120 {
                image.put_pixel(x, y, Rgb([20; 3]));
            }
        }
        let static_image = image.clone();
        for y in 175..179 {
            for x in 110..120 {
                image.put_pixel(x, y, Rgb([20; 3]));
            }
        }
        image.put_pixel(109, 176, Rgb([160; 3]));
        let mut page = Page::new(
            0,
            "gauge".into(),
            crate::model::Source::Image("unused.png".into()),
        );
        page.regions.push(crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Tag,
            text: "MBD-1001".into(),
            rect: BoxN {
                x: 0.6,
                y: 0.1,
                w: 0.2,
                h: 14. / 240.,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        });
        clean_vessel_level_gauges(&mut image, &page);
        for y in 175..179 {
            for x in 109..120 {
                assert_eq!(image.get_pixel(x, y).0, [210; 3]);
            }
        }
        for y in 0..240 {
            for x in 0..300 {
                if static_image.get_pixel(x, y).0 == [20; 3] {
                    assert_eq!(
                        image.get_pixel(x, y),
                        static_image.get_pixel(x, y),
                        "static ink {x},{y}"
                    );
                }
            }
        }
    }
    #[test]
    fn wide_show_and_ctrl_frames_follow_only_the_selected_rules_and_keep_neighbors() {
        let mut source = RgbImage::from_pixel(1000, 500, Rgb([192; 3]));
        for top in [50, 120] {
            for y in top..top + 36 {
                for x in 800..970 {
                    source.put_pixel(
                        x,
                        y,
                        Rgb(if x == 800 || x == 969 || y == top || y == top + 35 {
                            [80; 3]
                        } else {
                            [221; 3]
                        }),
                    );
                }
            }
        }
        for x in 760..990 {
            source.put_pixel(x, 160, Rgb([30; 3]));
        }
        let mut page = Page::new(0, "Controls".into(), Source::Image("unused.png".into()));
        let region =
            |text: &str, kind, x: f32, y: f32, width: f32, height: f32| crate::model::Region {
                text: text.into(),
                kind,
                rect: BoxN {
                    x: x / 1000.,
                    y: y / 500.,
                    w: width / 1000.,
                    h: height / 500.,
                },
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(1.),
                independently_confirmed: false,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
            };
        page.regions = vec![
            region("SHOW STATUS", Kind::Label, 850., 59., 65., 18.),
            region("CTRL:LOCAL", Kind::Label, 825., 129., 115., 18.),
            region("PT-100", Kind::Tag, 720., 58., 65., 18.),
            region("bar", Kind::Unit, 760., 99., 30., 15.),
            region("HH", Kind::Alarm, 975., 129., 20., 16.),
        ];
        for both in [false, true] {
            let mut img = source.clone();
            let mut patterns = vec!["SHOW *".into()];
            if both {
                patterns.push("CTRL:*".into());
            }
            clean_experion_top_right_controls(&mut img, &page, &patterns);
            for y in 50..86 {
                for x in 800..970 {
                    assert_eq!(
                        img.get_pixel(x, y).0,
                        [192; 3],
                        "SHOW frame residue at{x},{y}"
                    );
                }
            }
            for y in 120..156 {
                for x in 800..970 {
                    assert_eq!(
                        img.get_pixel(x, y).0,
                        if both {
                            [192; 3]
                        } else {
                            source.get_pixel(x, y).0
                        },
                        "CTRL frame at{x},{y}"
                    );
                }
            }
            for x in 760..990 {
                assert_eq!(img.get_pixel(x, 160), source.get_pixel(x, 160));
            }
        }
    }
    #[test]
    fn lower_strip_requires_station_evidence_and_preserves_display_content() {
        let mut content = RgbImage::from_pixel(1000, 1000, Rgb([192; 3]));
        for y in 950..1000 {
            for x in 0..1000 {
                content.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        assert_eq!(station_chrome_bounds(&content), (0, 0, 1000, 1000));
        let mut station = content.clone();
        for y in 950..1000 {
            for x in 0..1000 {
                station.put_pixel(x, y, Rgb([70; 3]));
            }
        }
        assert_eq!(station_chrome_bounds(&station), (0, 0, 1000, 950));
    }
    #[test]
    fn uniform_dark_or_light_canvas_is_never_trimmed_as_a_system_banner() {
        for background in [[20; 3], [30; 3], [192; 3], [217; 3], [255; 3]] {
            let mut image = RgbImage::from_pixel(1200, 1000, Rgb(background));
            for x in 300..900 {
                image.put_pixel(x, 500, Rgb([110; 3]));
            }
            assert_eq!(
                station_chrome_bounds(&image),
                (0, 0, 1200, 1000),
                "canvas={background:?}"
            );
        }
    }
    use crate::model::Source;

    #[test]
    fn qa_uses_final_geometry_after_crop_rotation_and_letterbox() {
        let mut page = Page::new(0, "geometry".into(), Source::Image("synthetic.png".into()));
        let rect = BoxN {
            x: 0.4,
            y: 0.4,
            w: 0.1,
            h: 0.1,
        };
        page.regions.push(crate::model::Region {
            manual: true,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: None,
            independently_confirmed: false,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "KEEP".into(),
            kind: Kind::Protect,
            rect,
        });
        let geometry = crate::image_geometry::ImageGeometry::new(
            (1200, 800),
            (200, 100, 800, 600),
            3.,
            (1920, 1080),
        );
        let mut image = RgbImage::from_pixel(1920, 1080, Rgb([192; 3]));
        let (x0, y0, x1, y1) = geometry.map_rect(rect).unwrap().to_pixel_rect(1920, 1080);
        for y in y0 + 2..y1 - 2 {
            for x in x0 + 2..x1 - 2 {
                image.put_pixel(x, y, Rgb([230, 20, 20]));
            }
        }
        assert!(run_qa_gate_for_geometry(&image, &page, &geometry, 0).passed);
        for x in 100..140 {
            image.put_pixel(x, 900, Rgb([230, 20, 20]));
        }
        assert!(!run_qa_gate_for_geometry(&image, &page, &geometry, 0).passed);
    }

    #[test]
    fn experion_monochrome_neutralizes_blue_pipes_and_buttons() {
        let mut img = RgbImage::from_pixel(120, 80, Rgb([205, 212, 222]));
        // Horizontal blue pipe (thin 2px stroke)
        for x in 10..110 {
            img.put_pixel(x, 20, Rgb([20, 90, 210]));
            img.put_pixel(x, 21, Rgb([20, 90, 210]));
        }
        // Active blue button block (30x18) with white center text stroke
        for y in 40..58 {
            for x in 30..60 {
                img.put_pixel(x, y, Rgb([30, 100, 200]));
            }
        }
        for x in 40..50 {
            img.put_pixel(x, 49, Rgb([250, 250, 250]));
        }
        let page = Page::new(0, "exp".into(), Source::Image("exp.png".into()));
        apply_experion_monochrome(
            &mut img,
            &page,
            &Settings {
                background: Some([192; 3]),
                ..Settings::default()
            },
        );
        assert_eq!(img.get_pixel(5, 5).0, [192, 192, 192]);
        assert_eq!(img.get_pixel(50, 20).0, [95, 95, 95]);
        assert_eq!(img.get_pixel(35, 45).0, [210, 210, 210]);
        assert!(
            luma(img.get_pixel(45, 49).0) < 80,
            "white button text must invert dark"
        );
    }

    #[test]
    fn legacy_experion_setting_uses_the_fixed_pi_vision_output() {
        let settings = Settings {
            resolution: crate::model::OutputResolution::Experion3702x1940,
            sharpness: false,
            ..Settings::default()
        };
        assert_eq!(settings.size(), (3072, 1806));
        let img = RgbImage::from_pixel(1280, 720, Rgb([192, 192, 192]));
        let out = crate::processing::fit(&img, settings.size(), [192, 192, 192], &settings);
        assert_eq!(out.dimensions(), (3072, 1806));
    }

    #[test]
    fn remove_colored_borders_erases_cyan_and_yellow_frames_preserving_pipes_and_badges() {
        let mut img = RgbImage::from_pixel(220, 160, Rgb([192, 192, 192]));
        // 1) Neutral gray indicator pill (x=24..124, y=24..44) surrounded by 2px cyan border (x=20..128, y=20..48)
        for y in 20..=48 {
            for x in 20..=128 {
                if y <= 21 || y >= 47 || x <= 21 || x >= 127 {
                    img.put_pixel(x, y, Rgb([0, 191, 191]));
                }
            }
        }
        for y in 24..=44 {
            for x in 24..=124 {
                if y == 24 || y == 44 || x == 24 || x == 124 {
                    img.put_pixel(x, y, Rgb([153, 153, 153]));
                } else {
                    img.put_pixel(x, y, Rgb([221, 221, 221]));
                }
            }
        }

        // 2) Yellow valve alarm border (x=20..80, y=80..135) crossed by a horizontal dark gray pipe at y=107..108
        for y in 80..=135 {
            for x in 20..=80 {
                if y <= 81 || y >= 134 || x <= 21 || x >= 79 {
                    img.put_pixel(x, y, Rgb([250, 197, 42]));
                }
            }
        }
        for y in 107..=108 {
            for x in 5..110 {
                img.put_pixel(x, y, Rgb([98, 98, 98]));
            }
        }

        // 3) Solid red PSD badge (24x12) + straight horizontal blue pipe (60x2)
        for y in 80..92 {
            for x in 140..164 {
                img.put_pixel(x, y, Rgb([230, 40, 40]));
            }
        }
        for y in 120..122 {
            for x in 130..190 {
                img.put_pixel(x, y, Rgb([20, 90, 210]));
            }
        }

        let page = Page::new(0, "borders".into(), Source::Image("borders.png".into()));
        remove_colored_borders(&mut img, &page, &Settings::default());

        // Cyan pill border erased cleanly; neutral pill wall & bright fill intact
        assert!(sat(img.get_pixel(60, 20).0) < 10);
        assert_eq!(img.get_pixel(60, 20).0, [192, 192, 192]);
        assert_eq!(img.get_pixel(60, 24).0, [153, 153, 153]);
        assert_eq!(img.get_pixel(60, 34).0, [221, 221, 221]);

        // Yellow border erased AND crossing horizontal pipe restored continuously at x=20..21 & x=79
        assert_eq!(img.get_pixel(50, 80).0, [192, 192, 192]);
        assert_eq!(img.get_pixel(20, 107).0, [98, 98, 98]);
        assert_eq!(img.get_pixel(79, 108).0, [98, 98, 98]);

        // Solid red badge and straight blue pipe untouched
        assert_eq!(img.get_pixel(150, 86).0, [230, 40, 40]);
        assert_eq!(img.get_pixel(160, 120).0, [20, 90, 210]);
    }

    #[test]
    fn remove_warning_triangles_erases_upward_and_downward_yellow_and_green_preserving_other_shapes(
    ) {
        let mut img = RgbImage::from_pixel(260, 140, Rgb([192, 192, 192]));
        let draw_tri =
            |im: &mut RgbImage, cx: i32, top_y: i32, h_tri: i32, upward: bool, fill: [u8; 3]| {
                for r in 0..h_tri {
                    let y = (top_y + r) as u32;
                    let half_w = if upward {
                        (r * 10 / h_tri).max(1)
                    } else {
                        (((h_tri - 1 - r) * 10) / h_tri).max(1)
                    };
                    for x in (cx - half_w - 2)..=(cx + half_w + 2) {
                        let is_border =
                            r == 0 || r == h_tri - 1 || x < cx - half_w || x > cx + half_w;
                        let is_excl =
                            x >= cx - 1 && x <= cx && r >= 4 && r <= h_tri - 3 && r != h_tri - 4;
                        let col = if is_border || is_excl {
                            [20, 20, 20]
                        } else {
                            fill
                        };
                        im.put_pixel(x as u32, y, Rgb(col));
                    }
                }
            };

        // 1) Yellow upward ▲ (!) at (40, 20) + dark pipe 5px to its right
        draw_tri(&mut img, 40, 20, 18, true, [250, 198, 39]);
        for y in 12..50 {
            img.put_pixel(55, y, Rgb([45, 45, 45]));
        }

        // 2) Green upward ▲ (!) inside #DDDDDD box at (110, 20)
        for y in 12..50 {
            for x in 85..140 {
                img.put_pixel(x, y, Rgb([221, 221, 221]));
            }
        }
        draw_tri(&mut img, 110, 20, 18, true, [40, 175, 65]);

        // 3) Teal-green downward ▼ (!) at (170, 20) -> ALSO erased!
        draw_tri(&mut img, 170, 20, 18, false, [0, 171, 171]);

        // 4) Yellow downward ▼ (!) at (220, 20) -> ALSO erased!
        draw_tri(&mut img, 220, 20, 18, false, [250, 198, 39]);

        // 5) Solid yellow rectangle (no `!`) + blue pipe -> preserved
        for y in 75..95 {
            for x in 25..55 {
                img.put_pixel(x, y, Rgb([250, 198, 39]));
            }
        }
        for x in 150..210 {
            img.put_pixel(x, 85, Rgb([20, 90, 210]));
        }

        // 6) Yellow upward ▲ (!) inside Kind::Protect -> preserved
        draw_tri(&mut img, 110, 80, 18, true, [250, 198, 39]);

        let mut page = Page::new(0, "tri".into(), Source::Image("tri.png".into()));
        page.regions.push(crate::model::Region {
            manual: true,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: None,
            independently_confirmed: false,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "PROTECT".into(),
            kind: Kind::Protect,
            rect: BoxN {
                x: 90.0 / 260.0,
                y: 72.0 / 140.0,
                w: 42.0 / 260.0,
                h: 32.0 / 140.0,
            },
        });

        remove_warning_triangles(&mut img, &page);

        // 1) Yellow upward ▲ + outline + `!` erased to #C0C0C0, pipe 5px away intact
        assert_eq!(img.get_pixel(40, 32).0, [192, 192, 192]);
        assert_eq!(img.get_pixel(40, 20).0, [192, 192, 192]);
        assert_eq!(img.get_pixel(55, 30).0, [45, 45, 45]);

        // 2) Green upward ▲ erased to local #DDDDDD
        assert_eq!(img.get_pixel(110, 32).0, [221, 221, 221]);
        assert_eq!(img.get_pixel(110, 20).0, [221, 221, 221]);

        // 3) Teal-green downward ▼ erased to #C0C0C0
        assert_eq!(img.get_pixel(173, 25).0, [192, 192, 192]);
        assert_eq!(img.get_pixel(170, 37).0, [192, 192, 192]);

        // 4) Yellow downward ▼ erased to #C0C0C0
        assert_eq!(img.get_pixel(223, 25).0, [192, 192, 192]);

        // 5) Solid yellow rect & blue pipe intact
        assert_eq!(img.get_pixel(40, 85).0, [250, 198, 39]);
        assert_eq!(img.get_pixel(180, 85).0, [20, 90, 210]);

        // 6) Protected yellow upward ▲ intact
        assert_eq!(img.get_pixel(113, 92).0, [250, 198, 39]);
    }

    #[test]
    fn high_resolution_inverted_triangle_clears_outline_and_aa_but_keeps_field_edges() {
        let mut image = RgbImage::from_pixel(600, 260, Rgb([192; 3]));
        for y in 50..=117 {
            for x in 175..=345 {
                image.put_pixel(
                    x,
                    y,
                    Rgb([if matches!(y, 50 | 117) || matches!(x, 175 | 345) {
                        153
                    } else {
                        221
                    }; 3]),
                );
            }
        }
        for row in 0..48i32 {
            let half = ((48 - row) as f32 * 0.55).ceil() as i32;
            for dx in -half..=half {
                let color = if dx.abs() == half {
                    [215; 3]
                } else if !(3..=44).contains(&row)
                    || dx.abs() > half - 4
                    || (dx.abs() <= 2 && (12..36).contains(&row))
                {
                    [30; 3]
                } else {
                    [0, 171, 171]
                };
                image.put_pixel((220 + dx) as u32, (60 + row) as u32, Rgb(color));
            }
        }
        for y in 78..96 {
            image.put_pixel(300, y, Rgb([45; 3]));
        }
        let mut page = Page::new(0, "triangle".into(), Source::Image("synthetic.png".into()));
        page.regions.push(crate::model::Region {
            text: "FQI-1001".into(),
            kind: Kind::Tag,
            rect: BoxN {
                x: 200. / 600.,
                y: 5. / 260.,
                w: 90. / 600.,
                h: 36. / 260.,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: false,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        });
        remove_warning_triangles(&mut image, &page);
        for y in 60..108 {
            for x in 193..248 {
                assert_eq!(image.get_pixel(x, y).0, [221; 3], "residual at ({x},{y})");
            }
        }
        for x in 175..=345 {
            assert_eq!(image.get_pixel(x, 50).0, [153; 3]);
            assert_eq!(image.get_pixel(x, 117).0, [153; 3]);
        }
        assert_eq!(image.get_pixel(300, 85).0, [45; 3]);
    }

    #[test]
    fn isolated_warning_rim_can_escape_only_an_automatic_tags_broad_ocr_box() {
        let mut source = RgbImage::from_pixel(320, 160, Rgb([192; 3]));
        for y in 40..105 {
            for x in 25..275 {
                source.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        // Real tag typography and a legitimate, disconnected comma remain
        // separate source components, even inside the same broad OCR box.
        for y in 55..=75 {
            for x in 170..180 {
                if !(172..178).contains(&x) || !(57..74).contains(&y) {
                    source.put_pixel(x, y, Rgb([20; 3]));
                }
            }
        }
        source.put_pixel(171, 60, Rgb([20, 90, 210]));
        for y in 72..78 {
            for x in 183..186 {
                source.put_pixel(x, y, Rgb([20; 3]));
            }
        }
        for row in 0..18i32 {
            let half = (row * 10 / 18).max(1);
            let y = (58 + row) as u32;
            for x in [200 - half - 2, 200 + half + 2] {
                source.put_pixel(x as u32, y, Rgb([180; 3]));
            }
            for x in 200 - half - 1..=200 + half + 1 {
                let outline = row == 0 || row == 17 || x < 200 - half || x > 200 + half;
                let mark = (199..=200).contains(&x) && (4..=15).contains(&row) && row != 14;
                source.put_pixel(
                    x as u32,
                    y,
                    Rgb(if outline || mark {
                        [20; 3]
                    } else {
                        [250, 198, 39]
                    }),
                );
            }
        }
        let mut page = Page::new(
            0,
            "tag and separate warning".into(),
            Source::Image("unused.png".into()),
        );
        page.regions.push(crate::model::Region {
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: false,
            text: "BP-UCP-1010,".into(),
            kind: Kind::Tag,
            rect: BoxN {
                x: 50. / 320.,
                y: 53. / 160.,
                w: 141. / 320.,
                h: 27. / 160.,
            },
        });
        let mut cleaned = source.clone();
        remove_warning_triangles(&mut cleaned, &page);
        for (x, y, original) in source.enumerate_pixels() {
            let expected = if (187..214).contains(&x) && (58..76).contains(&y) {
                Rgb([221; 3])
            } else {
                *original
            };
            assert_eq!(
                *cleaned.get_pixel(x, y),
                expected,
                "source component at {x},{y}"
            );
        }
        for keep in [false, true] {
            let mut manual = page.clone();
            manual.regions[0].manual = true;
            if keep {
                manual.regions[0].choose(crate::model::ReviewChoice::Keep);
            }
            let mut result = source.clone();
            remove_warning_triangles(&mut result, &manual);
            let (x0, y0, x1, y1) = manual.regions[0].rect.to_pixel_rect(320, 160);
            for y in y0..y1 {
                for x in x0..x1 {
                    assert_eq!(
                        result.get_pixel(x, y),
                        source.get_pixel(x, y),
                        "manual tag at {x},{y}"
                    );
                }
            }
        }
        // A genuine Tag box containing the warning's center is never released.
        let mut contained = page.clone();
        contained.regions[0].rect.w = 165. / 320.;
        let mut result = source.clone();
        remove_warning_triangles(&mut result, &contained);
        assert_eq!(result, source);
        let mut protected = page.clone();
        let mut guard = page.regions[0].clone();
        guard.kind = Kind::Protect;
        guard.rect = BoxN {
            x: 185. / 320.,
            y: 55. / 160.,
            w: 32. / 320.,
            h: 25. / 160.,
        };
        protected.regions.push(guard);
        let mut result = source.clone();
        remove_warning_triangles(&mut result, &protected);
        assert_eq!(result, source);
        // If a real tag stroke joins the rim, source isolation is insufficient.
        // Keep the complete protected typography and the overlapping rim.
        let mut joined = source.clone();
        for x in 178..191 {
            joined.put_pixel(x, 75, Rgb([20; 3]));
        }
        let original = joined.clone();
        remove_warning_triangles(&mut joined, &page);
        let (x0, y0, x1, y1) = page.regions[0].rect.to_pixel_rect(320, 160);
        for y in y0..y1 {
            for x in x0..x1 {
                assert_eq!(
                    joined.get_pixel(x, y),
                    original.get_pixel(x, y),
                    "joined tag at {x},{y}"
                );
            }
        }
    }

    #[test]
    fn table_headers_inside_the_process_canvas_are_not_station_banners() {
        for factor in [1, 2] {
            let mut image = RgbImage::from_pixel(1000 * factor, 600 * factor, Rgb([192; 3]));
            for y in 0..30 * factor {
                for x in 0..1000 * factor {
                    image.put_pixel(x, y, Rgb([221; 3]));
                }
            }
            for y in 70 * factor..100 * factor {
                for x in 80 * factor..920 * factor {
                    image.put_pixel(x, y, Rgb([221; 3]));
                }
            }
            for x in [80, 290, 500, 710, 920] {
                for y in 70 * factor..550 * factor {
                    image.put_pixel(x * factor, y, Rgb([20; 3]));
                }
            }
            let source = image.clone();
            let qa = run_qa_gate(&image, image.dimensions(), 30 * factor);
            assert!(
                !qa.experion_chrome_detected,
                "process table at factor{factor}"
            );
            assert!(qa.passed);
            assert_eq!(image, source);
        }
    }

    fn full_station_window(factor: u32) -> RgbImage {
        let (w, h) = (2000 * factor, 1000 * factor);
        let mut img = RgbImage::from_pixel(w, h, Rgb([192; 3]));
        for y in 0..180 * factor {
            for x in 0..w {
                img.put_pixel(x, y, Rgb([190; 3]));
            }
        }
        // The menus/tabs precede a separate process banner deeper than 16%.
        for y in 150 * factor..170 * factor {
            for x in 0..w {
                img.put_pixel(x, y, Rgb([205; 3]));
            }
        }
        for y in 180 * factor..216 * factor {
            for x in 0..w {
                img.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        for i in 0..13 {
            if i == 10 {
                continue;
            }
            for x in (1430 + i * 40) * factor..(1442 + i * 40) * factor {
                for y in 188 * factor..203 * factor {
                    img.put_pixel(x, y, Rgb([150, 166, 172]));
                }
            }
        }
        img.put_pixel(1835 * factor, 196 * factor, Rgb([0; 3]));
        img
    }

    #[test]
    fn full_station_window_requires_pagination_before_extending_the_chrome_search() {
        for factor in [1, 2] {
            let mut image = full_station_window(factor);
            assert_eq!(scan_experion_chrome_top(&image, 0, false), 0);
            assert_eq!(detect_experion_chrome_top(&image), 216 * factor as usize);
            image.put_pixel(1835 * factor, 196 * factor, Rgb([221; 3]));
            assert_eq!(
                detect_experion_chrome_top(&image),
                0,
                "A pale process band is insufficient without pagination"
            );
            let image = RgbImage::from_fn(2000 * factor, 1000 * factor, |_, y| {
                Rgb([if (180 * factor..216 * factor).contains(&y) {
                    221
                } else {
                    192
                }; 3])
            });
            assert_eq!(detect_experion_chrome_top(&image), 0);
        }
    }

    #[test]
    fn full_station_preparation_keeps_the_real_title_module_units_and_protected_source() {
        use crate::model::Source;
        let mut image = full_station_window(1);
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(
            &mut image,
            Rgb([0; 3]),
            90,
            8,
            38.,
            &font,
            "Station - Default - Process.htm",
        );
        imageproc::drawing::draw_text_mut(
            &mut image,
            Rgb([0; 3]),
            620,
            182,
            28.,
            &font,
            "PROCESS OVERVIEW",
        );
        imageproc::drawing::draw_text_mut(
            &mut image,
            Rgb([0; 3]),
            1740,
            235,
            16.,
            &font,
            "MODULE 5P",
        );
        imageproc::drawing::draw_text_mut(&mut image, Rgb([0; 3]), 900, 520, 16., &font, "m3/hr");
        for x in 40..1960 {
            image.put_pixel(x, 500, Rgb([70; 3]));
        }
        let mut page = Page::new(
            0,
            "full station".into(),
            Source::Image("fixture.png".into()),
        );
        page.regions = vec![
            navigation_label_for_audit(
                "Station - Default - Process.htm",
                [90, 8, 1000, 45],
                image.dimensions(),
            ),
            navigation_label_for_audit("PROCESS OVERVIEW", [620, 182, 440, 30], image.dimensions()),
            navigation_label_for_audit("MODULE 5P", [1740, 235, 150, 25], image.dimensions()),
        ];
        let dark = |p: [u8; 3]| sat(p) <= 24 && luma(p) < 100;
        let count = (180..216)
            .flat_map(|y| (0..1300).map(move |x| (x, y)))
            .filter(|&(x, y)| dark(image.get_pixel(x, y).0))
            .count();
        assert!(count > 100);
        let (prepared, geometry, title_height) = crate::processing::prepare_canvas(
            &image::DynamicImage::ImageRgb8(image.clone()),
            &page,
            &Settings::default(),
        );
        assert!(geometry.crop.1 >= 180 && geometry.crop.1 < 216);
        assert_eq!(
            prepared
                .pixels()
                .take(prepared.width() as usize * title_height as usize)
                .filter(|p| dark(p.0))
                .count(),
            count,
            "All real title ink remains; the taller Station caption does not"
        );
        assert_eq!(
            title_toolbar::residual_title_toolbar_pixels(&prepared, title_height, &[]),
            0
        );
        for y in 216..geometry.crop.1 + geometry.crop.3 {
            for x in geometry.crop.0..geometry.crop.0 + geometry.crop.2 {
                assert_eq!(
                    prepared.get_pixel(x - geometry.crop.0, y - geometry.crop.1),
                    image.get_pixel(x, y)
                );
            }
        }
        for manual in [false, true] {
            let mut protected = page.clone();
            let mut r = navigation_label_for_audit("keep", [0, 8, 2000, 40], image.dimensions());
            if manual {
                r.manual = true;
                r.remove = false;
            } else {
                r.kind = Kind::Protect;
            }
            protected.regions.push(r);
            let (kept, geometry, _) = crate::processing::prepare_canvas(
                &image::DynamicImage::ImageRgb8(image.clone()),
                &protected,
                &Settings::default(),
            );
            assert_eq!(geometry.crop, (0, 0, 2000, 1000));
            assert_eq!(kept, image);
        }
    }

    #[test]
    fn preparation_keeps_first_process_headers_and_units_without_preserving_document_chrome() {
        let mut source = full_station_window(1);
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        let mut page = Page::new(
            0,
            "process headers".into(),
            crate::model::Source::Image("unused".into()),
        );
        for (text, x, y, width, size, kind) in [
            ("DRAWING-01", 90, 8, 300, 30., Kind::Tag),
            ("PROCESS OVERVIEW", 620, 182, 440, 28., Kind::Label),
            ("ALARM PANEL A", 100, 235, 330, 20., Kind::Label),
            ("ALARM PANEL B", 560, 235, 330, 20., Kind::Label),
            ("ALARM PANEL C", 1020, 235, 330, 20., Kind::Label),
            ("ALARM PANEL D", 1480, 235, 330, 20., Kind::Label),
            // The same lexical identifier is process content here. Source
            // geometry/role, not a global document-name rule, decides the crop.
            ("DRAWING-01", 200, 340, 300, 22., Kind::Tag),
            ("m3/hr", 530, 340, 100, 22., Kind::Unit),
        ] {
            imageproc::drawing::draw_text_mut(&mut source, Rgb([0; 3]), x, y, size, &font, text);
            let mut region = navigation_label_for_audit(
                text,
                [x as u32, y as u32, width, size as u32 + 4],
                source.dimensions(),
            );
            region.kind = kind;
            page.regions.push(region);
        }
        for x in 40..1960 {
            source.put_pixel(x, 310, Rgb([70; 3]));
        }
        let original = image::DynamicImage::ImageRgb8(source.clone());
        let (prepared, geometry, _) =
            crate::processing::prepare_canvas(&original, &page, &Settings::default());
        assert!(geometry.crop.1 >= 180 && geometry.crop.1 < 216);
        assert!(!geometry.damaged_title);
        for y in 216..geometry.crop.1 + geometry.crop.3 {
            for x in geometry.crop.0..geometry.crop.0 + geometry.crop.2 {
                assert_eq!(
                    prepared.get_pixel(x - geometry.crop.0, y - geometry.crop.1),
                    source.get_pixel(x, y),
                    "Process source changed at{x},{y}"
                );
            }
        }
        for manual in [false, true] {
            let mut protected = page.clone();
            let guard = &mut protected.regions[0];
            guard.remove = false;
            if manual {
                guard.manual = true;
                guard.review_choice = Some(crate::model::ReviewChoice::Keep);
            } else {
                guard.kind = Kind::Protect;
            }
            let (image, geometry, _) =
                crate::processing::prepare_canvas(&original, &protected, &Settings::default());
            assert_eq!(geometry.crop, (0, 0, source.width(), source.height()));
            assert_eq!(
                image, source,
                "An explicit source decision takes precedence over Station trim"
            );
        }
    }

    #[test]
    #[ignore = "requires the private native inspection corpus and HMI_STATION_CASES"]
    fn local_station_chrome_preserves_native_title_and_process_pixels() {
        use crate::model::Source;
        let root = std::path::PathBuf::from(
            std::env::var_os("HMI_STATION_QA_ROOT").expect("Set HMI_STATION_QA_ROOT"),
        );
        let cases =
            std::env::var("HMI_STATION_CASES").expect("Set comma-separated HMI_STATION_CASES");
        for key in cases.split(',') {
            let folder = root.join(key);
            let mut session: crate::session::Session = serde_json::from_reader(
                std::fs::File::open(folder.join("review-session.pivision")).unwrap(),
            )
            .unwrap();
            let mut page = session.pages.remove(0);
            let source_crop = page.crop;
            page.regions = page
                .regions
                .into_iter()
                .filter_map(|mut r| {
                    r.rect = r.rect.clipped_local(source_crop)?;
                    Some(r)
                })
                .collect();
            page.crop = BoxN::default();
            page.source = Source::Image(folder.join("original-crop.png"));
            let image = image::open(page.source.path()).unwrap().to_rgb8();
            let canvas = detect_experion_chrome_top(&image) as u32;
            assert!(canvas > 0, "Station process canvas not found in {key}");
            let nav = navigation(&image, canvas).expect("Complete Station navigation");
            let dark = |p: [u8; 3]| sat(p) <= 24 && luma(p) < 100;
            let mut title_ink = 0;
            for y in nav.top..nav.bottom {
                for x in 0..image.width() * 2 / 3 {
                    title_ink += usize::from(dark(image.get_pixel(x, y).0));
                }
            }
            let (prepared, geometry, title_height) = crate::processing::prepare_canvas(
                &image::DynamicImage::ImageRgb8(image.clone()),
                &page,
                &Settings::default(),
            );
            assert!(geometry.crop.1 >= nav.top && geometry.crop.1 < canvas);
            let remaining_ink = prepared
                .pixels()
                .take(prepared.width() as usize * title_height as usize)
                .filter(|p| dark(p.0))
                .count();
            assert_eq!(remaining_ink, title_ink, "Real title ink: {key}");
            assert_eq!(
                title_toolbar::residual_title_toolbar_pixels(&prepared, title_height, &[]),
                0,
                "Toolbar: {key}"
            );
            let mut changed = 0;
            for y in canvas..geometry.crop.1 + geometry.crop.3 {
                for x in geometry.crop.0..geometry.crop.0 + geometry.crop.2 {
                    let before = image.get_pixel(x, y).0;
                    let after = prepared
                        .get_pixel(x - geometry.crop.0, y - geometry.crop.1)
                        .0;
                    if before != after {
                        assert!(
                            before[0] < 90 && before[1] > 100 && before[2] > 100,
                            "Process pixel changed in {key} at({x},{y}):{before:?}->{after:?}"
                        );
                        changed += 1;
                    }
                }
            }
            eprintln!("{key}: source {:?}, crop {:?}, title {title_ink}/{remaining_ink}, {changed} peripheral cyan pixels neutralized",image.dimensions(),geometry.crop);
        }
    }

    #[test]
    fn toolbar_glyphs_may_interrupt_a_small_part_of_a_proved_header_edge() {
        let mut image = RgbImage::from_pixel(1000, 600, Rgb([192; 3]));
        for y in 40..75 {
            for x in 0..1000 {
                image.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        // Neither uninterrupted fragment is tall enough on its own. The
        // source still proves one full-width band around these toolbar glyphs.
        for y in 54..61 {
            for x in 960..1000 {
                image.put_pixel(x, y, Rgb([160, 180, 210]));
            }
        }
        assert_eq!(detect_experion_chrome_top(&image), 75);
        assert!(!run_qa_gate(&image, image.dimensions(), 0).passed);
    }

    #[test]
    fn station_canvas_and_header_ignore_the_majority_panel_surface() {
        let mut image = RgbImage::from_pixel(1000, 600, Rgb([192; 3]));
        for y in 100..590 {
            for x in 25..975 {
                image.put_pixel(x, y, Rgb([210; 3]));
            }
        }
        for y in 0..60 {
            for x in 0..1000 {
                image.put_pixel(x, y, Rgb([if y < 24 { 210 } else { 221 }; 3]));
            }
        }
        assert_eq!(crate::pixel_ops::dominant(&image), [210; 3]);
        assert_eq!(station_canvas(&image), [192; 3]);
        assert_eq!(detect_experion_chrome_top(&image), 60);
        assert!(!run_qa_gate(&image, image.dimensions(), 0).passed);
    }

    #[test]
    fn selector_cleanup_uses_its_actual_canvas_beside_a_large_pale_panel() {
        let size = (1000, 500);
        let mut source = RgbImage::from_pixel(size.0, size.1, Rgb([192; 3]));
        for y in 100..495 {
            for x in 20..980 {
                source.put_pixel(x, y, Rgb([210; 3]));
            }
        }
        for left in [820, 900] {
            for y in 60..86 {
                for x in left..left + 70 {
                    let border = x == left || x == left + 69 || y == 60 || y == 85;
                    source.put_pixel(x, y, Rgb([if border { 60 } else { 128 }; 3]));
                }
            }
        }
        let mut page = Page::new(0, "panel".into(), Source::Image("unused.png".into()));
        page.regions = vec![
            navigation_label_for_audit("AREA", [825, 64, 60, 18], size),
            navigation_label_for_audit("SITE", [905, 64, 60, 18], size),
            navigation_label_for_audit("CTRL:", [760, 64, 50, 18], size),
        ];
        assert_eq!(crate::pixel_ops::dominant(&source), [210; 3]);
        let mut cleaned = source.clone();
        clean_experion_top_right_controls(&mut cleaned, &page, &[]);
        for (x, y, before) in source.enumerate_pixels() {
            let button =
                (60..86).contains(&y) && ((820..890).contains(&x) || (900..970).contains(&x));
            assert_eq!(
                cleaned.get_pixel(x, y).0,
                if button { [192; 3] } else { before.0 }
            );
        }
    }

    #[test]
    fn station_bounds_strip_navigation_and_residual_edges() {
        let mut img = RgbImage::from_pixel(400, 300, Rgb([192, 192, 192]));
        // Experion top tabs/header rows y=0..18 + light title banner y=18..42 + #C0C0C0 body y>=42
        for y in 0..18 {
            for x in 0..400 {
                img.put_pixel(x, y, Rgb([210, 210, 210]));
            }
        }
        for y in 18..42 {
            for x in 0..400 {
                img.put_pixel(x, y, Rgb([221, 221, 221]));
            }
        }
        // Residual 2px white bottom edge + 1px black right edge
        for y in 298..300 {
            for x in 0..400 {
                img.put_pixel(x, y, Rgb([255, 255, 255]));
            }
        }
        for y in 0..300 {
            img.put_pixel(399, y, Rgb([0, 0, 0]));
        }

        let (x, y, w, h) = station_chrome_bounds(&img);
        let trimmed = image::imageops::crop_imm(&img, x, y, w, h).to_image();
        assert_eq!(trimmed.dimensions(), (399, 256));
        assert_eq!(trimmed.get_pixel(10, 0).0, [192, 192, 192]);
        assert_eq!(trimmed.get_pixel(398, 255).0, [192, 192, 192]);
    }

    #[test]
    fn gauge_cap_tone_separates_darker_level_fills_without_assuming_symmetric_caps() {
        for factor in [1u32, 2] {
            for inverted in [false, true] {
                for (wall, fill) in [(45u8, 40u8), (80, 20)] {
                    for (top_cap, bottom_cap) in [(1, 3), (3, 1), (2, 2)] {
                        for touches_top in [false, true] {
                            let native =
                                |value: u8| Rgb([if inverted { 255 - value } else { value }; 3]);
                            let mut image =
                                RgbImage::from_pixel(360 * factor, 260 * factor, native(210));
                            let left = 90 * factor;
                            let right = 114 * factor;
                            let top = 55 * factor;
                            let bottom = 215 * factor;
                            let inside = |x, y| {
                                (left + 3 * factor..right - 3 * factor).contains(&x)
                                    && (top + top_cap * factor..bottom - bottom_cap * factor)
                                        .contains(&y)
                            };
                            let bar = |x, y| {
                                inside(x, y)
                                    && if touches_top {
                                        y < 135 * factor
                                    } else {
                                        y >= 135 * factor
                                    }
                            };
                            for y in top..bottom {
                                for x in left..right {
                                    image.put_pixel(
                                        x,
                                        y,
                                        native(if !inside(x, y) {
                                            wall
                                        } else if bar(x, y) {
                                            fill
                                        } else {
                                            221
                                        }),
                                    );
                                }
                            }
                            let original = image.clone();
                            let mut page = Page::new(
                                0,
                                "darker gauge fill".into(),
                                Source::Image("unused.png".into()),
                            );
                            page.regions.push(crate::model::Region {
                                uid: crate::model::new_region_id(),
                                removal_requested: false,
                                review_choice: None,
                                manual: false,
                                remove: false,
                                numeric_only: false,
                                number_bbox: None,
                                confidence: Some(0.99),
                                independently_confirmed: false,
                                text: "VES-1001".into(),
                                kind: Kind::Tag,
                                rect: BoxN {
                                    x: 155. / 360.,
                                    y: 120. / 260.,
                                    w: 65. / 360.,
                                    h: 14. / 260.,
                                },
                            });
                            clean_vessel_level_gauges(&mut image, &page);
                            for (x, y, before) in original.enumerate_pixels() {
                                let expected = if inverted && inside(x, y) {
                                    Rgb([192; 3])
                                } else if bar(x, y) {
                                    native(221)
                                } else {
                                    *before
                                };
                                assert_eq!(*image.get_pixel(x, y), expected,
                                    "scale={factor}, dark={inverted}, wall={wall}, fill={fill}, caps={top_cap}/{bottom_cap}, top={touches_top}, at {x},{y}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn clean_vessel_level_gauges_erases_pointer_and_dark_fill_preserving_walls() {
        let mut img = RgbImage::from_pixel(160, 180, Rgb([210, 210, 210]));
        // Gauge 1: bright top + dark bottom fill, x=70..=82, y=30..=120
        for y in 30..=120 {
            for x in 70..=82 {
                let is_wall = x <= 71 || x >= 81 || y <= 31 || y >= 119;
                let col = if is_wall {
                    [45, 45, 45]
                } else if y >= 102 {
                    [40, 40, 40] // dynamic dark fill at bottom
                } else {
                    [221, 221, 221]
                };
                img.put_pixel(x, y, Rgb(col));
            }
        }
        // Static 1px tick mark at y=60
        for x in 63..70 {
            img.put_pixel(x, 60, Rgb([45, 45, 45]));
        }
        // Dynamic black pointer `▸` at y=104..=114, x=59..69
        for y in 110..=120 {
            for x in 59..70 {
                img.put_pixel(x, y, Rgb([20, 20, 20]));
            }
        }
        // Two-pixel antialiasing fringe must not remain as a blurred pointer ghost.
        for x in 59..70 {
            img.put_pixel(x, 121, Rgb([150; 3]));
            img.put_pixel(x, 122, Rgb([180; 3]));
        }
        // Gauge 2: mostly filled (only 32px bright top out of 120px tall), x=115..=125, y=20..=140
        for y in 20..=140 {
            for x in 115..=125 {
                let is_wall = x == 115 || x == 125 || y == 20 || y == 140;
                let col = if is_wall {
                    [45, 45, 45]
                } else if y >= 53 {
                    [135, 135, 135]
                } else {
                    [221, 221, 221]
                };
                img.put_pixel(x, y, Rgb(col));
            }
        }

        // Static signal segment inside the pointer search strip, detached from the gauge wall.
        for y in 74..90 {
            for x in 53..57 {
                img.put_pixel(x, y, Rgb([45; 3]));
            }
        }
        // A clipped vessel curve at the left edge of that strip is not a pointer.
        for y in 74..89 {
            for x in 65..70 {
                img.put_pixel(x, y, Rgb([45; 3]));
            }
        }
        // A vessel wall crosses the top of the dynamic pointer.
        for x in 30..110 {
            img.put_pixel(x, 110, Rgb([45; 3]));
        }
        for y in 34..47 {
            for x in 52..55 {
                img.put_pixel(x, y, Rgb([45; 3]));
            }
        }
        for x in 52..61 {
            img.put_pixel(x, 46, Rgb([45; 3]));
        }
        let mut page = Page::new(0, "vessel".into(), Source::Image("vessel.png".into()));
        page.regions.push(crate::model::Region {
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(1.),
            independently_confirmed: false,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "LT-201".into(),
            kind: Kind::Tag,
            rect: BoxN {
                x: 0.,
                y: 0.,
                w: 14. / 160.,
                h: 14. / 180.,
            },
        });
        let original = img.clone();
        clean_vessel_level_gauges(&mut img, &page);

        assert_eq!(
            img.get_pixel(54, 80).0,
            [45; 3],
            "Static signal line erased"
        );
        assert_eq!(
            img.get_pixel(55, 46).0,
            [45; 3],
            "Static vessel curve erased"
        );
        assert_eq!(
            img.get_pixel(67, 80).0,
            [45; 3],
            "Signal beside gauge wall erased"
        );
        assert_eq!(
            img.get_pixel(54, 110).0,
            [45; 3],
            "Vessel wall crossing pointer erased"
        );
        assert_eq!(img.get_pixel(63, 116).0, [210, 210, 210]);
        assert_eq!(
            img.get_pixel(63, 122).0,
            [210; 3],
            "Blurred pointer fringe remains"
        );
        assert_eq!(img.get_pixel(76, 108).0, [221, 221, 221]);
        assert_eq!(img.get_pixel(70, 70).0, [45, 45, 45]);
        assert_eq!(img.get_pixel(65, 60).0, [45, 45, 45]);
        assert_eq!(img.get_pixel(120, 100).0, [221, 221, 221]);
        assert_eq!(img.get_pixel(115, 100).0, [45, 45, 45]);
        for (factor, dark) in [(1, true), (2, false), (2, true)] {
            let mut variant = image::imageops::resize(
                &original,
                160 * factor,
                180 * factor,
                image::imageops::FilterType::Nearest,
            );
            if dark {
                for pixel in variant.pixels_mut() {
                    pixel.0 = pixel.0.map(|value| 255 - value);
                }
            }
            clean_vessel_level_gauges(&mut variant, &page);
            for (x, y) in [
                (54, 80),
                (55, 46),
                (67, 80),
                (54, 110),
                (63, 116),
                (63, 122),
                (76, 108),
                (70, 70),
                (65, 60),
                (120, 100),
                (115, 100),
            ] {
                let expected = img
                    .get_pixel(x, y)
                    .0
                    .map(|value| if dark { 255 - value } else { value });
                let expected = if dark && matches!((x, y), (76, 108) | (120, 100)) {
                    [192; 3]
                } else {
                    expected
                };
                assert_eq!(
                    variant
                        .get_pixel(x * factor + factor / 2, y * factor + factor / 2)
                        .0,
                    expected,
                    "scale={factor} dark={dark} at {x},{y}"
                );
            }
        }
    }

    #[test]
    fn magenta_count_excludes_title_semantic_protection_and_canvas() {
        let mut image = RgbImage::from_pixel(100, 100, Rgb([192; 3]));
        for (x, y) in [(10, 5), (20, 20), (30, 30), (40, 40)] {
            image.put_pixel(x, y, Rgb([240, 0, 240]));
        }
        image.put_pixel(50, 50, Rgb([160, 20, 160]));
        let mut mask = image::GrayImage::new(100, 100);
        mask.put_pixel(20, 20, image::Luma([255]));
        let protected = [BoxN {
            x: 0.25,
            y: 0.25,
            w: 0.1,
            h: 0.1,
        }];
        let qa = run_qa_gate_with_mask(
            &image,
            &protected,
            image.dimensions(),
            10,
            Some(&mask),
            Some([160, 20, 160]),
        );
        assert_eq!(qa.magenta_pixels, 1);
        assert_eq!(qa.red_pixels + qa.yellow_pixels + qa.cyan_pixels, 0);
    }

    #[test]
    fn run_qa_gate_reports_pass_and_failure_reasons() {
        let mut clean_img = RgbImage::from_pixel(3072, 1806, Rgb([192, 192, 192]));
        let pass = run_qa_gate(&clean_img, (3072, 1806), 0);
        assert!(
            pass.passed,
            "expected clean image to pass: {:?}",
            pass.reasons
        );

        for y in 10..20 {
            for x in 10..20 {
                clean_img.put_pixel(x, y, Rgb([220, 30, 30]));
            }
        }
        let fail = run_qa_gate(&clean_img, (1920, 1080), 0);
        assert!(!fail.passed);
        assert!(fail.red_pixels >= 100);
        assert!(fail.reasons.len() >= 2);
    }

    #[test]
    fn clean_experion_top_right_controls_removes_show_status_and_ctrl_local_preserving_module_label(
    ) {
        let mut img = RgbImage::from_pixel(500, 300, Rgb([192, 192, 192]));
        // Draw active dark-gray `SHOW STATUS` button at x=410..480, y=52..74 with bevel border
        for y in 52..=74 {
            for x in 410..=480 {
                let is_border = y == 52 || y == 74 || x == 410 || x == 480;
                img.put_pixel(
                    x,
                    y,
                    Rgb(if is_border {
                        [30, 30, 30]
                    } else {
                        [110, 110, 110]
                    }),
                );
            }
        }
        // Draw `CTRL : LOCAL | REMOTE` selector at x=380..480, y=14..34 above `MODULE 4P` at y=40..50
        for y in 14..=34 {
            for x in 380..=480 {
                let is_local = (418..=450).contains(&x);
                img.put_pixel(
                    x,
                    y,
                    Rgb(if is_local {
                        [95, 95, 95]
                    } else {
                        [210, 210, 210]
                    }),
                );
            }
        }
        for y in 40..=48 {
            for x in 420..478 {
                img.put_pixel(x, y, Rgb([70, 70, 70]));
            }
        }

        let mut page = Page::new(0, "ctrl".into(), Source::Image("ctrl.png".into()));
        page.regions = vec![
            crate::model::Region {
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.99),
                independently_confirmed: false,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                text: "CTRL:LOCAL".into(),
                kind: Kind::Label,
                rect: BoxN {
                    x: 382.0 / 500.0,
                    y: 15.0 / 300.0,
                    w: 68.0 / 500.0,
                    h: 18.0 / 300.0,
                },
            },
            crate::model::Region {
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.99),
                independently_confirmed: false,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                text: "REMOTE".into(),
                kind: Kind::Label,
                rect: BoxN {
                    x: 452.0 / 500.0,
                    y: 15.0 / 300.0,
                    w: 26.0 / 500.0,
                    h: 18.0 / 300.0,
                },
            },
            crate::model::Region {
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.98),
                independently_confirmed: false,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                text: "MODULE 4P".into(),
                kind: Kind::Label,
                rect: BoxN {
                    x: 420.0 / 500.0,
                    y: 40.0 / 300.0,
                    w: 58.0 / 500.0,
                    h: 8.0 / 300.0,
                },
            },
            crate::model::Region {
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.99),
                independently_confirmed: false,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                text: "SHOW STATUS".into(),
                kind: Kind::Label,
                rect: BoxN {
                    x: 412.0 / 500.0,
                    y: 54.0 / 300.0,
                    w: 66.0 / 500.0,
                    h: 18.0 / 300.0,
                },
            },
        ];

        clean_experion_top_right_controls(
            &mut img,
            &page,
            &crate::model::Settings::default().interactive_controls,
        );

        assert_eq!(img.get_pixel(445, 63).0, [192, 192, 192]);
        assert_eq!(img.get_pixel(434, 24).0, [192, 192, 192]);
        assert_eq!(img.get_pixel(465, 24).0, [192, 192, 192]);
        // Static MODULE 4P label preserved!
        assert_eq!(img.get_pixel(445, 44).0, [70, 70, 70]);
    }

    #[test]
    fn protect_regions_shield_monochrome_alerts_and_qa_gate() {
        let mut page = Page::new(
            0,
            "prot".into(),
            crate::model::Source::Image("p.png".into()),
        );
        page.regions.push(crate::model::Region {
            manual: true,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: None,
            independently_confirmed: false,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "KEEP".into(),
            kind: Kind::Protect,
            rect: BoxN {
                x: 0.2,
                y: 0.2,
                w: 0.2,
                h: 0.2,
            },
        });
        let mut img = RgbImage::from_pixel(100, 100, Rgb([192, 192, 192]));
        // Bright red pixel strictly inside Protect region
        img.put_pixel(30, 30, Rgb([230, 20, 20]));
        // Saturated blue pixel strictly inside Protect region
        img.put_pixel(25, 25, Rgb([20, 70, 220]));
        let mut mono = img.clone();
        apply_experion_monochrome(&mut mono, &page, &Settings::default());
        assert_eq!(mono.get_pixel(30, 30).0, [230, 20, 20]);
        assert_eq!(mono.get_pixel(25, 25).0, [20, 70, 220]);

        let qa = run_qa_gate_for_page(&img, &page, (100, 100), 0);
        assert!(
            qa.passed,
            "Protected saturated pixels must not fail QA gate: {:?}",
            qa.reasons
        );
    }
}
