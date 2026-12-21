//! Recover discrete readouts from their real source fields. A clipped word is
//! only a search hint; two localized OCR paths must agree before replacing it.
use super::*;

/// The station-control detector may prefer a larger surrounding enclosure.
/// A connected light field supplies an independent, bounded readout boundary.
pub(crate) fn bright_frame(rgb: &RgbImage, rect: BoxN) -> Option<BoxN> {
    let (w, h) = rgb.dimensions();
    if !rect.valid() {
        return None;
    }
    let (a, b, c, d) = rect.to_pixel_rect(w, h);
    let glyph = d - b;
    if !(8..=128).contains(&glyph) {
        return None;
    }
    let (left, top, right, bottom) = (
        a.saturating_sub(glyph * 8),
        b.saturating_sub(glyph),
        (c + glyph * 8).min(w),
        (d + glyph).min(h),
    );
    let (sw, sh) = ((right - left) as usize, (bottom - top) as usize);
    if sw * sh > 262_144 {
        return None;
    }
    // A pale panel or bevel can connect to a brighter readout. Do not join
    // distinct surfaces into one component merely because both are light.
    // Four local tone hypotheses keep discovery bounded and independent of
    // the dominant color of the entire source document.
    let mut counts = [0usize; 256];
    for y in top..bottom {
        for x in left..right {
            let p = rgb.get_pixel(x, y).0;
            if processing::px_sat(p) <= 18 && processing::luma(p) >= 180 {
                counts[processing::luma(p) as usize] += 1;
            }
        }
    }
    let mut ranked: Vec<_> = counts
        .into_iter()
        .enumerate()
        .filter(|(_, count)| *count >= 64)
        .collect();
    ranked.sort_unstable_by_key(|a| std::cmp::Reverse(a.1));
    let mut tones: Vec<u8> = Vec::new();
    for (tone, _) in ranked {
        if tones
            .iter()
            .all(|&previous| previous.abs_diff(tone as u8) >= 9)
        {
            tones.push(tone as u8);
        }
        if tones.len() == 4 {
            break;
        }
    }
    let mut best = None;
    for tone in tones {
        let light = |x: usize, y: usize| {
            let p = rgb.get_pixel(left + x as u32, top + y as u32).0;
            processing::px_sat(p) <= 18 && processing::luma(p).abs_diff(tone) <= 4
        };
        let mut seen = vec![false; sw * sh];
        let mut flood = crate::cv::components::FloodFill::default();
        for y in 0..sh {
            for x in 0..sw {
                if seen[y * sw + x] || !light(x, y) {
                    continue;
                }
                let cc = flood.take((sw, sh), (x, y), &mut seen, 1, |xx, yy, _, _| light(xx, yy));
                let (x0, y0, x1, y1) = cc.bounds;
                let (fw, fh) = (x1 - x0 + 1, y1 - y0 + 1);
                if x0 == 0
                    || y0 == 0
                    || x1 + 1 == sw
                    || y1 + 1 == sh
                    || fw < fh * 2
                    || fw > fh * 20
                    || fh < glyph as usize / 2
                    || fh > glyph as usize * 2
                    || cc.points.len() * 100 < fw * fh * 50
                {
                    continue;
                }
                let bounds = BoxN {
                    x: (left + x0 as u32) as f32 / w as f32,
                    y: (top + y0 as u32) as f32 / h as f32,
                    w: fw as f32 / w as f32,
                    h: fh as f32 / h as f32,
                };
                if !bounds.contains_center(rect) {
                    continue;
                }
                // All four sides must be straight light runs. Letter strokes, a
                // white canvas and open process symbols cannot qualify as a field.
                let horizontal = [y0, y1]
                    .into_iter()
                    .all(|yy| (x0..=x1).filter(|&xx| light(xx, yy)).count() * 100 >= fw * 85);
                let vertical = [x0, x1]
                    .into_iter()
                    .all(|xx| (y0..=y1).filter(|&yy| light(xx, yy)).count() * 100 >= fh * 85);
                if horizontal && vertical && best.is_none_or(|(area, _)| fw * fh < area) {
                    best = Some((fw * fh, bounds));
                }
            }
        }
    }
    best.map(|(_, r)| r)
}

fn pump_pair(rgb: &RgbImage, d: &Detection, all: &[Detection]) -> Option<BoxN> {
    let text = d.text.split_whitespace().collect::<String>();
    if d.confidence < 0.85 || !matches!(text.as_str(), "A" | "R" | "AR") {
        return None;
    }
    let (w, h) = rgb.dimensions();
    if !(8. ..=128.).contains(&(d.rect.h * h as f32)) {
        return None;
    }
    let pad = d.rect.h * h as f32 / w as f32;
    let search = if text.len() == 1 {
        BoxN {
            x: (d.rect.x - pad).max(0.),
            w: (d.rect.w + pad * 2.).min(1. - (d.rect.x - pad).max(0.)),
            ..d.rect
        }
    } else {
        d.rect
    };
    let field = crate::cv::mode_cell::gray_cell(rgb, search)?;
    let width = field.w * w as f32;
    let height = field.h * h as f32;
    if width < height * 1.4 || width > height * 2.2 {
        return None;
    }
    let pump = all.iter().any(|p| {
        p.confidence >= 0.9
            && normalize_tag(&p.text).is_some_and(|tag| {
                ["PBE-", "PBA-", "PBT-", "PBC-", "PBP-", "PAT-"]
                    .iter()
                    .any(|prefix| tag.starts_with(prefix))
            })
            && p.rect.y < field.y
            && field.y - p.rect.y <= p.rect.h.max(field.h) * 7.
            && (p.rect.x + p.rect.w * 0.5 - field.x - field.w * 0.5).abs() * w as f32 <= height * 5.
    });
    let current = all.iter().any(|p| {
        p.rect != d.rect
            && p.confidence >= 0.9
            && numeric::parse_numeric_reading(&p.text).is_some()
            && (p.rect.y + p.rect.h * 0.5 - field.y - field.h * 0.5).abs()
                <= p.rect.h.max(field.h) * 0.6
            && p.rect.x + p.rect.w <= field.x
            && (field.x - p.rect.x - p.rect.w) * w as f32 <= height * 4.
    });
    (pump && !current).then_some(field)
}

fn digital_hint(rgb: &RgbImage, d: &Detection, all: &[Detection]) -> Option<BoxN> {
    let text = d.text.trim().to_ascii_uppercase();
    // TRIF never becomes TRIP by substitution. It merely schedules two new
    // readings of this source field, which must both actually read TRIP.
    if d.confidence < 0.85 || !matches!(text.as_str(), "NORMAL" | "TRIP" | "TRIF") {
        return None;
    }
    digital_state_field(
        rgb,
        if text == "TRIF" { "TRIP" } else { &text },
        d.rect,
        all.iter()
            .filter(|p| p.confidence >= 0.9 && is_digital_state_tag(&p.text))
            .map(|p| p.rect),
    )
}

fn windows(rgb: &RgbImage, detections: &[Detection]) -> Vec<(Detection, BoxN, bool)> {
    let mut windows: Vec<(Detection, BoxN, bool)> = Vec::new();
    // Either recognition path may discover a clipped state or a single A.
    // These are scheduling hints only; recovery still requires two new,
    // agreeing readings of the actual field before retiring any old token.
    for d in detections {
        let found = pump_pair(rgb, d, detections)
            .map(|r| (r, true))
            .or_else(|| digital_hint(rgb, d, detections).map(|r| (r, false)));
        let Some((frame, pair)) = found else { continue };
        if windows.iter().all(|(_, r, _)| r.iou(frame) < 0.5) {
            windows.push((d.clone(), frame, pair));
        }
        if windows.len() == 32 {
            break;
        }
    }
    windows
}

fn pair_for_recognition(source: &RgbImage) -> Option<RgbImage> {
    let (w, h) = source.dimensions();
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 262_144 {
        return None;
    }
    let gray = |x, y| {
        let p = source.get_pixel(x, y).0;
        processing::px_sat(p) <= 18 && (75..=145).contains(&processing::luma(p))
    };
    let (mut a, mut b, mut c, mut d) = (w, h, 0, 0);
    let mut count = 0;
    for y in 0..h {
        for x in 0..w {
            if gray(x, y) {
                a = a.min(x);
                b = b.min(y);
                c = c.max(x + 1);
                d = d.max(y + 1);
                count += 1;
            }
        }
    }
    if c <= a || d <= b {
        return None;
    }
    let (width, height) = (c - a, d - b);
    if width * 10 < height * 14 || width * 10 > height * 22 || count * 100 < width * height * 35 {
        return None;
    }
    let horizontal = [b, d - 1]
        .into_iter()
        .all(|y| (a..c).filter(|&x| gray(x, y)).count() * 100 >= width as usize * 85);
    let vertical = [a, c - 1]
        .into_iter()
        .all(|x| (b..d).filter(|&y| gray(x, y)).count() * 100 >= height as usize * 85);
    if !horizontal || !vertical {
        return None;
    }
    // Repeated normalized-to-pixel conversion can add a canvas column to the
    // proved gray rectangle. Its bright pixels must not become a false dark
    // glyph when contrast is inverted. Trim only the closed gray source box.
    let mut result = image::imageops::crop_imm(source, a, b, width, height).to_image();
    modes::normalize_gray_cell_for_recognition(&mut result, BoxN::default()).then_some(result)
}

pub(super) fn recover(
    models: &Path,
    rgb: &RgbImage,
    detections: &mut Vec<Detection>,
    cancel: &AtomicBool,
) -> Result<()> {
    let windows = windows(rgb, detections);
    #[cfg(test)]
    if let Some(directory) = std::env::var_os("HMI_TEST_DISCRETE_CAPTURE").map(PathBuf::from) {
        std::fs::create_dir_all(&directory)?;
        let inputs: Vec<_> = detections.iter().map(|d| serde_json::json!({
            "text":d.text,"rect":d.rect,"confidence":d.confidence,"engine":format!("{:?}",d.engine),
            "pair":pump_pair(rgb,d,detections),"digital":digital_hint(rgb,d,detections)
        })).collect();
        std::fs::write(
            directory.join("discrete-inputs.json"),
            serde_json::to_vec_pretty(&inputs)?,
        )?;
    }
    for (seed, frame, pair) in windows {
        check_cancel(cancel)?;
        let (a, b, c, d) = frame.to_pixel_rect(rgb.width(), rgb.height());
        let (sa, sb, sc, sd) = seed.rect.to_pixel_rect(rgb.width(), rgb.height());
        let pad = ((sd - sb) / 5).max(2);
        let (x, y, right, bottom) = if pair {
            (a, b, c, d)
        } else {
            (
                sa.saturating_sub(pad).max(a),
                sb.saturating_sub(pad).max(b),
                (sc + pad).min(c),
                (sd + pad).min(d),
            )
        };
        // PDF rasterizers can retain very different contrast in the white R
        // of a gray AR cell. Reuse the bounded mode-recognition transform;
        // the actual source glyph coverage supplies every transformed pixel.
        let pair_source = if pair {
            let source = image::imageops::crop_imm(rgb, x, y, right - x, bottom - y).to_image();
            let Some(source) = pair_for_recognition(&source) else {
                continue;
            };
            Some(source)
        } else {
            None
        };
        // The detector expands its text box beyond the glyphs. A complete
        // quiet margin keeps that expansion inside the recognition image,
        // including a one-pixel rounding difference in a full display crop.
        let quiet = 64;
        let (patch, transform) = match &pair_source {
            Some(source) => prepare_clean_ocr_patch(
                source,
                (0, 0, source.width(), source.height()),
                3,
                quiet,
                (896, 360),
            ),
            None => prepare_clean_ocr_patch(
                rgb,
                (x as usize, y as usize, right - x, bottom - y),
                3,
                quiet,
                (896, 360),
            ),
        };
        let content = BoxN {
            x: quiet as f32 / patch.width() as f32,
            y: quiet as f32 / patch.height() as f32,
            w: transform.up_w as f32 / patch.width() as f32,
            h: transform.up_h as f32 / patch.height() as f32,
        };
        let canonical = |text: &str| {
            let word = text
                .split_whitespace()
                .collect::<String>()
                .to_ascii_uppercase();
            (if pair {
                word == "AR"
            } else {
                matches!(word.as_str(), "NORMAL" | "TRIP")
            })
            .then_some(word)
        };
        let lines = paddle::lines_cancellable(models, &patch, &[content], cancel)?;
        let proofs = paddle::page(models, &patch, &[], cancel)?;
        #[cfg(test)]
        if std::env::var_os("HMI_DEBUG_DISCRETE_RECOVERY").is_some() {
            eprintln!("DISCRETE RAW at {frame:?}: line={lines:?}; detector={proofs:?}");
        }
        let Some((line, proof, word)) =
            lines
                .iter()
                .filter(|p| p.confidence >= 0.9)
                .find_map(|line| {
                    let word = canonical(&line.text)?;
                    proofs
                        .iter()
                        .find(|p| p.confidence >= 0.9 && canonical(&p.text).as_ref() == Some(&word))
                        .map(|p| (line, p, word))
                })
        else {
            continue;
        };
        let target = if pair { frame } else { seed.rect };
        // Retire only the exact overlapping hint. Tags, engineering units and
        // unrelated occurrences retain their own source coordinates.
        detections.retain(|d| {
            !(frame.contains_center(d.rect)
                && (if pair {
                    matches!(
                        d.text.split_whitespace().collect::<String>().as_str(),
                        "A" | "R" | "AR"
                    )
                } else {
                    d.text.trim().eq_ignore_ascii_case(seed.text.trim())
                }))
        });
        for original in [line, proof] {
            let mut output = original.clone();
            output.text = word.clone();
            output.rect = target;
            output.char_boxes.clear();
            detections.push(output);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_rounded_canvas_column_never_becomes_a_false_glyph_in_pair_recognition() {
        let mut source = RgbImage::from_pixel(81, 51, image::Rgb([221; 3]));
        for y in 0..50 {
            for x in 0..80 {
                source.put_pixel(x, y, image::Rgb([128; 3]));
            }
        }
        for y in 10..40 {
            for x in [8, 9, 10, 55, 56, 57] {
                source.put_pixel(x, y, image::Rgb([255; 3]));
            }
        }
        let before = source.clone();
        let prepared = pair_for_recognition(&source).unwrap();
        assert_eq!(prepared.dimensions(), (80, 50));
        assert_eq!(
            source, before,
            "Recognition preparation must not modify the source"
        );
        for y in 0..50 {
            assert_eq!(
                prepared.get_pixel(79, y).0,
                [235; 3],
                "Canvas cannot create a dark right-hand bar"
            );
        }
        for y in 10..40 {
            for x in [8, 9, 10, 55, 56, 57] {
                assert!(
                    processing::luma(prepared.get_pixel(x, y).0) <= 30,
                    "Both real source glyphs remain readable"
                );
            }
        }
        for y in 10..45 {
            source.put_pixel(79, y, image::Rgb([255; 3]));
        }
        assert!(
            pair_for_recognition(&source).is_none(),
            "A glyph touching an open edge is not a proved closed pair"
        );
        assert!(
            pair_for_recognition(&RgbImage::from_pixel(81, 51, image::Rgb([128; 3]))).is_none(),
            "No actual light glyphs"
        );
        assert!(
            pair_for_recognition(&RgbImage::from_pixel(81, 51, image::Rgb([221; 3]))).is_none()
        );
    }
    #[test]
    #[ignore = "Requires an explicitly supplied private review session"]
    fn local_discrete_field_recovery() {
        let directory = PathBuf::from(std::env::var_os("HMI_TEST_DISCRETE_REVIEW").unwrap());
        let session: crate::session::Session = serde_json::from_slice(
            &std::fs::read(directory.join("review-session.pivision")).unwrap(),
        )
        .unwrap();
        let page = &session.pages[0];
        let native = ingest::load_native(&page.source).unwrap();
        let rgb = processing::crop(&native, page.crop).to_rgb8();
        let mut detections = Vec::new();
        let captured = directory.join("raw-detections-local.json");
        if captured.exists() {
            detections = serde_json::from_slice(&std::fs::read(captured).unwrap()).unwrap();
        } else {
            for r in &page.regions {
                let d = Detection {
                    text: r.text.clone(),
                    rect: r.rect.local(page.crop),
                    char_boxes: vec![],
                    confidence: r.confidence.unwrap_or(0.),
                    engine: Engine::Paddle,
                };
                detections.push(d.clone());
                if r.independently_confirmed {
                    detections.push(Detection {
                        engine: Engine::LineRecognition,
                        ..d
                    });
                }
            }
        }
        for d in &detections {
            if matches!(d.text.trim(), "NORMAL" | "TRIP" | "TRIF" | "A" | "AR") {
                eprintln!(
                    "DISCRETE {:?} {:?} bright={:?} state={:?} pair={:?}",
                    d.engine,
                    d.text,
                    bright_frame(&rgb, d.rect),
                    digital_hint(&rgb, d, &detections),
                    pump_pair(&rgb, d, &detections)
                );
            }
        }
        let mut targets: Vec<(BoxN, String)> = Vec::new();
        for d in &detections {
            let candidate = pump_pair(&rgb, d, &detections)
                .map(|r| (r, "AR".to_owned()))
                .or_else(|| {
                    digital_hint(&rgb, d, &detections).map(|r| {
                        (
                            r,
                            if d.text == "TRIF" {
                                "TRIP".into()
                            } else {
                                d.text.clone()
                            },
                        )
                    })
                });
            if let Some((frame, text)) = candidate {
                if targets.iter().all(|(r, _)| r.iou(frame) < 0.5) {
                    targets.push((frame, text));
                }
            }
        }
        recover(
            &models_dir().unwrap(),
            &rgb,
            &mut detections,
            &AtomicBool::new(false),
        )
        .unwrap();
        let pills = detect_indicator_pill_boxes(&rgb);
        let regions = fuse_detections_with_verifier(detections, &rgb, &pills);
        std::fs::write(
            directory.join("recovered-regions.json"),
            serde_json::to_vec_pretty(&regions).unwrap(),
        )
        .unwrap();
        for (frame, text) in targets {
            assert!(
                regions.iter().any(|r| r.text == text
                    && r.independently_confirmed
                    && frame.contains_center(r.rect)
                    && if text == "AR" {
                        r.kind == Kind::Label
                    } else {
                        r.kind == Kind::Status && r.remove
                    }),
                "Unrecovered discrete source occurrence {text} at {frame:?}"
            );
        }
        let expected: Vec<String> = serde_json::from_slice(
            &std::fs::read(directory.join("expected-readings.json")).unwrap(),
        )
        .unwrap();
        for text in expected {
            assert!(
                regions
                    .iter()
                    .any(|r| r.text == text && r.independently_confirmed),
                "Missing confirmed {text}"
            );
        }
    }
    #[test]
    fn light_field_requires_closed_source_surface_and_never_a_white_canvas_or_free_text() {
        let mut image = RgbImage::from_pixel(600, 300, image::Rgb([192; 3]));
        for y in 110..151 {
            for x in 180..360 {
                image.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        let rect = BoxN {
            x: 200. / 600.,
            y: 117. / 300.,
            w: 140. / 600.,
            h: 29. / 300.,
        };
        assert!(bright_frame(&image, rect).is_some());
        for x in 180..360 {
            image.put_pixel(x, 110, image::Rgb([192; 3]));
        }
        // The remaining straight rectangle is still a real bounded field;
        // opening it into the canvas must remove the connected-light proof.
        for y in 0..151 {
            for x in 180..360 {
                image.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        assert!(bright_frame(&image, rect).is_none());
        assert!(
            bright_frame(&RgbImage::from_pixel(600, 300, image::Rgb([221; 3])), rect).is_none()
        );
        let mut panel = RgbImage::from_pixel(600, 300, image::Rgb([210; 3]));
        for y in 110..151 {
            for x in 180..360 {
                panel.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        assert!(
            bright_frame(&panel, rect).is_some(),
            "A pale panel is not the canvas of the source field"
        );
        // A different light tone reaches the edge and touches the field;
        // it is not permission to treat the whole combined surface as a box.
        let mut bridge = RgbImage::from_pixel(600, 300, image::Rgb([192; 3]));
        for y in 110..151 {
            for x in 180..360 {
                bridge.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        for y in 115..145 {
            for x in 360..600 {
                bridge.put_pixel(x, y, image::Rgb([210; 3]));
            }
        }
        assert!(bright_frame(&bridge, rect).is_some());
        for y in 115..145 {
            for x in 360..600 {
                bridge.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        assert!(
            bright_frame(&bridge, rect).is_none(),
            "A truly open source surface is not a closed field"
        );
    }
    #[test]
    fn a_single_letter_only_schedules_the_complete_gray_pump_pair_but_a_current_is_not_a_pair() {
        let mut image = RgbImage::from_pixel(600, 300, image::Rgb([192; 3]));
        for y in 150..180 {
            for x in 300..360 {
                image.put_pixel(x, y, image::Rgb([128; 3]));
            }
        }
        let seed = Detection {
            text: "A".into(),
            rect: BoxN {
                x: 303. / 600.,
                y: 154. / 300.,
                w: 19. / 600.,
                h: 21. / 300.,
            },
            confidence: 0.99,
            engine: Engine::Paddle,
            char_boxes: vec![],
        };
        let tag = Detection {
            text: "PBE-1001A".into(),
            rect: BoxN {
                x: 280. / 600.,
                y: 120. / 300.,
                w: 90. / 600.,
                h: 20. / 300.,
            },
            ..seed.clone()
        };
        assert!(pump_pair(&image, &seed, &[seed.clone(), tag.clone()]).is_some());
        let current = Detection {
            text: "12".into(),
            rect: BoxN {
                x: 270. / 600.,
                y: 154. / 300.,
                w: 25. / 600.,
                h: 21. / 300.,
            },
            ..seed.clone()
        };
        assert!(pump_pair(&image, &seed, &[seed.clone(), tag.clone(), current.clone()]).is_none());
        let mut uncertain_shape = current;
        uncertain_shape.confidence = 0.3;
        assert!(pump_pair(&image, &seed, &[seed.clone(), tag.clone(), uncertain_shape]).is_some(),
            "A weak numeric shape in a pump icon cannot veto a new two-path reading of its real AR cell");
        let secondary = Detection {
            engine: Engine::LineRecognition,
            ..seed.clone()
        };
        assert_eq!(
            windows(&image, &[secondary, tag]).len(),
            1,
            "A secondary A only schedules verification; it is not promoted to a primary proof"
        );
        assert!(pump_pair(&image, &seed, std::slice::from_ref(&seed)).is_none());
    }
    #[test]
    fn a_secondary_discrete_word_schedules_new_readings_without_becoming_independent_evidence() {
        let mut image = RgbImage::from_pixel(600, 300, image::Rgb([192; 3]));
        for y in 150..200 {
            for x in 200..480 {
                image.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        let seed = Detection {
            text: "NORMAL".into(),
            rect: BoxN {
                x: 260. / 600.,
                y: 160. / 300.,
                w: 150. / 600.,
                h: 28. / 300.,
            },
            confidence: 0.99,
            engine: Engine::LineRecognition,
            char_boxes: vec![],
        };
        let tag = Detection {
            text: "XS-1001-99".into(),
            rect: BoxN {
                x: 250. / 600.,
                y: 110. / 300.,
                w: 170. / 600.,
                h: 25. / 300.,
            },
            engine: Engine::Paddle,
            ..seed.clone()
        };
        let inputs = vec![seed.clone(), tag.clone()];
        let before = image.clone();
        assert_eq!(windows(&image, &inputs).len(), 1);
        assert_eq!(image, before);
        assert_eq!(inputs[0].engine, Engine::LineRecognition);
        let primary = Detection {
            engine: Engine::Paddle,
            ..seed.clone()
        };
        assert_eq!(
            windows(&image, &[primary, seed.clone(), tag.clone()]).len(),
            1,
            "One agenda entry per physical field"
        );
        assert!(
            windows(&image, std::slice::from_ref(&seed)).is_empty(),
            "No digital tag"
        );
        let weak = Detection {
            confidence: 0.4,
            ..seed
        };
        assert!(
            windows(&image, &[weak, tag]).is_empty(),
            "A weak word is not a scheduling hint"
        );
    }
}
