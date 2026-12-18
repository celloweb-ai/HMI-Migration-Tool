use super::*;

/// Neutral surfaces and strokes retain contrast on Silver, ISA-101 and dark canvases.
struct ThemeProfile {
    canvas: [u8; 3],
    stroke: [u8; 3],
    border: [u8; 3],
    surface: [u8; 3],
    vessel: [u8; 3],
}
impl ThemeProfile {
    fn new(canvas: [u8; 3]) -> Self {
        if luma(canvas) < 96 {
            Self {
                canvas,
                stroke: [220; 3],
                border: [135; 3],
                surface: [58; 3],
                vessel: [50; 3],
            }
        } else {
            Self {
                canvas,
                stroke: [95; 3],
                border: [150; 3],
                surface: [221; 3],
                vessel: [210; 3],
            }
        }
    }
}

/// Convert colored/bluish HMI screens to the clean Honeywell Experion PKS / ISA-101 monochrome grayscale palette.
pub fn apply_experion_monochrome(img: &mut RgbImage, page: &Page, settings: &Settings) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w == 0 || h == 0 {
        return;
    }
    let protect_boxes = collect_protect_boxes(page);

    let dom_rgb = crate::processing::dominant(img);
    let canvas = settings.background.unwrap_or([luma(dom_rgb); 3]);
    let profile = ThemeProfile::new(canvas);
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
            if dom_dist(p) <= 2 {
                img.put_pixel(xx as u32, yy as u32, Rgb(profile.canvas));
                continue;
            }

            if s <= 24 && (lum <= luma(dom_rgb) || luma(dom_rgb) < 96) {
                let source = luma(dom_rgb) as f32;
                let coverage = if source < 96. && lum as f32 >= source {
                    (lum as f32 - source) / (255. - source).max(1.)
                } else {
                    1. - lum as f32 / source.max(1.)
                }
                .clamp(0., 1.);
                let ink = if luma(profile.canvas) < 96 && settings.contrast {
                    235.
                } else {
                    0.
                };
                img.put_pixel(
                    xx as u32,
                    yy as u32,
                    Rgb(profile
                        .canvas
                        .map(|v| (v as f32 + (ink - v as f32) * coverage).round() as u8)),
                );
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
                        profile.border
                    } else {
                        profile.stroke
                    };
                    img.put_pixel(xx as u32, yy as u32, Rgb(out));
                } else {
                    // Broad colored fill (blue active button / red-blue vessel) -> `#D2D2D2` neutral gray
                    img.put_pixel(xx as u32, yy as u32, Rgb(profile.vessel));
                }
                continue;
            }

            // Light indicator read box interiors (`~#C6C6C6..#E8E8E8` lighter than canvas) -> `#DDDDDD`
            if s < 28 && (200..=245).contains(&lum) && dom_dist(p) > 12 {
                img.put_pixel(xx as u32, yy as u32, Rgb(profile.surface));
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
                img.put_pixel(
                    xx as u32,
                    yy as u32,
                    Rgb(if luma(profile.canvas) < 96 {
                        [255 - shade; 3]
                    } else {
                        [shade; 3]
                    }),
                );
            }
        }
    }
}
