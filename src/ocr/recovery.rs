use super::*;

/// Use the same bounded alarm cleanup as rendering for recognition only. A
/// neighboring alarm rim can touch a zero and otherwise join it to a tall icon.
/// The original source remains the reference for all actual cleanup decisions.
fn recognition_surface(rgb: &RgbImage, detections: &[Detection]) -> RgbImage {
    let mut page = Page::new(0, "OCR".into(), crate::model::Source::Image(PathBuf::new()));
    page.regions = detections
        .iter()
        .map(|d| Region {
            text: d.text.clone(),
            rect: d.rect,
            kind: classify(&d.text),
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(d.confidence),
            independently_confirmed: false,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        })
        .collect();
    let mut surface = rgb.clone();
    crate::experion_theme::remove_warning_triangles(&mut surface, &page);
    surface
}

pub(super) fn position_reading(text: &str) -> Option<ParsedNumeric> {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    // O/0 is ambiguous in general prose. This normalization is used only with
    // valve geometry, canvas background and a second independent reading.
    let normalized = if compact.eq_ignore_ascii_case("O%") {
        "0%"
    } else {
        &compact
    };
    numeric::parse_numeric_reading(normalized).filter(|p| {
        p.unit_suffix.as_deref() == Some("%")
            && (0.0..=100.0).contains(&p.canonical_value)
            && p.numeric_text.chars().all(|c| c.is_ascii_digit())
    })
}

fn position_rect(
    rect: BoxN,
    detections: &[Detection],
    rgb: &RgbImage,
    canvas: [u8; 3],
) -> Option<BoxN> {
    if rect.h > 0.08 || rect.w > 0.15 {
        return None;
    }
    let tag_height = detections
        .iter()
        .filter(|d| d.confidence >= 0.85)
        .filter(|d| normalize_tag(&d.text).is_some_and(|t| crate::model::is_valve_tag(&t)))
        .filter_map(|d| {
            let dx = (d.rect.x + d.rect.w * 0.5 - rect.x - rect.w * 0.5).abs();
            let dy = (d.rect.y + d.rect.h * 0.5 - rect.y - rect.h * 0.5).abs();
            (dx < 0.08 && dy < 0.10).then_some((dx * dx + dy * dy, d.rect.h))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))?
        .1;
    let max_height = (tag_height * rgb.height() as f32 * 1.3).round() as u32;
    let bounded = crate::cv::readout::Readout::new(rgb, rect, canvas, Some(max_height))
        .bounds(rgb.dimensions())?;
    (bounded.w * rgb.width() as f32 >= bounded.h * rgb.height() as f32 * 1.1).then_some(bounded)
}

fn valve_context(rect: BoxN, detections: &[Detection], rgb: &RgbImage, canvas: [u8; 3]) -> bool {
    let glyph = rect.h * rgb.height() as f32;
    if rect.w * rgb.width() as f32 > glyph * 4.5 {
        return false;
    }
    let anchored = detections.iter().any(|tag| {
        let Some(text) = normalize_tag(&tag.text) else {
            return false;
        };
        crate::model::is_valve_tag(&text)
            && tag.confidence >= 0.85
            && rect.h >= tag.rect.h * 0.35
            && rect.h <= tag.rect.h * 1.65
            && (rect.x + rect.w * 0.5 - tag.rect.x - tag.rect.w * 0.5).abs() * rgb.width() as f32
                <= glyph * 7.
            && (0.0..=tag.rect.h.max(rect.h) * 8.).contains(&(rect.y - tag.rect.y))
    });
    if !anchored {
        return false;
    }
    let (x0, y0, x1, y1) = rect.to_pixel_rect(rgb.width(), rgb.height());
    let pad = ((y1 - y0) / 5).max(2);
    let mut quiet = 0;
    let mut total = 0;
    for y in y0.saturating_sub(pad)..(y1 + pad).min(rgb.height()) {
        for x in x0.saturating_sub(pad)..(x1 + pad).min(rgb.width()) {
            if x >= x0 && x < x1 && y >= y0 && y < y1 {
                continue;
            }
            total += 1;
            quiet += usize::from(
                rgb.get_pixel(x, y)
                    .0
                    .iter()
                    .zip(canvas)
                    .all(|(a, b)| a.abs_diff(b) <= 10),
            );
        }
    }
    total > 0 && quiet * 100 >= total * 70
}

fn confirmed_positions(detections: &[Detection], rgb: &RgbImage) -> Vec<Region> {
    let mut positions: Vec<Region> = Vec::new();
    let canvas = crate::pixel_ops::dominant(rgb);
    for d in detections
        .iter()
        .filter(|d| d.engine != Engine::LineRecognition && d.confidence >= 0.90)
    {
        let Some(reading) = position_reading(&d.text) else {
            continue;
        };
        let Some(rect) = position_rect(d.rect, detections, rgb, canvas) else {
            continue;
        };
        if !valve_context(rect, detections, rgb, canvas) {
            continue;
        }
        let confirmed = d.engine == Engine::PdfNative
            || detections.iter().any(|other| {
                other.engine != d.engine
                    && other.confidence >= 0.90
                    && overlaps(d.rect, other.rect)
                    && position_reading(&other.text)
                        .is_some_and(|p| numeric::numbers_agree(&reading, &p))
            });
        if !confirmed || positions.iter().any(|p| overlaps(p.rect, rect)) {
            continue;
        }
        positions.push(Region {
            text: format!("{}%", reading.numeric_text),
            rect,
            kind: Kind::Status,
            manual: false,
            remove: true,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(d.confidence),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        });
    }
    positions
}

pub(super) fn apply_positions(regions: &mut Vec<Region>, detections: &[Detection], rgb: &RgbImage) {
    let surface = recognition_surface(rgb, detections);
    let positions = confirmed_positions(detections, &surface);
    regions.retain(|r| {
        r.manual
            || !positions.iter().any(|p| {
                matches!(r.kind, Kind::Value | Kind::Unit | Kind::Label)
                    && (p.rect.contains_center(r.rect)
                        || (r.rect.contains_center(p.rect) && r.rect.iou(p.rect) > 0.02))
                    && ((r.kind == Kind::Label && r.confidence.unwrap_or(0.) < 0.5)
                        || numeric::parse_numeric_reading(&r.text).is_some()
                        || matches!(r.text.trim(), "%" | "O%" | "o%"))
            })
    });
    regions.extend(positions);
}

/// Retry bounded neighborhoods of percent units or continuous-control valves.
/// Scheduling a crop never authorizes removal of a valve or an unconfirmed value.
fn percent_windows(detections: &[Detection], rgb: &RgbImage) -> Vec<(BoxN, BoxN, bool)> {
    let confirmed = confirmed_positions(detections, rgb);
    let mut windows: Vec<(BoxN, BoxN, bool)> = Vec::new();
    for unit in detections {
        if unit.text.trim() != "%" || unit.confidence < 0.9 {
            continue;
        }
        let u = unit.rect;
        let anchored = detections.iter().any(|tag| {
            let Some(text) = normalize_tag(&tag.text) else {
                return false;
            };
            let valve = crate::model::is_valve_tag(&text);
            valve
                && tag.confidence >= 0.85
                && u.h >= tag.rect.h * 0.35
                && u.h <= tag.rect.h * 1.65
                && u.w <= u.h * 1.3
                && (u.x + u.w * 0.5 - tag.rect.x - tag.rect.w * 0.5).abs() <= 0.065
                && (u.y - tag.rect.y).abs() <= tag.rect.h.max(u.h) * 7.
        });
        let already_read = confirmed
            .iter()
            .any(|d| overlaps(u, d.rect) || d.rect.contains_center(u));
        if !anchored
            || already_read
            || windows
                .iter()
                .any(|(_, previous, _)| previous.iou(u) > 0.35)
        {
            continue;
        }
        let horizontal_glyph = u.h * rgb.height() as f32 / rgb.width() as f32;
        let x = (u.x - horizontal_glyph * 3.).max(0.);
        let y = (u.y - u.h * 0.25).max(0.);
        let right = (u.x + u.w + horizontal_glyph * 0.35).min(1.);
        let bottom = (u.y + u.h * 1.25).min(1.);
        windows.push((
            BoxN {
                x,
                y,
                w: right - x,
                h: bottom - y,
            },
            u,
            true,
        ));
        if windows.len() >= 32 {
            break;
        }
    }
    // Search the position neighborhood when a continuous-control valve's small
    // percentage was missed altogether. A tag schedules OCR, never removal:
    // explicit '%' text, two readings and bounded glyphs remain mandatory.
    for tag in detections.iter().filter(|d| d.confidence >= 0.9) {
        let Some(name) = normalize_tag(&tag.text) else {
            continue;
        };
        if !crate::model::is_control_valve_tag(&name) {
            continue;
        }
        let th = tag.rect.h;
        let tx = th * rgb.height() as f32 / rgb.width() as f32;
        let cx = tag.rect.x + tag.rect.w * 0.5;
        // Position text can sit left of the symbol while its tag extends right.
        // Four glyphs clipped the leading zero on these valve layouts.
        let x = (cx - tx * 6.).max(0.);
        let y = (tag.rect.y + th).min(1.);
        let right = (cx + tx * 4.).min(1.);
        let bottom = (tag.rect.y + th * 7.).min(1.);
        let window = BoxN {
            x,
            y,
            w: right - x,
            h: bottom - y,
        };
        if !window.valid()
            || confirmed.iter().any(|d| window.contains_center(d.rect))
            || windows.iter().any(|(r, _, _)| r.iou(window) > 0.5)
        {
            continue;
        }
        windows.push((window, tag.rect, false));
        if windows.len() >= 32 {
            break;
        }
    }
    windows
}

fn word_candidates(rgb: &RgbImage, detections: &[Detection]) -> Vec<BoxN> {
    let canvas = crate::pixel_ops::dominant(rgb);
    // Known tags and safety lettering are not percent readings. Do not spend
    // the bounded recovery budget recognizing them again near each valve.
    let static_text: Vec<_> = detections
        .iter()
        .filter(|d| {
            d.confidence >= 0.85
                && matches!(classify(&d.text), Kind::Tag | Kind::Interlock | Kind::Alarm)
        })
        .map(|d| d.rect)
        .collect();
    let mut words: Vec<BoxN> = Vec::new();
    for (window, anchor, unit) in percent_windows(detections, rgb) {
        let max_height =
            (anchor.h * rgb.height() as f32 * if unit { 1.8 } else { 1.3 }).round() as u32;
        let readout = crate::cv::readout::Readout::new(rgb, window, canvas, Some(max_height));
        for rect in readout.word_boxes(rgb.dimensions()) {
            if static_text.iter().any(|r| r.contains_center(rect)) {
                continue;
            }
            if valve_context(rect, detections, rgb, canvas)
                && !words.iter().any(|b| b.iou(rect) > 0.5)
            {
                words.push(rect);
                if words.len() >= 64 {
                    return words;
                }
            }
        }
    }
    words
}

pub(super) fn recover_percent_readings(
    models: &Path,
    rgb: &RgbImage,
    detections: &[Detection],
    cancel: &AtomicBool,
) -> Result<Vec<Detection>> {
    let surface = recognition_surface(rgb, detections);
    let rgb = &surface;
    let words = word_candidates(rgb, detections);
    let preliminary = paddle::lines_cancellable(models, rgb, &words, cancel)?;
    let canvas = crate::pixel_ops::dominant(rgb);
    let mut recovered = Vec::new();
    for mut line in preliminary {
        check_cancel(cancel)?;
        let Some(reading) = position_reading(&line.text) else {
            continue;
        };
        if line.confidence < 0.9 {
            continue;
        }
        let Some(window) = words.iter().find(|r| r.contains_center(line.rect)) else {
            continue;
        };
        let (x0, y0, x1, y1) = window.to_pixel_rect(rgb.width(), rgb.height());
        let exact = BoxN {
            x: x0 as f32 / rgb.width() as f32,
            y: y0 as f32 / rgb.height() as f32,
            w: (x1 - x0) as f32 / rgb.width() as f32,
            h: (y1 - y0) as f32 / rgb.height() as f32,
        };
        // Give the detector real context around the localized glyph row; a
        // tightly cropped 30-pixel word can be lost at its padded tile boundary.
        let pad = (y1 - y0).max(8);
        let a = x0.saturating_sub(pad);
        let b = y0.saturating_sub(pad);
        let c = (x1 + pad).min(rgb.width());
        let d = (y1 + pad).min(rgb.height());
        let context = BoxN {
            x: a as f32 / rgb.width() as f32,
            y: b as f32 / rgb.height() as f32,
            w: (c - a) as f32 / rgb.width() as f32,
            h: (d - b) as f32 / rgb.height() as f32,
        };
        let patch = image::imageops::crop_imm(rgb, a, b, c - a, d - b).to_image();
        // Retry only an unresolved local word at 2x for detector stride/phase.
        // This temporary recognition crop never changes the rendered source.
        for factor in [1, 2, 3] {
            let scaled = if factor == 3 {
                // The valve can touch a detector polygon around the tiny word.
                // Retry on the independently localized glyph row with a quiet
                // margin. This recognition-only crop never edits source pixels.
                let mut isolated = patch.clone();
                for (x, y, p) in isolated.enumerate_pixels_mut() {
                    let (gx, gy) = (a + x, b + y);
                    if gx < x0 || gy < y0 || gx >= x1 || gy >= y1 {
                        *p = image::Rgb(canvas);
                    }
                }
                image::imageops::resize(
                    &isolated,
                    isolated.width() * 2,
                    isolated.height() * 2,
                    image::imageops::FilterType::CatmullRom,
                )
            } else if factor == 1 {
                patch.clone()
            } else {
                image::imageops::resize(
                    &patch,
                    patch.width() * factor,
                    patch.height() * factor,
                    image::imageops::FilterType::CatmullRom,
                )
            };
            let mut accepted = false;
            for mut proof in paddle::page(models, &scaled, &[], cancel)? {
                if proof.confidence < 0.9
                    || !position_reading(&proof.text)
                        .is_some_and(|p| numeric::numbers_agree(&reading, &p))
                {
                    continue;
                }
                let mapped = proof.rect.global(context);
                if !exact.contains_center(mapped) {
                    continue;
                }
                // The detector confirms the reading; its CTC box can clip the
                // first glyph. Reuse the complete, already bounded component
                // window for pixels, rather than truncating it to that box.
                let Some(rect) = position_rect(*window, detections, rgb, canvas) else {
                    continue;
                };
                if !valve_context(rect, detections, rgb, canvas) {
                    continue;
                }
                proof.rect = rect;
                proof.char_boxes.clear();
                line.rect = *window;
                line.char_boxes.clear();
                recovered.push(proof);
                recovered.push(line.clone());
                accepted = true;
                break;
            }
            if accepted {
                break;
            }
        }
    }
    Ok(recovered)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn percent_recovery_budget_excludes_known_safety_text_but_retains_an_unread_position() {
        use ab_glyph::FontRef;
        let mut rgb = RgbImage::from_pixel(800, 400, image::Rgb([192; 3]));
        let font =
            FontRef::try_from_slice(include_bytes!("../../runtime/models/NotoSans-Regular.ttf"))
                .unwrap();
        imageproc::drawing::draw_text_mut(&mut rgb, image::Rgb([20; 3]), 270, 90, 22., &font, "0%");
        imageproc::drawing::draw_text_mut(
            &mut rgb,
            image::Rgb([20; 3]),
            390,
            90,
            22.,
            &font,
            "PSD",
        );
        let detections = vec![
            token(
                "FV-1001",
                BoxN {
                    x: 0.38,
                    y: 0.05,
                    w: 0.2,
                    h: 0.06,
                },
            ),
            token(
                "PSD",
                BoxN {
                    x: 390. / 800.,
                    y: 90. / 400.,
                    w: 45. / 800.,
                    h: 25. / 400.,
                },
            ),
        ];
        let words = word_candidates(&rgb, &detections);
        assert!(
            words.iter().any(|r| r.contains(285. / 800., 103. / 400.)),
            "{words:?}"
        );
        assert!(
            !words.iter().any(|r| r.contains(410. / 800., 103. / 400.)),
            "Safety text must not use a percent recovery slot"
        );
    }

    #[test]
    #[ignore = "Requires an explicitly supplied local review fixture and OCR runtime"]
    fn local_position_recovery() {
        let directory = PathBuf::from(std::env::var("HMI_TEST_REVIEW_DIR").unwrap());
        let session: crate::session::Session = serde_json::from_slice(
            &std::fs::read(directory.join("review-session.pivision")).unwrap(),
        )
        .unwrap();
        let page = &session.pages[0];
        let rgb = image::open(directory.join("original-crop.png"))
            .unwrap()
            .to_rgb8();
        let mut detections = Vec::new();
        for region in &page.regions {
            let detection = Detection {
                text: region.text.clone(),
                rect: region.rect.local(page.crop),
                char_boxes: vec![],
                confidence: region.confidence.unwrap_or(0.),
                engine: Engine::Paddle,
            };
            if region.independently_confirmed && position_reading(&region.text).is_some() {
                detections.push(Detection {
                    engine: Engine::LineRecognition,
                    ..detection.clone()
                });
            }
            detections.push(detection);
        }
        let models = models_dir().unwrap();
        let cancel = AtomicBool::new(false);
        for d in detections
            .iter()
            .filter(|d| matches!(d.text.trim(), "M" | "M*" | "A" | "A*"))
        {
            eprintln!(
                "Local mode {} {:?}: anchor={} cell={:?}",
                d.text,
                d.rect,
                super::super::modes::field_anchor(&rgb, d, &detections),
                crate::cv::mode_cell::gray_cell(&rgb, d.rect)
            );
        }
        let mode_proofs =
            super::super::modes::recover(&models, &rgb, &detections, &cancel).unwrap();
        eprintln!("Local mode proofs: {mode_proofs:?}");
        let seals =
            super::super::safety_badges::recover(&models, &rgb, &detections, &cancel).unwrap();
        eprintln!("Recovered local seals: {seals:?}");
        detections.extend(seals);
        let surface = recognition_surface(&rgb, &detections);
        let words = word_candidates(&surface, &detections);
        eprintln!("Local word candidates: {words:?}");
        for line in paddle::lines_cancellable(&models, &surface, &words, &cancel).unwrap() {
            eprintln!("Local word: {line:?}");
        }
        detections.extend(recover_percent_readings(&models, &rgb, &detections, &cancel).unwrap());
        let positions = confirmed_positions(&detections, &surface);
        eprintln!("Confirmed local positions: {positions:?}");
        let expected: usize = std::env::var("HMI_TEST_EXPECT_POSITIONS")
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(positions.len(), expected);
    }

    fn token(text: &str, rect: BoxN) -> Detection {
        Detection {
            text: text.into(),
            rect,
            char_boxes: vec![],
            confidence: 0.98,
            engine: Engine::Paddle,
        }
    }
    #[test]
    fn recovery_requires_a_small_percent_unit_and_excludes_large_actuator_shapes() {
        let tag = token(
            "PV-1001",
            BoxN {
                x: 0.4,
                y: 0.4,
                w: 0.05,
                h: 0.015,
            },
        );
        let unit = token(
            "%",
            BoxN {
                x: 0.42,
                y: 0.45,
                w: 0.01,
                h: 0.015,
            },
        );
        let rgb = RgbImage::from_pixel(1000, 1000, image::Rgb([192; 3]));
        for name in ["PV-1001", "PDV-1001", "MOV-1001", "HCV-1001", "PCV-1001"] {
            let mut family = tag.clone();
            family.text = name.into();
            assert_eq!(percent_windows(&[family], &rgb).len(), 1, "{name}");
        }
        let tag_windows = percent_windows(std::slice::from_ref(&tag), &rgb);
        assert_eq!(tag_windows.len(), 1);
        assert!(tag_windows[0].0.contains(
            tag.rect.x + tag.rect.w * 0.5 - tag.rect.h * 5.,
            tag.rect.y + tag.rect.h * 3.
        ));
        assert!(percent_windows(std::slice::from_ref(&unit), &rgb).is_empty());
        let candidates = percent_windows(&[tag.clone(), unit.clone()], &rgb);
        assert_eq!(candidates.iter().filter(|(_, _, unit)| *unit).count(), 1);
        assert!(candidates[0].0.y > tag.rect.y + tag.rect.h);
        let oversized = token(
            "%",
            BoxN {
                h: 0.05,
                ..unit.rect
            },
        );
        assert!(percent_windows(&[tag, oversized], &rgb)
            .iter()
            .all(|(_, _, unit)| !*unit));
    }

    #[test]
    fn valve_position_requires_independent_reading_and_canvas_not_faceplate() {
        let tag = token(
            "PV-1001",
            BoxN {
                x: 0.4,
                y: 0.4,
                w: 0.05,
                h: 0.015,
            },
        );
        let reading = token(
            "0%",
            BoxN {
                x: 0.42,
                y: 0.45,
                w: 0.023,
                h: 0.015,
            },
        );
        let mut confirmation = reading.clone();
        confirmation.engine = Engine::LineRecognition;
        confirmation.text = "O%".into();
        let mut rgb = RgbImage::from_pixel(1000, 1000, image::Rgb([192; 3]));
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(
            &mut rgb,
            image::Rgb([20; 3]),
            420,
            448,
            18.,
            &font,
            "0%",
        );
        let mut regions = vec![];
        apply_positions(&mut regions, &[tag.clone(), reading.clone()], &rgb);
        assert!(regions.is_empty());
        let detections = [tag, reading, confirmation];
        apply_positions(&mut regions, &detections, &rgb);
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].text, "0%");
        assert_eq!(regions[0].kind, Kind::Status);
        assert!(regions[0].remove && regions[0].independently_confirmed);
        let mut wrapped = vec![Region {
            text: "0%".into(),
            kind: Kind::Value,
            rect: BoxN {
                w: 0.08,
                ..detections[1].rect
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: false,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        }];
        apply_positions(&mut wrapped, &detections, &rgb);
        assert_eq!(
            wrapped.len(),
            1,
            "The broad parent must not shield its confirmed glyphs"
        );
        assert_eq!(wrapped[0].kind, Kind::Status);
        for y in 440..475 {
            for x in 410..455 {
                rgb.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        let mut field_regions = vec![];
        apply_positions(&mut field_regions, &detections, &rgb);
        assert!(
            field_regions.is_empty(),
            "Engineering units inside a field are retained"
        );
        assert!(position_reading("OPEN O%").is_none());
        assert!(position_reading("200%").is_none());
    }
}
