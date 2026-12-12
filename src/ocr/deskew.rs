//! Small-angle estimation from horizontal/vertical edge projections, independent of OCR.
use image::RgbImage;

pub(super) fn estimate(image: &RgbImage) -> Option<f32> {
    let (w, h) = image.dimensions();
    if w < 64 || h < 64 {
        return None;
    }
    let step = (w.max(h) / 1600).max(1);
    let scale = 1600. / w.max(h) as f32;
    let mut horizontal = Vec::new();
    let mut vertical = Vec::new();
    for y in (step..h - step).step_by(step as usize) {
        for x in (step..w - step).step_by(step as usize) {
            let gray = |x, y| crate::processing::luma(image.get_pixel(x, y).0) as i16;
            let gx = (gray(x + step, y) - gray(x - step, y)).unsigned_abs();
            let gy = (gray(x, y + step) - gray(x, y - step)).unsigned_abs();
            let point = (
                (x as f32 - w as f32 / 2.) * scale,
                (y as f32 - h as f32 / 2.) * scale,
            );
            if gy >= 24 && gy > gx * 2 {
                horizontal.push(point);
            }
            if gx >= 24 && gx > gy * 2 {
                vertical.push(point);
            }
        }
    }
    if horizontal.len() + vertical.len() < 100 {
        return None;
    }
    let scores: Vec<_> = (-20..=20)
        .map(|i| {
            let angle = i as f32 * 0.25;
            (angle, score(&horizontal, &vertical, angle))
        })
        .collect();
    let &(coarse, peak) = scores.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
    let mut distribution: Vec<_> = scores.iter().map(|s| s.1).collect();
    distribution.sort_by(f64::total_cmp);
    if peak < 1000. || peak < distribution[distribution.len() / 2] * 1.25 {
        return None;
    }
    let (angle, _) = (-5..=5)
        .map(|i| {
            let angle = (coarse + i as f32 * 0.05).clamp(-5., 5.);
            (angle, score(&horizontal, &vertical, angle))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    (angle.abs() < 4.95).then_some(if angle.abs() < 0.1 { 0. } else { angle })
}

fn score(horizontal: &[(f32, f32)], vertical: &[(f32, f32)], angle: f32) -> f64 {
    let slope = angle.to_radians().tan();
    let projection = |points: &[(f32, f32)], vertical: bool| {
        let mut bins = [0u32; 4096];
        let stride = (points.len() / 120000).max(1);
        for &(x, y) in points.iter().step_by(stride) {
            let position = if vertical {
                x + y * slope
            } else {
                y - x * slope
            };
            let index = (position + 2048.).round() as usize;
            if let Some(bin) = bins.get_mut(index) {
                *bin += 1;
            }
        }
        bins.into_iter()
            .map(|count| count as f64 * count.saturating_sub(1) as f64)
            .sum::<f64>()
    };
    projection(horizontal, false) + projection(vertical, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;
    #[test]
    fn rotated_process_lines_recover_angle_without_recognition() {
        let mut image = RgbImage::from_pixel(800, 600, Rgb([192; 3]));
        for y in [90, 200, 420, 510] {
            for x in 80..720 {
                image.put_pixel(x, y, Rgb([35; 3]));
                image.put_pixel(x, y + 1, Rgb([35; 3]));
            }
        }
        for x in [160, 350, 580] {
            for y in 70..550 {
                image.put_pixel(x, y, Rgb([35; 3]));
            }
        }
        for angle in [-3., 0., 2.5] {
            let rotated = crate::processing::rotate(&image, angle, [192; 3]);
            let result = estimate(&rotated).unwrap();
            assert!(
                (result - angle).abs() <= 0.2,
                "Expected {angle}, got {result}"
            );
        }
        assert!(estimate(&RgbImage::from_pixel(800, 600, Rgb([192; 3]))).is_none());
    }
}
