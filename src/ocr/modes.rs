//! Local verification of field modes, including an asterisk read separately by
//! the page detector. A mode never authorizes deleting a neighboring tag/unit.
use super::*;

fn mode(text: &str) -> Option<String> {
    let s = text.trim().to_ascii_uppercase();
    matches!(s.as_str(), "M" | "M*" | "A" | "A*").then_some(s)
}

fn expected_mode(rgb: &RgbImage, d: &Detection) -> Option<String> {
    if let Some(text) = mode(&d.text) {
        return Some(text);
    }
    let mut chars = d.text.trim().chars();
    let first = chars.next()?.to_ascii_uppercase();
    // An OCR spelling such as M大 schedules verification only when a gray
    // cell and a separate five-arm star establish this exact field geometry.
    // It is never normalized in prose or promoted without two local readings.
    if !matches!(first, 'M' | 'A') || chars.count() > 2 {
        return None;
    }
    let cell = crate::cv::mode_cell::gray_cell(rgb, d.rect)?;
    crate::cv::mode_cell::adjacent_star(rgb, cell)?;
    Some(format!("{first}*"))
}

pub(super) fn field_anchor(rgb: &RgbImage, d: &Detection, detections: &[Detection]) -> bool {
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
    for d in detections.iter().filter(|d| d.confidence >= 0.4) {
        let Some(expected) = expected_mode(rgb, d) else {
            continue;
        };
        if d.confidence < 0.85 && crate::cv::mode_cell::gray_cell(rgb, d.rect).is_none() {
            continue;
        }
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
    // White letters in a gray mode cell can be missed by the page detector.
    // Normalize only this bounded recognition crop, then require agreement
    // between its local detector and line recognizer. Rendering uses the source.
    for (window, expected) in &boxes {
        let cell = crate::cv::mode_cell::gray_cell(rgb, *window);
        let star = cell.and_then(|cell| crate::cv::mode_cell::adjacent_star(rgb, cell));
        let already_confirmed = detections.iter().any(|d| {
            d.engine != Engine::LineRecognition
                && d.confidence >= 0.85
                && overlaps(d.rect, *window)
                && mode(&d.text)
                    .is_some_and(|m| m.trim_end_matches('*') == expected.trim_end_matches('*'))
                && star.is_none_or(|s| d.text.trim().ends_with('*') && d.rect.contains_center(s))
        }) && out.iter().any(|d| overlaps(d.rect, *window));
        if already_confirmed {
            continue;
        }
        let Some(cell) = cell else {
            continue;
        };
        let (x0, y0, x1, y1) = cell.to_pixel_rect(rgb.width(), rgb.height());
        let pad = ((y1 - y0) / 2).max(4);
        let (a, b, c, d) = (
            x0.saturating_sub(pad),
            y0.saturating_sub(pad),
            (x1 + pad).min(rgb.width()),
            (y1 + pad).min(rgb.height()),
        );
        let mut patch = image::imageops::crop_imm(rgb, a, b, c - a, d - b).to_image();
        let context = BoxN {
            x: a as f32 / rgb.width() as f32,
            y: b as f32 / rgb.height() as f32,
            w: (c - a) as f32 / rgb.width() as f32,
            h: (d - b) as f32 / rgb.height() as f32,
        };
        let local_cell = cell.local(context);
        if !normalize_gray_cell_for_recognition(&mut patch, local_cell) {
            continue;
        }
        // The independent detector verifies the mode letter. A partially
        // clipped neighboring asterisk must not turn that proof into M大;
        // the complete star is proved separately on the untouched source.
        for (x, y, pixel) in patch.enumerate_pixels_mut() {
            let (gx, gy) = (a + x, b + y);
            if gx < x0 || gx >= x1 || gy < y0 || gy >= y1 {
                *pixel = image::Rgb([221; 3]);
            }
        }
        let lines = paddle::lines_cancellable(models, &patch, &[local_cell], cancel)?;
        let Some(mut line) = lines.into_iter().find(|d| {
            d.confidence >= 0.9
                && mode(&d.text)
                    .is_some_and(|m| m.trim_end_matches('*') == expected.trim_end_matches('*'))
        }) else {
            continue;
        };
        let proof = paddle::page(models, &patch, &[], cancel)?
            .into_iter()
            .find(|d| {
                d.confidence >= 0.9
                    && mode(&d.text)
                        .is_some_and(|m| m.trim_end_matches('*') == expected.trim_end_matches('*'))
                    && overlaps(d.rect, line.rect)
            });
        let Some(mut proof) = proof else {
            continue;
        };
        let rect = star.and_then(|s| union_boxes(&[cell, s])).unwrap_or(cell);
        let text = if star.is_some() {
            format!("{}*", expected.trim_end_matches('*'))
        } else {
            expected.clone()
        };
        line.text = text.clone();
        line.rect = rect;
        line.char_boxes.clear();
        proof.text = text;
        proof.rect = rect;
        proof.char_boxes.clear();
        out.push(proof);
        out.push(line);
    }
    out.extend(super::overrides::recover(models, rgb, detections, cancel)?);
    Ok(out)
}

fn normalize_gray_cell_for_recognition(image: &mut RgbImage, rect: BoxN) -> bool {
    let (a, b, c, d) = rect.to_pixel_rect(image.width(), image.height());
    let mut gray = Vec::new();
    let mut white = 0;
    for y in b..d {
        for x in a..c {
            let p = image.get_pixel(x, y).0;
            let l = processing::luma(p);
            if processing::px_sat(p) <= 18 {
                if (75..=145).contains(&l) {
                    gray.push(l);
                }
                if l >= 200 {
                    white += 1;
                }
            }
        }
    }
    let area = ((c - a) * (d - b)) as usize;
    if area == 0 || gray.len() * 100 < area * 35 || white < 2 {
        return false;
    }
    gray.sort_unstable();
    let fill = gray[gray.len() / 2];
    for y in b..d {
        for x in a..c {
            let p = image.get_pixel(x, y).0;
            let l = processing::luma(p);
            if processing::px_sat(p) <= 18 && l >= fill.saturating_sub(8) {
                let alpha =
                    (l.saturating_sub(fill) as f32 / (255 - fill).max(1) as f32).clamp(0., 1.);
                image.put_pixel(x, y, image::Rgb([(235. - 215. * alpha).round() as u8; 3]));
            }
        }
    }
    true
}

pub(super) fn apply(regions: &mut Vec<Region>, detections: &[Detection], rgb: &RgbImage) {
    let mut candidates = Vec::new();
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
        let primary: Vec<_> = detections
            .iter()
            .filter(|d| {
                d.engine != Engine::LineRecognition
                    && d.confidence >= 0.85
                    && overlaps(d.rect, proof.rect)
                    && mode(&d.text)
                        .is_some_and(|m| m.trim_end_matches('*') == text.trim_end_matches('*'))
            })
            .collect();
        if primary.is_empty() {
            continue;
        }
        let cell = crate::cv::mode_cell::gray_cell(rgb, proof.rect);
        let source_star = cell.and_then(|cell| {
            crate::cv::mode_cell::adjacent_star(rgb, cell).filter(|star| {
                proof.rect.contains_center(cell) && proof.rect.contains_center(*star)
            })
        });
        let complete_star = text.ends_with('*')
            && (source_star.is_some()
                || primary.iter().any(|d| {
                    d.text.trim().ends_with('*')
                        && d.rect.contains_center(proof.rect)
                        && proof.rect.contains_center(d.rect)
                }));
        candidates.push((complete_star, proof, text));
    }
    // Recovery appends complete proofs after older clipped confirmations. Rank
    // all independently proved candidates before deduplication, so vector order
    // cannot let a narrow M suppress the same occurrence's complete M*.
    candidates.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| (b.1.rect.w * b.1.rect.h).total_cmp(&(a.1.rect.w * a.1.rect.h)))
            .then_with(|| b.1.confidence.total_cmp(&a.1.confidence))
            .then_with(|| a.1.rect.x.total_cmp(&b.1.rect.x))
            .then_with(|| a.1.rect.y.total_cmp(&b.1.rect.y))
            .then_with(|| a.2.cmp(&b.2))
    });
    let mut verified = Vec::new();
    for (_, proof, text) in candidates {
        if verified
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
    fn complete_mode_proof_wins_over_an_old_clipped_confirmation_in_either_order() {
        let mut rgb = RgbImage::from_pixel(600, 200, image::Rgb([192; 3]));
        for y in 72..106 {
            for x in 160..390 {
                rgb.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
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
        let narrow = Detection {
            text: "M".into(),
            rect: BoxN {
                x: 0.58,
                y: 0.4,
                w: 0.004,
                h: 0.1,
            },
            confidence: 0.999,
            ..unit.clone()
        };
        let narrow_line = Detection {
            engine: Engine::LineRecognition,
            ..narrow.clone()
        };
        let complete = Detection {
            text: "M*".into(),
            rect: BoxN {
                x: 0.55,
                y: 0.39,
                w: 0.07,
                h: 0.12,
            },
            ..unit.clone()
        };
        let complete_line = Detection {
            engine: Engine::LineRecognition,
            ..complete.clone()
        };
        let ordered = vec![unit, narrow, narrow_line, complete.clone(), complete_line];
        for reverse in [false, true] {
            let mut detections = ordered.clone();
            if reverse {
                detections.reverse();
            }
            let mut regions = vec![];
            apply(&mut regions, &detections, &rgb);
            assert_eq!(regions.len(), 1);
            assert_eq!(regions[0].text, "M*");
            assert_eq!(regions[0].rect, complete.rect);
            assert!(regions[0].independently_confirmed && regions[0].remove);
        }
    }

    #[test]
    fn ambiguous_mode_requires_a_cell_star_field_and_independent_readings() {
        let mut rgb = RgbImage::from_pixel(600, 240, image::Rgb([192; 3]));
        for y in 110..170 {
            for x in 200..460 {
                rgb.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        for y in 120..160 {
            for x in 350..390 {
                rgb.put_pixel(x, y, image::Rgb([128; 3]));
            }
        }
        let without_star = rgb.clone();
        for (dx, dy) in [(0., -14.), (-14., -3.), (14., -3.), (-8., 13.), (8., 13.)] {
            for offset in -2..=2 {
                imageproc::drawing::draw_line_segment_mut(
                    &mut rgb,
                    (415. + offset as f32, 138.),
                    (415. + dx + offset as f32, 138. + dy),
                    image::Rgb([20; 3]),
                );
            }
        }
        let unit = Detection {
            text: "Barg".into(),
            rect: BoxN {
                x: 250. / 600.,
                y: 125. / 240.,
                w: 70. / 600.,
                h: 30. / 240.,
            },
            char_boxes: vec![],
            confidence: 0.99,
            engine: Engine::Paddle,
        };
        let ambiguous = Detection {
            text: "M大".into(),
            rect: BoxN {
                x: 350. / 600.,
                y: 120. / 240.,
                w: 80. / 600.,
                h: 40. / 240.,
            },
            ..unit.clone()
        };
        assert_eq!(expected_mode(&rgb, &ambiguous).as_deref(), Some("M*"));
        assert!(expected_mode(&without_star, &ambiguous).is_none());
        assert_eq!(windows(&rgb, &[unit.clone(), ambiguous.clone()]).len(), 1);
        assert!(windows(&rgb, std::slice::from_ref(&ambiguous)).is_empty());
        let line = Detection {
            text: "M*".into(),
            engine: Engine::LineRecognition,
            ..ambiguous.clone()
        };
        let mut regions = vec![];
        apply(&mut regions, &[unit.clone(), ambiguous, line.clone()], &rgb);
        assert!(
            regions.is_empty(),
            "An ambiguous page token is not independent proof"
        );
        let proof = Detection {
            engine: Engine::Paddle,
            ..line.clone()
        };
        apply(&mut regions, &[unit, proof, line], &rgb);
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].text, "M*");
        assert_eq!(regions[0].rect.w, 80. / 600.);
    }

    #[test]
    fn local_gray_mode_recognition_normalizes_white_letters_without_changing_the_source() {
        let mut image = RgbImage::from_pixel(80, 60, image::Rgb([221; 3]));
        for y in 15..45 {
            for x in 25..55 {
                image.put_pixel(x, y, image::Rgb([128; 3]));
            }
        }
        for y in 20..40 {
            image.put_pixel(35, y, image::Rgb([255; 3]));
        }
        let source = image.clone();
        let cell = BoxN {
            x: 25. / 80.,
            y: 15. / 60.,
            w: 30. / 80.,
            h: 30. / 60.,
        };
        let mut recognition = image.clone();
        assert!(normalize_gray_cell_for_recognition(&mut recognition, cell));
        assert_eq!(recognition.get_pixel(35, 25).0, [20; 3]);
        assert_eq!(recognition.get_pixel(27, 25).0, [235; 3]);
        assert_eq!(recognition.get_pixel(10, 25), source.get_pixel(10, 25));
        assert!(image == source);
        image = image::RgbImage::from_pixel(80, 60, image::Rgb([128; 3]));
        assert!(
            !normalize_gray_cell_for_recognition(&mut image, cell),
            "No lettering, no normalization"
        );
    }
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
