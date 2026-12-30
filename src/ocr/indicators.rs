//! G18 7.3.3, 10.2.1, 10.2.3 and 10.3.4. Tag and readout are
//! separate rows. Use the light readout surface as a detector independent
//! of the text detector, including when the entire line was missed.
//! Layout schedules recognition only. No text comes from a template.
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Tag,
    Readout,
}

#[derive(Clone, Copy)]
struct Search {
    role: Row,
    rect: BoxN,
}

fn matches_role(role: Row, text: &str) -> bool {
    let t = text.trim();
    match role {
        Row::Tag => normalize_tag(t).is_some_and(|tag| {
            let raw = t
                .to_ascii_uppercase()
                .replace(['–', '—', '−', '_'], "-")
                .replace(char::is_whitespace, "");
            // Reject a tag embedded in prose or a document number.
            tag == raw
                && tag.starts_with(|c: char| c.is_ascii_alphabetic())
                && tag.split('-').count() >= 2
                && tag.chars().filter(char::is_ascii_digit).count() >= 2
        }),
        Row::Readout => {
            numeric::parse_numeric_reading(t).is_some_and(|v| {
                v.has_unit_suffix && v.unit_suffix.as_deref().is_some_and(numeric::is_known_unit)
            }) || (t.len() >= 3 && numeric::is_dynamic_status_text(t))
        }
    }
}

fn searches(
    rgb: &RgbImage,
    seen: &[Detection],
    fields: &[(usize, usize, usize, usize)],
) -> Vec<Search> {
    let (w, h) = rgb.dimensions();
    let mut out: Vec<Search> = Vec::new();
    for &(a, b, c, d) in fields {
        let height = d.saturating_sub(b);
        let width = c.saturating_sub(a);
        if !(12..=180).contains(&height)
            || !(height * 3..=height * 13).contains(&width)
            || c > w as usize
            || d > h as usize
            || b < height
        {
            continue;
        }
        let bounds = |l: usize, t: usize, r: usize, y: usize| BoxN {
            x: l as f32 / w as f32,
            y: t as f32 / h as f32,
            w: (r - l) as f32 / w as f32,
            h: (y - t) as f32 / h as f32,
        };
        let tag = bounds(
            a.saturating_sub(height / 2),
            b.saturating_sub(height * 5 / 4),
            (c + height / 2).min(w as usize),
            b,
        );
        let body = bounds(a, b, c, d);
        let tagged = seen
            .iter()
            .any(|p| tag.contains_center(p.rect) && normalize_tag(&p.text).is_some());
        let populated = seen.iter().any(|p| {
            body.contains_center(p.rect)
                && (numeric::parse_numeric_reading(&p.text).is_some()
                    // A plausible unit may schedule a tag search even when
                    // the prefix itself still needs a numeric confirmation.
                    || (p.confidence >= 0.85 && super::readouts::unresolved_unit(&p.text).is_some())
                    || numeric::is_dynamic_status_text(&p.text))
        });
        // The companion row must exist. Two blank rows are not an instrument
        // hypothesis. Do not override any existing OCR or PDF content.
        let (role, rect) = match (tagged, populated) {
            (false, true) => (Row::Tag, tag),
            (true, false) => (Row::Readout, body),
            _ => continue,
        };
        if out
            .iter()
            .any(|s| s.role == role && s.rect.iou(rect) > 0.55)
        {
            continue;
        }
        let (x0, y0, x1, y1) = rect.to_pixel_rect(w, h);
        let mut ink = 0;
        for y in (y0 + 2)..y1.saturating_sub(2) {
            for x in (x0 + 2)..x1.saturating_sub(2) {
                let p = rgb.get_pixel(x, y).0;
                if crate::pixel_ops::px_sat(p) < 24 && crate::pixel_ops::luma(p) < 165 {
                    ink += 1;
                }
            }
        }
        if ink >= height * 2 && ink * 2 < width * height {
            out.push(Search { role, rect });
        }
    }
    out
}

fn accept(role: Row, a: &Detection, b: &Detection) -> bool {
    a.engine == Engine::Paddle
        && b.engine == Engine::LineRecognition
        && a.confidence >= 0.92
        && b.confidence >= 0.92
        && a.rect.contains_center(b.rect)
        && b.rect.contains_center(a.rect)
        && matches_role(role, &a.text)
        && a.text.trim() == b.text.trim()
}

pub(super) fn recover(
    models: &Path,
    rgb: &RgbImage,
    seen: &[Detection],
    fields: &[(usize, usize, usize, usize)],
    cancel: &AtomicBool,
) -> Result<Vec<Detection>> {
    check_cancel(cancel)?;
    let _timing = timing::stage("indicator_row_recovery");
    let mut recovered: Vec<Detection> = Vec::new();
    for search in searches(rgb, seen, fields) {
        check_cancel(cancel)?;
        let (a, b, c, d) = search.rect.to_pixel_rect(rgb.width(), rgb.height());
        // Only one bounded row is resident. Contrast is applied on a copy.
        let mut local = image::imageops::crop_imm(rgb, a, b, c - a, d - b).to_image();
        let base = if search.role == Row::Tag { 192i16 } else { 221 };
        for p in local.pixels_mut() {
            let gray = (235 + (crate::pixel_ops::luma(p.0) as i16 - base) * 3).clamp(0, 255) as u8;
            *p = image::Rgb([gray; 3]);
        }
        let scale = (960 / local.width()).clamp(1, 3);
        let (patch, map) = prepare_clean_ocr_patch(
            &local,
            (0, 0, local.width(), local.height()),
            scale,
            24,
            (2400, 540),
        );
        let mut candidates = Vec::new();
        for mut first in paddle::page(models, &patch, &[], cancel)? {
            if first.confidence < 0.92 || !matches_role(search.role, &first.text) {
                continue;
            }
            let Some(r) = map.map(first.rect) else {
                continue;
            };
            // Use the exact integer bounds of the source crop for projection.
            let bounds = BoxN {
                x: a as f32 / rgb.width() as f32,
                y: b as f32 / rgb.height() as f32,
                w: (c - a) as f32 / rgb.width() as f32,
                h: (d - b) as f32 / rgb.height() as f32,
            };
            let target = r.global(bounds);
            if !target.valid()
                || r.h < 0.2
                || seen.iter().chain(recovered.iter()).any(|old| {
                    old.rect.contains_center(target)
                        || target.contains_center(old.rect)
                        || old.rect.iou(target) > 0.15
                })
            {
                continue;
            }
            first.rect = target;
            first.char_boxes = first
                .char_boxes
                .iter()
                .filter_map(|r| map.map(*r))
                .map(|r| r.global(bounds))
                .collect();
            candidates.push(first);
        }
        // Ambiguous fields stay unresolved. The second reading is taken on
        // the original pixels, not the enhanced raster used for discovery.
        if candidates.len() != 1 {
            continue;
        }
        let first = candidates.pop().unwrap();
        let lines = paddle::lines_cancellable(models, rgb, &[first.rect], cancel)?;
        if let [line] = lines.as_slice() {
            if accept(search.role, &first, line) {
                recovered.extend([first, line.clone()]);
            }
        }
    }
    Ok(recovered)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn detection(text: &str, engine: Engine, rect: BoxN) -> Detection {
        Detection {
            text: text.to_owned(),
            engine,
            rect,
            confidence: 0.99,
            char_boxes: vec![],
        }
    }

    #[test]
    fn missed_row_requires_a_companion_bounded_ink_and_two_consistent_readings() {
        let mut image = RgbImage::from_pixel(400, 200, Rgb([192; 3]));
        let box1 = BoxN {
            x: 0.28,
            y: 0.26,
            w: 0.24,
            h: 0.13,
        };
        let box2 = BoxN {
            x: 0.32,
            y: 0.43,
            w: 0.23,
            h: 0.14,
        };
        let tag = detection("PI-1470-01", Engine::Paddle, box1);
        let value = detection("1.70 Barg", Engine::Paddle, box2);
        let fields = [(80, 80, 280, 120)];
        assert!(searches(&image, std::slice::from_ref(&tag), &fields).is_empty());
        for x in 126..188 {
            for y in [60, 61, 95, 96] {
                image.put_pixel(x, y, Rgb([115; 3]));
            }
        }
        assert!(searches(&image, &[], &fields).is_empty());
        assert_eq!(
            searches(&image, std::slice::from_ref(&tag), &fields)[0].role,
            Row::Readout
        );
        assert_eq!(
            searches(&image, std::slice::from_ref(&value), &fields)[0].role,
            Row::Tag
        );
        assert!(searches(&image, &[tag.clone(), value.clone()], &fields).is_empty());
        let line = detection("PI-1470-01", Engine::LineRecognition, box1);
        assert!(accept(Row::Tag, &tag, &line));
        assert!(!accept(Row::Tag, &tag, &tag));
        assert!(!accept(
            Row::Tag,
            &tag,
            &detection("PI-1470-02", Engine::LineRecognition, box1)
        ));
        assert!(!accept(
            Row::Tag,
            &tag,
            &detection("PI-1470-01", Engine::LineRecognition, box2)
        ));
        assert!(!matches_role(Row::Tag, "SEE PI-1470-01 FOR DETAIL"));
        assert!(!matches_role(Row::Readout, "460.00"));
        assert!(matches_role(Row::Readout, &value.text));
        assert!(recover(
            Path::new("missing"),
            &image,
            &[],
            &fields,
            &AtomicBool::new(true)
        )
        .is_err());
    }

    #[test]
    #[ignore = "requires an original crop and a reference tag that can be hidden for a second-pass check"]
    fn local_missing_indicator_tag() {
        let dir = PathBuf::from(std::env::var_os("HMI_TEST_REVIEW_DIR").unwrap());
        let expected = std::env::var("HMI_TEST_MISSING_TAG").unwrap();
        let rgb = image::open(dir.join("original-crop.png"))
            .unwrap()
            .to_rgb8();
        let session: crate::session::Session =
            serde_json::from_slice(&std::fs::read(dir.join("review-session.pivision")).unwrap())
                .unwrap();
        let page = &session.pages[0];
        let target = page
            .regions
            .iter()
            .find(|r| r.kind == Kind::Tag && r.text == expected)
            .unwrap()
            .rect
            .local(page.crop);
        let seen: Vec<_> = page
            .regions
            .iter()
            .filter(|r| !r.manual && !r.text.contains(&expected))
            .map(|r| detection(&r.text, Engine::Paddle, r.rect.local(page.crop)))
            .collect();
        let results = recover(
            &models_dir().unwrap(),
            &rgb,
            &seen,
            &detect_indicator_pill_boxes(&rgb),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(
            results
                .iter()
                .any(|r| r.text == expected && r.rect.iou(target) > 0.5),
            "Missing tag was not independently recovered: {expected}"
        );
    }
}
