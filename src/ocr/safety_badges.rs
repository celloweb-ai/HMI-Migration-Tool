//! Recover missed, compact active seals without inferring their identifier from color.
use super::*;

fn shutdown_tag(name: &str) -> bool {
    ["SDV-", "ESDV-", "BDV-", "XV-"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

fn candidates(rgb: &RgbImage, detections: &[Detection]) -> Vec<BoxN> {
    let (w, h) = rgb.dimensions();
    let red = |x, y| {
        let p = rgb.get_pixel(x, y).0;
        p[0] >= 160 && p[0].saturating_sub(p[1]) >= 50 && p[0].saturating_sub(p[2]) >= 50
    };
    let mut boxes: Vec<BoxN> = Vec::new();
    for tag in detections.iter().filter(|d| d.confidence >= 0.9) {
        let Some(name) = normalize_tag(&tag.text) else {
            continue;
        };
        if !shutdown_tag(&name) {
            continue;
        }
        let font = (tag.rect.h * h as f32).round().max(4.) as u32;
        let (a, b, c, d) = tag.rect.to_pixel_rect(w, h);
        let x0 = a.saturating_sub(font * 3);
        let x1 = (c + font * 3).min(w);
        let y0 = b.saturating_sub(font);
        let y1 = (d + font * 7).min(h);
        let (sw, sh) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let mut seen = vec![false; sw * sh];
        let mut fill = crate::cv::components::FloodFill::default();
        for y in 0..sh {
            for x in 0..sw {
                if seen[y * sw + x] || !red(x0 + x as u32, y0 + y as u32) {
                    continue;
                }
                let component = fill.take((sw, sh), (x, y), &mut seen, 1, |xx, yy, _, _| {
                    red(x0 + xx as u32, y0 + yy as u32)
                });
                let (a, b, c, d) = component.bounds;
                let (bw, bh) = ((c - a + 1) as u32, (d - b + 1) as u32);
                if bw < font / 3
                    || bh < font / 3
                    || bw > font * 5
                    || bh > font * 5
                    || component.points.len() * 100 < (bw * bh) as usize * 40
                {
                    continue;
                }
                let left = (x0 + a as u32).saturating_sub(2);
                let top = (y0 + b as u32).saturating_sub(2);
                let right = (x0 + c as u32 + 3).min(w);
                let bottom = (y0 + d as u32 + 3).min(h);
                let rect = BoxN {
                    x: left as f32 / w as f32,
                    y: top as f32 / h as f32,
                    w: (right - left) as f32 / w as f32,
                    h: (bottom - top) as f32 / h as f32,
                };
                if detections.iter().any(|d| {
                    d.confidence >= 0.85
                        && crate::safety::semantic_kind(&d.text) == Some(Kind::Interlock)
                        && overlaps(d.rect, rect)
                }) || boxes.iter().any(|b| b.iou(rect) > 0.5)
                {
                    continue;
                }
                boxes.push(rect);
                if boxes.len() >= 32 {
                    return boxes;
                }
            }
        }
    }
    boxes
}

fn gray_candidates(rgb: &RgbImage, detections: &[Detection]) -> Vec<BoxN> {
    let (w, h) = rgb.dimensions();
    let canvas = processing::dominant(rgb);
    let mut output: Vec<BoxN> = Vec::new();
    for hint in detections.iter().filter(|d| {
        d.confidence >= 0.65
            && matches!(classify(&d.text), Kind::Label | Kind::Interlock)
            && (2..=12).contains(&d.text.chars().count())
    }) {
        if crate::safety::semantic_kind(&hint.text) == Some(Kind::Interlock)
            && hint.confidence >= 0.9
        {
            continue;
        }
        let glyph = hint.rect.h * h as f32;
        let anchored = detections.iter().any(|tag| {
            tag.confidence >= 0.9
                && normalize_tag(&tag.text).is_some_and(|name| shutdown_tag(&name))
                && tag.rect.y < hint.rect.y
                && (hint.rect.y - tag.rect.y) * h as f32 <= glyph * 3.
                && (tag.rect.x + tag.rect.w * 0.5 - hint.rect.x - hint.rect.w * 0.5).abs()
                    * w as f32
                    <= glyph * 2.
        });
        if !anchored {
            continue;
        }
        let Some(frame) = crate::safety::seal_frame(rgb, hint.rect, canvas) else {
            continue;
        };
        let (a, b, c, d) = frame.to_pixel_rect(w, h);
        let core = image::imageops::crop_imm(rgb, a + 1, b + 1, c - a - 2, d - b - 2).to_image();
        let surface = processing::dominant(&core);
        if processing::px_sat(surface) > 18
            || !(32..180).contains(&processing::luma(surface))
            || !core
                .pixels()
                .any(|p| processing::px_sat(p.0) <= 18 && processing::luma(p.0) >= 200)
            || output.iter().any(|r| r.iou(frame) > 0.5)
        {
            continue;
        }
        output.push(frame);
        if output.len() == 32 {
            break;
        }
    }
    output
}

pub(super) fn recover(
    models: &Path,
    rgb: &RgbImage,
    detections: &[Detection],
    cancel: &AtomicBool,
) -> Result<Vec<Detection>> {
    let mut recovered = Vec::new();
    for rect in candidates(rgb, detections) {
        check_cancel(cancel)?;
        let (x0, y0, x1, y1) = rect.to_pixel_rect(rgb.width(), rgb.height());
        let patch = image::imageops::crop_imm(rgb, x0, y0, x1 - x0, y1 - y0).to_image();
        for turn in [0, 90, 270] {
            let oriented = match turn {
                90 => image::imageops::rotate90(&patch),
                270 => image::imageops::rotate270(&patch),
                _ => patch.clone(),
            };
            let full = BoxN {
                x: 0.,
                y: 0.,
                w: 1.,
                h: 1.,
            };
            let lines = paddle::lines_cancellable(models, &oriented, &[full], cancel)?;
            if let Some(d) = lines.into_iter().find(|d| {
                d.confidence >= 0.9
                    && crate::safety::semantic_kind(&d.text) == Some(Kind::Interlock)
            }) {
                recovered.push(Detection {
                    text: d.text,
                    confidence: d.confidence,
                    rect,
                    char_boxes: vec![],
                    engine: Engine::LineRecognition,
                });
                break;
            }
        }
    }
    // A gray plaque misread as FSD/PSU only schedules a retry. Its identity
    // must be read independently twice; neither the tag nor its color can
    // supply the letters. Contrast changes apply solely to this OCR copy.
    for rect in gray_candidates(rgb, detections)
        .into_iter()
        .take(32usize.saturating_sub(recovered.len()))
    {
        check_cancel(cancel)?;
        let (a, b, c, d) = rect.to_pixel_rect(rgb.width(), rgb.height());
        let mut patch =
            image::imageops::crop_imm(rgb, a + 1, b + 1, c - a - 2, d - b - 2).to_image();
        let background = processing::luma(processing::dominant(&patch));
        for p in patch.pixels_mut() {
            let alpha = f32::from(processing::luma(p.0).saturating_sub(background))
                / f32::from(255u8.saturating_sub(background).max(1));
            p.0 = [((1. - alpha.clamp(0., 1.)) * 221.).round() as u8; 3];
        }
        let (patch, _) = prepare_clean_ocr_patch(
            &patch,
            (0, 0, patch.width(), patch.height()),
            3,
            64,
            (640, 240),
        );
        let lines = paddle::lines_cancellable(models, &patch, &[BoxN::default()], cancel)?;
        let primary = paddle::page(models, &patch, &[], cancel)?;
        let canonical = |text: &str| {
            text.trim()
                .trim_matches(['[', ']', '(', ')'])
                .to_ascii_uppercase()
        };
        for line in lines.iter().filter(|d| {
            d.confidence >= 0.9 && crate::safety::semantic_kind(&d.text) == Some(Kind::Interlock)
        }) {
            if let Some(proof) = primary
                .iter()
                .find(|d| d.confidence >= 0.9 && canonical(&d.text) == canonical(&line.text))
            {
                let proof = Detection {
                    text: canonical(&proof.text),
                    confidence: proof.confidence,
                    rect,
                    char_boxes: vec![],
                    engine: Engine::Paddle,
                };
                recovered.push(Detection {
                    confidence: line.confidence,
                    engine: Engine::LineRecognition,
                    ..proof.clone()
                });
                recovered.push(proof);
                break;
            }
        }
    }
    Ok(recovered)
}

// Retry only missed, fully framed red seals. The detector box includes
// padding and may be rounded outwards. Recover the exact inner face first.
fn red_face(source: &RgbImage, area: BoxN) -> Option<(RgbImage, bool)> {
    let (w, h) = source.dimensions();
    let (a, b, c, d) = area.to_pixel_rect(w, h);
    let (mut l, mut t, mut r, mut v) = (c, d, a, b);
    for y in b..d {
        for x in a..c {
            if source.get_pixel(x, y).0 == [255, 0, 0] {
                l = l.min(x);
                t = t.min(y);
                r = r.max(x + 1);
                v = v.max(y + 1);
            }
        }
    }
    if l >= r || t >= v || l == 0 || t == 0 || r >= w || v >= h {
        return None;
    }
    let short = (r - l).min(v - t);
    let long = (r - l).max(v - t);
    if !(12..=80).contains(&short) || long * 2 < 3 * short || long > 5 * short {
        return None;
    }
    let black = |x, y| source.get_pixel(x, y).0 == [0; 3];
    if !(l..r).all(|x| black(x, t - 1) && black(x, v))
        || !(t..v).all(|y| black(l - 1, y) && black(r, y))
    {
        return None;
    }
    let face = image::imageops::crop_imm(source, l, t, r - l, v - t).to_image();
    let white = face.pixels().any(|p| p.0 == [255; 3]);
    let mut ink = 0u32;
    let mut paper = 0u32;
    for p in face.pixels() {
        let [red, green, blue] = p.0;
        if green != blue || (white && red != 255) || (!white && green != 0) {
            return None;
        }
        ink += u32::from(if white { green > 180 } else { red < 75 });
        paper += u32::from(p.0 == [255, 0, 0]);
    }
    (ink * 15 >= long * short && paper * 2 >= long * short).then_some((face, white))
}

// The frame may abut the lowest letter strokes. Read the original face and
// its measured coverage separately, each without the black enclosing rails.
// Never infer an identifier from the shutdown tag, rotation or color.
fn read_face(
    face: &RgbImage,
    white: bool,
    mut read: impl FnMut(&RgbImage) -> Result<Option<(String, f32)>>,
) -> Result<Option<(String, f32)>> {
    let mut result: Option<(String, f32)> = None;
    for clockwise in [true, false] {
        let oriented = if face.width() >= face.height() {
            if !clockwise {
                break;
            }
            face.clone()
        } else if clockwise {
            image::imageops::rotate90(face)
        } else {
            image::imageops::rotate270(face)
        };
        let (w, h) = oriented.dimensions();
        let pad = h / 6;
        let mut color = RgbImage::from_pixel(w + 2 * pad, h + 2 * pad, image::Rgb([255; 3]));
        image::imageops::replace(&mut color, &oriented, i64::from(pad), i64::from(pad));
        let Some((name, score)) = read(&color)? else {
            continue;
        };
        if score < 0.9 || crate::safety::semantic_kind(&name) != Some(Kind::Interlock) {
            continue;
        }
        let mut mono = color;
        for (x, y, p) in oriented.enumerate_pixels() {
            mono.put_pixel(
                x + pad,
                y + pad,
                image::Rgb([if white { 255 - p[1] } else { p[0] }; 3]),
            );
        }
        let Some((second, confidence)) = read(&mono)? else {
            continue;
        };
        if confidence < 0.95 || !name.eq_ignore_ascii_case(&second) {
            continue;
        }
        if result
            .as_ref()
            .is_some_and(|(s, _)| !s.eq_ignore_ascii_case(&name))
        {
            return Ok(None);
        }
        result = Some((name.to_ascii_uppercase(), score.min(confidence)));
    }
    Ok(result)
}

// A full-page weak label can win over a rotated secondary reading during
// fusion. Reconcile only that label (or a missing region) after fusion,
// with the same evidence for fresh recognition and cached observations.
fn reconcile_red_seals(
    rgb: &RgbImage,
    rows: &mut Vec<Region>,
    mut read: impl FnMut(&RgbImage) -> Result<Option<(String, f32)>>,
) -> Result<()> {
    let tags: Vec<_> = rows
        .iter()
        .filter(|r| {
            !r.manual
                && r.kind == Kind::Tag
                && r.rect.valid()
                && !r.remove
                && !r.removal_requested
                && r.review_choice.is_none()
                && r.confidence.is_some_and(|s| s >= 0.9)
                && normalize_tag(&r.text).is_some_and(|s| shutdown_tag(&s))
        })
        .map(|r| Detection {
            text: r.text.clone(),
            rect: r.rect,
            confidence: r.confidence.unwrap_or_default(),
            char_boxes: vec![],
            engine: Engine::Paddle,
        })
        .collect();
    for rect in candidates(rgb, &tags) {
        let mut replace = None;
        if rows.iter().enumerate().any(|(i, r)| {
            if r.rect.iou(rect) == 0. {
                return false;
            }
            r.kind != Kind::Label
                || r.manual
                || r.remove
                || r.removal_requested
                || r.independently_confirmed
                || r.review_choice.is_some()
                || crate::safety::semantic_kind(&r.text).is_some()
                || crate::safety::preserved_badge(r)
                || !r.confidence.is_some_and(|s| s < 0.85)
                || !(2..=5).contains(&r.text.len())
                || !r.text.is_ascii()
                || r.rect.iou(rect) < 0.55
                || replace.replace(i).is_some()
        }) {
            continue;
        }
        let Some((face, white)) = red_face(rgb, rect) else {
            continue;
        };
        let Some((text, score)) = read_face(&face, white, &mut read)? else {
            continue;
        };
        let seal = Region {
            uid: replace
                .map(|i| rows[i].uid)
                .unwrap_or_else(crate::model::new_region_id),
            text,
            rect,
            kind: Kind::Interlock,
            confidence: Some(score),
            // Both reads use the same recognizer.
            independently_confirmed: false,
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            review_choice: None,
            removal_requested: false,
        };
        match replace {
            Some(i) => rows[i] = seal,
            None => rows.push(seal),
        }
    }
    Ok(())
}

pub(super) fn verify_red_seals(
    rgb: &RgbImage,
    rows: &mut Vec<Region>,
    models: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    check_cancel(cancel)?;
    reconcile_red_seals(rgb, rows, |patch| {
        let lines = paddle::lines_cancellable(models, patch, &[BoxN::default()], cancel)?;
        Ok(match lines.as_slice() {
            [d] => Some((d.text.trim().to_owned(), d.confidence)),
            _ => None,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> (RgbImage, Vec<Region>) {
        let mut rgb = RgbImage::from_pixel(600, 400, image::Rgb([192; 3]));
        for y in 96..130 {
            for x in 225..305 {
                let border = !(229..301).contains(&x) || !(100..126).contains(&y);
                let ink = (105..126).contains(&y) && (x - 225) % 20 < 6;
                rgb.put_pixel(
                    x,
                    y,
                    image::Rgb(if border || ink { [0; 3] } else { [255, 0, 0] }),
                );
            }
        }
        let tag = Region {
            uid: crate::model::new_region_id(),
            text: "BDV-1234-01".into(),
            kind: Kind::Tag,
            confidence: Some(0.99),
            rect: BoxN {
                x: 207. / 600.,
                y: 43. / 400.,
                w: 125. / 600.,
                h: 22. / 400.,
            },
            independently_confirmed: false,
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            review_choice: None,
            removal_requested: false,
        };
        let weak = Region {
            uid: crate::model::new_region_id(),
            text: "asd".into(),
            kind: Kind::Label,
            rect: BoxN {
                x: 225. / 600.,
                y: 96. / 400.,
                w: 79. / 600.,
                h: 34. / 400.,
            },
            confidence: Some(0.81),
            ..tag.clone()
        };
        (rgb, vec![tag, weak])
    }

    #[test]
    fn red_seal_requires_two_readings_and_never_overwrites_a_decision() {
        for mode in 0..12 {
            let (mut source, mut rows) = sample();
            let id = rows[1].uid;
            match mode {
                0 => rows.truncate(1),
                1..=4 => {}
                5 => rows[1].choose(crate::model::ReviewChoice::Keep),
                6 => rows[1].kind = Kind::Unit,
                7 => rows[1].confidence = Some(0.99),
                8 => rows[1].kind = Kind::Protect,
                9 => source.put_pixel(228, 116, image::Rgb([192; 3])),
                10 => rows[0].text = "TI-1234-01".into(),
                _ => rows[1].independently_confirmed = true,
            }
            let before = rows.clone();
            let mut calls = 0;
            reconcile_red_seals(&source, &mut rows, |_| {
                calls += 1;
                let value = match (mode, calls) {
                    (2, 2) => ("PSD", 0.99),
                    (3, _) => ("FSO", 0.99),
                    (4, 2) => ("ESD", 0.88),
                    _ => ("ESD", 0.99),
                };
                Ok(Some((value.0.into(), value.1)))
            })
            .unwrap();
            if mode < 2 {
                assert_eq!(calls, 2);
                assert_eq!(rows.len(), 2);
                assert_eq!(rows[1].text, "ESD");
                assert_eq!(rows[1].kind, Kind::Interlock);
                assert!(!rows[1].remove);
                if mode == 1 {
                    assert_eq!(rows[1].uid, id);
                }
                reconcile_red_seals(&source, &mut rows, |_| panic!("Repeated OCR")).unwrap();
            } else {
                assert_eq!(rows, before, "veto {mode}");
                if mode >= 5 {
                    assert_eq!(calls, 0);
                }
            }
        }
    }

    #[test]
    #[ignore = "Requires a private inspection with a residual red seal"]
    fn native_red_seal_witness() -> Result<()> {
        let folder = PathBuf::from(std::env::var_os("HMI_TEST_RED_CASE").unwrap());
        let expected = std::env::var("HMI_TEST_RED_NAME")?;
        let load = |name: &str| -> Result<serde_json::Value> {
            Ok(serde_json::from_slice(&std::fs::read(folder.join(name))?)?)
        };
        let session = load("review-session.pivision")?;
        let q = load("quality.json")?;
        let mut page: Page = serde_json::from_value(session["pages"][0].clone())?;
        let crop = page.crop;
        for row in &mut page.regions {
            row.rect = row.rect.local(crop);
            row.number_bbox = row.number_bbox.map(|b| b.local(crop));
        }
        page.crop = BoxN::default();
        let before = page.regions.clone();
        let src = image::open(folder.join("original-crop.png"))?.to_rgb8();
        let models = models_dir().unwrap();
        verify_red_seals(&src, &mut page.regions, &models, &AtomicBool::new(false))?;
        let mut output = src.clone();
        let snapshots = crate::safety::capture(&src, &page);
        crate::safety::restore(&mut output, &snapshots, &crate::model::Settings::default());
        let mut seen = 0;
        for finding in q["qa_gate"]["pixel_findings"].as_array().unwrap() {
            if finding["reason"] != "pixels vermelhos residuais" {
                continue;
            }
            let b: BoxN = serde_json::from_value(finding["rect"].clone())?;
            let b = b.local(crop);
            let Some(r) = page.regions.iter().find(|r| {
                r.kind == Kind::Interlock
                    && r.rect.iou(b) > 0.5
                    && !before.iter().any(|old| old == *r)
            }) else {
                continue;
            };
            println!("{} {} {:?}", r.uid, r.text, r.confidence);
            assert_eq!(r.text, expected);
            let (l, t, u, d) = b.to_pixel_rect(output.width(), output.height());
            let mut paper = 0;
            let mut ink = 0;
            for j in t..d {
                for i in l..u {
                    let p = output.get_pixel(i, j).0;
                    paper += usize::from(p == [221; 3]);
                    ink += usize::from(p == [0; 3]);
                    assert_eq!(p, [p[0]; 3]);
                }
            }
            let area = ((u - l) * (d - t)) as usize;
            println!("paper {paper} ink {ink} total {area}");
            assert!(paper * 3 > area && ink * 9 > area);
            seen += 1;
        }
        assert!(seen > 0);
        Ok(())
    }
    #[test]
    fn esdv_schedules_the_same_rotated_seal_retry_without_guessing_its_letters() {
        let mut rgb = RgbImage::from_pixel(700, 300, image::Rgb([192; 3]));
        for (left, top, width, height) in [(275, 108, 24, 72), (315, 108, 24, 72)] {
            for y in top..top + height {
                for x in left..left + width {
                    rgb.put_pixel(x, y, image::Rgb([255, 0, 0]));
                }
            }
        }
        let tag = |text: &str, confidence| Detection {
            text: text.into(),
            confidence,
            char_boxes: vec![],
            engine: Engine::Paddle,
            rect: BoxN {
                x: 280. / 700.,
                y: 70. / 300.,
                w: 130. / 700.,
                h: 18. / 300.,
            },
        };
        let expected = candidates(&rgb, &[tag("SDV-1001-01", 0.99)]);
        assert_eq!(expected.len(), 2);
        assert_eq!(candidates(&rgb, &[tag("ESDV-1001-01", 0.99)]), expected);
        assert!(candidates(&rgb, &[tag("ESDV-1001-01", 0.60)]).is_empty());
        assert!(candidates(&rgb, &[tag("CC-1001-01", 0.99)]).is_empty());
        let mut far = tag("ESDV-1001-01", 0.99);
        far.rect.y = 210. / 300.;
        assert!(candidates(&rgb, &[far]).is_empty());
        // Scheduling is not recognition: an existing proved seal is not
        // retried, and the recovery path still has to read its exact text.
        let mut seal = tag("PSD", 0.99);
        seal.rect = expected[0];
        assert_eq!(
            candidates(&rgb, &[tag("ESDV-1001-01", 0.99), seal]).len(),
            1
        );
    }

    #[test]
    fn gray_seal_retry_requires_a_closed_plate_below_a_shutdown_tag() {
        let mut rgb = RgbImage::from_pixel(600, 400, image::Rgb([192; 3]));
        for y in 136..166 {
            for x in 238..318 {
                let v = if x == 238 || x == 317 || y == 136 || y == 165 {
                    60
                } else if [250, 270, 290].contains(&x) && (145..158).contains(&y) {
                    255
                } else {
                    128
                };
                rgb.put_pixel(x, y, image::Rgb([v; 3]));
            }
        }
        let tag = Detection {
            text: "SDV-1001".into(),
            rect: BoxN {
                x: 240. / 600.,
                y: 100. / 400.,
                w: 80. / 600.,
                h: 14. / 400.,
            },
            confidence: 0.99,
            char_boxes: vec![],
            engine: Engine::Paddle,
        };
        let hint = Detection {
            text: "[FSD]".into(),
            rect: BoxN {
                x: 248. / 600.,
                y: 143. / 400.,
                w: 50. / 600.,
                h: 17. / 400.,
            },
            confidence: 0.8,
            ..tag.clone()
        };
        assert_eq!(gray_candidates(&rgb, &[tag.clone(), hint.clone()]).len(), 1);
        assert!(gray_candidates(&rgb, std::slice::from_ref(&hint)).is_empty());
        let mut unframed = rgb.clone();
        for y in 136..166 {
            for x in 238..318 {
                unframed.put_pixel(x, y, image::Rgb([192; 3]));
            }
        }
        assert!(gray_candidates(&unframed, &[tag, hint]).is_empty());
    }

    #[test]
    fn missed_seal_candidates_require_dense_compact_red_and_shutdown_context() {
        let mut rgb = RgbImage::from_pixel(600, 400, image::Rgb([192; 3]));
        for y in 140..170 {
            for x in 265..280 {
                rgb.put_pixel(x, y, image::Rgb([255, 0, 0]));
            }
        }
        for x in 230..330 {
            rgb.put_pixel(x, 180, image::Rgb([255, 0, 0]));
        }
        let tag = Detection {
            text: "SDV-1001".into(),
            rect: BoxN {
                x: 0.4,
                y: 0.3,
                w: 0.1,
                h: 0.025,
            },
            char_boxes: vec![],
            confidence: 0.99,
            engine: Engine::Paddle,
        };
        let boxes = candidates(&rgb, std::slice::from_ref(&tag));
        assert_eq!(boxes.len(), 1);
        let known = Detection {
            text: "PSD".into(),
            rect: boxes[0],
            ..tag.clone()
        };
        assert!(candidates(&rgb, &[tag.clone(), known]).is_empty());
        assert!(candidates(
            &rgb,
            &[Detection {
                text: "LABEL".into(),
                ..tag
            }]
        )
        .is_empty());
    }
}
