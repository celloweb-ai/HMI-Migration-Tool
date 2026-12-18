//! Local verification of field modes, including an asterisk read separately by
//! the page detector. A mode never authorizes deleting a neighboring tag/unit.
use super::*;

fn mode(text: &str) -> Option<String> {
    let s = text.trim().to_ascii_uppercase();
    matches!(s.as_str(), "M" | "M*" | "A" | "A*").then_some(s)
}

fn field_anchor(rgb: &RgbImage, d: &Detection, detections: &[Detection]) -> bool {
    let (w, h) = rgb.dimensions();
    let glyph = d.rect.h * h as f32;
    let cell = crate::cv::mode_cell::gray_cell(rgb, d.rect).unwrap_or(d.rect);
    if glyph < 4. || d.rect.w * w as f32 > glyph * 2.5 {
        return false;
    }
    detections
        .iter()
        .filter(|u| u.confidence >= 0.85 && u.rect != d.rect)
        .any(|u| {
            let unit = if numeric::is_known_unit(&u.text) {
                Some(u.rect)
            } else {
                numeric::parse_numeric_reading(&u.text)
                    .filter(|p| p.has_unit_suffix)
                    .and_then(|p| split_number_and_unit_geometry(u, rgb, &p).map(|(_, b)| b))
            };
            let Some(unit) = unit else {
                return false;
            };
            if (unit.y + unit.h * 0.5 - d.rect.y - d.rect.h * 0.5).abs() * h as f32 > glyph * 0.8 {
                return false;
            }
            let right = (unit.x + unit.w) * w as f32;
            let left = cell.x * w as f32;
            if right > left + glyph * 0.15 || left - right > glyph * 6. {
                return false;
            }
            // The gap must be the quiet surface of a field, not the canvas between
            // an equipment label and a distant engineering unit.
            let y = ((d.rect.y + d.rect.h * 0.5) * h as f32) as u32;
            let a = (right as u32 + 2).min(w - 1);
            let b = (left as u32).saturating_sub(2);
            if b <= a {
                return false;
            }
            let bright = (a..b)
                .filter(|&x| {
                    let p = rgb.get_pixel(x, y.min(h - 1)).0;
                    processing::px_sat(p) <= 80 && processing::luma(p) >= 200
                })
                .count();
            bright * 100 >= (b - a) as usize * 65
        })
}

fn windows(rgb: &RgbImage, detections: &[Detection]) -> Vec<(BoxN, String)> {
    let (w, h) = rgb.dimensions();
    let mut boxes: Vec<(BoxN, String)> = Vec::new();
    for d in detections.iter().filter(|d| d.confidence >= 0.85) {
        let Some(expected) = mode(&d.text) else {
            continue;
        };
        if !field_anchor(rgb, d, detections) {
            continue;
        }
        let cell = crate::cv::mode_cell::gray_cell(rgb, d.rect).unwrap_or(d.rect);
        let (x0, y0, x1, y1) = cell.to_pixel_rect(w, h);
        let glyph = (y1 - y0).max(4);
        let left = x0.saturating_sub(2);
        let top = y0.saturating_sub(2);
        let right = (x1 + glyph * 9 / 10).min(w);
        let bottom = (y1 + 2).min(h);
        let r = BoxN {
            x: left as f32 / w as f32,
            y: top as f32 / h as f32,
            w: (right - left) as f32 / w as f32,
            h: (bottom - top) as f32 / h as f32,
        };
        if !boxes.iter().any(|(b, _)| b.iou(r) > 0.6) {
            boxes.push((r, expected));
        }
        if boxes.len() >= 64 {
            break;
        }
    }
    boxes
}

pub(super) fn recover(
    models: &Path,
    rgb: &RgbImage,
    detections: &[Detection],
    cancel: &AtomicBool,
) -> Result<Vec<Detection>> {
    let boxes = windows(rgb, detections);
    let rectangles: Vec<_> = boxes.iter().map(|(r, _)| *r).collect();
    let lines = paddle::lines_cancellable(models, rgb, &rectangles, cancel)?;
    #[cfg(test)]
    if std::env::var_os("HMI_DEBUG_FIELD_MODES").is_some() {
        for (rect, expected) in &boxes {
            eprintln!("MODE WINDOW {expected} {rect:?}");
        }
        for line in &lines {
            eprintln!(
                "MODE RAW {:?} {} {:?}",
                line.text, line.confidence, line.rect
            );
        }
    }
    let mut out = Vec::new();
    for mut line in lines {
        if line.confidence < 0.9 {
            continue;
        }
        let Some((window, expected)) = boxes.iter().find(|(b, _)| b.contains_center(line.rect))
        else {
            continue;
        };
        let cell = crate::cv::mode_cell::gray_cell(rgb, *window);
        let star = cell.and_then(|cell| crate::cv::mode_cell::adjacent_star(rgb, cell));
        let text = mode(&line.text).or_else(|| {
            let mut chars = line.text.trim().chars();
            let first = chars.next()?.to_ascii_uppercase();
            // Both engines identify the mode letter; the field and five-arm
            // pixel geometry prove the suffix that recognition misread.
            (star.is_some()
                && expected.starts_with(first)
                && matches!(first, 'M' | 'A')
                && chars.count() <= 2)
                .then(|| format!("{first}*"))
        });
        let Some(mut text) = text else {
            continue;
        };
        if star.is_some() && !text.ends_with('*') {
            text.push('*');
        }
        let Some((window, expected)) = boxes.iter().find(|(b, expected)| {
            b.contains_center(line.rect)
                && text.trim_end_matches('*') == expected.trim_end_matches('*')
        }) else {
            continue;
        };
        let _ = expected;
        let field = [221; 3];
        let mut rect = crate::cv::readout::Readout::new(
            rgb,
            *window,
            field,
            Some((window.h * rgb.height() as f32).ceil() as u32),
        )
        .bounds(rgb.dimensions())
        .unwrap_or(*window);
        if let Some(cell) = cell {
            rect = union_boxes(&[rect, cell]).unwrap_or(rect);
        }
        if let Some(star) = star {
            rect = union_boxes(&[rect, star]).unwrap_or(rect);
        }
        line.text = text;
        line.rect = rect;
        line.char_boxes.clear();
        out.push(line);
    }
    Ok(out)
}

pub(super) fn apply(regions: &mut Vec<Region>, detections: &[Detection], rgb: &RgbImage) {
    let mut verified = Vec::new();
    for proof in detections
        .iter()
        .filter(|d| d.engine == Engine::LineRecognition && d.confidence >= 0.9)
    {
        let Some(text) = mode(&proof.text) else {
            continue;
        };
        if !field_anchor(rgb, proof, detections) {
            continue;
        }
        let agrees = detections.iter().any(|d| {
            d.engine != Engine::LineRecognition
                && d.confidence >= 0.85
                && overlaps(d.rect, proof.rect)
                && mode(&d.text)
                    .is_some_and(|m| m.trim_end_matches('*') == text.trim_end_matches('*'))
        });
        if !agrees
            || verified
                .iter()
                .any(|r: &Region| overlaps(r.rect, proof.rect))
        {
            continue;
        }
        verified.push(Region {
            text,
            rect: proof.rect,
            kind: Kind::Status,
            manual: false,
            remove: true,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(proof.confidence),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        });
    }
    regions.retain(|r| {
        r.manual
            || !verified.iter().any(|p| {
                p.rect.contains_center(r.rect)
                    && (mode(&r.text).is_some()
                        || r.kind == Kind::Value
                        || (r.kind == Kind::Label && r.text.chars().count() <= 2))
            })
    });
    regions.extend(verified);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn field_modes_require_a_unit_on_the_same_bright_surface() {
        let mut rgb = RgbImage::from_pixel(600, 200, image::Rgb([192; 3]));
        let unit = Detection {
            text: "Barg".into(),
            rect: BoxN {
                x: 0.35,
                y: 0.4,
                w: 0.08,
                h: 0.1,
            },
            char_boxes: vec![],
            confidence: 0.99,
            engine: Engine::Paddle,
        };
        let marker = Detection {
            text: "M".into(),
            rect: BoxN {
                x: 0.5,
                w: 0.03,
                ..unit.rect
            },
            ..unit.clone()
        };
        assert!(!field_anchor(
            &rgb,
            &marker,
            &[unit.clone(), marker.clone()]
        ));
        for y in 72..105 {
            for x in 160..350 {
                rgb.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        assert!(field_anchor(&rgb, &marker, &[unit.clone(), marker.clone()]));
        let proof = Detection {
            text: "M*".into(),
            rect: BoxN {
                w: 0.06,
                ..marker.rect
            },
            engine: Engine::LineRecognition,
            ..marker.clone()
        };
        let mut regions = vec![];
        apply(&mut regions, &[unit, marker, proof], &rgb);
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].text, "M*");
        assert!(regions[0].remove);
    }

    #[test]
    #[ignore = "Requires an explicitly supplied local review fixture and OCR runtime"]
    fn local_numeric_inputs() {
        let root = PathBuf::from(std::env::var("HMI_TEST_REVIEW_DIR").unwrap());
        let rgb = image::open(root.join("original-crop.png"))
            .unwrap()
            .to_rgb8();
        let models = models_dir().unwrap();
        let cancel = AtomicBool::new(false);
        let mut detections = paddle::page(&models, &rgb, &[], &cancel).unwrap();
        let confirmations =
            paddle::confirmations(&models, &rgb, &detections, &[], &cancel).unwrap();
        detections.extend(confirmations);
        for d in &detections {
            if d.rect.x < 0.3 && d.rect.y > 0.15 && d.rect.y < 0.35 {
                eprintln!("INPUT {d:?}");
                if let Some(p) = numeric::parse_numeric_reading(&d.text) {
                    eprintln!("SPLIT {:?}", split_number_and_unit_geometry(d, &rgb, &p));
                }
            }
        }
    }
    #[test]
    #[ignore = "Requires an explicitly supplied local review fixture and OCR runtime"]
    fn local_field_modes() {
        let root = PathBuf::from(std::env::var("HMI_TEST_REVIEW_DIR").unwrap());
        let session: crate::session::Session =
            serde_json::from_slice(&std::fs::read(root.join("review-session.pivision")).unwrap())
                .unwrap();
        let page = &session.pages[0];
        let rgb = image::open(root.join("original-crop.png"))
            .unwrap()
            .to_rgb8();
        let detections: Vec<_> = page
            .regions
            .iter()
            .map(|r| Detection {
                text: r.text.clone(),
                rect: r.rect.local(page.crop),
                char_boxes: vec![],
                confidence: r.confidence.unwrap_or(0.),
                engine: Engine::Paddle,
            })
            .collect();
        let recovered = recover(
            &models_dir().unwrap(),
            &rgb,
            &detections,
            &AtomicBool::new(false),
        )
        .unwrap();
        for r in &recovered {
            eprintln!("Verified local mode: {r:?}");
        }
        assert!(!recovered.is_empty());
    }
}
