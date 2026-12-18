//! Confirmed canvas percentages have no faceplate chamber. Erase their bounded
//! glyph components without allowing a nearby valve to become an infill boundary.
use super::*;

pub(super) fn clean_canvas_position(
    img: &mut RgbImage,
    rect: BoxN,
    protected: &[BoxN],
    seg: Option<&segmentation::Layer>,
    canvas: [u8; 3],
) {
    let (w, h) = img.dimensions();
    let selected = crate::cv::readout::Readout::new(img, rect, canvas, None);
    let (sx, sy) = selected.origin;
    let (sw, sh) = selected.source.dimensions();
    let glyph = (rect.h * h as f32).round() as u32;
    let aa = (glyph / 8).clamp(1, 5) as u8;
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
                && !px_protected(gx, gy, w as usize, h as usize, protected, &[])
                && !seg.is_some_and(|layer| layer.protects(gx, gy))
            {
                img.put_pixel(gx as u32, gy as u32, Rgb(canvas));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ab_glyph::FontRef;
    use imageproc::drawing::draw_text_mut;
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
            None,
            [192; 3],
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
