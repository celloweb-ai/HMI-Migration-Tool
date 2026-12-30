//! Recognize numeric cells in identified level-limit tables. Headings, row
//! identifiers, equality signs, engineering units and table lines stay static.
use super::*;

const LIMIT: usize = 32;

fn row(text: &str) -> Option<(String, ParsedNumeric)> {
    numeric::level_table_reading(text)
}

fn caption_key(caption: &str) -> String {
    caption
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_uppercase()
}

fn agenda(detections: &[Detection]) -> Vec<Detection> {
    let mut out: Vec<Detection> = Vec::new();
    for heading in detections.iter().filter(|d| {
        d.engine != Engine::LineRecognition
            && d.confidence >= 0.85
            && numeric::is_level_table_heading(&d.text)
    }) {
        let candidates: Vec<_> = detections
            .iter()
            .filter(|d| {
                d.engine != Engine::LineRecognition
                    && d.confidence >= 0.9
                    && row(&d.text).is_some()
                    && d.rect.y > heading.rect.y + heading.rect.h * 0.5
                    && d.rect.y - heading.rect.y <= heading.rect.h.max(d.rect.h) * 12.
                    && (d.rect.x + d.rect.w * 0.5 - heading.rect.x - heading.rect.w * 0.5).abs()
                        <= heading.rect.w * 0.75
            })
            .collect();
        let names: std::collections::HashSet<_> = candidates
            .iter()
            .filter_map(|d| row(&d.text).map(|r| caption_key(&r.0)))
            .collect();
        if names.len() < 3 {
            continue;
        }
        for d in candidates {
            if out.iter().all(|other| other.rect.iou(d.rect) < 0.5) {
                out.push(d.clone());
                if out.len() == LIMIT {
                    return out;
                }
            }
        }
    }
    out
}

fn pieces(source: &RgbImage, detection: &Detection) -> Option<Vec<Detection>> {
    let (caption, parsed) = row(&detection.text)?;
    let prefix_count = caption.chars().filter(|c| !c.is_whitespace()).count();
    let suffix_count = parsed
        .numeric_text
        .chars()
        .filter(|c| !c.is_whitespace())
        .count()
        + parsed
            .unit_suffix
            .as_deref()
            .unwrap_or("")
            .chars()
            .filter(|c| !c.is_whitespace())
            .count();
    let (prefix, tail) = crate::cv::ink::split_number_unit_by_ink_projection(
        source,
        detection.rect,
        prefix_count,
        suffix_count,
    )?;
    let mut number = detection.clone();
    number.text = parsed.numeric_text.clone();
    number.rect = tail;
    // Preserve actual character locations after stripping the row caption.
    // Projected components can incorrectly split repeated `mm` between its
    // letters and assign the first m to the removable numeric span.
    let text = detection.text.trim();
    let count = text.chars().filter(|c| !c.is_whitespace()).count();
    let boxes: Vec<_> = if detection.char_boxes.len() == count {
        detection.char_boxes.clone()
    } else if detection.char_boxes.len() == text.chars().count() {
        text.chars()
            .zip(&detection.char_boxes)
            .filter_map(|(c, r)| (!c.is_whitespace()).then_some(*r))
            .collect()
    } else {
        Vec::new()
    };
    number.char_boxes = boxes
        .get(prefix_count..)
        .filter(|tail| tail.len() == suffix_count)
        .unwrap_or_default()
        .to_vec();
    let mut caption_detection = detection.clone();
    caption_detection.text = caption;
    caption_detection.rect = prefix;
    caption_detection.char_boxes.clear();
    let mut out = vec![caption_detection];
    if let Some(unit) = parsed.unit_suffix.clone() {
        number.text = format!("{} {unit}", parsed.numeric_text);
        let (value_rect, unit_rect) = split_number_and_unit_geometry(&number, source, &parsed)?;
        number.text = parsed.numeric_text;
        number.rect = value_rect;
        number.char_boxes.clear();
        let mut unit_detection = number.clone();
        unit_detection.text = unit;
        unit_detection.rect = unit_rect;
        out.push(unit_detection);
    }
    out.push(number);
    Some(out)
}

/// A number already read by both recognizers may still lack a unit on its
/// individual row. A proved level table supplies that context, not permission
/// to erase arbitrary small integers near labels or equipment identifiers.
pub(super) fn proven_cell(source: &RgbImage, number: &Region, regions: &[Region]) -> bool {
    if number.kind != Kind::Value
        || number.manual
        || !number.numeric_only
        || !number.independently_confirmed
        || number.confidence.unwrap_or(0.) < 0.9
        || number.number_bbox.is_none()
        || matches!(
            number.review_choice,
            Some(crate::model::ReviewChoice::Keep | crate::model::ReviewChoice::Pending)
        )
        || !numeric::parse_numeric_reading(&number.text)
            .is_some_and(|p| !p.has_unit_suffix && !p.is_nan)
        || regions.iter().any(|guard| {
            ((guard.kind == Kind::Protect || guard.manual && !guard.remove)
                && guard.rect.iou(number.rect) > 0.)
                || ((matches!(guard.kind, Kind::Tag | Kind::Unit | Kind::Interlock)
                    || crate::safety::is_safety(guard))
                    && guard.rect.iou(number.effective_numeric_rect()) > 0.)
        })
    {
        return false;
    }
    let bounds = number.effective_numeric_rect();
    let (w, h) = source.dimensions();
    let (a, b, c, d) = bounds.to_pixel_rect(w, h);
    if d - b > 128 || u64::from(c - a) * u64::from(d - b) > 65_536 {
        return false;
    }
    regions.iter().any(|heading| {
        if heading.kind != Kind::Label
            || heading.confidence.unwrap_or(0.) < 0.85
            || !numeric::is_level_table_heading(&heading.text)
            || heading.rect.y >= bounds.y
            || bounds.y - heading.rect.y > bounds.h.max(heading.rect.h) * 14.
        {
            return false;
        }
        let captions: Vec<_> = regions
            .iter()
            .filter(|caption| {
                caption.kind == Kind::Label
                    && !caption.manual
                    && caption.independently_confirmed
                    && caption.confidence.unwrap_or(0.) >= 0.9
                    && numeric::is_level_table_caption(&caption.text)
                    && caption.rect.y > heading.rect.y
                    && caption.rect.y - heading.rect.y <= bounds.h.max(heading.rect.h) * 14.
                    && (caption.rect.x + caption.rect.w * 0.5
                        - heading.rect.x
                        - heading.rect.w * 0.5)
                        .abs()
                        <= heading.rect.w
            })
            .collect();
        let names: std::collections::HashSet<_> =
            captions.iter().map(|r| caption_key(&r.text)).collect();
        if names.len() < 3 {
            return false;
        }
        captions.into_iter().any(|caption| {
            let row_height = caption.rect.h.max(bounds.h);
            if caption.rect.x + caption.rect.w > bounds.x + 1. / w as f32
                || (bounds.x - caption.rect.x - caption.rect.w) * w as f32
                    > row_height * h as f32 * 4.
                || (caption.rect.y + caption.rect.h * 0.5 - bounds.y - bounds.h * 0.5).abs()
                    > row_height * 0.35
            {
                return false;
            }
            let Some(row) = union_boxes(&[caption.rect, bounds]) else {
                return false;
            };
            let Some((caption_ink, numeric_ink)) =
                crate::cv::ink::split_number_unit_by_ink_projection(
                    source,
                    row,
                    caption.text.chars().filter(|c| !c.is_whitespace()).count(),
                    number.text.chars().filter(|c| !c.is_whitespace()).count(),
                )
            else {
                return false;
            };
            // A printed number, including a real bottom zero, has its own ink
            // after the caption. A nearby rule or a vote/suffix is not enough.
            caption_ink.iou(caption.rect) >= 0.5 && numeric_ink.iou(bounds) >= 0.6
        })
    })
}

// A weak horizontal slice through several digits can be read as an "H".
// Resolve the duplicate only in automatic OCR, before merging user choices.
// Require agreement on a numeric row, a separate unit and a level table.
pub(super) fn retire_digit_shadows(source: &RgbImage, rows: &mut Vec<Region>) {
    let mut retired = std::collections::HashSet::new();
    for alarm in rows.iter().filter(|a| {
        a.kind == Kind::Alarm
            && !a.manual
            && !a.independently_confirmed
            && a.text.trim() == "H"
            && a.confidence.is_some_and(|c| c < 0.4)
            && a.rect.w >= 2. * a.rect.h
    }) {
        let a = alarm.rect;
        let Some(value) = rows.iter().find(|v| {
            let n = v.rect;
            v.kind == Kind::Value
                && !v.manual
                && v.independently_confirmed
                && v.confidence.unwrap_or_default() >= 0.95
                && v.text.len() >= 3
                && v.text.bytes().all(|c| c.is_ascii_digit())
                && a.h <= n.h * 0.35
                && a.w >= n.w * 0.55
                && a.w <= n.w * 1.1
                && a.y >= n.y
                && a.y + a.h <= n.y + n.h
                && a.x >= n.x - n.w * 0.05
                && a.x + a.w <= n.x + n.w * 1.05
        }) else {
            continue;
        };
        let n = value.rect;
        if !rows.iter().any(|u| {
            u.kind == Kind::Unit
                && u.independently_confirmed
                && !u.manual
                && u.text.eq_ignore_ascii_case("mm")
                && !u.remove
                && u.rect.x >= n.x + n.w
                && u.rect.x - n.x - n.w < n.w * 0.5
                && (u.rect.y + u.rect.h * 0.5 - n.y - n.h * 0.5).abs() <= n.h * 0.25
        }) {
            continue;
        }
        let others: Vec<_> = rows
            .iter()
            .filter(|r| r.uid != alarm.uid)
            .cloned()
            .collect();
        if proven_cell(source, value, &others) {
            retired.insert(alarm.uid);
        }
    }
    rows.retain(|r| !retired.contains(&r.uid));
}

pub(super) fn recover(
    models: &Path,
    source: &RgbImage,
    detections: &mut Vec<Detection>,
    cancel: &AtomicBool,
) -> Result<()> {
    let windows = agenda(detections);
    for batch in windows.chunks(16) {
        check_cancel(cancel)?;
        let rects: Vec<_> = batch.iter().map(|d| d.rect).collect();
        let lines = paddle::lines_cancellable(models, source, &rects, cancel)?;
        for original in batch {
            check_cancel(cancel)?;
            let Some((expected_caption, expected)) = row(&original.text) else {
                continue;
            };
            let Some(line) = lines.iter().find(|line| {
                line.confidence >= 0.9
                    && original.rect.contains_center(line.rect)
                    && row(&line.text).is_some_and(|(caption, parsed)| {
                        caption_key(&caption) == caption_key(&expected_caption)
                            && numeric::numbers_agree(&expected, &parsed)
                            && expected.unit_suffix == parsed.unit_suffix
                    })
            }) else {
                continue;
            };
            let Some(parts) = pieces(source, original) else {
                continue;
            };
            // The original detector and independent line recognizer agree on
            // this entire row; pixel projections delimit each real text cell.
            detections.retain(|d| {
                !(original.rect.contains_center(d.rect)
                    && d.rect.w <= original.rect.w * 1.1
                    && d.rect.h <= original.rect.h * 1.8
                    && !matches!(classify(&d.text), Kind::Tag | Kind::Alarm | Kind::Interlock))
            });
            for mut part in parts {
                let mut proof = part.clone();
                proof.engine = Engine::LineRecognition;
                proof.confidence = line.confidence;
                part.engine = Engine::Paddle;
                detections.extend([part, proof]);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_mm_keeps_both_letters_despite_misleading_component_counts() {
        let mut source = RgbImage::from_pixel(600, 300, image::Rgb([221; 3]));
        // Two digits touch and the first unit letter has disconnected strokes.
        // Their component count must not assign part of that m to the value.
        for (a, b) in [
            (40, 50),
            (55, 65),
            (70, 80),
            (130, 140),
            (146, 156),
            (162, 193),
            (199, 220),
            (240, 260),
            (267, 287),
        ] {
            for y in 110..140 {
                for x in a..b {
                    source.put_pixel(x, y, image::Rgb([20; 3]));
                }
            }
        }
        let rect = |a: f32, b: f32| BoxN {
            x: a / 600.,
            y: 100. / 300.,
            w: (b - a) / 600.,
            h: 60. / 300.,
        };
        let (_, wrong_unit) =
            crate::cv::ink::split_number_unit_by_ink_projection(&source, rect(130., 287.), 4, 2)
                .unwrap();
        assert!(
            wrong_unit.x > 215. / 600.,
            "Exercise the misleading unit gap"
        );
        for space_box in [false, true] {
            let mut boxes: Vec<_> = [
                (40., 50.),
                (55., 65.),
                (70., 80.),
                (130., 140.),
                (146., 156.),
                (162., 178.),
                (178., 193.),
                (199., 260.),
                (267., 287.),
            ]
            .into_iter()
            .map(|(a, b)| rect(a, b))
            .collect();
            if space_box {
                boxes.insert(3, rect(80., 130.));
            }
            let row = Detection {
                text: "LAL 1022mm".into(),
                rect: rect(40., 287.),
                char_boxes: boxes,
                confidence: 0.99,
                engine: Engine::Paddle,
            };
            let parts = pieces(&source, &row).unwrap();
            let unit = parts.iter().find(|p| p.text == "mm").unwrap();
            assert!(unit.rect.x <= 199. / 600.);
            let verified = parts
                .into_iter()
                .flat_map(|part| {
                    let proof = Detection {
                        engine: Engine::LineRecognition,
                        ..part.clone()
                    };
                    [part, proof]
                })
                .collect();
            let regions = fuse_detections_with_verifier(verified, &source, &[]);
            let unit = regions.iter().find(|r| r.kind == Kind::Unit).unwrap();
            let value = regions.iter().find(|r| r.kind == Kind::Value).unwrap();
            assert!(unit.independently_confirmed && value.independently_confirmed);
            assert!(unit.rect.x <= 199. / 600.);
            assert!(
                value.effective_numeric_rect().x + value.effective_numeric_rect().w <= 199. / 600.
            );
            assert!(unit.rect.x + unit.rect.w >= 287. / 600.);
        }
    }
    #[test]
    fn singular_level_heading_colon_rows_and_bottom_zero_split_real_ink() {
        use imageproc::drawing::{draw_text_mut, text_size};
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        let mut source = RgbImage::from_pixel(800, 600, image::Rgb([192; 3]));
        let texts = [
            "LIQUID LEVEL (mm)",
            "LAHH:1950",
            "LAH: 1850",
            "NLL:1450",
            "NLL3 1436mm",
            "NLL2 1292mm",
            "NLL1 1052mm",
            "LAL:450",
            "LALL: 300",
            "BOTTOM OF TANK : 0",
        ];
        let mut detections = Vec::new();
        for (index, text) in texts.iter().enumerate() {
            let y = 70 + index as i32 * 40;
            draw_text_mut(&mut source, image::Rgb([110; 3]), 100, y, 26., &font, text);
            detections.push(Detection {
                text: (*text).into(),
                rect: BoxN {
                    x: 100. / 800.,
                    y: y as f32 / 600.,
                    w: text_size(26., &font, text).0 as f32 / 800.,
                    h: 30. / 600.,
                },
                char_boxes: vec![],
                confidence: 0.99,
                engine: Engine::Paddle,
            });
        }
        assert_eq!(agenda(&detections).len(), 9);
        for index in 1..texts.len() {
            let split = pieces(&source, &detections[index])
                .expect("caption and number have distinct source ink");
            let (caption, parsed) = row(texts[index]).unwrap();
            assert_eq!(split[0].text, caption);
            assert_eq!(split.last().unwrap().text, parsed.numeric_text);
            assert!(split[0].rect.x + split[0].rect.w <= split.last().unwrap().rect.x);
        }
        // Fusion must retain the table proof for short integers and the real
        // bottom zero, even though those rows have no repeated unit suffix.
        let mut verified = vec![detections[0].clone()];
        for detection in &detections[1..] {
            for part in pieces(&source, detection).unwrap() {
                let secondary = Detection {
                    engine: Engine::LineRecognition,
                    ..part.clone()
                };
                verified.extend([part, secondary]);
            }
        }
        let regions = fuse_detections_with_verifier(verified, &source, &[]);
        for text in [
            "1950", "1850", "1450", "1436", "1292", "1052", "450", "300", "0",
        ] {
            let number = regions
                .iter()
                .find(|r| r.kind == Kind::Value && r.text == text)
                .unwrap();
            assert!(
                number.independently_confirmed && number.remove && number.removal_requested,
                "{text}"
            );
            assert!(proven_cell(&source, number, &regions), "{text}");
            if text == "1436" {
                let shadow = Region {
                    uid: crate::model::new_region_id(),
                    kind: Kind::Alarm,
                    text: "H".into(),
                    manual: false,
                    rect: BoxN {
                        h: number.rect.h * 0.2,
                        ..number.rect
                    },
                    confidence: Some(0.2),
                    independently_confirmed: false,
                    remove: false,
                    numeric_only: false,
                    number_bbox: None,
                    removal_requested: false,
                    review_choice: Some(crate::model::ReviewChoice::Keep),
                };
                for (variant, keep) in [
                    (shadow.clone(), false),
                    (
                        Region {
                            manual: true,
                            ..shadow.clone()
                        },
                        true,
                    ),
                    (
                        Region {
                            independently_confirmed: true,
                            ..shadow.clone()
                        },
                        true,
                    ),
                    (
                        Region {
                            rect: number.rect,
                            ..shadow.clone()
                        },
                        true,
                    ),
                    (
                        Region {
                            confidence: Some(0.99),
                            ..shadow.clone()
                        },
                        true,
                    ),
                ] {
                    let mut values = regions.clone();
                    values.push(variant);
                    retire_digit_shadows(&source, &mut values);
                    assert_eq!(values.iter().any(|r| r.uid == shadow.uid), keep);
                    assert!(values.iter().any(|r| r.uid == number.uid));
                }
            }
            for changed in [
                Region {
                    manual: true,
                    ..number.clone()
                },
                Region {
                    independently_confirmed: false,
                    ..number.clone()
                },
                Region {
                    review_choice: Some(crate::model::ReviewChoice::Keep),
                    ..number.clone()
                },
            ] {
                assert!(!proven_cell(&source, &changed, &regions));
            }
            let mut no_heading = regions.clone();
            no_heading.retain(|r| !numeric::is_level_table_heading(&r.text));
            assert!(!proven_cell(&source, number, &no_heading));
            let one_caption: Vec<_> = regions
                .iter()
                .filter(|r| {
                    !numeric::is_level_table_caption(&r.text) || caption_key(&r.text) == "LAL"
                })
                .cloned()
                .collect();
            assert!(!proven_cell(&source, number, &one_caption));
            let mut guarded = regions.clone();
            guarded.push(Region {
                kind: Kind::Protect,
                text: "keep".into(),
                ..number.clone()
            });
            assert!(!proven_cell(&source, number, &guarded));
            for (kind, text) in [
                (Kind::Tag, "LI-1001"),
                (Kind::Unit, "mm"),
                (Kind::Interlock, "PSD"),
            ] {
                let mut conflict = regions.clone();
                conflict.push(Region {
                    uid: crate::model::new_region_id(),
                    kind,
                    text: text.into(),
                    rect: number.effective_numeric_rect(),
                    remove: false,
                    numeric_only: false,
                    number_bbox: None,
                    ..number.clone()
                });
                assert!(
                    !proven_cell(&source, number, &conflict),
                    "Protected {text} cannot become a table number"
                );
            }
        }
        let mut page = Page::new(
            0,
            "table".into(),
            crate::model::Source::Image("unused.png".into()),
        );
        page.regions = regions;
        page.apply_operational_policy();
        let result = processing::clean(
            &DynamicImage::ImageRgb8(source.clone()),
            &page,
            &crate::model::Settings {
                trim_system_chrome: false,
                deskew: false,
                ..Default::default()
            },
        );
        for r in page.regions.iter().filter(|r| r.kind == Kind::Label) {
            let (a, b, c, d) = r.rect.to_pixel_rect(800, 600);
            for y in b..d {
                for x in a..c {
                    assert_eq!(
                        result.get_pixel(x, y),
                        source.get_pixel(x, y),
                        "Caption/heading {0}",
                        r.text
                    );
                }
            }
        }
        for r in page.regions.iter().filter(|r| r.kind == Kind::Value) {
            assert!(r.remove && r.removal_requested);
            let (a, b, c, d) = r.effective_numeric_rect().to_pixel_rect(800, 600);
            assert!(
                (b..d)
                    .flat_map(|y| (a..c).map(move |x| (x, y)))
                    .all(|(x, y)| result.get_pixel(x, y)[0] >= 145),
                "Number {}",
                r.text
            );
        }
        assert_eq!(row("BOTTOM OF TANK:0").unwrap().1.canonical_value, 0.);
        assert_eq!(
            caption_key(&row("LAHH:1950").unwrap().0),
            caption_key(&row("LAHH 1950").unwrap().0)
        );
        let mut duplicates = vec![detections[0].clone()];
        for text in ["LAHH:1950", "LAHH = 1950", "lahh 1950"] {
            let mut d = detections[1].clone();
            d.text = text.into();
            duplicates.push(d);
        }
        assert!(
            agenda(&duplicates).is_empty(),
            "Three spellings of one limit are not three limit types"
        );
        for text in ["LIQUID LEVEL SENSOR", "BOTTOM OF TANK STATUS", "LAHH alarm"] {
            assert!(!numeric::is_level_table_heading(text));
        }
        for text in [
            "NLL31436mm",
            "NLL9 1436mm",
            "NLL3 alarm",
            "NLL3 NaN",
            "NLL3 14 bar",
        ] {
            assert!(row(text).is_none(), "Ambiguous or non-level row {text}");
        }
        assert_eq!(row("NLL3 1436mm").unwrap().0, "NLL3");
        assert_eq!(caption_key(&row("NLL 3 1436mm").unwrap().0), "NLL3");
        assert!(row("NLL9").is_none());
        assert_eq!(caption_key("NLL3"), "NLL3");

        let mut unsplit = page.clone();
        unsplit
            .regions
            .retain(|r| r.kind == Kind::Label && numeric::is_level_table_heading(&r.text));
        let hint = &detections[4];
        unsplit.regions.push(Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Label,
            text: hint.text.clone(),
            rect: hint.rect,
            confidence: Some(0.99),
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        });
        let qa = processing::render_final(
            &DynamicImage::ImageRgb8(source),
            &unsplit,
            &crate::model::Settings::default(),
        )
        .qa;
        assert!(
            !qa.passed && qa.numeric_labels_for_review > 0,
            "An unsplit indexed level row must block export: {:?}",
            qa.reasons
        );
    }
    #[test]
    fn table_roles_require_a_heading_and_three_real_limit_rows_and_keep_mm() {
        use imageproc::drawing::{draw_text_mut, text_size};
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        let mut source = RgbImage::from_pixel(800, 600, image::Rgb([192; 3]));
        let mut detections = Vec::new();
        for (i, text) in [
            "LIQUID LEVELS (mm)",
            "LAHH = 6430",
            "LAH = 5720",
            "NLL = 3580",
            "LAL = 1430",
            "LALL = 800",
        ]
        .iter()
        .enumerate()
        {
            let y = 80 + i as i32 * 40;
            draw_text_mut(&mut source, image::Rgb([100; 3]), 160, y, 24., &font, text);
            detections.push(Detection {
                text: (*text).into(),
                rect: BoxN {
                    x: 160. / 800.,
                    y: y as f32 / 600.,
                    w: text_size(24., &font, text).0 as f32 / 800.,
                    h: 26. / 600.,
                },
                char_boxes: vec![],
                confidence: 0.99,
                engine: Engine::Paddle,
            });
        }
        assert_eq!(agenda(&detections).len(), 5);
        assert!(agenda(&detections[1..]).is_empty());
        assert!(agenda(&detections[..3]).is_empty());
        let parts = pieces(&source, &detections[1]).expect("actual caption/value ink gap");
        assert_eq!(parts[0].text, "LAHH =");
        assert_eq!(parts.last().unwrap().text, "6430");
        assert!(parts[0].rect.x + parts[0].rect.w <= parts[1].rect.x);
        assert_eq!(
            row("LAH 850mm").unwrap().1.unit_suffix.as_deref(),
            Some("mm")
        );
        for prose in ["LOW LEVEL 10", "LAHH enabled", "LAL = NaN", "LALL = 20 bar"] {
            assert!(row(prose).is_none());
        }
    }
}
