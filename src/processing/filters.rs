use super::*;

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
    if settings.denoise && settings.denoise_strength > 0 {
        *img = denoise_edges_with_strength(img, settings.denoise_strength);
    }
    apply_dark_boost(img, settings.dark_boost, bg);
    apply_unsharp_mask(img, settings, was_upscaled);
    if settings.experion_monochrome {
        apply_grayscale_guard(img);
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
                filters_applied: settings.applied_filters_summary(Some(bg), false),
            },
        );
    }
    let (x, y, w, h) = super::geometry::fit_rect(img.dimensions(), (out_w, out_h));
    let upscaled = w > img.width() || h > img.height();
    let mut resized = resize_exact(img, (w, h));

    // Explicit filters precede the final canvas snap, keeping letterbox pixels exact.
    let letterbox_bg = apply_post_filters_chain(&mut resized, bg, settings, upscaled);

    let mut canvas = RgbImage::from_pixel(out_w, out_h, Rgb(letterbox_bg));
    imageops::replace(&mut canvas, &resized, x as i64, y as i64);
    let report = PostProcessReport {
        #[cfg(test)]
        upscaled,
        filters_applied: settings.applied_filters_summary(Some(bg), upscaled),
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
        assert!(report.filters_applied.iter().any(|s| s.contains("#1E1E1E")));
        assert!(!report
            .filters_applied
            .iter()
            .any(|s| s.contains("Grayscale")));
    }
}
