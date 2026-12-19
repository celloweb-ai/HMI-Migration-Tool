//! Retry unresolved number/unit rows inside an anchored bright field. The
//! malformed token only schedules OCR; two agreeing readings and ink separation
//! are required before its exact shadow label can be discarded.
use super::*;

const MAX_WINDOWS: usize = 16;

struct Window {
    rect: BoxN,
    unit: String,
    shadow: Detection,
}

#[derive(Default)]
pub(super) struct Recovered {
    proofs: Vec<Detection>,
    shadows: Vec<Detection>,
}

impl Recovered {
    pub fn apply(self, detections: &mut Vec<Detection>) {
        detections.retain(|d| {
            !self.shadows.iter().any(|shadow| {
                d.engine == shadow.engine
                    && d.rect == shadow.rect
                    && d.text == shadow.text
                    && classify(&d.text) == Kind::Label
            })
        });
        detections.extend(self.proofs);
    }
}

fn unresolved_unit(text: &str) -> Option<String> {
    let text = text.trim();
    if numeric::parse_numeric_reading(text).is_some() {
        return None;
    }
    for (index, ch) in text.char_indices() {
        if !ch.is_whitespace() {
            continue;
        }
        let (prefix, suffix) = text.split_at(index);
        let suffix = suffix.trim();
        // Punctuation and O/0 can be a clipped digit. Prose, a mode letter,
        // safety identifier or an arbitrary engineering label cannot qualify.
        if !prefix.is_empty()
            && prefix.chars().count() <= 8
            && prefix
                .chars()
                .all(|c| c.is_ascii_digit() || "Oo.,+-−()[]'`".contains(c))
            && numeric::is_known_unit(suffix)
        {
            return Some(suffix.to_owned());
        }
    }
    None
}

fn windows(
    rgb: &RgbImage,
    detections: &[Detection],
    pills: &[(usize, usize, usize, usize)],
) -> Vec<Window> {
    let (w, h) = rgb.dimensions();
    let mut output: Vec<Window> = Vec::new();
    for shadow in detections.iter().filter(|d| {
        d.engine != Engine::LineRecognition
            && d.confidence >= 0.85
            && classify(&d.text) == Kind::Label
    }) {
        let Some(unit) = unresolved_unit(&shadow.text) else {
            continue;
        };
        let (a, b, c, d) = shadow.rect.to_pixel_rect(w, h);
        let glyph = (d - b).max(4);
        let anchored = detections.iter().any(|tag| {
            tag.confidence >= 0.9
                && normalize_tag(&tag.text).is_some()
                && tag.rect.y < shadow.rect.y
                && shadow.rect.y - tag.rect.y <= shadow.rect.h.max(tag.rect.h) * 5.
                && (tag.rect.x + tag.rect.w * 0.5 - shadow.rect.x - shadow.rect.w * 0.5).abs()
                    * w as f32
                    <= glyph as f32 * 5.
        });
        if !anchored {
            continue;
        }
        let Some(&(left, top, right, bottom)) = pills.iter().find(|&&(l, t, r, bot)| {
            let (cx, cy) = ((a + c) as usize / 2, (b + d) as usize / 2);
            cx > l && cx < r && cy > t && cy < bot
        }) else {
            continue;
        };
        let rect = BoxN {
            x: a.saturating_sub(glyph).max(left as u32 + 2) as f32 / w as f32,
            y: b.saturating_sub(glyph / 2).max(top as u32 + 2) as f32 / h as f32,
            w: 0.,
            h: 0.,
        };
        let rect = BoxN {
            w: ((c + glyph / 3).min(right.saturating_sub(2) as u32) as f32 / w as f32) - rect.x,
            h: ((d + glyph / 2).min(bottom.saturating_sub(2) as u32) as f32 / h as f32) - rect.y,
            ..rect
        };
        if !rect.valid() {
            continue;
        }
        // A nearby process line is classified as static by the component
        // localizer. Its presence must not become an apostrophe before zero.
        let readout = crate::cv::readout::Readout::new(rgb, rect, [221; 3], Some(glyph * 2));
        for row in readout.word_boxes((w, h)) {
            if !row.contains_center(shadow.rect)
                || output.iter().any(|previous| previous.rect.iou(row) > 0.5)
            {
                continue;
            }
            let already_confirmed = detections.iter().any(|number| {
                number.engine != Engine::LineRecognition
                    && row.contains_center(number.rect)
                    && numeric::parse_numeric_reading(&number.text).is_some_and(|parsed| {
                        detections.iter().any(|proof| {
                            proof.engine == Engine::LineRecognition
                                && proof.confidence >= 0.9
                                && overlaps(number.rect, proof.rect)
                                && numeric::parse_numeric_reading(&proof.text)
                                    .is_some_and(|other| numeric::numbers_agree(&parsed, &other))
                        })
                    })
            });
            if already_confirmed {
                continue;
            }
            output.push(Window {
                rect: row,
                unit: unit.clone(),
                shadow: shadow.clone(),
            });
            if output.len() >= MAX_WINDOWS {
                return output;
            }
        }
    }
    output
}

fn agrees(line: &Detection, proof: &Detection, expected_unit: &str) -> bool {
    let (Some(a), Some(b)) = (
        numeric::parse_numeric_reading(&line.text),
        numeric::parse_numeric_reading(&proof.text),
    ) else {
        return false;
    };
    line.engine == Engine::LineRecognition
        && proof.engine == Engine::Paddle
        && line.confidence >= 0.9
        && proof.confidence >= 0.9
        && a.unit_suffix
            .as_deref()
            .is_some_and(|u| u.eq_ignore_ascii_case(expected_unit))
        && b.unit_suffix
            .as_deref()
            .is_some_and(|u| u.eq_ignore_ascii_case(expected_unit))
        && numeric::numbers_agree(&a, &b)
}

pub(super) fn recover(
    models: &Path,
    rgb: &RgbImage,
    detections: &[Detection],
    pills: &[(usize, usize, usize, usize)],
    cancel: &AtomicBool,
) -> Result<Recovered> {
    check_cancel(cancel)?;
    let windows = windows(rgb, detections, pills);
    if windows.is_empty() {
        return Ok(Recovered::default());
    }
    let rectangles: Vec<_> = windows.iter().map(|window| window.rect).collect();
    let lines = paddle::lines_cancellable(models, rgb, &rectangles, cancel)?;
    let mut output = Recovered::default();
    for window in windows {
        check_cancel(cancel)?;
        let Some(line) = lines.iter().find(|line| {
            line.confidence >= 0.9
                && window.rect.contains_center(line.rect)
                && numeric::parse_numeric_reading(&line.text).is_some_and(|p| {
                    p.unit_suffix
                        .as_deref()
                        .is_some_and(|u| u.eq_ignore_ascii_case(&window.unit))
                })
        }) else {
            continue;
        };
        // A stage call counts an actual local detector retry, not each full
        // page or each already-confirmed value. Windows are deduplicated above.
        let _timing = timing::stage("field_readout_recovery");
        let (a, b, c, d) = window.rect.to_pixel_rect(rgb.width(), rgb.height());
        let (patch, transform) = prepare_clean_ocr_patch(
            rgb,
            (a as usize, b as usize, c - a, d - b),
            1,
            12,
            (960, 360),
        );
        for mut proof in paddle::page(models, &patch, &[], cancel)? {
            if !agrees(line, &proof, &window.unit) {
                continue;
            }
            let Some(mapped) = transform.map(proof.rect) else {
                continue;
            };
            if !window.rect.contains_center(mapped) || !overlaps(line.rect, mapped) {
                continue;
            }
            proof.rect = window.rect;
            proof.char_boxes.clear();
            let parsed = numeric::parse_numeric_reading(&proof.text).expect("agreed reading");
            if split_number_and_unit_geometry(&proof, rgb, &parsed).is_none() {
                continue;
            }
            let mut line = line.clone();
            line.rect = window.rect;
            line.char_boxes.clear();
            output.shadows.push(window.shadow);
            output.proofs.extend([proof, line]);
            break;
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detection(text: &str, engine: Engine) -> Detection {
        Detection {
            text: text.into(),
            rect: BoxN {
                x: 0.2,
                y: 0.3,
                w: 0.2,
                h: 0.1,
            },
            char_boxes: vec![],
            confidence: 0.99,
            engine,
        }
    }

    #[test]
    fn unresolved_readout_schedules_ambiguity_without_changing_the_strict_parser() {
        for text in [") m3/hr", "'0 m3/hr", "O Barg"] {
            assert!(numeric::parse_numeric_reading(text).is_none());
            assert!(unresolved_unit(text).is_some(), "{text}");
        }
        for text in [
            "0 m3/hr",
            "TOTAL m3/hr",
            "M m3/hr",
            "L h",
            "PSD Barg",
            "() prose",
        ] {
            assert!(unresolved_unit(text).is_none(), "{text}");
        }
    }

    #[test]
    fn independent_readings_must_agree_on_value_and_unit() {
        let line = detection("0 m3/hr", Engine::LineRecognition);
        let mut proof = detection("0 m3/hr", Engine::Paddle);
        assert!(agrees(&line, &proof, "m3/hr"));
        proof.text = "8 m3/hr".into();
        assert!(!agrees(&line, &proof, "m3/hr"));
        proof.text = "0 Barg".into();
        assert!(!agrees(&line, &proof, "m3/hr"));
        proof.text = "0 m3/hr".into();
        proof.engine = Engine::LineRecognition;
        assert!(!agrees(&line, &proof, "m3/hr"));
    }

    #[test]
    fn recovered_reading_discards_only_its_exact_shadow_detection() {
        let shadow = detection(") m3/hr", Engine::Paddle);
        let mut other = shadow.clone();
        other.rect.x += 0.3;
        let label = detection("CALIBRATION", Engine::Paddle);
        let mut detections = vec![shadow.clone(), other.clone(), label];
        Recovered {
            proofs: vec![],
            shadows: vec![shadow],
        }
        .apply(&mut detections);
        assert_eq!(detections.len(), 2);
        assert_eq!(detections[0].rect, other.rect);
        assert_eq!(detections[1].text, "CALIBRATION");
    }

    #[test]
    fn recovery_agenda_requires_a_field_tag_and_unit_and_excludes_a_crossing_line() {
        let mut rgb = RgbImage::from_pixel(600, 240, image::Rgb([192; 3]));
        for y in 100..180 {
            for x in 50..450 {
                rgb.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(
            &mut rgb,
            image::Rgb([20; 3]),
            110,
            115,
            40.,
            &font,
            "0 m3/hr",
        );
        for y in 60..145 {
            rgb.put_pixel(100, y, image::Rgb([20; 3]));
        }
        let mut shadow = detection(") m3/hr", Engine::Paddle);
        shadow.rect = BoxN {
            x: 125. / 600.,
            y: 115. / 240.,
            w: 130. / 600.,
            h: 45. / 240.,
        };
        let mut tag = detection("FIC-1001", Engine::Paddle);
        tag.rect = BoxN {
            x: 130. / 600.,
            y: 55. / 240.,
            w: 150. / 600.,
            h: 25. / 240.,
        };
        let pills = [(50, 100, 450, 180)];
        let detections = vec![tag.clone(), shadow.clone(), shadow.clone()];
        let agenda = windows(&rgb, &detections, &pills);
        assert_eq!(agenda.len(), 1, "Duplicate OCR tiles must share one retry");
        assert!(
            agenda[0].rect.x * 600. > 100.,
            "The process line is outside the word"
        );
        assert!(windows(&rgb, &[shadow.clone()], &pills).is_empty());
        assert!(windows(&rgb, &detections, &[]).is_empty());
        shadow.text = "TOTAL m3/hr".into();
        assert!(windows(&rgb, &[tag.clone(), shadow.clone()], &pills).is_empty());
        shadow.text = ") arbitrary".into();
        assert!(windows(&rgb, &[tag, shadow], &pills).is_empty());
    }

    #[test]
    fn failed_or_cancelled_recovery_keeps_the_original_shadow() {
        let shadow = detection(") m3/hr", Engine::Paddle);
        let mut detections = vec![shadow];
        Recovered::default().apply(&mut detections);
        assert_eq!(detections.len(), 1);
        assert!(recover(
            Path::new("missing-models"),
            &RgbImage::new(1, 1),
            &detections,
            &[],
            &AtomicBool::new(true)
        )
        .is_err());
    }

    #[test]
    fn prior_label_keep_survives_reclassification_as_a_numeric_reading() {
        let shadow = detection(") m3/hr", Engine::Paddle);
        let mut kept = Region {
            text: shadow.text,
            rect: shadow.rect,
            kind: Kind::Label,
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: false,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        };
        kept.choose(crate::model::ReviewChoice::Keep);
        let mut recovered = kept.clone();
        recovered.uid = crate::model::new_region_id();
        recovered.kind = Kind::Value;
        recovered.text = "0".into();
        recovered.rect.w *= 0.2;
        recovered.manual = false;
        recovered.remove = true;
        recovered.numeric_only = true;
        recovered.independently_confirmed = true;
        recovered.review_choice = None;
        let mut page = Page::new(
            0,
            "review".into(),
            crate::model::Source::Image("unused.png".into()),
        );
        page.regions.push(kept.clone());
        page.replace_ocr_regions(vec![recovered]);
        assert_eq!(page.regions.len(), 1);
        assert_eq!(page.regions[0].uid, kept.uid);
        assert_eq!(
            page.regions[0].review_choice,
            Some(crate::model::ReviewChoice::Keep)
        );
    }
}
