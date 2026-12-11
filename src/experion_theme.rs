use crate::{
    model::{BoxN, Kind, Page, Settings},
    processing::{luma, median_rgb_of, px_sat as sat},
};
use image::{Rgb, RgbImage};
use std::collections::VecDeque;

fn is_red_alert(p: [u8; 3]) -> bool {
    p[0] >= 150 && p[0] > p[1].saturating_add(55) && p[0] > p[2].saturating_add(55)
}

fn collect_protect_boxes(page: &Page) -> Vec<BoxN> {
    page.regions
        .iter()
        .filter(|r| r.kind == Kind::Protect)
        .map(|r| r.rect.local(page.crop))
        .collect()
}

fn is_protected_pixel(x: usize, y: usize, w: usize, h: usize, protected_boxes: &[BoxN]) -> bool {
    let nx = (x as f32 + 0.5) / w as f32;
    let ny = (y as f32 + 0.5) / h as f32;
    protected_boxes.iter().any(|b| b.contains(nx, ny))
}

fn sample_ring_bg(img: &RgbImage, x0: usize, y0: usize, x1: usize, y1: usize) -> [u8; 3] {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let rx0 = x0.saturating_sub(4);
    let ry0 = y0.saturating_sub(4);
    let rx1 = (x1 + 4).min(w);
    let ry1 = (y1 + 4).min(h);
    let mut samples = Vec::new();
    for y in ry0..ry1 {
        for x in rx0..rx1 {
            if x >= x0 && x < x1 && y >= y0 && y < y1 {
                continue;
            }
            let p = img.get_pixel(x as u32, y as u32).0;
            if sat(p) <= 22 && luma(p) >= 120 {
                samples.push(p);
            }
        }
    }
    median_rgb_of(&samples, [192, 192, 192])
}

/// Remove solid red active alarm squares / fault badges (`R [U][T]`, `E [E][E]`)
/// and colored/dark interior fills inside tall narrow tank/tower level bars.
pub fn remove_alerts_and_level_fills(img: &mut RgbImage, page: &Page, _settings: &Settings) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 32 || h < 32 {
        return;
    }
    let protected: Vec<BoxN> = page
        .regions
        .iter()
        .filter(|r| matches!(r.kind, Kind::Tag | Kind::Protect))
        .map(|r| r.rect.local(page.crop))
        .collect();

    // Also avoid erasing static `PSD` / `HIPPS` red shutdown badges labeled in OCR.
    let psd_boxes: Vec<BoxN> = page
        .regions
        .iter()
        .filter(|r| {
            let up = r.text.trim().to_ascii_uppercase();
            up == "PSD" || up.contains("PSD") || up == "HIPPS"
        })
        .map(|r| r.rect.local(page.crop))
        .collect();

    // 1) Red alarm squares & small fault badges
    let mut visited = vec![false; w * h];
    let mut q = VecDeque::new();
    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            if visited[idx] {
                continue;
            }
            let p = img.get_pixel(x as u32, y as u32).0;
            if !is_red_alert(p) {
                continue;
            }
            visited[idx] = true;
            q.push_back((x, y));
            let mut pts = Vec::new();
            let (mut x0, mut x1, mut y0, mut y1) = (x, x, y, y);
            while let Some((cx, cy)) = q.pop_front() {
                pts.push((cx, cy));
                x0 = x0.min(cx);
                x1 = x1.max(cx);
                y0 = y0.min(cy);
                y1 = y1.max(cy);
                for (dx, dy) in [(-1i32, 0), (1, 0), (0, -1), (0, 1)] {
                    let nx = cx as i32 + dx;
                    let ny = cy as i32 + dy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                        let nidx = ny as usize * w + nx as usize;
                        if !visited[nidx] && is_red_alert(img.get_pixel(nx as u32, ny as u32).0) {
                            visited[nidx] = true;
                            q.push_back((nx as usize, ny as usize));
                        }
                    }
                }
            }
            let cw = x1 - x0 + 1;
            let ch = y1 - y0 + 1;
            let fill = pts.len() as f32 / (cw * ch).max(1) as f32;
            // Small compact alarm squares/badges (~6..44 px) not tagged as PSD/Protect
            if (5..=48).contains(&cw)
                && (5..=42).contains(&ch)
                && fill >= 0.45
                && !is_protected_pixel((x0 + x1) / 2, (y0 + y1) / 2, w, h, &protected)
                && !is_protected_pixel((x0 + x1) / 2, (y0 + y1) / 2, w, h, &psd_boxes)
            {
                let bg = sample_ring_bg(img, x0, y0, x1 + 1, y1 + 1);
                let px0 = x0.saturating_sub(1);
                let py0 = y0.saturating_sub(1);
                let px1 = (x1 + 2).min(w);
                let py1 = (y1 + 2).min(h);
                for yy in py0..py1 {
                    for xx in px0..px1 {
                        if is_protected_pixel(xx, yy, w, h, &protected)
                            || is_protected_pixel(xx, yy, w, h, &psd_boxes)
                        {
                            continue;
                        }
                        let px = img.get_pixel(xx as u32, yy as u32).0;
                        if is_red_alert(px) || sat(px) >= 40 || luma(px) > 225 {
                            img.put_pixel(xx as u32, yy as u32, Rgb(bg));
                        }
                    }
                }
            }
        }
    }

    // 2) Vertical narrow tank/tower level bars: tall dark/colored bars inside bounded columns.
    // Scan dark or saturated tall runs in vertical columns of bounded width 4..26 px.
    let is_bar_frame = |p: [u8; 3]| luma(p) <= 135 || (sat(p) >= 35 && luma(p) < 200);
    let mut dark_col_runs: Vec<(usize, usize, usize)> = Vec::new();
    for x in 1..w.saturating_sub(1) {
        let mut y = 0usize;
        while y < h {
            if is_bar_frame(img.get_pixel(x as u32, y as u32).0) {
                let start = y;
                while y < h && is_bar_frame(img.get_pixel(x as u32, y as u32).0) {
                    y += 1;
                }
                if y - start >= 45 && y - start <= (h * 45 / 100) {
                    dark_col_runs.push((x, start, y));
                }
            } else {
                y += 1;
            }
        }
    }
    for (i, &(lx, ly0, ly1)) in dark_col_runs.iter().enumerate() {
        for &(rx, ry0, ry1) in dark_col_runs.iter().skip(i + 1) {
            if rx <= lx + 4 {
                continue;
            }
            if rx - lx > 26 {
                break;
            }
            if ly0.abs_diff(ry0) <= 2 && ly1.abs_diff(ry1) <= 2 {
                let y0 = ly0.max(ry0) + 2;
                let y1 = ly1.min(ry1).saturating_sub(1);
                if y1 <= y0 + 25 {
                    continue;
                }
                if is_protected_pixel((lx + rx) / 2, (y0 + y1) / 2, w, h, &protected) {
                    continue;
                }
                // Check interior has a solid colored/dark fill bottom portion contrasting with top empty portion
                let mut fill_px = 0usize;
                let mut total_px = 0usize;
                for yy in y0..y1 {
                    for xx in (lx + 2)..rx.saturating_sub(1) {
                        total_px += 1;
                        let p = img.get_pixel(xx as u32, yy as u32).0;
                        if luma(p) < 155 || sat(p) >= 35 {
                            fill_px += 1;
                        }
                    }
                }
                if total_px > 0 && fill_px * 10 >= total_px && fill_px * 10 <= total_px * 9 {
                    let fill_rgb = [221, 221, 221];
                    for yy in y0..y1 {
                        for xx in (lx + 2)..rx.saturating_sub(1) {
                            if is_protected_pixel(xx, yy, w, h, &protected) {
                                continue;
                            }
                            let p = img.get_pixel(xx as u32, yy as u32).0;
                            if luma(p) < 165 || sat(p) >= 35 {
                                img.put_pixel(xx as u32, yy as u32, Rgb(fill_rgb));
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Remove outer background leakage and title-bar close `[X]` / icon on framed pop-up windows.
pub fn clean_popup_chrome(img: &mut RgbImage, page: &Page) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 80 || h < 80 {
        return;
    }
    let protect_boxes = collect_protect_boxes(page);
    // Check if image looks like a framed dialog (title bar band ~18..46 px at top with `[X]` button near top-right).
    let mut title_h = 0usize;
    let mid_x0 = w / 4;
    let mid_x1 = (w * 3) / 4;
    let mut row_luma = vec![0u32; 56.min(h / 4)];
    for (y, slot) in row_luma.iter_mut().enumerate() {
        let sum: u32 = (mid_x0..mid_x1)
            .map(|x| luma(img.get_pixel(x as u32, y as u32).0) as u32)
            .sum();
        *slot = sum / (mid_x1 - mid_x0).max(1) as u32;
    }
    // Detect transition from darker/blue title bar (<155) across a coherent multi-row band to lighter body (>=175).
    let first_dark = row_luma.first().copied().unwrap_or(200) < 155;
    if first_dark {
        for (y, &lum) in row_luma.iter().enumerate().skip(14) {
            if lum >= 175 {
                let dark_rows = row_luma[..y].iter().filter(|&&l| l < 160).count();
                if dark_rows * 100 >= y * 70 {
                    title_h = y;
                }
                break;
            }
        }
    }
    if (16..=48).contains(&title_h) {
        // Sample clean title-bar middle fill color using median across rows/cols so text glyphs never poison it.
        let mut samples = Vec::new();
        for y in 2..title_h.saturating_sub(2) {
            let mut x = w / 3;
            while x < (w * 2) / 3 {
                let p = img.get_pixel(x as u32, y as u32).0;
                if luma(p) < 170 {
                    samples.push(p);
                }
                x += 3;
            }
        }
        let fill_rgb = median_rgb_of(
            &samples,
            img.get_pixel((w / 2) as u32, (title_h / 2) as u32).0,
        );
        let x_left_end = (title_h + 6).min(w / 6);
        let x_right_start = w.saturating_sub(title_h + 10).max((w * 5) / 6);
        for y in 2..title_h.saturating_sub(2) {
            for x in 2..x_left_end {
                if !is_protected_pixel(x, y, w, h, &protect_boxes) {
                    img.put_pixel(x as u32, y as u32, Rgb(fill_rgb));
                }
            }
            for x in x_right_start..w.saturating_sub(2) {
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
        lum <= 105 || (s >= 38 && lum <= 145)
    };

    let max_trim_top = (h * 14 / 100).max(20);
    let mut y0 = 0usize;
    if is_dark_banner(0) {
        while y0 < max_trim_top && is_dark_banner(y0) {
            y0 += 1;
        }
        if y0 < (h * 3 / 100).max(12) {
            y0 = 0;
        }
    }

    let min_trim_bot = h.saturating_sub((h * 12 / 100).max(16));
    let mut y1 = h;
    if is_dark_banner(h - 1) {
        while y1 > min_trim_bot && is_dark_banner(y1 - 1) {
            y1 -= 1;
        }
        if h - y1 < (h * 3 / 100).max(12) {
            y1 = h;
        }
    }

    if y0 == 0 && y1 == h {
        return (0, img.height());
    }
    (y0 as u32, y1.max(y0 + 1) as u32)
}

/// Detect the Y row where Experion Station top chrome (tabs, title banner, toolbar, pagination
/// `<< < 1 > >>`) transitions into the uniform gray `#C0C0C0` process canvas (`>80%` pixels within
/// `±3` of `RGB(192,192,192)` immediately after the title banner). Returns `0` when absent.
pub fn detect_experion_chrome_top(img: &RgbImage) -> usize {
    detect_experion_chrome_top_from(img, 0)
}

fn detect_experion_chrome_top_from(img: &RgbImage, y_offset: usize) -> usize {
    let w = img.width() as usize;
    let h = (img.height() as usize).saturating_sub(y_offset);
    if w < 200 || h < 200 {
        return 0;
    }
    let scan_h = (h * 16 / 100).min(h);
    let step_x = (w / 320).max(1);
    let mut c0_frac = vec![0.0_f32; scan_h];
    let mut banner_frac = vec![0.0_f32; scan_h];

    for y in 0..scan_h {
        let mut total = 0usize;
        let mut c0 = 0usize;
        let mut ban = 0usize;
        let mut x = 0usize;
        while x < w {
            let p = img.get_pixel(x as u32, (y_offset + y) as u32).0;
            total += 1;
            if p[0].abs_diff(192) <= 3 && p[1].abs_diff(192) <= 3 && p[2].abs_diff(192) <= 3 {
                c0 += 1;
            }
            let lum = luma(p);
            if sat(p) <= 12 && (204..=240).contains(&lum) {
                ban += 1;
            }
            x += step_x;
        }
        let denom = total.max(1) as f32;
        c0_frac[y] = c0 as f32 / denom;
        banner_frac[y] = ban as f32 / denom;
    }

    let min_banner_h = (h * 22 / 1000).max(16);
    let start_lo = h * 2 / 100;
    let start_hi = (h * 13 / 100).min(scan_h);
    let mut y = start_lo;
    while y < start_hi {
        if banner_frac[y] >= 0.55 && c0_frac[y] < 0.80 {
            let b_start = y;
            while y < scan_h && banner_frac[y] >= 0.45 && c0_frac[y] < 0.80 {
                y += 1;
            }
            if y - b_start >= min_banner_h {
                for cand_y in y..scan_h {
                    if c0_frac[cand_y] >= 0.80 {
                        let check_end = (cand_y + 6).min(scan_h);
                        let steady = c0_frac[cand_y..check_end]
                            .iter()
                            .filter(|&&f| f >= 0.70)
                            .count();
                        if steady >= 4 {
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

/// Automatically crop the Experion Station top chrome (`title/tabs/toolbar/pagination`) and
/// clean up residual 1–3 px white/black edge borders along bottom, left, and right margins.
#[cfg(test)]
pub fn trim_experion_station_chrome(img: &RgbImage) -> RgbImage {
    let (x, y, w, h) = station_chrome_bounds(img);
    image::imageops::crop_imm(img, x, y, w, h).to_image()
}

/// Exact source-pixel rectangle shared by both comparison layers.
pub(crate) fn station_chrome_bounds(img: &RgbImage) -> (u32, u32, u32, u32) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 100 || h < 120 {
        return (0, 0, img.width(), img.height());
    }
    let y0 = detect_experion_chrome_top(img);
    let (base_top, base_bottom) = if y0 > 0 && y0 + 80 < h {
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
        s <= 12 && (l >= 242 || l <= 24)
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
        while top < 3 && top + 16 < bh && row_artifact(top) {
            top += 1;
        }
    }
    let mut bot = bh;
    let mut trimmed_bot = 0usize;
    while trimmed_bot < 3 && bot > top + 16 && row_artifact(bot - 1) {
        bot -= 1;
        trimmed_bot += 1;
    }
    let mut left = 0usize;
    while left < 3 && left + 16 < bw && col_artifact(left) {
        left += 1;
    }
    let mut right = bw;
    let mut trimmed_right = 0usize;
    while trimmed_right < 3 && right > left + 16 && col_artifact(right - 1) {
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

/// Remove colored SCADA alarm/status highlight borders (cyan/blue, yellow/amber, red, green,
/// magenta) around indicator pills, valves, vessel level bars, and top navigation tabs, while
/// preserving neutral gray borders, crossing pipes/signal lines, solid badges (`PSD`, `R U T O`),
/// non-border colored pipes, and `Kind::Protect` regions.
pub fn remove_colored_borders(img: &mut RgbImage, page: &Page, _settings: &Settings) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 24 || h < 24 {
        return;
    }
    let protect_boxes = collect_protect_boxes(page);

    let src = img.clone();
    let mut sat_mask = vec![false; w * h];
    let mut hue_grid = vec![4u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let p = src.get_pixel(x as u32, y as u32).0;
            if sat(p) >= 22 {
                let idx = y * w + x;
                sat_mask[idx] = true;
                hue_grid[idx] = hue_bucket(p);
            }
        }
    }

    struct BorderComp {
        minx: usize,
        miny: usize,
        maxx: usize,
        maxy: usize,
        hue: u8,
        pts: Vec<(usize, usize)>,
        alive: bool,
    }

    let mut comps: Vec<BorderComp> = Vec::new();
    let mut vis = vec![false; w * h];
    let mut q = VecDeque::new();
    for y0 in 0..h {
        for x0 in 0..w {
            let start = y0 * w + x0;
            if !sat_mask[start] || vis[start] {
                continue;
            }
            let seed_hue = hue_grid[start];
            vis[start] = true;
            q.push_back((x0, y0));
            let mut pts = Vec::new();
            let (mut minx, mut maxx, mut miny, mut maxy) = (x0, x0, y0, y0);
            while let Some((cx, cy)) = q.pop_front() {
                pts.push((cx, cy));
                minx = minx.min(cx);
                maxx = maxx.max(cx);
                miny = miny.min(cy);
                maxy = maxy.max(cy);
                for dy in -2i32..=2 {
                    for dx in -2i32..=2 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = cx as i32 + dx;
                        let ny = cy as i32 + dy;
                        if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                            let nidx = ny as usize * w + nx as usize;
                            if !sat_mask[nidx] || vis[nidx] {
                                continue;
                            }
                            let nb_hue = hue_grid[nidx];
                            let hue_ok = nb_hue == seed_hue
                                || (dx.abs() <= 1 && dy.abs() <= 1 && seed_hue <= 1 && nb_hue <= 1);
                            if hue_ok {
                                vis[nidx] = true;
                                q.push_back((nx as usize, ny as usize));
                            }
                        }
                    }
                }
            }
            if pts.len() >= 18 {
                comps.push(BorderComp {
                    minx,
                    miny,
                    maxx,
                    maxy,
                    hue: seed_hue,
                    pts,
                    alive: true,
                });
            }
        }
    }

    let max_w = (w * 45 / 100).max(320);
    let max_h = (h * 45 / 100).max(260);
    let is_merge_candidate = |c: &BorderComp| -> bool {
        if !c.alive {
            return false;
        }
        let bw = c.maxx - c.minx + 1;
        let bh = c.maxy - c.miny + 1;
        if bw > max_w || bh > max_h || bw < 4 || bh < 4 {
            return false;
        }
        let fill = c.pts.len() as f32 / (bw * bh) as f32;
        if fill > 0.48 {
            return false;
        }
        let band = (bw.min(bh) / 5).clamp(2, 5);
        let interior = c
            .pts
            .iter()
            .filter(|&&(px, py)| {
                px > c.minx + band && px + band < c.maxx && py > c.miny + band && py + band < c.maxy
            })
            .count() as f32
            / c.pts.len() as f32;
        interior <= 0.25
    };

    let mut cand_flag: Vec<bool> = comps.iter().map(is_merge_candidate).collect();
    loop {
        let mut active: Vec<usize> = (0..comps.len()).filter(|&i| cand_flag[i]).collect();
        active.sort_unstable_by_key(|&i| comps[i].minx);
        let mut merged_any = false;
        for pos_i in 0..active.len() {
            let i = active[pos_i];
            if !cand_flag[i] {
                continue;
            }
            for &j in active.iter().skip(pos_i + 1) {
                if !cand_flag[j] {
                    continue;
                }
                if comps[j].minx > comps[i].maxx + 3 {
                    break;
                }
                if comps[i].hue != comps[j].hue {
                    continue;
                }
                let a = &comps[i];
                let b = &comps[j];
                if a.maxy + 3 < b.miny || b.maxy + 3 < a.miny {
                    continue;
                }
                let u_minx = a.minx.min(b.minx);
                let u_miny = a.miny.min(b.miny);
                let u_maxx = a.maxx.max(b.maxx);
                let u_maxy = a.maxy.max(b.maxy);
                if u_maxx - u_minx + 1 > max_w || u_maxy - u_miny + 1 > max_h {
                    continue;
                }
                let moved_pts = std::mem::take(&mut comps[j].pts);
                comps[j].alive = false;
                cand_flag[j] = false;
                comps[i].minx = u_minx;
                comps[i].miny = u_miny;
                comps[i].maxx = u_maxx;
                comps[i].maxy = u_maxy;
                comps[i].pts.extend(moved_pts);
                cand_flag[i] = is_merge_candidate(&comps[i]);
                merged_any = true;
                if !cand_flag[i] {
                    break;
                }
            }
        }
        if !merged_any {
            break;
        }
    }

    let mut border_mask = vec![false; w * h];
    for c in &comps {
        if !c.alive || c.pts.len() < 35 {
            continue;
        }
        let bw = c.maxx - c.minx + 1;
        let bh = c.maxy - c.miny + 1;
        if bw < 16 || bh < 14 {
            continue;
        }
        let fill = c.pts.len() as f32 / (bw * bh) as f32;
        let band = (bw.min(bh) / 5).clamp(3, 5);
        let mut top_seen = vec![false; bw];
        let mut bot_seen = vec![false; bw];
        let mut left_seen = vec![false; bh];
        let mut right_seen = vec![false; bh];
        let mut interior_cnt = 0usize;
        for &(px, py) in &c.pts {
            if py <= c.miny + band {
                top_seen[px - c.minx] = true;
            }
            if py >= c.maxy.saturating_sub(band) {
                bot_seen[px - c.minx] = true;
            }
            if px <= c.minx + band {
                left_seen[py - c.miny] = true;
            }
            if px >= c.maxx.saturating_sub(band) {
                right_seen[py - c.miny] = true;
            }
            if px > c.minx + band && px + band < c.maxx && py > c.miny + band && py + band < c.maxy
            {
                interior_cnt += 1;
            }
        }
        let top_cols = top_seen.iter().filter(|&&v| v).count() as f32 / bw as f32;
        let bot_cols = bot_seen.iter().filter(|&&v| v).count() as f32 / bw as f32;
        let left_rows = left_seen.iter().filter(|&&v| v).count() as f32 / bh as f32;
        let right_rows = right_seen.iter().filter(|&&v| v).count() as f32 / bh as f32;
        let interior = interior_cnt as f32 / c.pts.len() as f32;

        let fill_cap = if bh <= 22 { 0.48 } else { 0.36 };
        let closed_rect = bw <= max_w
            && bh <= max_h
            && fill <= fill_cap
            && interior <= 0.22
            && top_cols >= 0.68
            && bot_cols >= 0.68
            && left_rows >= 0.52
            && right_rows >= 0.52
            && (left_rows.max(right_rows) >= 0.65 || left_rows.min(right_rows) >= 0.55);
        let three_side_pill = bw <= max_w
            && bh <= (h * 55 / 1000).max(55)
            && bw >= bh * 2
            && fill <= 0.34
            && interior <= 0.22
            && top_cols >= 0.85
            && bot_cols >= 0.85
            && left_rows.max(right_rows) >= 0.80;
        let top_tab = c.miny < (h * 8 / 100).max(60)
            && bh <= (h * 55 / 1000).max(55)
            && fill <= 0.30
            && interior <= 0.22
            && top_cols >= 0.85
            && left_rows >= 0.85
            && right_rows >= 0.85;

        if closed_rect || three_side_pill || top_tab {
            for &(px, py) in &c.pts {
                if !is_protected_pixel(px, py, w, h, &protect_boxes) {
                    border_mask[py * w + px] = true;
                }
            }
        }
    }

    if !border_mask.iter().any(|&v| v) {
        return;
    }

    // 1-px anti-aliasing halo dilation around confirmed border pixels.
    let base_mask = border_mask.clone();
    for y in 0..h {
        for x in 0..w {
            if !base_mask[y * w + x] {
                continue;
            }
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                        let (ux, uy) = (nx as usize, ny as usize);
                        let nidx = uy * w + ux;
                        if !border_mask[nidx]
                            && !is_protected_pixel(ux, uy, w, h, &protect_boxes)
                            && sat(src.get_pixel(ux as u32, uy as u32).0) >= 10
                        {
                            border_mask[nidx] = true;
                        }
                    }
                }
            }
        }
    }

    // Coarse dominant background luma so parallel dark lines never bleed into erased borders.
    let mut bg_lums = Vec::new();
    let mut sy = 0usize;
    while sy < h {
        let mut sx = 0usize;
        while sx < w {
            let p = src.get_pixel(sx as u32, sy as u32).0;
            if sat(p) < 22 {
                bg_lums.push(luma(p));
            }
            sx += 4;
        }
        sy += 4;
    }
    let dom_lum = if bg_lums.is_empty() {
        192u8
    } else {
        bg_lums.sort_unstable();
        bg_lums[bg_lums.len() / 2]
    };

    let find_clean =
        |x: usize, y: usize, dx: i32, dy: i32, max_step: usize| -> Option<(usize, [u8; 3])> {
            for step in 1..=max_step {
                let nx = x as i32 + dx * step as i32;
                let ny = y as i32 + dy * step as i32;
                if nx < 0 || ny < 0 || (nx as usize) >= w || (ny as usize) >= h {
                    break;
                }
                let (ux, uy) = (nx as usize, ny as usize);
                if !border_mask[uy * w + ux] {
                    let p = src.get_pixel(ux as u32, uy as u32).0;
                    if sat(p) < 22 {
                        return Some((step, p));
                    }
                }
            }
            None
        };

    let blend_pair = |a: (usize, [u8; 3]), b: (usize, [u8; 3])| -> [u8; 3] {
        let la = luma(a.1);
        let lb = luma(b.1);
        if la.abs_diff(lb) <= 35 {
            let denom = (a.0 + b.0) as f32;
            [
                ((b.0 as f32 * a.1[0] as f32 + a.0 as f32 * b.1[0] as f32) / denom)
                    .round()
                    .clamp(0., 255.) as u8,
                ((b.0 as f32 * a.1[1] as f32 + a.0 as f32 * b.1[1] as f32) / denom)
                    .round()
                    .clamp(0., 255.) as u8,
                ((b.0 as f32 * a.1[2] as f32 + a.0 as f32 * b.1[2] as f32) / denom)
                    .round()
                    .clamp(0., 255.) as u8,
            ]
        } else if la.abs_diff(dom_lum) <= lb.abs_diff(dom_lum) {
            a.1
        } else {
            b.1
        }
    };

    for y in 0..h {
        for x in 0..w {
            if !border_mask[y * w + x] {
                continue;
            }
            let mut h_run = 1usize;
            for step in 1..=4 {
                if x >= step && border_mask[y * w + (x - step)] {
                    h_run += 1;
                } else {
                    break;
                }
            }
            for step in 1..=4 {
                if x + step < w && border_mask[y * w + (x + step)] {
                    h_run += 1;
                } else {
                    break;
                }
            }
            let mut v_run = 1usize;
            for step in 1..=4 {
                if y >= step && border_mask[(y - step) * w + x] {
                    v_run += 1;
                } else {
                    break;
                }
            }
            for step in 1..=4 {
                if y + step < h && border_mask[(y + step) * w + x] {
                    v_run += 1;
                } else {
                    break;
                }
            }

            let mut out_px = None;
            if v_run <= 6 && h_run > v_run + 1 {
                if let (Some(up), Some(down)) =
                    (find_clean(x, y, 0, -1, 6), find_clean(x, y, 0, 1, 6))
                {
                    out_px = Some(blend_pair(up, down));
                }
            } else if h_run <= 6 && v_run > h_run + 1 {
                if let (Some(left), Some(right)) =
                    (find_clean(x, y, -1, 0, 6), find_clean(x, y, 1, 0, 6))
                {
                    out_px = Some(blend_pair(left, right));
                }
            }

            let final_rgb = if let Some(px) = out_px {
                px
            } else {
                let mut ch = [Vec::new(), Vec::new(), Vec::new()];
                for rad in [2i32, 4i32] {
                    for dy in -rad..=rad {
                        for dx in -rad..=rad {
                            let nx = x as i32 + dx;
                            let ny = y as i32 + dy;
                            if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                                let (ux, uy) = (nx as usize, ny as usize);
                                if !border_mask[uy * w + ux] {
                                    let p = src.get_pixel(ux as u32, uy as u32).0;
                                    if sat(p) < 22 {
                                        for c in 0..3 {
                                            ch[c].push(p[c]);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if !ch[0].is_empty() {
                        break;
                    }
                }
                if ch[0].is_empty() {
                    [dom_lum; 3]
                } else {
                    for v in &mut ch {
                        v.sort_unstable();
                    }
                    [
                        ch[0][ch[0].len() / 2],
                        ch[1][ch[1].len() / 2],
                        ch[2][ch[2].len() / 2],
                    ]
                }
            };
            img.put_pixel(x as u32, y as u32, Rgb(final_rgb));
        }
    }
}

/// Remove both upward (`▲`) and downward (`▼`) yellow or green/cyan SCADA warning triangles
/// with interior `!` using RGB color masks + 3-px morphological dilation, restoring neutral
/// local background (`#C0C0C0` canvas or `#DDDDDD` box) without damaging adjacent valve/pipe lines
/// or `Kind::Protect` regions.
pub fn remove_warning_triangles(img: &mut RgbImage, page: &Page) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 24 || h < 24 {
        return;
    }
    let protect_boxes: Vec<BoxN> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Protect)
        .map(|r| r.rect.local(page.crop))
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
    let mut q: VecDeque<(usize, usize)> = VecDeque::new();
    let max_dim = (w.max(h) / 24).clamp(48, 120);

    for sy in 0..h {
        for sx in 0..w {
            let s_idx = sy * w + sx;
            let c_bucket = bucket[s_idx];
            if c_bucket == 0 || vis[s_idx] {
                continue;
            }
            vis[s_idx] = true;
            q.clear();
            q.push_back((sx, sy));
            let mut minx = sx;
            let mut maxx = sx;
            let mut miny = sy;
            let mut maxy = sy;
            let mut pts: Vec<(usize, usize)> = Vec::new();
            while let Some((x, y)) = q.pop_front() {
                pts.push((x, y));
                minx = minx.min(x);
                maxx = maxx.max(x);
                miny = miny.min(y);
                maxy = maxy.max(y);
                for dy in -2i32..=2 {
                    let ny = y as i32 + dy;
                    if ny < 0 || ny >= h as i32 {
                        continue;
                    }
                    for dx in -2i32..=2 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = x as i32 + dx;
                        if nx < 0 || nx >= w as i32 {
                            continue;
                        }
                        let ni = (ny as usize) * w + (nx as usize);
                        if !vis[ni] && bucket[ni] == c_bucket {
                            vis[ni] = true;
                            q.push_back((nx as usize, ny as usize));
                        }
                    }
                }
            }

            let bw = maxx - minx + 1;
            let bh = maxy - miny + 1;
            if bw < 8
                || bh < 8
                || bw > max_dim
                || bh > max_dim
                || pts.len() < 18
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
                && bot_px * 100 >= top_px * 155
                && bot_span >= 6
                && top_span * 100 <= bot_span * 72;
            let is_downward = bot_px > 0
                && top_px * 100 >= bot_px * 155
                && top_span >= 6
                && bot_span * 100 <= top_span * 72;
            if !is_upward && !is_downward {
                continue;
            }

            let mut tri_area = 0usize;
            for py in miny..=maxy {
                for px in minx..=maxx {
                    let p = src.get_pixel(px as u32, py as u32).0;
                    if bucket[py * w + px] == c_bucket || (luma(p) <= 125 && sat(p) < 45) {
                        tri_area += 1;
                    }
                }
            }
            if tri_area * 100 < bw * bh * 25 || tri_area * 100 > bw * bh * 80 {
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
                    if luma(p) <= 125 && sat(p) < 45 {
                        excl_px += 1;
                    }
                }
            }
            if excl_px < 2 {
                continue;
            }

            // Sample quiet local background from the 4..=7px ring outside the triangle.
            let r_in_x0 = minx.saturating_sub(3);
            let r_in_y0 = miny.saturating_sub(3);
            let r_in_x1 = (maxx + 3).min(w - 1);
            let r_in_y1 = (maxy + 3).min(h - 1);
            let r_out_x0 = minx.saturating_sub(7);
            let r_out_y0 = miny.saturating_sub(7);
            let r_out_x1 = (maxx + 7).min(w - 1);
            let r_out_y1 = (maxy + 7).min(h - 1);
            let mut bg_ch = [Vec::new(), Vec::new(), Vec::new()];
            for py in r_out_y0..=r_out_y1 {
                for px in r_out_x0..=r_out_x1 {
                    if px >= r_in_x0 && px <= r_in_x1 && py >= r_in_y0 && py <= r_in_y1 {
                        continue;
                    }
                    let p = src.get_pixel(px as u32, py as u32).0;
                    if sat(p) <= 18 && luma(p) >= 145 {
                        for c in 0..3 {
                            bg_ch[c].push(p[c]);
                        }
                    }
                }
            }
            let bg_rgb = if bg_ch[0].is_empty() {
                [192, 192, 192]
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

            // Build local mask, apply 3-px morphological dilation, and intersect edge expansion
            // with bounded ink-connected sweep up to 4px so nearby valve stems are never eaten.
            let px0 = minx.saturating_sub(3);
            let px1 = (maxx + 3).min(w - 1);
            let (py0, py1) = if is_upward {
                (miny.saturating_sub(4), (maxy + 3).min(h - 1))
            } else {
                (miny.saturating_sub(2), (maxy + 4).min(h - 1))
            };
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
                3,
            );

            while let Some((gx, gy)) = eq.pop_front() {
                let d = dist[(gy - py0) * pw + (gx - px0)];
                if d >= 4 {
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
                        if diff >= 12 {
                            dist[li] = d + 1;
                            eq.push_back((ux, uy));
                        }
                    }
                }
            }

            for ly in 0..ph {
                for lx in 0..pw {
                    let li = ly * pw + lx;
                    let is_seed = local_mask.get_pixel(lx as u32, ly as u32)[0] == 255;
                    let in_dilated = dilated.get_pixel(lx as u32, ly as u32)[0] == 255;
                    let in_connected_rim = dist[li] <= 4;
                    if (is_seed || (in_dilated && in_connected_rim))
                        && !is_protected_pixel(px0 + lx, py0 + ly, w, h, &protect_boxes)
                    {
                        img.put_pixel((px0 + lx) as u32, (py0 + ly) as u32, Rgb(bg_rgb));
                    }
                }
            }
        }
    }
}

/// Neutralize solid red SCADA alarm/interlock badges (`PSD`, `U`, `T`, `R`, `L`) and their 2-px
/// anti-aliased fringe to neutral `#878787` gray while preserving internal white label luminance.
pub fn neutralize_red_active_states(img: &mut RgbImage, page: &Page) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 16 || h < 16 {
        return;
    }
    let protect_boxes: Vec<BoxN> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Protect)
        .map(|r| r.rect.local(page.crop))
        .collect();

    let src = img.clone();
    let is_red_core_px = |p: [u8; 3]| -> bool {
        let [r, g, b] = p;
        r > 135 && g < 95 && b < 95 && r > g.saturating_add(45)
    };
    let mut red_raw = vec![false; w * h];
    for (idx, px) in src.pixels().enumerate() {
        let x = idx % w;
        let y = idx / w;
        if is_red_core_px(px.0) && !is_protected_pixel(x, y, w, h, &protect_boxes) {
            red_raw[idx] = true;
        }
    }

    // Only neutralize red state badges (`PSD`, `U`, `T`, `R`, `L`) that contain internal bright
    // label characters, leaving non-badge solid red graphics intact.
    let mut red_core = image::GrayImage::new(w as u32, h as u32);
    let mut vis = vec![false; w * h];
    let mut q: VecDeque<(usize, usize)> = VecDeque::new();
    for sy in 0..h {
        for sx in 0..w {
            let start = sy * w + sx;
            if !red_raw[start] || vis[start] {
                continue;
            }
            vis[start] = true;
            q.clear();
            q.push_back((sx, sy));
            let mut minx = sx;
            let mut maxx = sx;
            let mut miny = sy;
            let mut maxy = sy;
            let mut pts = Vec::new();
            while let Some((x, y)) = q.pop_front() {
                pts.push((x, y));
                minx = minx.min(x);
                maxx = maxx.max(x);
                miny = miny.min(y);
                maxy = maxy.max(y);
                for dy in -4i32..=4 {
                    let ny = y as i32 + dy;
                    if ny < 0 || ny >= h as i32 {
                        continue;
                    }
                    for dx in -4i32..=4 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = x as i32 + dx;
                        if nx < 0 || nx >= w as i32 {
                            continue;
                        }
                        let ux = nx as usize;
                        let uy = ny as usize;
                        let ni = uy * w + ux;
                        if red_raw[ni] && !vis[ni] {
                            vis[ni] = true;
                            q.push_back((ux, uy));
                        }
                    }
                }
            }
            let bw = maxx - minx + 1;
            let bh = maxy - miny + 1;
            if bw < 7 || bh < 7 || bw > 90 || bh > 65 || pts.len() < 25 {
                continue;
            }
            let mut white_label_px = 0usize;
            for py in (miny + 1)..maxy {
                for px in (minx + 1)..maxx {
                    let p = src.get_pixel(px as u32, py as u32).0;
                    if luma(p) >= 175 && sat(p) <= 65 {
                        white_label_px += 1;
                    }
                }
            }
            if white_label_px < 4 {
                continue;
            }
            for &(px, py) in &pts {
                red_core.put_pixel(px as u32, py as u32, image::Luma([255]));
            }
            // Also catch any isolated interior red islands inside closed letter loops (`P`, `D`, `R`).
            let bx0 = minx.saturating_sub(2);
            let by0 = miny.saturating_sub(2);
            let bx1 = (maxx + 2).min(w - 1);
            let by1 = (maxy + 2).min(h - 1);
            for py in by0..=by1 {
                for px in bx0..=bx1 {
                    if red_raw[py * w + px] {
                        red_core.put_pixel(px as u32, py as u32, image::Luma([255]));
                    }
                }
            }
        }
    }
    let red_zone =
        imageproc::morphology::dilate(&red_core, imageproc::distance_transform::Norm::LInf, 2);

    for y in 0..h {
        for x in 0..w {
            if red_zone.get_pixel(x as u32, y as u32)[0] == 0 {
                continue;
            }
            if is_protected_pixel(x, y, w, h, &protect_boxes) {
                continue;
            }
            if red_core.get_pixel(x as u32, y as u32)[0] == 255 {
                img.put_pixel(x as u32, y as u32, Rgb([135, 135, 135]));
            } else {
                let p = src.get_pixel(x as u32, y as u32).0;
                let [r, g, b] = p;
                if r > g.saturating_add(12) {
                    let gb = ((g as u16 + b as u16) / 2) as u8;
                    let gray = if r > 170 && gb >= 90 {
                        (135.0 + ((gb as f32 - 40.0) / 215.0).clamp(0.0, 1.0) * 120.0)
                            .round()
                            .clamp(135.0, 255.0) as u8
                    } else {
                        luma(p).min(192)
                    };
                    img.put_pixel(x as u32, y as u32, Rgb([gray, gray, gray]));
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
    if w < 48 || h < 80 {
        return;
    }
    let protect_boxes: Vec<BoxN> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Protect)
        .map(|r| r.rect.local(page.crop))
        .collect();

    let src = img.clone();
    let mut bright = vec![false; w * h];
    for (idx, px) in src.pixels().enumerate() {
        let p = px.0;
        bright[idx] = luma(p) >= 198 && sat(p) <= 14;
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

            let bw = maxx - minx + 1;
            let bh = maxy - miny + 1;
            if bh < 25
                || !(6..=26).contains(&bw)
                || bh < bw * 2
                || cnt < bh * 3
                || is_protected_pixel((minx + maxx) / 2, (miny + maxy) / 2, w, h, &protect_boxes)
            {
                continue;
            }

            // Locate innermost dark left & right vertical gauge walls along >=70% of bright seed height.
            let left_wall_x = [minx.saturating_sub(1), minx.saturating_sub(2)]
                .into_iter()
                .find(|&wx| {
                    wx < minx && {
                        let hits = (miny..=maxy)
                            .filter(|&y| luma(src.get_pixel(wx as u32, y as u32).0) <= 145)
                            .count();
                        hits * 100 >= bh * 70
                    }
                });
            let right_wall_x = [(maxx + 1).min(w - 1), (maxx + 2).min(w - 1)]
                .into_iter()
                .find(|&wx| {
                    wx > maxx && {
                        let hits = (miny..=maxy)
                            .filter(|&y| luma(src.get_pixel(wx as u32, y as u32).0) <= 145)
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
                && gy1 - maxy < 400
                && luma(src.get_pixel(gx0 as u32, (gy1 + 1) as u32).0) <= 155
                && luma(src.get_pixel(gx1 as u32, (gy1 + 1) as u32).0) <= 155
            {
                gy1 += 1;
            }
            while gy0 > 0
                && miny - gy0 < 400
                && luma(src.get_pixel(gx0 as u32, (gy0 - 1) as u32).0) <= 155
                && luma(src.get_pixel(gx1 as u32, (gy0 - 1) as u32).0) <= 155
            {
                gy0 -= 1;
            }
            // Trim trailing dark cap beyond bottom horizontal gauge wall.
            for y in (maxy + 2..=gy1).rev() {
                let inner_lum_sum: u32 = ((gx0 + 2)..gx1)
                    .map(|x| luma(src.get_pixel(x as u32, y as u32).0) as u32)
                    .sum();
                let inner_cnt = gx1.saturating_sub(gx0 + 2).max(1) as u32;
                if inner_lum_sum / inner_cnt <= 95 {
                    gy1 = y;
                    break;
                }
            }
            let total_h = gy1.saturating_sub(gy0) + 1;
            if total_h < 55 || total_h < bw * 4 {
                continue;
            }

            // Sample vessel interior fill median from 14..=24px outside left & right gauge walls.
            let mut samples = Vec::new();
            for y in gy0..=gy1 {
                for dx in 14usize..=24 {
                    for px in [gx0.checked_sub(dx), (gx1 + dx < w).then_some(gx1 + dx)]
                        .into_iter()
                        .flatten()
                    {
                        let p = src.get_pixel(px as u32, y as u32).0;
                        if sat(p) <= 14 && luma(p) >= 175 {
                            samples.push(p);
                        }
                    }
                }
            }
            let vessel_bg = median_rgb_of(&samples, [210, 210, 210]);

            samples.clear();
            for y in miny..=maxy {
                for x in (minx + 1)..maxx {
                    let p = src.get_pixel(x as u32, y as u32).0;
                    if luma(p) >= 195 && sat(p) <= 14 {
                        samples.push(p);
                    }
                }
            }
            let gauge_bg = median_rgb_of(&samples, [221, 221, 221]);
            let gauge_lum = luma(gauge_bg);

            // Clear dynamic dark/gray interior bar fills (runs >= 3 rows) while preserving 1-2px ticks.
            let in_x0 = gx0 + 1;
            let in_x1 = gx1;
            if in_x1 > in_x0 && gy1 > gy0 + 6 {
                let in_w = in_x1 - in_x0;
                let mut dark_row = vec![false; gy1 - gy0 + 1];
                for y in (gy0 + 3)..gy1.saturating_sub(2) {
                    let dark_px = (in_x0..in_x1)
                        .filter(|&x| {
                            luma(src.get_pixel(x as u32, y as u32).0)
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
                    if ry - rs >= 3 {
                        for r in rs..ry {
                            let y = gy0 + r;
                            for x in in_x0..in_x1 {
                                if !is_protected_pixel(x, y, w, h, &protect_boxes) {
                                    img.put_pixel(x as u32, y as u32, Rgb(gauge_bg));
                                }
                            }
                        }
                    }
                }
            }

            // Detect and erase protruding black pointer (`▸`) strictly left of the outer static gauge wall.
            let mut wall_x0 = gx0;
            while wall_x0 > 0 && gx0 - wall_x0 < 3 {
                let col_dark = (miny..=maxy)
                    .filter(|&y| luma(src.get_pixel((wall_x0 - 1) as u32, y as u32).0) <= 145)
                    .count();
                if col_dark * 100 >= bh * 60 {
                    wall_x0 -= 1;
                } else {
                    break;
                }
            }
            let scan_x0 = wall_x0.saturating_sub(26);
            let scan_x1 = wall_x0;
            if scan_x1 > scan_x0 {
                let sw_p = scan_x1 - scan_x0;
                let pointer_y0 = gy0.saturating_sub(3);
                let pointer_y1 = (gy1 + 3).min(h - 1);
                let sh_p = pointer_y1 - pointer_y0 + 1;
                // A level pointer can touch a vessel's horizontal wall. Separate that
                // long thin wall before finding the pointer, and preserve its AA fringe.
                let line_x0 = wall_x0.saturating_sub(42);
                let line_span = wall_x0.saturating_sub(line_x0).max(1);
                let mut static_rows = vec![false; sh_p];
                for y in pointer_y0..=pointer_y1 {
                    let hits = (line_x0..wall_x0)
                        .filter(|&x| luma(src.get_pixel(x as u32, y as u32).0) <= 145)
                        .count();
                    if hits * 100 >= line_span * 85 {
                        for yy in y.saturating_sub(2).max(pointer_y0)..=(y + 2).min(pointer_y1) {
                            // Preserve only rows where the wall continues beyond the
                            // pointer, not blank rows occupied by the pointer itself.
                            let reference = if scan_x0 > line_x0 {
                                line_x0..scan_x0
                            } else {
                                (gx1 + 4).min(w)..(gx1 + 24).min(w)
                            };
                            let count = reference.len();
                            let wall_pixels = if count > 0 {
                                reference
                                    .filter(|&x| {
                                        luma(src.get_pixel(x as u32, yy as u32).0)
                                            < luma(vessel_bg).saturating_sub(8)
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
                for py in 0..sh_p {
                    for px in 0..sw_p {
                        let pi = py * sw_p + px;
                        if p_vis[pi] || static_rows[py] {
                            continue;
                        }
                        let p = src
                            .get_pixel((scan_x0 + px) as u32, (pointer_y0 + py) as u32)
                            .0;
                        if luma(p) > 80 || sat(p) > 20 {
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
                                            if luma(np) <= 80 && sat(np) <= 20 {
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
                        if (5..=26).contains(&ph_c)
                            && (4..=20).contains(&pw_c)
                            && cpts.len() >= 20
                            && pminx > 0
                            && pmaxx + 2 >= sw_p
                            && cpts.len() * 100 >= pw_c * ph_c * 30
                            && pw_c * 100 >= ph_c * 80
                        {
                            for &(cx, cy) in &cpts {
                                for dy in -3i32..=3 {
                                    for dx in -3i32..=3 {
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
                                                && luma(p) <= 190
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
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct QaGateReport {
    pub passed: bool,
    pub dimensions: (u32, u32),
    pub expected_dimensions: (u32, u32),
    pub red_pixels: usize,
    pub yellow_pixels: usize,
    pub cyan_pixels: usize,
    pub experion_chrome_detected: bool,
    pub reasons: Vec<String>,
}

/// Validate normalized output dimensions, residual saturated pixels (red/yellow/cyan), and
/// absence of Experion Station top chrome.
#[cfg(test)]
pub fn run_qa_gate(img: &RgbImage, expected_size: (u32, u32), title_height: u32) -> QaGateReport {
    run_qa_gate_with_protect(img, &[], expected_size, title_height)
}

pub(crate) fn run_qa_gate_for_page(
    img: &RgbImage,
    page: &Page,
    expected_size: (u32, u32),
    title_height: u32,
) -> QaGateReport {
    let protect = collect_protect_boxes(page);
    run_qa_gate_with_protect(img, &protect, expected_size, title_height)
}

fn run_qa_gate_with_protect(
    img: &RgbImage,
    protect_boxes: &[BoxN],
    expected_size: (u32, u32),
    title_height: u32,
) -> QaGateReport {
    let dimensions = img.dimensions();
    let (w, h) = (dimensions.0 as usize, dimensions.1 as usize);
    let mut red_pixels = 0usize;
    let mut yellow_pixels = 0usize;
    let mut cyan_pixels = 0usize;

    for (idx, px) in img.pixels().enumerate() {
        if !protect_boxes.is_empty() && w > 0 && h > 0 {
            let x = idx % w;
            let y = idx / w;
            if is_protected_pixel(x, y, w, h, protect_boxes) {
                continue;
            }
        }
        let [r, g, b] = px.0;
        if r > 135 && g < 95 && b < 95 && r > g.saturating_add(45) {
            red_pixels += 1;
        } else if r > 160 && g > 130 && b < 95 {
            yellow_pixels += 1;
        } else if g > 100 && b > 100 && r < 90 && g > r.saturating_add(25) {
            cyan_pixels += 1;
        }
    }

    // Geometry identifies the intentionally retained process title. Inspect the canvas
    // below it for leftover navigation chrome without copying the image.
    let y_off = if title_height > 0 && title_height < img.height() {
        title_height as usize
    } else {
        0
    };
    let experion_chrome_detected = detect_experion_chrome_top_from(img, y_off) > 0;
    let mut reasons = Vec::new();
    if dimensions != expected_size {
        reasons.push(format!(
            "dimensões {}x{} diferem do alvo {}x{}",
            dimensions.0, dimensions.1, expected_size.0, expected_size.1
        ));
    }
    const MAX_SAT_RESIDUAL: usize = 25;
    if red_pixels > MAX_SAT_RESIDUAL {
        reasons.push(format!("pixels vermelhos residuais: {red_pixels}"));
    }
    if yellow_pixels > MAX_SAT_RESIDUAL {
        reasons.push(format!("pixels amarelos residuais: {yellow_pixels}"));
    }
    if cyan_pixels > MAX_SAT_RESIDUAL {
        reasons.push(format!("pixels ciano residuais: {cyan_pixels}"));
    }
    if experion_chrome_detected {
        reasons.push("barra superior do Experion ainda detectada".into());
    }

    QaGateReport {
        passed: reasons.is_empty(),
        dimensions,
        expected_dimensions: expected_size,
        red_pixels,
        yellow_pixels,
        cyan_pixels,
        experion_chrome_detected,
        reasons,
    }
}

/// Remove Experion Station interactive top-right controls (`SHOW STATUS`, `CTRL : LOCAL | REMOTE`) and
/// their active dark-gray selected state/bevel borders while strictly preserving nearby static
/// labels (`MODULE 4P`, `MODULE 3P`), tags, and protected regions.
pub fn clean_experion_top_right_controls(img: &mut RgbImage, page: &Page, patterns: &[String]) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 64 || h < 64 {
        return;
    }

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
            if r.kind == Kind::Protect || r.kind == Kind::Tag {
                return None;
            }
            let lr = r.rect.local(page.crop);
            if lr.valid() && lr.x >= 0.70 && lr.y <= 0.30 && is_control_text(&r.text) {
                Some((idx, lr))
            } else {
                None
            }
        })
        .collect();

    if candidates.is_empty() {
        return;
    }

    // Group horizontally adjacent control tokens on the same row (e.g. `CTRL:LOCAL` + `REMOTE`).
    let mut matched_indices = vec![false; page.regions.len()];
    for &(idx, _) in &candidates {
        matched_indices[idx] = true;
    }
    let protect_boxes: Vec<(usize, usize, usize, usize)> = page
        .regions
        .iter()
        .enumerate()
        .filter(|&(idx, _)| !matched_indices[idx])
        .map(|(_, r)| {
            let (x0, y0, x1, y1) = r.rect.local(page.crop).to_pixel_rect(w as u32, h as u32);
            (x0 as usize, y0 as usize, x1 as usize, y1 as usize)
        })
        .collect();

    let mut used = vec![false; candidates.len()];
    for i in 0..candidates.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut group_boxes = vec![candidates[i].1];
        for j in (i + 1)..candidates.len() {
            if used[j] {
                continue;
            }
            let a = group_boxes[0];
            let b = candidates[j].1;
            let dy = ((a.y + a.h * 0.5) - (b.y + b.h * 0.5)).abs();
            if dy <= a.h.max(b.h) * 1.1 && (a.x - b.x).abs() <= 0.14 {
                used[j] = true;
                group_boxes.push(b);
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

        let mut wx0 = sx0.saturating_sub(28);
        let mut wy0 = sy0.saturating_sub(10);
        let mut wx1 = (sx1 + 28).min(w);
        let mut wy1 = (sy1 + 10).min(h);
        // Clip window against any non-matching nearby label/tag (`MODULE 4P`, pipes below, etc.).
        for &(px0, py0, px1, py1) in &protect_boxes {
            let x_overlap = px0 < wx1 && px1 > wx0;
            let y_overlap = py0 < wy1 && py1 > wy0;
            if !x_overlap || !y_overlap {
                continue;
            }
            if py0 >= sy1.saturating_sub(2) {
                wy1 = wy1.min(py0.saturating_sub(2));
            } else if py1 <= sy0 + 2 {
                wy0 = wy0.max(py1 + 2);
            } else if px1 <= sx0 + 2 {
                wx0 = wx0.max(px1 + 2);
            } else if px0 >= sx1.saturating_sub(2) {
                wx1 = wx1.min(px0.saturating_sub(2));
            }
        }
        if wx1 <= wx0 + 4 || wy1 <= wy0 + 4 {
            continue;
        }

        // Sample quiet canvas color from 3..=10px ring outside window.
        let mut samples = Vec::new();
        let rx0 = wx0.saturating_sub(10);
        let ry0 = wy0.saturating_sub(10);
        let rx1 = (wx1 + 10).min(w);
        let ry1 = (wy1 + 10).min(h);
        for gy in ry0..ry1 {
            for gx in rx0..rx1 {
                if gx >= wx0 && gx < wx1 && gy >= wy0 && gy < wy1 {
                    continue;
                }
                let p = img.get_pixel(gx as u32, gy as u32).0;
                if sat(p) <= 16 && (160..=220).contains(&luma(p)) {
                    samples.push(p);
                }
            }
        }
        let canvas_bg = if samples.len() >= 12 {
            median_rgb_of(&samples, [192, 192, 192])
        } else {
            [192, 192, 192]
        };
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
                if dilated.get_pixel(lx as u32, ly as u32)[0] == 255 {
                    let gx = wx0 + lx;
                    let gy = wy0 + ly;
                    if !is_protected_pt(gx, gy) {
                        img.put_pixel(gx as u32, gy as u32, Rgb(canvas_bg));
                    }
                }
            }
        }
    }
}

/// Convert colored/bluish HMI screens to the clean Honeywell Experion PKS / ISA-101 monochrome grayscale palette.
pub fn apply_experion_monochrome(img: &mut RgbImage, page: &Page, _settings: &Settings) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w == 0 || h == 0 {
        return;
    }
    let protect_boxes = collect_protect_boxes(page);

    // Estimate dominant canvas background pixel to normalize canvas to Experion `#C0C0C0`.
    let mut hist = vec![0u32; 4096];
    let mut y = 0usize;
    while y < h {
        let mut x = 0usize;
        while x < w {
            let p = img.get_pixel(x as u32, y as u32).0;
            let k =
                ((p[0] as usize >> 4) << 8) | ((p[1] as usize >> 4) << 4) | (p[2] as usize >> 4);
            hist[k] += 1;
            x += 3;
        }
        y += 3;
    }
    let dom_bin = hist
        .iter()
        .enumerate()
        .max_by_key(|(_, &c)| c)
        .map(|(i, _)| i)
        .unwrap_or(0);
    let dom_rgb = [
        (((dom_bin >> 8) & 0xF) * 16 + 8) as u8,
        (((dom_bin >> 4) & 0xF) * 16 + 8) as u8,
        ((dom_bin & 0xF) * 16 + 8) as u8,
    ];
    let dom_dist = |p: [u8; 3]| -> i32 {
        (p[0] as i32 - dom_rgb[0] as i32)
            .abs()
            .max((p[1] as i32 - dom_rgb[1] as i32).abs())
            .max((p[2] as i32 - dom_rgb[2] as i32).abs())
    };

    // Pass 1: Identify thin colored/saturated borders & strokes vs broader blue/colored active buttons/vessels.
    let src = img.clone();
    for yy in 0..h {
        for xx in 0..w {
            if is_protected_pixel(xx, yy, w, h, &protect_boxes) {
                continue;
            }
            let p = src.get_pixel(xx as u32, yy as u32).0;
            let lum = luma(p);
            let s = sat(p);

            // Dominant colored/bluish or off-gray canvas -> `#C0C0C0`
            if dom_dist(p) <= 14 {
                img.put_pixel(xx as u32, yy as u32, Rgb([192, 192, 192]));
                continue;
            }

            // Saturated pixels (colored pipes, cyan/blue/yellow/magenta borders, active blue buttons, colored vessels)
            if s >= 28 {
                // Measure local run length horizontally and vertically to distinguish thin strokes/borders from filled regions
                let mut h_sat = 0usize;
                for dx in 1..=6 {
                    if xx >= dx && sat(src.get_pixel((xx - dx) as u32, yy as u32).0) >= 24 {
                        h_sat += 1;
                    } else {
                        break;
                    }
                }
                for dx in 1..=6 {
                    if xx + dx < w && sat(src.get_pixel((xx + dx) as u32, yy as u32).0) >= 24 {
                        h_sat += 1;
                    } else {
                        break;
                    }
                }
                let mut v_sat = 0usize;
                for dy in 1..=6 {
                    if yy >= dy && sat(src.get_pixel(xx as u32, (yy - dy) as u32).0) >= 24 {
                        v_sat += 1;
                    } else {
                        break;
                    }
                }
                for dy in 1..=6 {
                    if yy + dy < h && sat(src.get_pixel(xx as u32, (yy + dy) as u32).0) >= 24 {
                        v_sat += 1;
                    } else {
                        break;
                    }
                }
                let thin_stroke = h_sat <= 4 || v_sat <= 4;
                if thin_stroke {
                    // Indicator box colored border adjacent to light box interior (distinct from canvas) -> `#969696`, pipes/signal lines -> `#5F5F5F`
                    let touches_light_box = (-2i32..=2).any(|dy| {
                        (-2i32..=2).any(|dx| {
                            let nx = xx as i32 + dx;
                            let ny = yy as i32 + dy;
                            if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                                let np = src.get_pixel(nx as u32, ny as u32).0;
                                sat(np) < 28 && luma(np) >= 210 && dom_dist(np) > 16
                            } else {
                                false
                            }
                        })
                    });
                    let out = if touches_light_box {
                        [150, 150, 150]
                    } else {
                        [95, 95, 95]
                    };
                    img.put_pixel(xx as u32, yy as u32, Rgb(out));
                } else {
                    // Broad colored fill (blue active button / red-blue vessel) -> `#D2D2D2` neutral gray
                    img.put_pixel(xx as u32, yy as u32, Rgb([210, 210, 210]));
                }
                continue;
            }

            // Light indicator read box interiors (`~#C6C6C6..#E8E8E8` lighter than canvas) -> `#DDDDDD`
            if s < 28 && (200..=245).contains(&lum) && dom_dist(p) > 12 {
                img.put_pixel(xx as u32, yy as u32, Rgb([221, 221, 221]));
            }
        }
    }

    // Pass 2: White/very bright anti-aliased text sitting inside originally saturated blue/dark fills -> dark readable text!
    // Uses a 2D integral image over saturated/blue anchor pixels so 9x9 neighborhood checks run in O(1) per pixel.
    let stride = w + 1;
    let mut pref = vec![0u32; stride * (h + 1)];
    for yy in 0..h {
        let mut row_acc = 0u32;
        for xx in 0..w {
            let np = src.get_pixel(xx as u32, yy as u32).0;
            let is_sat_anchor =
                (sat(np) >= 35 && luma(np) < 175) || (np[0] < 90 && np[1] < 95 && np[2] > 125);
            if is_sat_anchor {
                row_acc += 1;
            }
            pref[(yy + 1) * stride + (xx + 1)] = pref[yy * stride + (xx + 1)] + row_acc;
        }
    }
    let mut white_on_saturated = vec![false; w * h];
    for yy in 1..h.saturating_sub(1) {
        let y0 = yy.saturating_sub(4);
        let y1 = (yy + 5).min(h);
        for xx in 1..w.saturating_sub(1) {
            if is_protected_pixel(xx, yy, w, h, &protect_boxes) {
                continue;
            }
            let p = src.get_pixel(xx as u32, yy as u32).0;
            if luma(p) >= 225 && sat(p) <= 22 {
                let x0 = xx.saturating_sub(4);
                let x1 = (xx + 5).min(w);
                let sat_nbrs = pref[y1 * stride + x1] + pref[y0 * stride + x0]
                    - pref[y0 * stride + x1]
                    - pref[y1 * stride + x0];
                if sat_nbrs >= 10 {
                    white_on_saturated[yy * w + xx] = true;
                }
            }
        }
    }
    for yy in 0..h {
        for xx in 0..w {
            if white_on_saturated[yy * w + xx] && !is_protected_pixel(xx, yy, w, h, &protect_boxes)
            {
                let lum = luma(src.get_pixel(xx as u32, yy as u32).0) as f32;
                let shade = ((255.0 - lum) * 1.4).clamp(18.0, 90.0) as u8;
                img.put_pixel(xx as u32, yy as u32, Rgb([shade, shade, shade]));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Source;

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
        apply_experion_monochrome(&mut img, &page, &Settings::default());
        assert_eq!(img.get_pixel(5, 5).0, [192, 192, 192]);
        assert_eq!(img.get_pixel(50, 20).0, [95, 95, 95]);
        assert_eq!(img.get_pixel(35, 45).0, [210, 210, 210]);
        assert!(
            luma(img.get_pixel(45, 49).0) < 80,
            "white button text must invert dark"
        );
    }

    #[test]
    fn experion_resolution_preset_produces_exact_3702_by_1940() {
        let settings = Settings {
            resolution: 4,
            sharpness: false,
            ..Settings::default()
        };
        assert_eq!(settings.size(), (3702, 1940));
        let img = RgbImage::from_pixel(1280, 720, Rgb([192, 192, 192]));
        let out = crate::processing::fit(&img, settings.size(), [192, 192, 192], &settings);
        assert_eq!(out.dimensions(), (3702, 1940));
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
            engines_agreed: false,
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
    fn trim_experion_station_chrome_strips_top_header_and_residual_edges() {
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

        let trimmed = trim_experion_station_chrome(&img);
        assert_eq!(trimmed.dimensions(), (399, 256));
        assert_eq!(trimmed.get_pixel(10, 0).0, [192, 192, 192]);
        assert_eq!(trimmed.get_pixel(398, 255).0, [192, 192, 192]);
    }

    #[test]
    fn neutralize_red_active_states_converts_psd_preserving_white_text() {
        let mut img = RgbImage::from_pixel(100, 80, Rgb([192, 192, 192]));
        for y in 20..36 {
            for x in 20..50 {
                img.put_pixel(x, y, Rgb([210, 35, 35]));
            }
        }
        // Anti-aliased red fringe + internal white text stroke + enclosed 'D'-like red island
        for x in 20..50 {
            img.put_pixel(x, 19, Rgb([180, 140, 140]));
        }
        for y in 24..32 {
            img.put_pixel(35, y, Rgb([250, 250, 250]));
        }
        for y in 23..=32 {
            for x in 38..=46 {
                let is_white_ring = x <= 40 || x >= 44 || y <= 25 || y >= 30;
                if is_white_ring {
                    img.put_pixel(x, y, Rgb([250, 250, 250]));
                }
            }
        }
        let page = Page::new(0, "red".into(), Source::Image("red.png".into()));
        neutralize_red_active_states(&mut img, &page);

        assert_eq!(img.get_pixel(25, 25).0, [135, 135, 135]);
        assert_eq!(img.get_pixel(42, 27).0, [135, 135, 135]);
        assert_eq!(img.get_pixel(35, 28).0, [250, 250, 250]);
        assert_eq!(img.get_pixel(39, 27).0, [250, 250, 250]);
        let fringe = img.get_pixel(25, 19).0;
        assert_eq!(fringe[0], fringe[1]);
        assert_eq!(fringe[1], fringe[2]);
        let qa = run_qa_gate(&img, (100, 80), 0);
        assert_eq!(qa.red_pixels, 0);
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
        let page = Page::new(0, "vessel".into(), Source::Image("vessel.png".into()));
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
                engines_agreed: false,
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
                engines_agreed: false,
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
                engines_agreed: false,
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
                engines_agreed: false,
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
            engines_agreed: false,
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
