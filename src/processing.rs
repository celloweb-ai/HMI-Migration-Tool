use crate::model::{BoxN, Kind, Page, Settings};
use image::{
    imageops::{self, FilterType},
    DynamicImage, Rgb, RgbImage,
};

pub fn crop(img: &DynamicImage, b: BoxN) -> DynamicImage {
    let x = (b.x * img.width() as f32)
        .round()
        .clamp(0., (img.width() - 1) as f32) as u32;
    let y = (b.y * img.height() as f32)
        .round()
        .clamp(0., (img.height() - 1) as f32) as u32;
    let w = (b.w * img.width() as f32).round().max(1.) as u32;
    let h = (b.h * img.height() as f32).round().max(1.) as u32;
    img.crop_imm(x, y, w.min(img.width() - x), h.min(img.height() - y))
}
pub fn dominant(img: &RgbImage) -> [u8; 3] {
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
pub fn auto_crop(img: &DynamicImage) -> BoxN {
    let small = img.thumbnail(1000, 1000).to_rgb8();
    let (w, h) = small.dimensions();
    if w < 20 || h < 20 {
        return BoxN::default();
    }
    // Find the broadest sustained non-white block, rather than isolated page text.
    let rows: Vec<_> = (0..h)
        .map(|y| {
            (0..w)
                .filter(|&x| {
                    let p = small.get_pixel(x, y);
                    p[0].min(p[1]).min(p[2]) < 220
                })
                .count() as f32
                / w as f32
        })
        .collect();
    let mut best = (0, 0);
    let mut begin = None;
    for y in 0..=h {
        if y < h && rows[y as usize] > 0.35 {
            if begin.is_none() {
                begin = Some(y);
            }
        } else if let Some(s) = begin.take() {
            if y - s > best.1 - best.0 {
                best = (s, y);
            }
        }
    }
    if best.1 - best.0 < h / 6 {
        return BoxN::default();
    }
    let mut left = w;
    let mut right = 0;
    for x in 0..w {
        let hits = (best.0..best.1)
            .filter(|&y| {
                let p = small.get_pixel(x, y);
                p[0].min(p[1]).min(p[2]) < 220
            })
            .count();
        if hits as f32 / (best.1 - best.0) as f32 > 0.3 {
            left = left.min(x);
            right = right.max(x);
        }
    }
    if right <= left || right - left < w / 4 {
        return BoxN::default();
    }
    let pad = 2;
    let x = left.saturating_sub(pad);
    let y = best.0.saturating_sub(pad);
    let r = (right + pad + 1).min(w);
    let b = (best.1 + pad).min(h);
    BoxN {
        x: x as f32 / w as f32,
        y: y as f32 / h as f32,
        w: (r - x) as f32 / w as f32,
        h: (b - y) as f32 / h as f32,
    }
}
fn distance(a: [u8; 3], b: [u8; 3]) -> i32 {
    (0..3)
        .map(|i| (a[i] as i32 - b[i] as i32).abs())
        .max()
        .unwrap()
}

pub fn clean(original: &DynamicImage, page: &Page, settings: &Settings) -> RgbImage {
    let mut img = crop(original, page.crop).to_rgb8();
    let old = dominant(&img);
    let bg = settings.background.unwrap_or(old);
    let (w, h) = img.dimensions();
    if settings.background.is_some() {
        for p in img.pixels_mut() {
            // Transfer neutral background while retaining the coverage of faint text/lines.
            // A broad threshold used to turn low-contrast foreground into solid background.
            let neutral =
                |color: [u8; 3]| color.iter().max().unwrap() - color.iter().min().unwrap() <= 10;
            if neutral(old) && neutral(p.0) && old[0] > 100 {
                let ink = 1. - luma(p.0) as f32 / luma(old).max(1) as f32;
                let foreground = if settings.contrast && luma(bg) < 100 {
                    235.
                } else {
                    0.
                };
                for c in 0..3 {
                    p[c] = (bg[c] as f32 + (foreground - bg[c] as f32) * ink)
                        .round()
                        .clamp(0., 255.) as u8;
                }
            } else if distance(p.0, old) <= 2 {
                *p = Rgb(bg);
            }
        }
    }
    let protected: Vec<_> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Protect || (r.kind == Kind::Value && !r.remove))
        .map(|r| r.rect.local(page.crop))
        .collect();
    for region in &page.regions {
        if region.kind == Kind::Value && !region.remove {
            continue;
        }
        if region.kind != Kind::Value && !(region.kind == Kind::Unit && !settings.keep_units) {
            continue;
        }
        let r = region.rect.local(page.crop);
        let x0 = (r.x * w as f32 - 1.).floor().clamp(0., w as f32) as u32;
        let y0 = (r.y * h as f32 - 1.).floor().clamp(0., h as f32) as u32;
        let x1 = ((r.x + r.w) * w as f32 + 1.).ceil().clamp(0., w as f32) as u32;
        let y1 = ((r.y + r.h) * h as f32 + 1.).ceil().clamp(0., h as f32) as u32;
        let fill = if settings.background.is_some() {
            bg
        } else {
            local_background(&img, x0, y0, x1, y1, old)
        };
        for y in y0..y1 {
            for x in x0..x1 {
                if !protected
                    .iter()
                    .any(|b| b.contains(x as f32 / w as f32, y as f32 / h as f32))
                {
                    img.put_pixel(x, y, Rgb(fill));
                }
            }
        }
    }
    if settings.denoise {
        img = denoise_edges(&img);
    }
    if settings.deskew && page.angle.abs() > 0.05 {
        img = rotate(&img, -page.angle, bg);
    }
    img
}
fn local_background(
    img: &RgbImage,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    fallback: [u8; 3],
) -> [u8; 3] {
    let mut values = vec![];
    for x in x0.saturating_sub(2)..(x1 + 2).min(img.width()) {
        for y in [y0.saturating_sub(2), (y1 + 1).min(img.height() - 1)] {
            values.push(img.get_pixel(x, y).0);
        }
    }
    for y in y0..y1 {
        for x in [x0.saturating_sub(2), (x1 + 1).min(img.width() - 1)] {
            values.push(img.get_pixel(x, y).0);
        }
    }
    if values.is_empty() {
        return fallback;
    }
    let mut out = [0; 3];
    for c in 0..3 {
        values.sort_unstable_by_key(|p| p[c]);
        out[c] = values[values.len() / 2][c];
    }
    out
}
pub fn denoise_edges(img: &RgbImage) -> RgbImage {
    use imageproc::filter::bilateral::{bilateral_filter, GaussianEuclideanColorDistance};
    bilateral_filter(img, 1, 1.2, GaussianEuclideanColorDistance::new(12.))
}
pub fn rotate(img: &RgbImage, degrees: f32, bg: [u8; 3]) -> RgbImage {
    use imageproc::geometric_transformations::{rotate_about_center, Border, Interpolation};
    if degrees.abs() < 0.001 {
        return img.clone();
    }
    rotate_about_center(
        img,
        degrees.to_radians(),
        Interpolation::Bicubic,
        Border::Constant(Rgb(bg)),
    )
}
fn luma(pixel: [u8; 3]) -> u8 {
    ((54 * pixel[0] as u32 + 183 * pixel[1] as u32 + 19 * pixel[2] as u32 + 128) >> 8) as u8
}

pub fn enhance_detail(image: &mut RgbImage, amount: u8) {
    if amount == 0 {
        return;
    }
    let gray = image::GrayImage::from_fn(image.width(), image.height(), |x, y| {
        image::Luma([luma(image.get_pixel(x, y).0)])
    });
    let blurred = imageproc::filter::gaussian_blur_f32(&gray, 0.85);
    let gain = amount.min(100) as f32 / 100.;
    let maximum = (4. + 14. * gain).round() as i16;
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let detail = gray.get_pixel(x, y)[0] as i16 - blurred.get_pixel(x, y)[0] as i16;
        // Ignore tiny scan fluctuations; cap overshoot to avoid bright/dark halos around glyphs.
        if detail.abs() < 3 {
            continue;
        }
        let delta = (detail as f32 * gain)
            .round()
            .clamp(-maximum as f32, maximum as f32) as i16;
        for channel in &mut pixel.0 {
            *channel = (*channel as i16 + delta).clamp(0, 255) as u8;
        }
    }
}

pub fn fit(img: &RgbImage, size: (u32, u32), bg: [u8; 3], settings: &Settings) -> RgbImage {
    let scale = (size.0 as f64 / img.width() as f64).min(size.1 as f64 / img.height() as f64);
    let w = (img.width() as f64 * scale).round().max(1.) as u32;
    let h = (img.height() as f64 * scale).round().max(1.) as u32;
    let mut resized = if img.dimensions() == (w, h) {
        img.clone()
    } else {
        let mut destination = RgbImage::new(w, h);
        let options = fast_image_resize::ResizeOptions::new().resize_alg(
            fast_image_resize::ResizeAlg::Convolution(fast_image_resize::FilterType::Lanczos3),
        );
        if fast_image_resize::Resizer::new()
            .resize(img, &mut destination, &options)
            .is_err()
        {
            destination = imageops::resize(img, w, h, FilterType::Lanczos3);
        }
        destination
    };
    if settings.sharpness {
        enhance_detail(&mut resized, settings.detail);
    }
    let mut canvas = RgbImage::from_pixel(size.0, size.1, Rgb(bg));
    imageops::replace(
        &mut canvas,
        &resized,
        ((size.0 - w) / 2) as i64,
        ((size.1 - h) / 2) as i64,
    );
    canvas
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Region, Source};
    #[test]
    fn background_transfer_preserves_faint_gray_lines() {
        let mut image = RgbImage::from_pixel(50, 50, Rgb([217; 3]));
        for x in 5..45 {
            image.put_pixel(x, 25, Rgb([195; 3]));
        }
        let page = Page::new(0, "line".into(), Source::Image("fixture".into()));
        let settings = Settings {
            sharpness: false,
            ..Settings::default()
        };
        let output = clean(&DynamicImage::ImageRgb8(image.clone()), &page, &settings);
        assert_eq!(output.get_pixel(20, 25).0, [195; 3]);
        assert_eq!(output.get_pixel(20, 20).0, [217; 3]);
        let dark = clean(
            &DynamicImage::ImageRgb8(image),
            &page,
            &Settings {
                background: Some([30; 3]),
                ..settings
            },
        );
        assert!(dark.get_pixel(20, 25)[0] > 40);
        assert_eq!(dark.get_pixel(20, 20).0, [30; 3]);
    }
    #[test]
    fn bilateral_preserves_single_pixel_pipes_and_reduces_flat_noise() {
        let mut image = RgbImage::from_fn(41, 41, |x, y| {
            Rgb([if (x + y) % 2 == 0 { 210 } else { 220 }; 3])
        });
        for y in 2..39 {
            image.put_pixel(20, y, Rgb([30; 3]));
        }
        let output = denoise_edges(&image);
        for y in 3..38 {
            assert!(
                output.get_pixel(20, y)[0] < 35,
                "one-pixel pipe must survive"
            );
        }
        let source_deviation: i32 = (5..15)
            .map(|x| (image.get_pixel(x, 10)[0] as i32 - 215).abs())
            .sum();
        let output_deviation: i32 = (5..15)
            .map(|x| (output.get_pixel(x, 10)[0] as i32 - 215).abs())
            .sum();
        assert!(output_deviation < source_deviation);
    }
    #[test]
    fn adaptive_detail_leaves_flat_colors_unchanged_and_caps_halos() {
        let mut flat = RgbImage::from_pixel(32, 32, Rgb([70, 120, 180]));
        let reference = flat.clone();
        enhance_detail(&mut flat, 100);
        assert_eq!(flat, reference);
        let mut edge = RgbImage::from_fn(32, 32, |x, _| Rgb([if x < 16 { 80 } else { 180 }; 3]));
        let before = edge.clone();
        enhance_detail(&mut edge, 100);
        assert!(edge.get_pixel(15, 16)[0] < before.get_pixel(15, 16)[0]);
        for (a, b) in edge.pixels().zip(before.pixels()) {
            for c in 0..3 {
                assert!((a[c] as i16 - b[c] as i16).abs() <= 18);
            }
        }
    }
    #[test]
    fn units_toggle_without_changing_original_or_tags() {
        let mut input = RgbImage::from_pixel(100, 100, Rgb([255, 255, 255]));
        for (x, y) in [(20, 20), (60, 60), (85, 85)] {
            input.put_pixel(x, y, Rgb([200, 0, 0]));
        }
        let original = DynamicImage::ImageRgb8(input);
        let mut p = Page::new(0, "p".into(), Source::Image("x".into()));
        p.regions = vec![
            Region {
                manual: false,
                remove: true,
                text: "14".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 0.1,
                    y: 0.1,
                    w: 0.2,
                    h: 0.2,
                },
            },
            Region {
                manual: false,
                remove: true,
                text: "bar".into(),
                kind: Kind::Unit,
                rect: BoxN {
                    x: 0.5,
                    y: 0.5,
                    w: 0.2,
                    h: 0.2,
                },
            },
        ];
        let mut s = Settings {
            background: Some([30, 30, 30]),
            ..Settings::default()
        };
        let a = clean(&original, &p, &s);
        s.keep_units = false;
        let b = clean(&original, &p, &s);
        assert_eq!(a.dimensions(), b.dimensions());
        assert_eq!(a.get_pixel(20, 20).0, [30, 30, 30]);
        assert_eq!(a.get_pixel(60, 60).0, [200, 0, 0]);
        assert_eq!(b.get_pixel(60, 60).0, [30, 30, 30]);
        assert_eq!(b.get_pixel(85, 85).0, [200, 0, 0]);
        assert_eq!(original.to_rgb8().get_pixel(0, 0).0, [255, 255, 255]);
        assert_eq!(p.regions.len(), 2);
        p.regions.push(Region {
            manual: false,
            remove: true,
            text: "protegido".into(),
            kind: Kind::Protect,
            rect: BoxN {
                x: 0.15,
                y: 0.15,
                w: 0.1,
                h: 0.1,
            },
        });
        let protected = clean(&original, &p, &s);
        assert_eq!(protected.get_pixel(20, 20).0, [200, 0, 0]);
    }
    #[test]
    fn letterbox_preserves_aspect() {
        let input = RgbImage::from_pixel(100, 100, Rgb([200, 0, 0]));
        let out = fit(
            &input,
            (160, 90),
            [30, 30, 30],
            &Settings {
                sharpness: false,
                ..Settings::default()
            },
        );
        assert_eq!(out.get_pixel(0, 45).0, [30, 30, 30]);
        assert_eq!(out.get_pixel(80, 45).0, [200, 0, 0]);
    }
    #[test]
    fn only_checked_values_are_removed_with_crop_and_overlapping_masks() {
        let mut source = RgbImage::from_pixel(100, 100, Rgb([255, 255, 255]));
        source.put_pixel(25, 40, Rgb([200, 0, 0]));
        source.put_pixel(55, 40, Rgb([200, 0, 0]));
        let original = DynamicImage::ImageRgb8(source);
        let mut page = Page::new(0, "source".into(), Source::Image("source.jpg".into()));
        page.crop = BoxN {
            x: 0.1,
            y: 0.2,
            w: 0.8,
            h: 0.6,
        };
        page.regions = vec![
            Region {
                manual: true,
                remove: true,
                text: "14.85".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 0.2,
                    y: 0.35,
                    w: 0.1,
                    h: 0.1,
                },
            },
            Region {
                manual: true,
                remove: false,
                text: "68.2".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 0.5,
                    y: 0.35,
                    w: 0.1,
                    h: 0.1,
                },
            },
            Region {
                manual: false,
                remove: true,
                text: "overlap".into(),
                kind: Kind::Value,
                rect: BoxN {
                    x: 0.48,
                    y: 0.33,
                    w: 0.15,
                    h: 0.15,
                },
            },
        ];
        let settings = Settings {
            background: None,
            deskew: false,
            denoise: false,
            sharpness: false,
            ..Default::default()
        };
        let result = clean(&original, &page, &settings);
        assert_eq!(result.dimensions(), (80, 60));
        assert_eq!(result.get_pixel(15, 20).0, [255, 255, 255]);
        assert_eq!(result.get_pixel(45, 20).0, [200, 0, 0]);
        assert_eq!(original.to_rgb8().get_pixel(25, 40).0, [200, 0, 0]);
        page.regions[0].remove = false;
        assert_eq!(
            clean(&original, &page, &settings).get_pixel(15, 20).0,
            [200, 0, 0]
        );
        page.regions[1].remove = true;
        assert_eq!(
            clean(&original, &page, &settings).get_pixel(45, 20).0,
            [255, 255, 255]
        );
    }
    #[test]
    fn detects_large_display_without_footer() {
        let mut img = RgbImage::from_pixel(1000, 1000, Rgb([255, 255, 255]));
        for y in 200..700 {
            for x in 100..900 {
                img.put_pixel(x, y, Rgb([30, 30, 30]));
            }
        }
        let b = auto_crop(&DynamicImage::ImageRgb8(img));
        assert!((b.x - 0.1).abs() < 0.01);
        assert!((b.y - 0.2).abs() < 0.01);
        assert!((b.h - 0.5).abs() < 0.01);
    }
}
