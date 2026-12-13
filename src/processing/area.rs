use super::*;

/// Automatic Area Filter: remove orphan micro-specks (display-relative area) around newly-cleaned OCR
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
    let scale = crate::cv::Scale::for_page(w, h, page);
    let pad = scale.pixels(5.);
    let halo = scale.pixels(1.);
    let search = scale.pixels(12.);
    let gap = scale.pixels(2.);
    let lead = scale.pixels(3.);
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
        let px0 = ((lr.x * w as f32).floor() as usize).saturating_sub(pad);
        let py0 = ((lr.y * h as f32).floor() as usize).saturating_sub(pad);
        let px1 = (((lr.x + lr.w) * w as f32).ceil() as usize + pad).min(w);
        let py1 = (((lr.y + lr.h) * h as f32).ceil() as usize + pad).min(h);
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
                if px_sat(p) <= 18
                    && if luma(dom) < 96 {
                        luma(p) <= luma(dom).saturating_add(80)
                    } else {
                        luma(p) >= luma(dom).saturating_sub(32)
                    }
                {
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
            if st.area == 0 || st.area >= scale.area(12.) || st.touches_edge {
                continue;
            }
            let gbx0 = px0 + st.minx;
            let gbx1 = px0 + st.maxx;
            let gby0 = py0 + st.miny;
            let gby1 = py0 + st.maxy;
            let touches_prot = (gbx0.saturating_sub(halo)..=(gbx1 + halo).min(w - 1)).any(|gx| {
                (gby0.saturating_sub(halo)..=(gby1 + halo).min(h - 1))
                    .any(|gy| px_protected(gx, gy, w, h, hard_protected, soft_units))
            });
            if touches_prot {
                continue;
            }
            let gcx = (gbx0 + gbx1) / 2;
            let gcy = (gby0 + gby1) / 2;
            let collinear_h = (gbx0.saturating_sub(search)..gbx0.saturating_sub(gap))
                .chain((gbx1 + lead)..=(gbx1 + search).min(w - 1))
                .any(|gx| color_dist(img.get_pixel(gx as u32, gcy as u32).0, local_bg) >= 24.0);
            let collinear_v = (gby0.saturating_sub(search)..gby0.saturating_sub(gap))
                .chain((gby1 + lead)..=(gby1 + search).min(h - 1))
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
