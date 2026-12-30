//! Bounded pixel evidence for quality findings that have no OCR occurrence.
use super::*;
use std::collections::HashSet;

pub(super) fn locate(
    image: &RgbImage,
    report: &QaGateReport,
    geometry: &crate::image_geometry::ImageGeometry,
    protected: &[BoxN],
    semantic: Option<&image::GrayImage>,
    title_height: u32,
    canvas: [u8; 3],
) -> Vec<PixelFinding> {
    let names = [
        "pixels vermelhos residuais",
        "pixels amarelos residuais",
        "pixels ciano residuais",
    ];
    let wanted = names.map(|name| report.reasons.iter().any(|r| r.starts_with(name)));
    if !wanted.into_iter().any(|v| v) {
        return Vec::new();
    }
    let (w, h) = image.dimensions();
    let mut points = HashSet::new();
    for (x, y, pixel) in image.enumerate_pixels() {
        if y < title_height || matches_canvas(pixel.0, canvas) {
            continue;
        }
        let [r, g, b] = pixel.0;
        let color = if crate::cv::is_red(pixel.0) {
            0
        } else if r > 160 && g > 130 && b < 95 {
            1
        } else if g > 100 && b > 100 && r < 90 && g > r.saturating_add(25) {
            2
        } else {
            continue;
        };
        if !wanted[color]
            || semantic
                .is_some_and(|m| m.dimensions() == image.dimensions() && m.get_pixel(x, y)[0] > 8)
            || is_protected_pixel(x as usize, y as usize, w as usize, h as usize, protected)
        {
            continue;
        }
        // A severely contaminated page stays a global finding; never report a
        // sampled subset as if it located all defects or allocate an image mask.
        if points.len() >= 65_536 {
            return Vec::new();
        }
        points.insert((x, y, color));
    }
    let mut found = Vec::new();
    while let Some(&start) = points.iter().next() {
        points.remove(&start);
        let mut stack = vec![start];
        let (mut x0, mut y0, mut x1, mut y1) = (start.0, start.1, start.0, start.1);
        let mut count = 0;
        while let Some((x, y, color)) = stack.pop() {
            count += 1;
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if let (Some(nx), Some(ny)) =
                        (x.checked_add_signed(dx), y.checked_add_signed(dy))
                    {
                        if points.remove(&(nx, ny, color)) {
                            stack.push((nx, ny, color));
                        }
                    }
                }
            }
        }
        if count < 3 {
            continue;
        }
        let (a, b, c, d) = (
            x0.saturating_sub(3),
            y0.saturating_sub(3),
            (x1 + 4).min(w),
            (y1 + 4).min(h),
        );
        let rect = BoxN {
            x: a as f32 / w as f32,
            y: b as f32 / h as f32,
            w: (c - a) as f32 / w as f32,
            h: (d - b) as f32 / h as f32,
        };
        if let Some(rect) = geometry.unmap_rect(rect) {
            found.push(PixelFinding {
                component: None,
                reason: names[start.2].into(),
                rect,
                pixels: count,
            });
        }
    }
    found.sort_by(|a, b| {
        a.rect
            .y
            .total_cmp(&b.rect.y)
            .then_with(|| a.rect.x.total_cmp(&b.rect.x))
            .then_with(|| a.reason.cmp(&b.reason))
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pixel_findings_map_to_source_and_skip_protected_and_semantic_pixels() {
        let mut image = RgbImage::from_pixel(300, 200, Rgb([192; 3]));
        for (a, b) in [(50, 60), (150, 60), (220, 120)] {
            for y in b..b + 5 {
                for x in a..a + 5 {
                    image.put_pixel(x, y, Rgb([255, 0, 0]));
                }
            }
        }
        let mut semantic = image::GrayImage::new(300, 200);
        for y in 60..65 {
            for x in 150..155 {
                semantic.put_pixel(x, y, image::Luma([255]));
            }
        }
        let mut report = super::super::run_qa_gate(&image, (300, 200), 0);
        report.reasons = vec!["pixels vermelhos residuais: 75".into()];
        let geometry = crate::image_geometry::ImageGeometry::new(
            (1000, 800),
            (100, 100, 600, 400),
            0.,
            (300, 200),
        );
        let protected = [BoxN {
            x: 0.72,
            y: 0.59,
            w: 0.06,
            h: 0.06,
        }];
        let found = locate(
            &image,
            &report,
            &geometry,
            &protected,
            Some(&semantic),
            0,
            [192; 3],
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].pixels, 25);
        let source_center = ((100. + 52. * 2.) / 1000., (100. + 62. * 2.) / 800.);
        assert!(found[0].rect.contains(source_center.0, source_center.1));
        let output = geometry.map_rect(found[0].rect).unwrap();
        assert!(output.contains(52. / 300., 62. / 200.));
    }
    #[test]
    fn dense_contamination_retains_a_global_cause_without_unbounded_allocation() {
        let image = RgbImage::from_pixel(600, 200, Rgb([255, 0, 0]));
        let mut report = super::super::run_qa_gate(&image, (600, 200), 0);
        report.reasons = vec!["pixels vermelhos residuais: 120000".into()];
        let geometry =
            crate::image_geometry::ImageGeometry::new((600, 200), (0, 0, 600, 200), 0., (600, 200));
        assert!(locate(&image, &report, &geometry, &[], None, 0, [192; 3]).is_empty());
    }
}
