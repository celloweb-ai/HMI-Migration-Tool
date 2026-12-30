//! Image primitives shared by recognition, rendering and QA. No pipeline dependencies.
use image::{Rgb, RgbImage};

pub(crate) fn dominant(img: &RgbImage) -> [u8; 3] {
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

pub(crate) fn rotate(img: &RgbImage, degrees: f32, bg: [u8; 3]) -> RgbImage {
    use imageproc::geometric_transformations::{
        rotate_about_center_no_crop, Border, Interpolation,
    };
    if degrees.abs() < 0.001 || img.width() == 0 || img.height() == 0 {
        return img.clone();
    }
    rotate_about_center_no_crop(
        img,
        degrees.to_radians(),
        Interpolation::Bicubic,
        Border::Constant(Rgb(bg)),
    )
}

pub(crate) fn luma(pixel: [u8; 3]) -> u8 {
    ((54 * pixel[0] as u32 + 183 * pixel[1] as u32 + 19 * pixel[2] as u32 + 128) >> 8) as u8
}

pub(crate) fn color_dist(a: [u8; 3], b: [u8; 3]) -> f32 {
    let dr = a[0] as f32 - b[0] as f32;
    let dg = a[1] as f32 - b[1] as f32;
    let db = a[2] as f32 - b[2] as f32;
    (dr * dr + dg * dg + db * db).sqrt()
}

pub(crate) fn resize_exact(source: &RgbImage, size: (u32, u32)) -> RgbImage {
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
        destination = image::imageops::resize(
            source,
            size.0,
            size.1,
            image::imageops::FilterType::Lanczos3,
        );
    }
    destination
}

pub(crate) fn ring(source: &RgbImage, (a, b, c, d): (u32, u32, u32, u32)) -> Vec<[u8; 3]> {
    let gap = ((c - a).min(d - b) / 4).clamp(4, 12);
    let pad = gap * 2 + 4;
    let mut samples = Vec::new();
    for y in b.saturating_sub(pad)..(d + pad).min(source.height()) {
        for x in a.saturating_sub(pad)..(c + pad).min(source.width()) {
            // The near edge may be a bright bevel or thick rail. Read the
            // surrounding surface beyond that edge, not the contour itself.
            if (a.saturating_sub(gap)..c + gap).contains(&x)
                && (b.saturating_sub(gap)..d + gap).contains(&y)
            {
                continue;
            }
            let p = source.get_pixel(x, y).0;
            if px_sat(p) <= 18 {
                samples.push(p);
            }
        }
    }
    samples
}

/// Use a real nearby light surface; a dark/tinted canvas cannot turn a cleared
/// chamber back into a dark fill. This changes surfaces only, never the canvas.
pub(crate) fn light_surface(
    source: &RgbImage,
    bounds: (u32, u32, u32, u32),
    fallback: [u8; 3],
) -> [u8; 3] {
    let surrounding = ring(source, bounds);
    let samples: Vec<_> = surrounding
        .iter()
        .copied()
        .filter(|&p| luma(p) >= 180)
        .collect();
    let fallback = if px_sat(fallback) <= 18 && luma(fallback) >= 180 {
        fallback
    } else {
        [192; 3]
    };
    if samples.len() >= 8 && samples.len() * 2 >= surrounding.len() {
        median_rgb_of(&samples, fallback)
    } else {
        fallback
    }
}

pub(crate) fn color_dist_f(a: [u8; 3], b: [f32; 3]) -> f32 {
    let dr = a[0] as f32 - b[0];
    let dg = a[1] as f32 - b[1];
    let db = a[2] as f32 - b[2];
    (dr * dr + dg * dg + db * db).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_statistics_keep_rounding_tie_breaks_and_fallbacks() {
        assert_eq!(luma([200, 100, 50]), 117);
        assert_eq!(luma([255; 3]), 255);
        assert_eq!(px_sat([255, 80, 0]), 255);
        assert_eq!(px_sat([31; 3]), 0);
        assert_eq!(median_rgb_of(&[], [17; 3]), [17; 3]);
        assert_eq!(median_rgb_of(&[[4, 1, 10], [2, 7, 5]], [0; 3]), [4, 7, 10]);
        assert_eq!(dominant(&RgbImage::new(0, 0)), [255; 3]);
        let img = RgbImage::from_fn(4, 1, |x, _| {
            Rgb([[0; 3], [80; 3], [0; 3], [83; 3]][x as usize])
        });
        assert_eq!(dominant(&img), [82; 3]);
    }

    #[test]
    fn tiny_rotation_and_exact_resize_keep_all_channels() {
        let img = RgbImage::from_fn(5, 3, |x, y| Rgb([x as u8, y as u8, 231]));
        assert_eq!(rotate(&img, -0.0009, [255; 3]), img);
        assert_eq!(resize_exact(&img, img.dimensions()), img);
        let empty = RgbImage::new(0, 3);
        assert_eq!(rotate(&empty, 15., [255; 3]), empty);
    }
}
