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
        "M" | "M*" | "A" | "A*" | "B" | "SI" | "MOS" | "ASUO" | "MSUO"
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

    if matches!(up.as_str(), "M" | "M*" | "A" | "A*") {
        if let Some(cell) = crate::cv::mode_cell::gray_cell(img, local_rect) {
            let (a, b, c, d) = cell.to_pixel_rect(w as u32, h as u32);
            let mut samples = Vec::new();
            for y in b..d {
                for x in [a.saturating_sub(4), (c + 3).min(w as u32 - 1)] {
                    let p = img.get_pixel(x, y).0;
                    if tone.luma(p) >= tone.surface_min(190) && px_sat(p) <= 18 {
                        samples.push(p);
                    }
                }
            }
            if !samples.is_empty() {
                let bg = median_rgb_of(&samples, tone.native([221; 3]));
                let (left, top, right, bottom) = (
                    a.saturating_sub(1),
                    b.saturating_sub(1),
                    (c + 1).min(w as u32),
                    (d + 1).min(h as u32),
                );
                let edge = |x: u32, y: u32| {
                    let p = img.get_pixel(x, y).0;
                    px_sat(p) <= 18
                        && tone.luma(p)
                            <= tone
                                .luma(bg)
                                .saturating_sub(15)
                                .min(tone.luma(tone.canvas()).saturating_sub(8))
                };
                let center_x = (a + c) / 2;
                let center_y = (b + d) / 2;
                let rows: Vec<_> = (top..bottom)
                    .map(|y| {
                        let reach = (c - a) * 4;
                        let run = (center_x.saturating_sub(reach)..center_x)
                            .rev()
                            .take_while(|&x| edge(x, y))
                            .count()
                            + (center_x..(center_x + reach).min(w as u32))
                                .take_while(|&x| edge(x, y))
                                .count();
                        run >= ((c - a) * 2) as usize
                    })
                    .collect();
                let cols: Vec<_> = (left..right)
                    .map(|x| {
                        let reach = (d - b) * 3;
                        let run = (center_y.saturating_sub(reach)..center_y)
                            .rev()
                            .take_while(|&y| edge(x, y))
                            .count()
                            + (center_y..(center_y + reach).min(h as u32))
                                .take_while(|&y| edge(x, y))
                                .count();
                        run * 10 >= ((d - b) * 13) as usize
                    })
                    .collect();
                for y in top..bottom {
                    for x in left..right {
                        if !rows[(y - top) as usize]
                            && !cols[(x - left) as usize]
                            && !px_cleanup_protected(
                                x as usize,
                                y as usize,
                                w,
                                h,
                                hard_protected,
                                soft_units,
                                seg,
                            )
                        {
                            img.put_pixel(x, y, Rgb(bg));
                        }
                    }
                }
                return;
            }
        }
    }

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
                    // A badge's padded search can include the faceplate frame. Long
                    // neutral runs (and their AA fringe) belong to that static frame,
                    // not to the small mode square. Compute this before painting.
                    let cx = (minx + maxx) / 2;
                    let cy = (miny + maxy) / 2;
                    let edge = |x: usize, y: usize| {
                        let p = img.get_pixel(x as u32, y as u32).0;
                        let lum = tone.luma(p);
                        px_sat(p) <= 18
                            && (lum
                                <= tone
                                    .luma(faceplate_bg)
                                    .saturating_sub(15)
                                    .min(tone.luma(tone.canvas()).saturating_sub(8))
                                || lum >= tone.luma(faceplate_bg).saturating_add(15))
                    };
                    let rows: Vec<bool> = (miny..=maxy)
                        .map(|y| {
                            let reach = (sq_w * 3).max(scale.pixels(40.));
                            let left = (cx.saturating_sub(reach)..cx)
                                .rev()
                                .take_while(|&x| edge(x, y))
                                .count();
                            let right = (cx..(cx + reach).min(w))
                                .take_while(|&x| edge(x, y))
                                .count();
                            left + right >= (sq_w * 2).max(scale.pixels(32.))
                        })
                        .collect();
                    let cols: Vec<bool> = (minx..=maxx)
                        .map(|x| {
                            let reach = (sq_h * 2).max(scale.pixels(32.));
                            let top = (cy.saturating_sub(reach)..cy)
                                .rev()
                                .take_while(|&y| edge(x, y))
                                .count();
                            let bottom = (cy..(cy + reach).min(h))
                                .take_while(|&y| edge(x, y))
                                .count();
                            top + bottom >= sq_h + scale.pixels(5.)
                        })
                        .collect();
                    for gy in miny..=maxy {
                        for gx in minx..=maxx {
                            if !rows[gy - miny]
                                && !cols[gx - minx]
                                && !px_cleanup_protected(
                                    gx,
                                    gy,
                                    w,
                                    h,
                                    hard_protected,
                                    soft_units,
                                    seg,
                                )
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_cleanup_keeps_the_faceplate_frame_inside_its_padded_search() {
        let mut image = RgbImage::from_pixel(200, 90, Rgb([192; 3]));
        for y in 20..=44 {
            for x in 10..=170 {
                let edge = matches!(y, 20 | 44) || matches!(x, 10 | 170);
                image.put_pixel(x, y, Rgb([if edge { 153 } else { 221 }; 3]));
            }
        }
        // The mode fill touches both horizontal edges. The surrounding canvas
        // must not turn the entire badge column into a protected static wall.
        for y in 21..=43 {
            for x in 132..=146 {
                image.put_pixel(x, y, Rgb([128; 3]));
            }
        }
        clean_status_badge_box(
            &mut image,
            BoxN {
                x: 135. / 200.,
                y: 27. / 90.,
                w: 8. / 200.,
                h: 14. / 90.,
            },
            "M",
            &[],
            &[],
            None,
        );
        assert_eq!(image.get_pixel(139, 33).0, [221; 3]);
        for x in 10..=170 {
            assert_eq!(image.get_pixel(x, 20).0, [153; 3]);
            assert_eq!(image.get_pixel(x, 44).0, [153; 3]);
        }
        assert_eq!(image.get_pixel(139, 46).0, [192; 3]);
    }
}
