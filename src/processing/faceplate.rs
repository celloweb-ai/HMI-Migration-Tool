use super::*;

/// Remove solid dark-gray mode squares (`[M]`, `[M*]`) inside bright faceplates as well as thin
/// outline boxes around dynamic canvas badges (`MOS`, `ASUO`, `MSUO`, `[B]`, `SI`) without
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

pub(super) fn clean_status_badge_box(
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
        "M" | "M*" | "B" | "SI" | "MOS" | "ASUO" | "MSUO"
    );
    if !is_flag || !local_rect.valid() {
        return;
    }
    let (w, h) = (img.width() as usize, img.height() as usize);
    let tone = crate::cv::Tone::new(img);
    let scale = crate::cv::Scale::for_glyph(local_rect.h * h as f32);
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
    if matches!(up.as_str(), "M" | "M*" | "B") {
        let mut left_samples = Vec::new();
        let lx0 = cx0.saturating_sub(scale.pixels(28.));
        let lx1 = cx0.saturating_sub(scale.pixels(4.));
        for gy in cy0..cy1 {
            for gx in lx0..lx1 {
                let p = img.get_pixel(gx as u32, gy as u32).0;
                if tone.luma(p) >= tone.surface_min(200) && px_sat(p) <= 16 {
                    left_samples.push(p);
                }
            }
        }
        if left_samples.len() >= scale.area(12.) {
            let faceplate_bg = median_rgb_of(&left_samples, tone.native([221; 3]));
            let sx0 = cx0.saturating_sub(scale.pixels(6.));
            let sy0 = cy0.saturating_sub(scale.pixels(5.));
            let sx1 = (cx1 + scale.pixels(6.)).min(w);
            let sy1 = (cy1 + scale.pixels(5.)).min(h);
            let mut dark_pts = Vec::new();
            for gy in sy0..sy1 {
                for gx in sx0..sx1 {
                    let p = img.get_pixel(gx as u32, gy as u32).0;
                    let lum = tone.luma(p);
                    if (75..=165).contains(&lum) && px_sat(p) <= 18 {
                        dark_pts.push((gx, gy));
                    }
                }
            }
            if dark_pts.len() >= scale.area(36.) {
                let minx = dark_pts.iter().map(|&(x, _)| x).min().unwrap_or(cx0);
                let maxx = dark_pts.iter().map(|&(x, _)| x).max().unwrap_or(cx1 - 1);
                let miny = dark_pts.iter().map(|&(_, y)| y).min().unwrap_or(cy0);
                let maxy = dark_pts.iter().map(|&(_, y)| y).max().unwrap_or(cy1 - 1);
                let sq_w = maxx - minx + 1;
                let sq_h = maxy - miny + 1;
                if (scale.pixels(7.)..=scale.pixels(28.)).contains(&sq_w)
                    && (scale.pixels(7.)..=scale.pixels(28.)).contains(&sq_h)
                {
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

    // 2. Boxed dynamic badges on neutral canvas (`MOS`, `ASUO`, `MSUO`, `B`, `SI`).
    if !matches!(up.as_str(), "MOS" | "ASUO" | "MSUO" | "B" | "SI") {
        return;
    }
    let rx0 = cx0.saturating_sub(scale.pixels(5.));
    let ry0 = cy0.saturating_sub(scale.pixels(5.));
    let rx1 = (cx1 + scale.pixels(5.)).min(w);
    let ry1 = (cy1 + scale.pixels(5.)).min(h);
    let ox0 = cx0.saturating_sub(scale.pixels(11.));
    let oy0 = cy0.saturating_sub(scale.pixels(11.));
    let ox1 = (cx1 + scale.pixels(11.)).min(w);
    let oy1 = (cy1 + scale.pixels(11.)).min(h);
    let mut ring_samples = Vec::new();
    for gy in oy0..oy1 {
        for gx in ox0..ox1 {
            if gx >= rx0 && gx < rx1 && gy >= ry0 && gy < ry1 {
                continue;
            }
            let p = img.get_pixel(gx as u32, gy as u32).0;
            if px_sat(p) <= 16 && tone.luma(p) >= 155 {
                ring_samples.push(p);
            }
        }
    }
    if ring_samples.len() < scale.area(20.) {
        return;
    }
    let canvas_bg = median_rgb_of(&ring_samples, tone.canvas());
    if color_dist(canvas_bg, tone.canvas()) > 35. {
        return;
    }
    let bw = cx1 - cx0;
    let bh = cy1 - cy0;
    let max_h_span = bw + scale.pixels(14.);
    let max_v_span = bh + scale.pixels(14.);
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
