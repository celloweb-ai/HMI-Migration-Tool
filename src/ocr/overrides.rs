//! Local verification of a clipped canvas override badge. An MSU spelling only
//! schedules recognition; a closed source frame and two MSUO readings prove the
//! occurrence, including its rim. Rendering never uses the recognition surface.
use super::*;

const LIMIT: usize = 16;
const MARGIN: u32 = 40;

struct Window {
    frame: BoxN,
    patch: RgbImage,
    content: BoxN,
}

fn context(rect: BoxN, detections: &[Detection], (w, h): (u32, u32)) -> bool {
    let glyph = rect.h * h as f32;
    let near = |d: &Detection| {
        (d.rect.x + d.rect.w * 0.5 - rect.x - rect.w * 0.5).abs() * w as f32 <= glyph * 6.
            && (d.rect.y + d.rect.h * 0.5 - rect.y - rect.h * 0.5).abs() * h as f32 <= glyph * 4.
    };
    let tag = detections.iter().any(|d| {
        d.confidence >= 0.9 && normalize_tag(&d.text).is_some() && d.rect.y < rect.y && near(d)
    });
    let reading = detections.iter().any(|d| {
        d.confidence >= 0.9 && near(d) && numeric::parse_numeric_reading(&d.text).is_some()
    });
    let unit = detections.iter().any(|d| {
        d.confidence >= 0.85
            && near(d)
            && (numeric::is_known_unit(&d.text)
                || numeric::parse_numeric_reading(&d.text).is_some_and(|p| p.has_unit_suffix))
    });
    let timer = detections.iter().any(|d| {
        d.confidence >= 0.9
            && numeric::is_dynamic_timer_text(&d.text)
            && (d.rect.y + d.rect.h * 0.5 - rect.y - rect.h * 0.5).abs() * h as f32 <= glyph * 0.6
            && d.rect.x >= rect.x + rect.w - rect.h * h as f32 / w as f32 * 0.3
            && (d.rect.x - rect.x - rect.w) * w as f32 <= glyph * 3.
    });
    tag && ((reading && unit) || timer)
}

fn source_frame(rgb: &RgbImage, seed: BoxN) -> Option<(BoxN, [u8; 3])> {
    let (w, h) = rgb.dimensions();
    let (a, b, c, d) = seed.to_pixel_rect(w, h);
    let glyph = d - b;
    if !(12..=160).contains(&glyph) || c <= a || c - a > glyph * 5 {
        return None;
    }
    let pad = (glyph * 3 / 4).clamp(4, 32);
    let (x0, y0, x1, y1) = (
        a.saturating_sub(pad),
        b.saturating_sub(pad),
        (c + pad).min(w),
        (d + pad).min(h),
    );
    let patch = image::imageops::crop_imm(rgb, x0, y0, x1 - x0, y1 - y0).to_image();
    let background = processing::dominant(&patch);
    if processing::px_sat(background) > 18 || processing::luma(background) < 160 {
        return None;
    }
    let (sw, sh) = (patch.width() as usize, patch.height() as usize);
    let ink = |x: usize, y: usize| {
        let p = patch.get_pixel(x as u32, y as u32).0;
        processing::px_sat(p) <= 18
            && p.iter()
                .zip(background)
                .map(|(&a, b)| f32::from(a.abs_diff(b)).powi(2))
                .sum::<f32>()
                >= 18. * 18.
    };
    let mut seen = vec![false; sw * sh];
    let mut fill = crate::cv::components::FloodFill::default();
    let mut frames = Vec::new();
    for y in 0..sh {
        for x in 0..sw {
            if seen[y * sw + x] || !ink(x, y) {
                continue;
            }
            let component = fill.take((sw, sh), (x, y), &mut seen, 1, |xx, yy, _, _| ink(xx, yy));
            let (l, t, r, bottom) = component.bounds;
            let (bw, bh) = (r - l + 1, bottom - t + 1);
            if l == 0
                || t == 0
                || r + 1 == sw
                || bottom + 1 == sh
                || bw * 10 < bh * 18
                || bw > bh * 4
                || bh * 10 < glyph as usize * 6
                || bh * 10 > glyph as usize * 18
                || bw as f32 > (c - a) as f32 * 1.65
                || component.points.len() * 100 > bw * bh * 65
            {
                continue;
            }
            let band = (bh / 12).clamp(1, 4);
            let horizontal = |top: bool| {
                (l..=r)
                    .filter(|&xx| {
                        (0..band)
                            .any(|offset| ink(xx, if top { t + offset } else { bottom - offset }))
                    })
                    .count()
                    * 100
                    >= bw * 80
            };
            let vertical = |left: bool| {
                (t..=bottom)
                    .filter(|&yy| {
                        (0..band).any(|offset| ink(if left { l + offset } else { r - offset }, yy))
                    })
                    .count()
                    * 100
                    >= bh * 80
            };
            if !horizontal(true) || !horizontal(false) || !vertical(true) || !vertical(false) {
                continue;
            }
            let frame = BoxN {
                x: (x0 + l as u32) as f32 / w as f32,
                y: (y0 + t as u32) as f32 / h as f32,
                w: bw as f32 / w as f32,
                h: bh as f32 / h as f32,
            };
            if !frame.contains_center(seed) {
                continue;
            }
            frames.push(frame);
        }
    }
    let [frame] = frames.as_slice() else {
        return None;
    };
    Some((*frame, background))
}

/// Recheck only source pixels. The target must already describe this complete
/// badge; a clipped OCR word cannot claim another frame while rendering.
pub(crate) fn canvas_override_frame(
    rgb: &RgbImage,
    target: BoxN,
    text: &str,
) -> Option<(BoxN, [u8; 3])> {
    if !text.trim().eq_ignore_ascii_case("MSUO") || !target.valid() {
        return None;
    }
    let (frame, background) = source_frame(rgb, target)?;
    let (w, h) = rgb.dimensions();
    let (a, b, c, d) = target.to_pixel_rect(w, h);
    let (left, top, right, bottom) = frame.to_pixel_rect(w, h);
    if frame.iou(target) < 0.97
        || a.abs_diff(left) > 1
        || b.abs_diff(top) > 1
        || c.abs_diff(right) > 1
        || d.abs_diff(bottom) > 1
    {
        return None;
    }
    Some((frame, background))
}

fn framed_word(rgb: &RgbImage, seed: BoxN) -> Option<(BoxN, RgbImage, BoxN)> {
    let (frame, background) = source_frame(rgb, seed)?;
    let (w, h) = rgb.dimensions();
    let (left, top, right, bottom) = frame.to_pixel_rect(w, h);
    let inset = (bottom - top).div_ceil(8).clamp(2, 12);
    if right <= left + inset * 2 || bottom <= top + inset * 2 {
        return None;
    }
    let body = BoxN {
        x: inset as f32 / (right - left) as f32,
        y: inset as f32 / (bottom - top) as f32,
        w: (right - left - inset * 2) as f32 / (right - left) as f32,
        h: (bottom - top - inset * 2) as f32 / (bottom - top) as f32,
    };
    let mut surface =
        image::imageops::crop_imm(rgb, left, top, right - left, bottom - top).to_image();
    // Recognition-only contrast on this already proved body. Peel the border
    // before component localization so it cannot be read as another letter.
    let luminance = processing::luma(background) as f32;
    let (a, b, c, d) = body.to_pixel_rect(surface.width(), surface.height());
    for (x, y, p) in surface.enumerate_pixels_mut() {
        let value = if x >= a && x < c && y >= b && y < d {
            (235. + (processing::luma(p.0) as f32 - luminance) * 6.).clamp(0., 255.) as u8
        } else {
            235
        };
        *p = image::Rgb([value; 3]);
    }
    let readout = crate::cv::readout::Readout::new(&surface, body, [235; 3], Some(bottom - top));
    let words = readout.word_boxes(surface.dimensions());
    let [word] = words.as_slice() else {
        return None;
    };
    Some((frame, surface, *word))
}

fn windows(rgb: &RgbImage, detections: &[Detection]) -> Vec<Window> {
    let mut output: Vec<Window> = Vec::new();
    for d in detections.iter().filter(|d| {
        d.engine != Engine::LineRecognition
            && d.confidence >= 0.85
            && matches!(d.text.trim().to_ascii_uppercase().as_str(), "MSU" | "MSUO")
    }) {
        let Some((frame, surface, word)) = framed_word(rgb, d.rect) else {
            continue;
        };
        if !context(frame, detections, rgb.dimensions())
            || output
                .iter()
                .any(|previous| overlaps(previous.frame, frame))
        {
            continue;
        }
        let (a, b, c, d) = word.to_pixel_rect(surface.width(), surface.height());
        let (patch, transform) = prepare_clean_ocr_patch(
            &surface,
            (a as usize, b as usize, c - a, d - b),
            3,
            MARGIN,
            (960, 360),
        );
        let content = BoxN {
            x: MARGIN as f32 / patch.width() as f32,
            y: MARGIN as f32 / patch.height() as f32,
            w: transform.up_w as f32 / patch.width() as f32,
            h: transform.up_h as f32 / patch.height() as f32,
        };
        output.push(Window {
            frame,
            patch,
            content,
        });
        if output.len() >= LIMIT {
            break;
        }
    }
    output
}

fn agrees(line: &Detection, proof: &Detection) -> bool {
    line.engine == Engine::LineRecognition
        && proof.engine == Engine::Paddle
        && line.confidence >= 0.9
        && proof.confidence >= 0.9
        && line.text.trim().eq_ignore_ascii_case("MSUO")
        && proof.text.trim().eq_ignore_ascii_case("MSUO")
}

pub(super) fn recover(
    models: &Path,
    rgb: &RgbImage,
    detections: &[Detection],
    cancel: &AtomicBool,
) -> Result<Vec<Detection>> {
    check_cancel(cancel)?;
    let windows = windows(rgb, detections);
    if windows.is_empty() {
        return Ok(vec![]);
    }
    let width = windows.iter().map(|w| w.patch.width()).max().unwrap_or(1);
    let height: u32 = windows.iter().map(|w| w.patch.height()).sum();
    let mut atlas = RgbImage::from_pixel(width, height, image::Rgb([235; 3]));
    let mut locations = Vec::new();
    let mut y = 0;
    for window in &windows {
        image::imageops::replace(&mut atlas, &window.patch, 0, i64::from(y));
        let frame = BoxN {
            x: 0.,
            y: y as f32 / height as f32,
            w: window.patch.width() as f32 / width as f32,
            h: window.patch.height() as f32 / height as f32,
        };
        locations.push((frame, window.content.global(frame)));
        y += window.patch.height();
    }
    let rectangles: Vec<_> = locations.iter().map(|(_, content)| *content).collect();
    let lines = paddle::lines_cancellable(models, &atlas, &rectangles, cancel)?;
    #[cfg(test)]
    if std::env::var_os("HMI_DEBUG_FIELD_MODES").is_some() {
        for line in &lines {
            eprintln!("CANVAS OVERRIDE LINE {line:?}");
        }
    }
    let mut out = Vec::new();
    for (window, (location, _)) in windows.iter().zip(locations) {
        check_cancel(cancel)?;
        let Some(line) = lines.iter().find(|line| {
            location.contains_center(line.rect)
                && line.confidence >= 0.9
                && line.text.trim().eq_ignore_ascii_case("MSUO")
        }) else {
            continue;
        };
        let _timing = timing::stage("canvas_override_recovery");
        for mut proof in paddle::page(models, &window.patch, &[], cancel)? {
            #[cfg(test)]
            if std::env::var_os("HMI_DEBUG_FIELD_MODES").is_some() {
                eprintln!("CANVAS OVERRIDE PAGE {proof:?}");
            }
            if !agrees(line, &proof) || !window.content.contains_center(proof.rect) {
                continue;
            }
            let mut line = line.clone();
            line.text = "MSUO".into();
            line.rect = window.frame;
            line.char_boxes.clear();
            proof.text = "MSUO".into();
            proof.rect = window.frame;
            proof.char_boxes.clear();
            out.extend([proof, line]);
            break;
        }
    }
    Ok(out)
}

pub(super) fn apply(regions: &mut Vec<Region>, detections: &[Detection], rgb: &RgbImage) {
    let mut verified: Vec<Region> = Vec::new();
    for line in detections.iter().filter(|d| {
        d.engine == Engine::LineRecognition
            && d.confidence >= 0.9
            && d.text.trim().eq_ignore_ascii_case("MSUO")
    }) {
        let Some((frame, _, _)) = framed_word(rgb, line.rect) else {
            continue;
        };
        // Only the complete source frame agreed by both engines bypasses the
        // generic page-relative flag-size heuristic. A clipped word or a broad
        // prose detection cannot turn this into a global MSU replacement.
        if frame.iou(line.rect) < 0.8
            || !context(frame, detections, rgb.dimensions())
            || !detections
                .iter()
                .any(|proof| agrees(line, proof) && frame.iou(proof.rect) >= 0.8)
            || verified.iter().any(|other| overlaps(other.rect, frame))
        {
            continue;
        }
        verified.push(Region {
            text: "MSUO".into(),
            rect: frame,
            kind: Kind::Status,
            manual: false,
            remove: true,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(line.confidence),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        });
        if verified.len() >= LIMIT {
            break;
        }
    }
    regions.retain(|region| {
        region.manual
            || !verified.iter().any(|status| {
                matches!(region.kind, Kind::Label | Kind::Status)
                    && matches!(
                        region.text.trim().to_ascii_uppercase().as_str(),
                        "MSU" | "MSUO"
                    )
                    && status.rect.contains_center(region.rect)
            })
    });
    regions.extend(verified);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (RgbImage, Vec<Detection>) {
        let mut rgb = RgbImage::from_pixel(640, 320, image::Rgb([192; 3]));
        for y in 100..154 {
            for x in 150..280 {
                if !(154..276).contains(&x) || !(104..150).contains(&y) {
                    rgb.put_pixel(x, y, image::Rgb([150; 3]));
                }
            }
        }
        for y in 104..107 {
            for x in 153..276 {
                rgb.put_pixel(x, y, image::Rgb([0, 191, 191]));
            }
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(
            &mut rgb,
            image::Rgb([150; 3]),
            162,
            110,
            28.,
            &font,
            "MSUO",
        );
        let detection = |text: &str, rect: BoxN| Detection {
            text: text.into(),
            rect,
            char_boxes: vec![],
            confidence: 0.99,
            engine: Engine::Paddle,
        };
        let detections = vec![
            detection(
                "MSU",
                BoxN {
                    x: 142. / 640.,
                    y: 106. / 320.,
                    w: 113. / 640.,
                    h: 44. / 320.,
                },
            ),
            detection(
                "PI-1001",
                BoxN {
                    x: 170. / 640.,
                    y: 55. / 320.,
                    w: 100. / 640.,
                    h: 25. / 320.,
                },
            ),
            detection(
                "0.98",
                BoxN {
                    x: 20. / 640.,
                    y: 110. / 320.,
                    w: 40. / 640.,
                    h: 32. / 320.,
                },
            ),
            detection(
                "Barg",
                BoxN {
                    x: 70. / 640.,
                    y: 110. / 320.,
                    w: 60. / 640.,
                    h: 32. / 320.,
                },
            ),
            detection(
                "02:00:00",
                BoxN {
                    x: 300. / 640.,
                    y: 110. / 320.,
                    w: 150. / 640.,
                    h: 40. / 320.,
                },
            ),
        ];
        (rgb, detections)
    }

    #[test]
    fn override_agenda_requires_a_closed_source_frame_and_instrument_context() {
        let (mut rgb, detections) = fixture();
        let agenda = windows(&rgb, &detections);
        assert_eq!(agenda.len(), 1);
        let frame = agenda[0].frame;
        for y in 104..107 {
            for x in 153..276 {
                assert!(
                    frame.contains((x as f32 + 0.5) / 640., (y as f32 + 0.5) / 320.),
                    "The cyan rim belongs to the occurrence"
                );
            }
        }
        assert!(windows(&rgb, &detections[..1]).is_empty());
        let no_tag: Vec<_> = detections
            .iter()
            .filter(|d| d.text != "PI-1001")
            .cloned()
            .collect();
        assert!(windows(&rgb, &no_tag).is_empty());
        for y in 100..154 {
            for x in 150..154 {
                rgb.put_pixel(x, y, image::Rgb([192; 3]));
            }
        }
        assert!(
            windows(&rgb, &detections).is_empty(),
            "A loose line is not a closed badge"
        );
    }

    #[test]
    fn msu_never_becomes_a_global_spelling_replacement() {
        let (rgb, mut detections) = fixture();
        detections[0].text = "MSU CONTROL".into();
        assert!(windows(&rgb, &detections).is_empty());
        assert_eq!(classify("MSU"), Kind::Label);
    }

    #[test]
    fn canvas_override_frame_rechecks_the_complete_source_target_and_background() {
        let (rgb, detections) = fixture();
        let (frame, _) = source_frame(&rgb, detections[0].rect).unwrap();
        let before = rgb.clone();
        let (confirmed, background) = canvas_override_frame(&rgb, frame, "MSUO").unwrap();
        assert_eq!(confirmed, frame);
        assert_eq!(background, [192; 3]);
        assert_eq!(rgb, before, "Source verification must not paint pixels");
        assert!(canvas_override_frame(&rgb, frame, "MSU").is_none());
        assert!(canvas_override_frame(&rgb, detections[0].rect, "MSUO").is_none());
        assert!(
            canvas_override_frame(
                &rgb,
                BoxN {
                    x: 162. / 640.,
                    y: 110. / 320.,
                    w: 100. / 640.,
                    h: 32. / 320.,
                },
                "MSUO",
            )
            .is_none(),
            "A glyph-only target cannot expand while rendering"
        );
    }

    #[test]
    fn canvas_override_frame_rejects_partial_and_neighboring_frames() {
        let (mut rgb, detections) = fixture();
        let (frame, _) = source_frame(&rgb, detections[0].rect).unwrap();
        for y in 100..154 {
            for x in 276..280 {
                rgb.put_pixel(x, y, image::Rgb([192; 3]));
            }
        }
        assert!(canvas_override_frame(&rgb, frame, "MSUO").is_none());
        for y in 100..154 {
            for x in 290..420 {
                if x == 290 || x == 419 || y == 100 || y == 153 {
                    rgb.put_pixel(x, y, image::Rgb([150; 3]));
                }
            }
        }
        assert!(canvas_override_frame(&rgb, frame, "MSUO").is_none());
    }

    #[test]
    fn canvas_override_frame_rejects_ambiguous_nested_source_frames() {
        let mut rgb = RgbImage::from_pixel(640, 320, image::Rgb([192; 3]));
        for (left, top, right, bottom) in [(150, 100, 280, 154), (160, 110, 270, 144)] {
            for y in top..bottom {
                for x in left..right {
                    if x == left || x == right - 1 || y == top || y == bottom - 1 {
                        rgb.put_pixel(x, y, image::Rgb([150; 3]));
                    }
                }
            }
        }
        let target = BoxN {
            x: 150. / 640.,
            y: 100. / 320.,
            w: 130. / 640.,
            h: 54. / 320.,
        };
        assert!(canvas_override_frame(&rgb, target, "MSUO").is_none());
    }

    #[test]
    fn override_proofs_must_be_independent_canonical_and_agree() {
        let (_, detections) = fixture();
        let mut line = detections[0].clone();
        line.engine = Engine::LineRecognition;
        line.text = "MSUO".into();
        let mut proof = line.clone();
        proof.engine = Engine::Paddle;
        assert!(agrees(&line, &proof));
        proof.text = "MSU".into();
        assert!(!agrees(&line, &proof));
        proof.text = "ASUO".into();
        assert!(!agrees(&line, &proof));
        proof.text = "MSUO".into();
        proof.confidence = 0.89;
        assert!(!agrees(&line, &proof));
        proof.confidence = 0.99;
        proof.engine = Engine::LineRecognition;
        assert!(!agrees(&line, &proof));
    }

    #[test]
    fn clipped_canonical_words_cannot_bypass_the_complete_source_frame() {
        let (rgb, mut detections) = fixture();
        let mut proof = detections[0].clone();
        proof.text = "MSUO".into();
        let line = Detection {
            engine: Engine::LineRecognition,
            ..proof.clone()
        };
        detections.extend([proof, line]);
        let mut regions = Vec::new();
        apply(&mut regions, &detections, &rgb);
        assert!(
            regions.is_empty(),
            "Text agreement alone does not authorize a larger occurrence"
        );
    }

    #[test]
    fn absent_proof_preserves_the_label_and_verified_geometry_keeps_neighbors_separate() {
        let (rgb, mut detections) = fixture();
        let unchanged = fuse_detections_with_verifier(detections.clone(), &rgb, &[]);
        assert!(unchanged
            .iter()
            .any(|r| r.text == "MSU" && r.kind == Kind::Label && !r.remove));
        let frame = windows(&rgb, &detections)[0].frame;
        let mut proof = detections[0].clone();
        proof.text = "MSUO".into();
        proof.rect = frame;
        let line = Detection {
            engine: Engine::LineRecognition,
            ..proof.clone()
        };
        detections.extend([proof, line]);
        let verified = fuse_detections_with_verifier(detections, &rgb, &[]);
        let status = verified
            .iter()
            .find(|r| r.kind == Kind::Status && r.text == "MSUO")
            .unwrap();
        assert!(status.remove && status.independently_confirmed);
        assert_eq!(status.rect, frame);
        assert!(!verified
            .iter()
            .any(|r| r.kind == Kind::Label && r.text == "MSU"));
        for neighbor in ["0.98", "Barg", "02:00:00"] {
            assert!(
                verified.iter().any(|r| r.text == neighbor),
                "Neighbor {neighbor} was absorbed"
            );
        }
    }

    #[test]
    #[ignore = "Requires an explicitly supplied local review fixture and OCR runtime"]
    fn local_canvas_override_recovery() {
        let directory = PathBuf::from(std::env::var("HMI_TEST_REVIEW_DIR").unwrap());
        let session: crate::session::Session = serde_json::from_slice(
            &std::fs::read(directory.join("review-session.pivision")).unwrap(),
        )
        .unwrap();
        let page = &session.pages[0];
        let rgb = image::open(directory.join("original-crop.png"))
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
        eprintln!(
            "Canvas override windows: {}",
            windows(&rgb, &detections).len()
        );
        let proofs = recover(
            &models_dir().unwrap(),
            &rgb,
            &detections,
            &AtomicBool::new(false),
        )
        .unwrap();
        for proof in &proofs {
            eprintln!("Verified canvas override: {proof:?}");
        }
        assert!(proofs
            .iter()
            .any(|d| d.engine == Engine::Paddle && d.text == "MSUO"));
        assert!(proofs
            .iter()
            .any(|d| d.engine == Engine::LineRecognition && d.text == "MSUO"));
        let proof = proofs.iter().find(|d| d.text == "MSUO").unwrap();
        let (frame, background) = canvas_override_frame(&rgb, proof.rect, &proof.text).unwrap();
        assert!(frame.iou(proof.rect) >= 0.97);
        eprintln!("Verified source override frame: {frame:?}, background: {background:?}");
    }
}
