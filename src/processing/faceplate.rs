use super::*;

/// Remove solid dark-gray mode squares (`[M]`, `[M*]`) inside bright faceplates as well as thin
/// outline boxes around dynamic canvas badges (`SBY`, `DTY`, `[B]`, `SI`) without
/// erasing crossing process pipes or protected labels/units.
fn px_cleanup_protected(
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    hard: &[BoxN],
    soft: &[BoxN],
    static_points: &[(u32, u32)],
) -> bool {
    static_points.binary_search(&(x as u32, y as u32)).is_ok()
        || px_protected(x, y, w, h, hard, soft)
}

/// Half-open paint footprint of boxed badges, including the same scaled five
/// pixel padding used by cleanup. Source QA can inspect it before any mutation.
pub(super) fn boxed_footprint(img: &RgbImage, rect: BoxN, text: &str) -> Option<BoxN> {
    let up = text.trim().to_ascii_uppercase();
    if !rect.valid()
        || !matches!(
            up.as_str(),
            "MOS" | "ASUO" | "MSUO" | "SBY" | "DTY" | "B" | "SI"
        )
    {
        return None;
    }
    let (w, h) = img.dimensions();
    if w < 16 || h < 16 {
        return None;
    }
    let (a, b, c, d) = rect.to_pixel_rect(w, h);
    let pad = crate::cv::Scale::for_glyph(rect.h * h as f32).pixels(5.) as u32;
    let (left, top, right, bottom) = (
        a.saturating_sub(pad),
        b.saturating_sub(pad),
        (c + pad).min(w),
        (d + pad).min(h),
    );
    Some(BoxN {
        x: left as f32 / w as f32,
        y: top as f32 / h as f32,
        w: (right - left) as f32 / w as f32,
        h: (bottom - top) as f32 / h as f32,
    })
}

// The generic eraser can mistake the middle of a wide five-arm star for a
// pipe. Prove both halves of the mode token while the square is still intact.
// The extra ring is read-only. A crossing stroke or a protected pixel vetoes
// the entire operation, even when the OCR explicitly reads an asterisk.
pub(super) fn clear_mode_star(
    img: &mut RgbImage,
    rect: BoxN,
    hard: &[BoxN],
    units: &[BoxN],
    static_points: &[(u32, u32)],
) {
    let (w, h) = img.dimensions();
    let (x0, y0, x1, y1) = rect.to_pixel_rect(w, h);
    let glyph = y1 - y0;
    if !(20..=100).contains(&glyph) || !(glyph..=3 * glyph).contains(&(x1 - x0)) {
        return;
    }
    let Some(cell) = crate::cv::mode_cell::gray_cell(img, rect) else {
        return;
    };
    let Some(star) = crate::cv::mode_cell::adjacent_star(img, cell) else {
        return;
    };
    let (l, t, r, b) = star.to_pixel_rect(w, h);
    let (_, _, edge, _) = cell.to_pixel_rect(w, h);
    let pad = (glyph / 10).clamp(2, 4);
    if !rect.contains_center(cell)
        || !rect.contains_center(star)
        || l < edge + pad
        || t < y0 + pad
        || b + pad > y1
        || r > x1 + 2
        || r + pad > w
        || b + pad > h
    {
        return;
    }
    let mut ring = Vec::new();
    for y in t - pad..b + pad {
        for x in l - pad..r + pad {
            let p = img.get_pixel(x, y).0;
            if px_sat(p) > 40
                || px_cleanup_protected(
                    x as usize,
                    y as usize,
                    w as usize,
                    h as usize,
                    hard,
                    units,
                    static_points,
                )
            {
                return;
            }
            if y == t - pad || y + 1 == b + pad || x == l - pad || x + 1 == r + pad {
                if luma(p) < 160 {
                    return;
                }
                ring.push(p);
            }
        }
    }
    let bg = median_rgb_of(&ring, [0; 3]);
    if luma(bg) < 205 || px_sat(bg) > 12 {
        return;
    }
    for y in t..b {
        for x in l..r.min(x1) {
            if luma(img.get_pixel(x, y).0) < luma(bg) - 8 {
                img.put_pixel(x, y, Rgb(bg));
            }
        }
    }
}

/// `static_points` is the sorted source-reference geometry captured before any
/// status pass, not geometry inferred from an already modified badge footprint.
pub(super) fn clean_status_badge_box(
    img: &mut RgbImage,
    local_rect: BoxN,
    text: &str,
    hard_protected: &[BoxN],
    soft_units: &[BoxN],
    static_points: &[(u32, u32)],
) {
    if crate::safety::override_badge(text) {
        return;
    }
    let up = text.trim().to_ascii_uppercase();
    let is_flag = matches!(
        up.as_str(),
        "M" | "M*" | "A" | "A*" | "B" | "SI" | "SBY" | "DTY"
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
                                static_points,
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
                                    static_points,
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

    // 2. Removable boxed states; override plates are preserved above.
    if !matches!(up.as_str(), "SBY" | "DTY" | "B" | "SI") {
        return;
    }
    let tone = crate::cv::Tone::for_region(img, local_rect);
    let Some(footprint) = boxed_footprint(img, local_rect, text) else {
        return;
    };
    let (rx0, ry0, rx1, ry1) = footprint.to_pixel_rect(w as u32, h as u32);
    let (rx0, ry0, rx1, ry1) = (rx0 as usize, ry0 as usize, rx1 as usize, ry1 as usize);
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
    // Continuity uses the same sensitivity on both sides of the OCR boundary.
    // The stricter outside threshold authorizes erasure only; it must not hide
    // the continuation of a faint static pipe from the span checks.
    let structural_ink = |gx: usize, gy: usize| -> bool {
        let p = img.get_pixel(gx as u32, gy as u32).0;
        color_dist(p, canvas_bg) >= 6. && px_sat(p) <= 24
    };
    let removable_ink = |gx: usize, gy: usize| -> bool {
        let p = img.get_pixel(gx as u32, gy as u32).0;
        let inside = gx >= cx0 && gx < cx1 && gy >= cy0 && gy < cy1;
        color_dist(p, canvas_bg) >= if inside { 6. } else { 18. } && px_sat(p) <= 24
    };
    let mut to_clear = Vec::new();
    for gy in ry0..ry1 {
        for gx in rx0..rx1 {
            if px_cleanup_protected(gx, gy, w, h, hard_protected, soft_units, static_points)
                || !removable_ink(gx, gy)
            {
                continue;
            }
            let mut h_span = 1usize;
            for step in 1..=max_h_span {
                if gx >= step && structural_ink(gx - step, gy) {
                    h_span += 1;
                } else {
                    break;
                }
            }
            for step in 1..=max_h_span {
                if gx + step < w && structural_ink(gx + step, gy) {
                    h_span += 1;
                } else {
                    break;
                }
            }
            let mut v_span = 1usize;
            for step in 1..=max_v_span {
                if gy >= step && structural_ink(gx, gy - step) {
                    v_span += 1;
                } else {
                    break;
                }
            }
            for step in 1..=max_v_span {
                if gy + step < h && structural_ink(gx, gy + step) {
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
    fn mode_star_checks_cell_shape_crossings_and_source_protections() {
        let mut img = RgbImage::from_pixel(600, 240, Rgb([221; 3]));
        let rect = BoxN {
            x: 348. / 600.,
            y: 117. / 240.,
            w: 88. / 600.,
            h: 46. / 240.,
        };
        for y in 120..160 {
            for x in 350..390 {
                img.put_pixel(x, y, Rgb([128; 3]));
            }
        }
        for (dx, dy) in [(0., -14.), (-14., -3.), (14., -3.), (-8., 13.), (8., 13.)] {
            for offset in -2..=2 {
                imageproc::drawing::draw_line_segment_mut(
                    &mut img,
                    (415. + offset as f32, 138.),
                    (415. + dx + offset as f32, 138. + dy),
                    Rgb([20; 3]),
                );
            }
        }
        let mut cleared = img.clone();
        clear_mode_star(&mut cleared, rect, &[], &[], &[]);
        assert!(cleared.enumerate_pixels().all(|(x, y, p)| if x > 390 {
            p.0 == [221; 3]
        } else {
            p == img.get_pixel(x, y)
        }));
        for scenario in 0..5 {
            let mut copy = img.clone();
            if scenario == 0 {
                for x in 394..510 {
                    copy.put_pixel(x, 137, Rgb([85; 3]));
                }
            } else if scenario == 1 {
                for y in 120..160 {
                    for x in 350..390 {
                        copy.put_pixel(x, y, Rgb([221; 3]));
                    }
                }
            }
            let original = copy.clone();
            let protected = [rect];
            clear_mode_star(
                &mut copy,
                rect,
                if scenario == 2 { &protected } else { &[] },
                if scenario == 3 { &protected } else { &[] },
                if scenario == 4 { &[(415, 138)] } else { &[] },
            );
            assert_eq!(copy, original, "scenario {scenario}");
        }
    }

    #[test]
    fn source_static_reference_shields_dashes_in_status_padding_before_painting() {
        use ab_glyph::FontRef;
        use imageproc::drawing::draw_text_mut;
        let font =
            FontRef::try_from_slice(include_bytes!("../../runtime/models/NotoSans-Regular.ttf"))
                .unwrap();
        let rect = BoxN {
            x: 65. / 480.,
            y: 95. / 320.,
            w: 130. / 480.,
            h: 54. / 320.,
        };
        for timer in [false, true] {
            let mut source = RgbImage::from_pixel(480, 320, Rgb([192; 3]));
            draw_text_mut(&mut source, Rgb([182; 3]), 65, 95, 32., &font, "DTY");
            if timer {
                draw_text_mut(&mut source, Rgb([20; 3]), 220, 100, 30., &font, "02:00:00");
            }
            for top in [16, 52, 88, 124, 160, 196] {
                for y in top..top + 27 {
                    for x in 202..206 {
                        source.put_pixel(x, y, Rgb([95; 3]));
                    }
                }
            }
            let footprint = boxed_footprint(&source, rect, "DTY").unwrap();
            let (left, top, right, bottom) = footprint.to_pixel_rect(480, 320);
            assert!(left < 65 && top < 95 && right >= 206 && bottom > 149);
            let static_points = signals::dashed_vertical(&source, footprint, &[]);
            assert_eq!(
                static_points.len(),
                6 * 27 * 4,
                "source proof with timer={timer}"
            );
            // The old consumer, with no source geometry, really does cut the
            // independent dash. This fixture is not a vacuous mask assertion.
            let mut unguarded = source.clone();
            clean_status_badge_box(&mut unguarded, rect, "DTY", &[], &[], &[]);
            let damaged = static_points
                .iter()
                .filter(|&&(x, y)| unguarded.get_pixel(x, y) != source.get_pixel(x, y))
                .count();
            assert!(
                damaged >= 108,
                "old footprint did not exercise the regression"
            );
            let mut image = source.clone();
            clean_status_badge_box(&mut image, rect, "DTY", &[], &[], &static_points);
            for &(x, y) in &static_points {
                assert_eq!(
                    image.get_pixel(x, y),
                    source.get_pixel(x, y),
                    "source dash at {x},{y}"
                );
            }
            let mut removed = 0;
            for y in 95..149 {
                for x in 65..195 {
                    if source.get_pixel(x, y).0 == [182; 3] {
                        removed += 1;
                        assert!(color_dist(image.get_pixel(x, y).0, [192; 3]) <= 8.);
                    }
                }
            }
            assert!(removed > 30);
            for soft in [false, true] {
                let mut kept = source.clone();
                if soft {
                    clean_status_badge_box(&mut kept, rect, "DTY", &[], &[rect], &static_points);
                } else {
                    clean_status_badge_box(&mut kept, rect, "DTY", &[rect], &[], &static_points);
                }
                for y in 95..149 {
                    for x in 65..195 {
                        assert_eq!(
                            kept.get_pixel(x, y),
                            source.get_pixel(x, y),
                            "kept core {x},{y}"
                        );
                    }
                }
                for &(x, y) in &static_points {
                    assert_eq!(kept.get_pixel(x, y), source.get_pixel(x, y));
                }
            }
        }
        let blank = RgbImage::from_pixel(480, 320, Rgb([192; 3]));
        assert!(boxed_footprint(&blank, rect, "M").is_none());
        assert!(boxed_footprint(&blank, rect, "TITLE").is_none());
        for label in ["MOS", "ASUO", "MSUO", "SBY", "DTY", "B", "SI"] {
            assert!(boxed_footprint(&blank, rect, label).is_some());
        }
    }

    fn faint_badge(canvas: u8, ink: u8, label: &str) -> (RgbImage, BoxN) {
        use ab_glyph::FontRef;
        use imageproc::drawing::draw_text_mut;
        let mut image = RgbImage::from_pixel(240, 160, Rgb([canvas; 3]));
        let font =
            FontRef::try_from_slice(include_bytes!("../../runtime/models/NotoSans-Regular.ttf"))
                .unwrap();
        draw_text_mut(&mut image, Rgb([ink; 3]), 80, 60, 28., &font, label);
        let rect = BoxN {
            x: 80. / 240.,
            y: 60. / 160.,
            w: 80. / 240.,
            h: 40. / 160.,
        };
        (image, rect)
    }

    #[test]
    fn override_badges_retain_text_and_all_four_edges_without_external_masks() {
        for label in ["MOS", "ASUO", "MSUO"] {
            for (canvas, ink) in [(192, 182), (63, 225)] {
                let (mut image, rect) = faint_badge(canvas, ink, label);
                for y in 58..=101 {
                    for x in 78..=161 {
                        if matches!(y, 58 | 101) || matches!(x, 78 | 161) {
                            image.put_pixel(x, y, Rgb([135; 3]));
                        }
                    }
                }
                let source = image.clone();
                clean_status_badge_box(&mut image, rect, label, &[], &[], &[]);
                assert_eq!(image, source, "badge {label} on canvas {canvas}");
            }
        }
    }

    #[test]
    fn weak_status_ink_is_removed_without_structural_continuation() {
        for (canvas, ink) in [(192, 182), (63, 73)] {
            let (mut image, rect) = faint_badge(canvas, ink, "SBY");
            let original = image.clone();
            let original_core = original.pixels().filter(|p| p.0 == [ink; 3]).count();
            assert!(original_core > 30);
            clean_status_badge_box(&mut image, rect, "SBY", &[], &[], &[]);
            for (x, y, before) in original.enumerate_pixels() {
                if (80..160).contains(&x) && (60..100).contains(&y) {
                    assert!(
                        color_dist(image.get_pixel(x, y).0, [canvas; 3]) <= 8.,
                        "residual status at {x},{y}, canvas={canvas}"
                    );
                } else {
                    assert_eq!(image.get_pixel(x, y), before);
                }
            }
            for soft in [false, true] {
                let mut protected = original.clone();
                if soft {
                    clean_status_badge_box(&mut protected, rect, "SBY", &[], &[rect], &[]);
                } else {
                    clean_status_badge_box(&mut protected, rect, "SBY", &[rect], &[], &[]);
                }
                assert_eq!(protected, original);
            }
        }
    }

    #[test]
    fn weak_horizontal_and_vertical_pipes_remain_continuous_across_status() {
        for (canvas, ink) in [(192, 182), (63, 73)] {
            for horizontal in [false, true] {
                let (mut image, rect) = faint_badge(canvas, ink, "SBY");
                if horizontal {
                    for x in 20..225 {
                        image.put_pixel(x, 82, Rgb([ink; 3]));
                    }
                } else {
                    for y in 20..145 {
                        image.put_pixel(110, y, Rgb([ink; 3]));
                    }
                }
                let original = image.clone();
                clean_status_badge_box(&mut image, rect, "SBY", &[], &[], &[]);
                let mut erased_glyph = 0;
                for (x, y, before) in original.enumerate_pixels() {
                    let pipe = if horizontal {
                        y == 82 && (20..225).contains(&x)
                    } else {
                        x == 110 && (20..145).contains(&y)
                    };
                    if pipe {
                        assert_eq!(
                            image.get_pixel(x, y),
                            before,
                            "pipe cut at {x},{y}, horizontal={horizontal}, canvas={canvas}"
                        );
                    } else if before.0 == [ink; 3] {
                        erased_glyph += 1;
                        assert!(
                            color_dist(image.get_pixel(x, y).0, [canvas; 3]) <= 8.,
                            "Dynamic status must remain removable beside the pipe at {x},{y}"
                        );
                    }
                }
                assert!(erased_glyph > 30);
            }
        }
    }

    #[test]
    fn bounded_status_uses_its_field_polarity_instead_of_the_outer_canvas() {
        for (outer, field, ink) in [(30, 221, 182), (221, 30, 225)] {
            let (glyphs, rect) = faint_badge(field, ink, "SBY");
            let mut image = RgbImage::from_pixel(240, 160, Rgb([outer; 3]));
            for y in 40..115 {
                for x in 60..190 {
                    image.put_pixel(x, y, *glyphs.get_pixel(x, y));
                }
            }
            let original = image.clone();
            clean_status_badge_box(&mut image, rect, "SBY", &[], &[], &[]);
            for (x, y, before) in original.enumerate_pixels() {
                if (80..160).contains(&x) && (60..100).contains(&y) {
                    assert!(
                        color_dist(image.get_pixel(x, y).0, [field; 3]) <= 8.,
                        "field={field}, outer={outer}, at {x},{y}"
                    );
                } else {
                    assert_eq!(image.get_pixel(x, y), before);
                }
            }
        }
    }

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
            &[],
        );
        assert_eq!(image.get_pixel(139, 33).0, [221; 3]);
        for x in 10..=170 {
            assert_eq!(image.get_pixel(x, 20).0, [153; 3]);
            assert_eq!(image.get_pixel(x, 44).0, [153; 3]);
        }
        assert_eq!(image.get_pixel(139, 46).0, [192; 3]);
    }
}
