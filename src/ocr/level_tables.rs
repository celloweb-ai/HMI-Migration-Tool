//! Recognize numeric cells in identified level-limit tables. Headings, row
//! identifiers, equality signs, engineering units and table lines stay static.
use super::*;

const LIMIT: usize = 32;

fn row(text: &str) -> Option<(String, ParsedNumeric)> {
    let text = text.trim();
    let count = text
        .char_indices()
        .take_while(|(_, c)| c.is_ascii_alphabetic() || c.is_ascii_whitespace())
        .map(|(i, c)| i + c.len_utf8())
        .last()
        .unwrap_or(0);
    let (name, tail) = text.split_at(count);
    let name = name.trim();
    if !numeric::is_level_table_caption(name) {
        return None;
    }
    let tail = tail.trim_start();
    let (caption, tail) =
        if let Some(separator) = tail.chars().next().filter(|c| matches!(c, '=' | ':')) {
            (
                format!("{name} {separator}"),
                tail[separator.len_utf8()..].trim(),
            )
        } else {
            (name.to_owned(), tail)
        };
    let parsed = numeric::parse_numeric_reading(tail)?;
    if parsed.is_nan
        || parsed
            .unit_suffix
            .as_deref()
            .is_some_and(|u| !u.eq_ignore_ascii_case("mm"))
    {
        return None;
    }
    Some((caption, parsed))
}

fn caption_key(caption: &str) -> String {
    caption
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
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
    let (prefix, tail) = processing::split_number_unit_by_ink_projection(
        source,
        detection.rect,
        prefix_count,
        suffix_count,
    )?;
    let mut number = detection.clone();
    number.text = parsed.numeric_text.clone();
    number.rect = tail;
    number.char_boxes.clear();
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
            let Some((caption_ink, numeric_ink)) = processing::split_number_unit_by_ink_projection(
                source,
                row,
                caption.text.chars().filter(|c| !c.is_whitespace()).count(),
                number.text.chars().filter(|c| !c.is_whitespace()).count(),
            ) else {
                return false;
            };
            // A printed number, including a real bottom zero, has its own ink
            // after the caption. A nearby rule or a vote/suffix is not enough.
            caption_ink.iou(caption.rect) >= 0.5 && numeric_ink.iou(bounds) >= 0.6
        })
    })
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
            "LAL:450",
            "LALL: 300",
            "BOTTOM OF TANK : 0",
        ];
        let mut detections = Vec::new();
        for (index, text) in texts.iter().enumerate() {
            let y = 70 + index as i32 * 45;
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
        assert_eq!(agenda(&detections).len(), 6);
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
        for text in ["1950", "1850", "1450", "450", "300", "0"] {
            let number = regions
                .iter()
                .find(|r| r.kind == Kind::Value && r.text == text)
                .unwrap();
            assert!(
                number.independently_confirmed && number.remove && number.removal_requested,
                "{text}"
            );
            assert!(proven_cell(&source, number, &regions), "{text}");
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
