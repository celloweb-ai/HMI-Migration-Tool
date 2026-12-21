//! SET @ keeps its caption and engineering unit. Only the independently read
//! numeric span participates in the normal numeric-removal contract.
use super::*;

pub(super) fn expand(det: &Detection, rgb: &RgbImage) -> Option<Vec<Candidate>> {
    let (tail, parsed) = numeric::setpoint_reading(&det.text)?;
    let full = det.text.trim();
    let prefix_len = full.find('@')? + 1;
    let prefix_text = &full[..prefix_len];
    let count = full.chars().filter(|c| !c.is_whitespace()).count();
    let prefix_chars = prefix_text.chars().filter(|c| !c.is_whitespace()).count();
    let boxes: Vec<_> = if det.char_boxes.len() == count {
        det.char_boxes.clone()
    } else if det.char_boxes.len() == full.chars().count() {
        full.chars()
            .zip(&det.char_boxes)
            .filter_map(|(c, r)| (!c.is_whitespace()).then_some(*r))
            .collect()
    } else {
        Vec::new()
    };
    let (prefix, reading) = if boxes.len() == count {
        (
            union_boxes(&boxes[..prefix_chars])?,
            union_boxes(&boxes[prefix_chars..])?,
        )
    } else {
        // The source's real ink valley is required; no proportional crop can
        // safely distinguish an @ from the leading digit beside it.
        split_number_unit_with_upscale_fallback(rgb, det.rect, prefix_chars, count - prefix_chars)?
    };
    if !prefix.valid()
        || !reading.valid()
        || prefix.x + prefix.w > reading.x + 0.5 / rgb.width() as f32
    {
        return None;
    }
    let mut caption = det.clone();
    caption.text = prefix_text.to_owned();
    caption.rect = prefix;
    caption.char_boxes.clear();
    let mut value = det.clone();
    value.text = tail.to_owned();
    value.rect = reading;
    value.char_boxes = boxes.get(prefix_chars..).unwrap_or_default().to_vec();
    let mut parts = expand_detection_with_reading(&caption, rgb, None);
    parts.extend(expand_detection_with_reading(&value, rgb, Some(parsed)));
    Some(parts)
}

pub(super) fn confirmation_rect(det: &Detection, rgb: &RgbImage) -> Option<BoxN> {
    let parts = expand(det, rgb)?;
    let spans: Vec<_> = parts
        .into_iter()
        .filter(|c| matches!(c.region.kind, Kind::Value | Kind::Unit))
        .map(|c| c.region.rect)
        .collect();
    union_boxes(&spans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Settings, Source};

    fn fixture(text: &str) -> (RgbImage, Detection) {
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        let mut source = RgbImage::from_pixel(900, 220, image::Rgb([192; 3]));
        let mut boxes = Vec::new();
        for (i, c) in text.chars().enumerate() {
            let x = 60 + i as u32 * 28;
            imageproc::drawing::draw_text_mut(
                &mut source,
                image::Rgb([0; 3]),
                x as i32,
                80,
                30.,
                &font,
                &c.to_string(),
            );
            if !c.is_whitespace() {
                boxes.push(BoxN {
                    x: x as f32 / 900.,
                    y: 80. / 220.,
                    w: 28. / 900.,
                    h: 38. / 220.,
                });
            }
        }
        // Real structural neighbors outside the text row must stay exact.
        for x in 20..880 {
            source.put_pixel(x, 150, image::Rgb([60; 3]));
        }
        let rect = union_boxes(&boxes).unwrap();
        (
            source,
            Detection {
                text: text.into(),
                rect,
                char_boxes: boxes,
                confidence: 0.99,
                engine: Engine::Paddle,
            },
        )
    }

    #[test]
    fn set_at_numbers_are_removed_while_prefix_units_and_contours_stay_exact() {
        for text in [
            "SET @ 9 barg",
            "SET @ 42 DegC",
            "SET @2barg",
            "set @ -0.25 kPa",
        ] {
            let (source, first) = fixture(text);
            let second = Detection {
                engine: Engine::LineRecognition,
                ..first.clone()
            };
            let regions = fuse_detections_with_verifier(vec![first, second], &source, &[]);
            let number = regions.iter().find(|r| r.kind == Kind::Value).unwrap();
            assert!(
                number.remove && number.numeric_only && number.independently_confirmed,
                "{text}: {regions:?}"
            );
            let unit = regions.iter().find(|r| r.kind == Kind::Unit).unwrap();
            let prefix = regions
                .iter()
                .find(|r| r.text.trim_end().ends_with('@'))
                .unwrap();
            assert!(!unit.remove && !prefix.remove);
            let mut page = Page::new(0, "setpoint".into(), Source::Image("unused".into()));
            page.regions = regions.clone();
            let mut settings = Settings::default();
            settings.apply_preset_original();
            settings.remove_values = true;
            settings.remove_units = false;
            settings.deskew = false;
            let cleaned =
                processing::clean(&DynamicImage::ImageRgb8(source.clone()), &page, &settings);
            for kept in [prefix.rect, unit.rect] {
                let (a, b, c, d) = kept.to_pixel_rect(900, 220);
                for y in b..d {
                    for x in a..c {
                        assert_eq!(
                            cleaned.get_pixel(x, y),
                            source.get_pixel(x, y),
                            "{text} kept pixel {x},{y}"
                        );
                    }
                }
            }
            let (a, b, c, d) = number.rect.to_pixel_rect(900, 220);
            assert!(
                (b..d)
                    .flat_map(|y| (a..c).map(move |x| (x, y)))
                    .any(|(x, y)| source.get_pixel(x, y)[0] < 80),
                "Numeric ink must exist"
            );
            assert!(
                (b..d)
                    .flat_map(|y| (a..c).map(move |x| (x, y)))
                    .all(|(x, y)| cleaned.get_pixel(x, y)[0] >= 180),
                "{text} still has digits"
            );
            for x in 20..880 {
                assert_eq!(cleaned.get_pixel(x, 150), source.get_pixel(x, 150));
            }
        }
    }

    #[test]
    fn set_at_still_requires_two_numeric_readings_and_real_separation() {
        let (source, first) = fixture("SET @ 9 barg");
        let regions = fuse_detections_with_verifier(vec![first.clone()], &source, &[]);
        assert!(!regions.iter().any(|r| r.kind == Kind::Value && r.remove));
        let (_, mut other) = fixture("SET @ 8 barg");
        other.engine = Engine::LineRecognition;
        let regions = fuse_detections_with_verifier(vec![first, other], &source, &[]);
        assert!(!regions.iter().any(|r| r.kind == Kind::Value && r.remove));
        let (_, mut missing_boxes) = fixture("SET @ 9 barg");
        missing_boxes.char_boxes.clear();
        let blank = RgbImage::from_pixel(900, 220, image::Rgb([192; 3]));
        assert!(expand(&missing_boxes, &blank).is_none());
        for text in [
            "RESET @9 barg",
            "SET 9 barg",
            "SET @PCV-1562-06",
            "SET @42 unknown",
            "SET @NaN barg",
            "SET @9 barg @2",
        ] {
            assert!(numeric::setpoint_reading(text).is_none(), "{text}");
        }
    }

    #[test]
    fn qa_rejects_a_legacy_setpoint_label_instead_of_exporting_its_number() {
        let (source, detection) = fixture("SET @ 9 barg");
        let mut page = Page::new(0, "legacy setpoint".into(), Source::Image("unused".into()));
        page.regions = expand_detection_with_reading(&detection, &source, None)
            .into_iter()
            .map(|c| c.region)
            .collect();
        let frame = processing::render_final(
            &DynamicImage::ImageRgb8(source),
            &page,
            &Settings::default(),
        );
        assert!(!frame.qa.passed);
        assert_eq!(
            frame.qa.numeric_labels_for_review, 1,
            "{:?}",
            frame.qa.reasons
        );
    }
}
