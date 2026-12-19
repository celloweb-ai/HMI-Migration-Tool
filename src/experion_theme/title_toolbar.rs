use super::*;

fn toolbar_pixel([r, g, b]: [u8; 3]) -> bool {
    r >= 100 && u16::from(b) >= u16::from(r) + 10 && u16::from(g) >= u16::from(r) + 4
}

pub(crate) fn residual_title_toolbar_pixels(img: &RgbImage, end: u32, protect: &[BoxN]) -> usize {
    let (w, h) = img.dimensions();
    if end == 0 || end >= h || end > h / 3 {
        return 0;
    }
    (0..end)
        .flat_map(|y| ((w * 68 / 100)..w).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            !is_protected_pixel(x as usize, y as usize, w as usize, h as usize, protect)
                && toolbar_pixel(img.get_pixel(x, y).0)
        })
        .count()
}

/// Keep only the main heading in the Station band. Automatic tabs, document
/// identifiers and controls are chrome, regardless of their color or OCR kind.
pub(crate) fn clean_title_toolbar(
    img: &mut RgbImage,
    page: &Page,
    end: u32,
    heading: Option<BoxN>,
) {
    let (w, h) = img.dimensions();
    if end == 0 || end >= h || end > h / 3 {
        return;
    }
    let Some(heading) = heading else {
        return;
    };
    let tone = crate::cv::Tone::new(img);
    let (x0, y0, x1, y1) = heading.to_pixel_rect(w, h);
    let pad = ((y1 - y0) / 10).clamp(1, 6);
    let keep = BoxN {
        x: x0.saturating_sub(pad) as f32 / w as f32,
        y: y0.saturating_sub(pad) as f32 / h as f32,
        w: ((x1 + pad).min(w) - x0.saturating_sub(pad)) as f32 / w as f32,
        h: ((y1 + pad).min(end) - y0.saturating_sub(pad)) as f32 / h as f32,
    };
    let mut protected: Vec<_> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Protect || (r.manual && !r.remove))
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .collect();
    protected.push(keep);
    let mut samples = Vec::new();
    for y in y0..y1.min(end) {
        for x in (0..w).step_by((w as usize / 160).max(1)) {
            let p = img.get_pixel(x, y).0;
            if sat(p) <= 8 && (140..=245).contains(&tone.luma(p)) {
                samples.push(p);
            }
        }
    }
    let fill = median_rgb_of(&samples, tone.native([221; 3]));
    for y in 0..end {
        for x in 0..w {
            if !is_protected_pixel(x as usize, y as usize, w as usize, h as usize, &protected) {
                img.put_pixel(x, y, Rgb(fill));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Region, Source};

    #[test]
    fn toolbar_requires_real_channel_contrast_even_near_white() {
        for gray in 0..=255 {
            assert!(!toolbar_pixel([gray; 3]), "neutral {gray}");
        }
        for pixel in [
            [255; 3],
            [254, 255, 255],
            [251, 255, 255],
            [250, 254, 255],
            [246, 250, 255],
            [245, 249, 254],
            [245, 248, 255],
            [99, 120, 140],
        ] {
            assert!(!toolbar_pixel(pixel), "insufficient contrast: {pixel:?}");
        }
        for pixel in [
            [100, 104, 110],
            [140, 165, 180],
            [244, 248, 254],
            [245, 249, 255],
        ] {
            assert!(toolbar_pixel(pixel), "real blue contrast: {pixel:?}");
        }
    }

    #[test]
    fn toolbar_qa_counts_blue_residue_without_counting_white_title_antialiasing() {
        let mut image = RgbImage::from_pixel(100, 60, Rgb([192; 3]));
        for gray in 0u16..=255 {
            image.put_pixel(
                68 + u32::from(gray % 32),
                u32::from(gray / 32),
                Rgb([gray as u8; 3]),
            );
        }
        assert_eq!(residual_title_toolbar_pixels(&image, 12, &[]), 0);
        assert_eq!(
            run_qa_gate(&image, image.dimensions(), 12).residual_toolbar_pixels,
            0
        );
        for (x, color) in [
            (70, [140, 165, 180]),
            (71, [245, 249, 255]),
            (72, [100, 104, 110]),
        ] {
            image.put_pixel(x, 10, Rgb(color));
        }
        image.put_pixel(73, 10, Rgb([250, 254, 255]));
        image.put_pixel(20, 10, Rgb([140, 165, 180]));
        image.put_pixel(80, 30, Rgb([140, 165, 180]));
        assert_eq!(residual_title_toolbar_pixels(&image, 12, &[]), 3);
        let protected = BoxN {
            x: 0.7,
            y: 10. / 60.,
            w: 0.01,
            h: 1. / 60.,
        };
        assert_eq!(residual_title_toolbar_pixels(&image, 12, &[protected]), 2);
        assert_eq!(
            run_qa_gate(&image, image.dimensions(), 12).residual_toolbar_pixels,
            3
        );
        for x in 74..78 {
            image.put_pixel(x, 10, Rgb([140, 165, 180]));
        }
        let qa = run_qa_gate(&image, image.dimensions(), 12);
        assert_eq!(qa.residual_toolbar_pixels, 7);
        assert!(qa.experion_chrome_detected);
        assert!(!qa.passed);
    }

    #[test]
    fn retained_title_is_the_only_automatic_header_content() {
        let mut img = RgbImage::from_pixel(1000, 400, Rgb([192; 3]));
        for y in 0..32 {
            for x in 0..1000 {
                img.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        for y in 8..22 {
            for x in 300..480 {
                img.put_pixel(x, y, Rgb([20; 3]));
            }
        }
        for y in 8..22 {
            for x in 740..790 {
                img.put_pixel(x, y, Rgb([40; 3]));
            }
        }
        for x in [700, 850, 910] {
            for y in 10..18 {
                for xx in x..x + 8 {
                    img.put_pixel(xx, y, Rgb([140, 165, 180]));
                }
            }
        }
        let mut page = Page::new(0, "neutral".into(), Source::Image("neutral.png".into()));
        page.regions.push(Region {
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(1.),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "MODULE".into(),
            kind: Kind::Label,
            rect: BoxN {
                x: 0.74,
                y: 0.02,
                w: 0.05,
                h: 0.035,
            },
        });
        assert!(residual_title_toolbar_pixels(&img, 32, &[]) > 0);
        clean_title_toolbar(
            &mut img,
            &page,
            32,
            Some(BoxN {
                x: 0.3,
                y: 0.02,
                w: 0.18,
                h: 0.035,
            }),
        );
        assert_eq!(residual_title_toolbar_pixels(&img, 32, &[]), 0);
        assert_eq!(img.get_pixel(710, 14).0, [221; 3]);
        assert_eq!(img.get_pixel(400, 14).0, [20; 3]);
        assert_eq!(img.get_pixel(760, 14).0, [221; 3]);
        assert_eq!(img.get_pixel(710, 70).0, [192; 3]);
    }
}
