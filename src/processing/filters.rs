use super::*;

/// Legacy background normalization needs spatial evidence: repeated faint ink
/// along any principal direction is structure, even four RGB levels below canvas.
pub(crate) fn apply_background_snap(img: &mut RgbImage, target_bg: [u8; 3]) {
    let (w, h) = img.dimensions();
    let source = img.clone();
    let candidate = |p: [u8; 3]| p.iter().zip(target_bg).all(|(a, b)| a.abs_diff(b) <= 4);
    for y in 0..h {
        for x in 0..w {
            let p = source.get_pixel(x, y).0;
            if !candidate(p) || p == target_bg {
                continue;
            }
            let structure = [(1, 0), (0, 1), (1, 1), (1, -1)]
                .into_iter()
                .any(|(dx, dy)| {
                    let mut count = 1;
                    for direction in [-1, 1] {
                        for step in 1..=4 {
                            let nx = x as i64 + dx * direction * step;
                            let ny = y as i64 + dy * direction * step;
                            if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                                break;
                            }
                            let other = source.get_pixel(nx as u32, ny as u32).0;
                            if other == target_bg
                                || !other.iter().zip(p).all(|(a, b)| a.abs_diff(b) <= 1)
                            {
                                break;
                            }
                            count += 1;
                        }
                    }
                    let mut thickness = 1;
                    for direction in [-1, 1] {
                        for step in 1..=4 {
                            let nx = x as i64 - dy * direction * step;
                            let ny = y as i64 + dx * direction * step;
                            if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                                break;
                            }
                            let other = source.get_pixel(nx as u32, ny as u32).0;
                            if other == target_bg
                                || !other.iter().zip(p).all(|(a, b)| a.abs_diff(b) <= 1)
                            {
                                break;
                            }
                            thickness += 1;
                        }
                    }
                    count >= 4 && thickness <= 3
                });
            if !structure {
                img.put_pixel(x, y, Rgb(target_bg));
            }
        }
    }
}

/// Pipeline stage [Dark-Boost]: smoothly deepens pixels with `luma < 110` (`strength` 0..=100%)
/// so tags, valves, and lines gain contrast without affecting `#C0C0C0` canvas or `#DDDDDD` faceplates.
pub(crate) fn apply_dark_boost(img: &mut RgbImage, strength: u8, bg: [u8; 3]) {
    if strength == 0 {
        return;
    }
    let gain = strength.min(100) as f32 / 100.0;
    for px in img.pixels_mut() {
        let l = luma(px.0);
        if l >= 110 || px.0.iter().zip(bg).all(|(a, b)| a.abs_diff(b) <= 4) {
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

/// Opt-in unsharp masking with a bounded halo and explicit strength/radius.
pub(crate) fn apply_unsharp_mask(img: &mut RgbImage, settings: &Settings, _was_upscaled: bool) {
    let active_strength = if settings.sharpness {
        settings.detail.min(100)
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
    // Protect existing strong transitions plus the blur footprint. Soft edges
    // still gain definition; a clean one-pixel line never acquires a bright ring.
    let mut edges = image::GrayImage::new(img.width(), img.height());
    for y in 0..img.height() {
        for x in 0..img.width() {
            let p = img.get_pixel(x, y).0;
            let strong = [
                (x.saturating_sub(1), y),
                ((x + 1).min(img.width() - 1), y),
                (x, y.saturating_sub(1)),
                (x, (y + 1).min(img.height() - 1)),
            ]
            .iter()
            .any(|&(nx, ny)| {
                p.iter()
                    .zip(img.get_pixel(nx, ny).0)
                    .any(|(a, b)| a.abs_diff(b) >= 48)
            });
            if strong {
                edges.put_pixel(x, y, image::Luma([255]));
            }
        }
    }
    let edges = imageproc::morphology::dilate(
        &edges,
        imageproc::distance_transform::Norm::LInf,
        (sigma * 2.).ceil() as u8,
    );
    let raw_sharp = imageops::unsharpen(img, sigma, 4);
    for ((dst, sharp), edge) in img.pixels_mut().zip(raw_sharp.pixels()).zip(edges.pixels()) {
        if edge[0] > 0 {
            continue;
        }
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
pub(crate) fn apply_grayscale_guard(img: &mut RgbImage, bg: [u8; 3]) {
    for px in img.pixels_mut() {
        let s = px_sat(px.0);
        if (4..=45).contains(&s) && !px.0.iter().zip(bg).all(|(a, b)| a.abs_diff(b) <= 4) {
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
    if settings.denoise && settings.denoise_strength > 0 {
        *img = denoise_edges_with_strength(img, settings.denoise_strength);
    }
    apply_dark_boost(img, settings.dark_boost, bg);
    apply_unsharp_mask(img, settings, was_upscaled);
    if settings.experion_monochrome {
        apply_grayscale_guard(img, bg);
    }
    if settings.background_snap {
        apply_background_snap(img, bg);
    }
    bg
}

#[derive(Clone, Debug, Default)]
pub struct PostProcessReport {
    #[cfg(test)]
    pub upscaled: bool,
    pub filters_applied: Vec<String>,
    pub protected_pixels_checked: usize,
    pub restored_protected_pixels: usize,
    pub damaged_protected_pixels: usize,
    pub neutral_fill: Option<crate::neutral_fill::Report>,
    pub(super) protected_final_mask: Option<image::GrayImage>,
}

#[cfg(test)]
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
        filters_applied: settings.applied_filters_summary(Some(bg), was_upscaled),
        ..PostProcessReport::default()
    }
}

pub fn fit_with_report(
    img: &RgbImage,
    size: (u32, u32),
    bg: [u8; 3],
    settings: &Settings,
) -> (RgbImage, PostProcessReport) {
    fit_with_protection(img, size, bg, settings, None)
}

pub(super) fn fit_with_protection(
    img: &RgbImage,
    size: (u32, u32),
    bg: [u8; 3],
    settings: &Settings,
    protected: Option<&image::GrayImage>,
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
                filters_applied: settings.applied_filters_summary(Some(bg), false),
                ..PostProcessReport::default()
            },
        );
    }
    let (x, y, w, h) = super::geometry::fit_rect(img.dimensions(), (out_w, out_h));
    let upscaled = w > img.width() || h > img.height();
    // Denoising newly interpolated pixels is needlessly expensive for small
    // inputs. Treat their native noise first, then preserve the same source
    // masks and fit once. Large originals retain the bounded output-size pass.
    let before_upscale = settings.denoise
        && settings.denoise_strength > 0
        && u64::from(img.width()) * u64::from(img.height()) < u64::from(w) * u64::from(h);
    let mut local = settings.clone();
    let mut filtered;
    let source = if before_upscale {
        filtered = denoise_edges_with_strength(img, settings.denoise_strength);
        if let Some(mask) = protected {
            for ((pixel, original), keep) in
                filtered.pixels_mut().zip(img.pixels()).zip(mask.pixels())
            {
                if keep[0] > 0 {
                    *pixel = *original;
                }
            }
        }
        local.denoise = false;
        &filtered
    } else {
        img
    };
    let mut resized = resize_exact(source, (w, h));

    let mask = protected.map(|source| {
        let mut target = image::GrayImage::new(w, h);
        let options = fast_image_resize::ResizeOptions::new().resize_alg(
            fast_image_resize::ResizeAlg::Convolution(fast_image_resize::FilterType::Lanczos3),
        );
        if fast_image_resize::Resizer::new()
            .resize(source, &mut target, &options)
            .is_err()
        {
            target = imageops::resize(source, w, h, FilterType::Lanczos3);
        }
        target
    });
    let finishing = (settings.denoise && settings.denoise_strength > 0)
        || settings.dark_boost > 0
        || (settings.sharpness && settings.detail > 0)
        || settings.experion_monochrome
        || settings.background_snap;
    let reference = (finishing && mask.is_some()).then(|| resized.clone());
    // Explicit filters precede the final canvas snap, keeping letterbox pixels exact.
    let letterbox_bg = apply_post_filters_chain(&mut resized, bg, &local, upscaled);

    let mut protected_pixels_checked = 0;
    let mut restored_protected_pixels = 0;
    let mut damaged_protected_pixels = 0;
    if let Some(mask) = &mask {
        for (index, keep) in mask.pixels().enumerate().filter(|(_, p)| p[0] > 0) {
            let _ = keep;
            protected_pixels_checked += 1;
            if let Some(reference) = &reference {
                let (x, y) = (index as u32 % w, index as u32 / w);
                if resized.get_pixel(x, y) != reference.get_pixel(x, y) {
                    restored_protected_pixels += 1;
                    resized.put_pixel(x, y, *reference.get_pixel(x, y));
                }
                damaged_protected_pixels +=
                    usize::from(resized.get_pixel(x, y) != reference.get_pixel(x, y));
            }
        }
    }
    let mut canvas = RgbImage::from_pixel(out_w, out_h, Rgb(letterbox_bg));
    imageops::replace(&mut canvas, &resized, x as i64, y as i64);
    let protected_final_mask = mask.map(|mask| {
        let mut canvas = image::GrayImage::new(out_w, out_h);
        imageops::replace(&mut canvas, &mask, x as i64, y as i64);
        // QA must include the resampler's support around intentional semantic
        // colors. Ringing outside a kept plate is not a surviving alarm. This
        // provenance mask does not extend removal or restoration operations.
        if canvas.pixels().any(|p| p[0] > 8) {
            let scale = (w as f32 / img.width() as f32)
                .max(h as f32 / img.height() as f32)
                .max(1.);
            let support = (3. * scale).ceil().min(255.) as u8;
            canvas = imageproc::morphology::dilate(
                &canvas,
                imageproc::distance_transform::Norm::LInf,
                support,
            );
        }
        canvas
    });
    let report = PostProcessReport {
        #[cfg(test)]
        upscaled,
        filters_applied: settings.applied_filters_summary(Some(bg), upscaled),
        protected_pixels_checked,
        restored_protected_pixels,
        damaged_protected_pixels,
        protected_final_mask,
        neutral_fill: None,
    };
    (canvas, report)
}

#[cfg(test)]
pub(crate) fn fit(img: &RgbImage, size: (u32, u32), bg: [u8; 3], settings: &Settings) -> RgbImage {
    fit_with_report(img, size, bg, settings).0
}

pub(super) fn resize_exact(source: &RgbImage, size: (u32, u32)) -> RgbImage {
    if source.dimensions() == size {
        return source.clone();
    }
    let mut destination = RgbImage::new(size.0, size.1);
    if source.width() == 0 || source.height() == 0 {
        return destination;
    }
    let options = fast_image_resize::ResizeOptions::new().resize_alg(
        fast_image_resize::ResizeAlg::Convolution(fast_image_resize::FilterType::Lanczos3),
    );
    if fast_image_resize::Resizer::new()
        .resize(source, &mut destination, &options)
        .is_err()
    {
        destination = imageops::resize(source, size.0, size.1, FilterType::Lanczos3);
    }
    destination
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_snap_reduces_flat_noise_but_preserves_faint_solid_and_dashed_lines() {
        let mut img = RgbImage::from_fn(160, 100, |x, y| {
            Rgb([190 + ((x * 17 + y * 31) % 5) as u8; 3])
        });
        for x in 10..150 {
            img.put_pixel(x, 20, Rgb([188; 3]));
        }
        for x in 10..150 {
            if x % 12 < 6 {
                img.put_pixel(x, 40, Rgb([188; 3]));
            }
        }
        for y in 10..90 {
            img.put_pixel(155, y, Rgb([20; 3]));
        }
        let before = img.pixels().filter(|p| p[0] != 192).count();
        apply_background_snap(&mut img, [192; 3]);
        for x in 10..150 {
            assert_eq!(img.get_pixel(x, 20).0, [188; 3]);
            if x % 12 < 6 {
                assert_eq!(img.get_pixel(x, 40).0, [188; 3]);
            }
        }
        for y in 10..90 {
            assert_eq!(img.get_pixel(155, y).0, [20; 3]);
        }
        assert!(img.pixels().filter(|p| p[0] != 192).count() < before / 2);
        if let Some(dir) = std::env::var_os("HMI_TEST_FIDELITY_DIR") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::create_dir_all(&dir).unwrap();
            img.save(dir.join("legacy-snap-lines-after.png")).unwrap();
        }
    }
    #[test]
    fn unsharp_keeps_clean_edges_exact_and_improves_a_soft_edge() {
        let source = RgbImage::from_fn(160, 100, |x, y| {
            Rgb([if (40..120).contains(&x) && (35..65).contains(&y) {
                32
            } else {
                192
            }; 3])
        });
        let settings = Settings {
            sharpness: true,
            detail: 40,
            unsharp_radius: 1.1,
            ..Settings::default()
        };
        let mut clean = source.clone();
        apply_unsharp_mask(&mut clean, &settings, false);
        assert_eq!(clean, source, "A clean edge must not acquire halos");
        let blurred = imageops::blur(&source, 1.4);
        let mut improved = blurred.clone();
        apply_unsharp_mask(&mut improved, &settings, false);
        let error = |img: &RgbImage| {
            img.pixels()
                .zip(source.pixels())
                .map(|(a, b)| i64::from(a[0].abs_diff(b[0])).pow(2))
                .sum::<i64>()
        };
        assert!(error(&improved) < error(&blurred));
        if let Some(dir) = std::env::var_os("HMI_TEST_FIDELITY_DIR") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::create_dir_all(&dir).unwrap();
            source.save(dir.join("sharp-clean-source.png")).unwrap();
            clean.save(dir.join("sharp-clean-after.png")).unwrap();
            blurred.save(dir.join("sharp-blurred-source.png")).unwrap();
            improved.save(dir.join("sharp-blurred-after.png")).unwrap();
            let mut times = Vec::new();
            for radius in [1.1, 2.0] {
                let start = std::time::Instant::now();
                let mut output = blurred.clone();
                let mut settings = settings.clone();
                settings.unsharp_radius = radius;
                apply_unsharp_mask(&mut output, &settings, false);
                times.push(serde_json::json!({"radius":radius,"milliseconds":start.elapsed().as_secs_f64()*1000.}));
            }
            std::fs::write(
                dir.join("sharp-radius-times.json"),
                serde_json::to_vec_pretty(&times).unwrap(),
            )
            .unwrap();
        }
    }
    #[test]
    fn default_filters_keep_tinted_strokes_and_dark_background_exact() {
        let settings = Settings::default();
        assert!(!settings.sharpness && settings.detail == 0);
        let mut image = RgbImage::from_pixel(40, 40, Rgb([192; 3]));
        image.put_pixel(20, 20, Rgb([180, 150, 150]));
        apply_post_filters_chain(&mut image, [192; 3], &settings, true);
        assert_eq!(image.get_pixel(20, 20).0, [180, 150, 150]);
        let mut dark = RgbImage::from_pixel(40, 40, Rgb([30; 3]));
        let report = apply_post_filters_proxy(
            &mut dark,
            [30; 3],
            &Settings {
                dark_boost: 100,
                sharpness: true,
                detail: 70,
                ..settings
            },
            true,
        );
        assert!(dark.pixels().all(|p| p.0 == [30; 3]));
        assert!(!report
            .filters_applied
            .iter()
            .any(|s| s.contains("Background Snap")));
        assert!(!report
            .filters_applied
            .iter()
            .any(|s| s.contains("Grayscale")));
    }
}
