//! Confirmed canvas percentages have no faceplate chamber. Erase their bounded
//! glyph components without allowing a nearby valve to become an infill boundary.
use super::*;

pub(super) fn clean_canvas_position(
    img: &mut RgbImage,
    rect: BoxN,
    protected: &[BoxN],
    units: &[BoxN],
    canvas: [u8; 3],
    static_points: &[(u32, u32)],
) {
    let (w, h) = img.dimensions();
    let selected = crate::cv::readout::Readout::new(img, rect, canvas, None);
    let (sx, sy) = selected.origin;
    let (sw, sh) = selected.source.dimensions();
    let mut fringe = fringes::capture(img, rect, protected, units);
    let structural: std::collections::HashSet<_> = static_points
        .iter()
        .copied()
        .filter(|&(x, y)| x >= sx && x < sx + sw && y >= sy && y < sy + sh)
        .collect();
    fringe.exclude_structural(|point| structural.contains(&point));
    let glyph = (rect.h * h as f32).round() as u32;
    let aa = (glyph / 8).clamp(1, 5) as u8;
    let structural_mask = imageproc::morphology::dilate(
        &image::GrayImage::from_fn(sw, sh, |x, y| {
            image::Luma([if structural.contains(&(sx + x, sy + y)) {
                255
            } else {
                0
            }])
        }),
        imageproc::distance_transform::Norm::LInf,
        aa,
    );
    let mask = |values: &[bool]| {
        image::GrayImage::from_fn(sw, sh, |x, y| {
            image::Luma([if values[(y * sw + x) as usize] {
                255
            } else {
                0
            }])
        })
    };
    let expanded = imageproc::morphology::dilate(
        &mask(&selected.selected),
        imageproc::distance_transform::Norm::LInf,
        aa,
    );
    let protected_ink = imageproc::morphology::dilate(
        &mask(&selected.static_ink),
        imageproc::distance_transform::Norm::LInf,
        aa,
    );
    for y in 0..sh {
        for x in 0..sw {
            let i = (y * sw + x) as usize;
            let gx = (sx + x) as usize;
            let gy = (sy + y) as usize;
            let remove = selected.selected[i]
                || (expanded.get_pixel(x, y)[0] > 0
                    && protected_ink.get_pixel(x, y)[0] == 0
                    && color_dist(selected.source.get_pixel(x, y).0, canvas) >= 4.);
            if remove
                && !selected.static_ink[i]
                && structural_mask.get_pixel(x, y)[0] == 0
                && !px_protected(gx, gy, w as usize, h as usize, protected, units)
            {
                img.put_pixel(gx as u32, gy as u32, Rgb(canvas));
            }
        }
    }
    fringe.erase_confirmed(img);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ab_glyph::FontRef;
    use imageproc::drawing::draw_text_mut;

    #[test]
    fn confirmed_position_preserves_source_proved_static_points_inside_its_core() {
        let mut original = RgbImage::from_pixel(400, 180, Rgb([192; 3]));
        let font =
            FontRef::try_from_slice(include_bytes!("../../runtime/models/NotoSans-Regular.ttf"))
                .unwrap();
        draw_text_mut(&mut original, Rgb([20; 3]), 100, 80, 36., &font, "0%");
        let letters = original.clone();
        let rect = BoxN {
            x: 98. / 400.,
            y: 75. / 180.,
            w: 85. / 400.,
            h: 48. / 180.,
        };
        let static_points: Vec<_> = (170..172)
            .flat_map(|x| (90..100).map(move |y| (x, y)))
            .collect();
        assert_eq!(static_points.len(), 20);
        for &(x, y) in &static_points {
            original.put_pixel(x, y, Rgb([20; 3]));
        }
        for y in 90..100 {
            original.put_pixel(169, y, Rgb([182; 3]));
        }
        let readout = crate::cv::readout::Readout::new(&original, rect, [192; 3], None);
        assert!(
            readout.points().contains(&(170, 90)),
            "The bounded static stroke can otherwise be mistaken for a glyph"
        );
        let mut without_proof = original.clone();
        clean_canvas_position(&mut without_proof, rect, &[], &[], [192; 3], &[]);
        assert_eq!(without_proof.get_pixel(170, 90).0, [192; 3]);
        let mut cleaned = original.clone();
        clean_canvas_position(&mut cleaned, rect, &[], &[], [192; 3], &static_points);
        for y in 90..100 {
            for x in 169..172 {
                assert_eq!(
                    cleaned.get_pixel(x, y),
                    original.get_pixel(x, y),
                    "Static stroke or AA damaged at {x},{y}"
                );
            }
        }
        let mut erased = 0;
        for (x, y, pixel) in letters.enumerate_pixels() {
            if luma(pixel.0) < 150 {
                assert_eq!(cleaned.get_pixel(x, y).0, [192; 3], "reading at {x},{y}");
                erased += 1;
            }
        }
        assert!(erased > 100, "The confirmed reading must still be removed");
    }

    #[test]
    fn confirmed_position_preserves_an_automatic_unit_crossing_the_core_by_one_pixel() {
        let mut original = RgbImage::from_pixel(240, 160, Rgb([192; 3]));
        for y in 68..80 {
            for x in 100..103 {
                original.put_pixel(x, y, Rgb([20; 3]));
            }
            for x in 119..121 {
                original.put_pixel(x, y, Rgb([20; 3]));
            }
        }
        let rect = BoxN {
            x: 98. / 240.,
            y: 65. / 160.,
            w: 22. / 240.,
            h: 21. / 160.,
        };
        let unit = crate::model::Region {
            text: "%".into(),
            kind: Kind::Unit,
            rect: BoxN {
                x: 119. / 240.,
                y: 68. / 160.,
                w: 4. / 240.,
                h: 12. / 160.,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        };
        assert!(!unit.manual && unit.review_choice.is_none());
        let readout = crate::cv::readout::Readout::new(&original, rect, [192; 3], None);
        assert!(readout.points().iter().all(|&(x, _)| x < 119));
        let mut without_unit = original.clone();
        clean_canvas_position(&mut without_unit, rect, &[], &[], [192; 3], &[]);
        assert_eq!(without_unit.get_pixel(119, 70).0, [192; 3]);
        assert_eq!(without_unit.get_pixel(120, 70).0, [192; 3]);
        let mut cleaned = original.clone();
        clean_canvas_position(&mut cleaned, rect, &[], &[unit.rect], [192; 3], &[]);
        let mut preserved = 0;
        let mut erased = 0;
        for y in 68..80 {
            for x in 119..121 {
                assert_eq!(cleaned.get_pixel(x, y), original.get_pixel(x, y));
                preserved += 1;
            }
            for x in 100..103 {
                assert_eq!(cleaned.get_pixel(x, y).0, [192; 3]);
                erased += 1;
            }
        }
        assert_eq!(preserved, 24);
        assert_eq!(erased, 36);
    }

    #[test]
    fn confirmed_position_erases_letters_and_keeps_the_neighboring_valve_complete() {
        let mut image = RgbImage::from_pixel(400, 180, Rgb([192; 3]));
        let font =
            FontRef::try_from_slice(include_bytes!("../../runtime/models/NotoSans-Regular.ttf"))
                .unwrap();
        draw_text_mut(&mut image, Rgb([20; 3]), 100, 80, 36., &font, "0%");
        let text_source = image.clone();
        for y in 60..140 {
            image.put_pixel(170 + (y - 60) / 2, y, Rgb([20; 3]));
        }
        let original = image.clone();
        let rect = BoxN {
            x: 98. / 400.,
            y: 75. / 180.,
            w: 85. / 400.,
            h: 48. / 180.,
        };
        let mut page = Page::new(
            0,
            "position".into(),
            crate::model::Source::Image("synthetic.png".into()),
        );
        page.regions.push(crate::model::Region {
            text: "0%".into(),
            kind: Kind::Status,
            rect,
            manual: false,
            remove: true,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        });
        let audit = validation::Audit::capture(&image, &page, &Settings::default(), 0);
        clean_canvas_position(
            &mut image,
            BoxN {
                x: 98. / 400.,
                y: 75. / 180.,
                w: 85. / 400.,
                h: 48. / 180.,
            },
            &[],
            &[],
            [192; 3],
            &[],
        );
        let mut clipped = original.clone();
        clean_canvas_position(
            &mut clipped,
            BoxN {
                h: 37. / 180.,
                ..rect
            },
            &[],
            &[],
            [192; 3],
            &[],
        );
        assert_eq!(
            clipped, image,
            "A clipped OCR bottom must not leave half of a confirmed percent glyph"
        );
        for y in 60..140 {
            let x = 170 + (y - 60) / 2;
            assert_eq!(
                image.get_pixel(x, y),
                original.get_pixel(x, y),
                "valve at {x},{y}"
            );
        }
        for y in 80..115 {
            for x in 100..156 {
                if luma(text_source.get_pixel(x, y).0) < 188 {
                    assert_eq!(image.get_pixel(x, y).0, [192; 3], "digit at {x},{y}");
                }
            }
        }
        let report = audit.finish(&image);
        assert_eq!(
            report.remaining_status, 0,
            "The preserved valve is not residual numeric ink"
        );
        assert_eq!(report.pending, 0);
        page.regions.push(crate::model::Region {
            text: "keep".into(),
            kind: Kind::Protect,
            rect,
            manual: true,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: None,
            independently_confirmed: false,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        });
        let kept =
            validation::Audit::capture(&original, &page, &Settings::default(), 0).finish(&original);
        assert_eq!(
            kept.remaining_status, 0,
            "QA respects an explicit user keep"
        );
        assert_eq!(kept.pending, 0);
    }
}
