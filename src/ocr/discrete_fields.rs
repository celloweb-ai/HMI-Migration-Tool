//! Recover discrete readouts from their real source fields. A clipped word is
//! only a search hint; two localized OCR paths must agree before replacing it.
use super::*;
use crate::domain_profile::PumpContext;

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
    let (mut left, top, mut right, bottom) = (
        a.saturating_sub(glyph * 8),
        b.saturating_sub(glyph),
        (c + glyph * 8).min(w),
        (d + glyph).min(h),
    );
    let sh = (bottom - top) as usize;
    let max_width = 262_144 / sh.max(1);
    if (c - a) as usize > max_width {
        return None;
    }
    if (right - left) as usize > max_width {
        // An inflated detector box must not discard an otherwise bounded
        // field. Reduce the search margin while retaining the same budget.
        let center = (a + c) / 2;
        right = (center + max_width as u32 / 2).min(w);
        left = right.saturating_sub(max_width as u32);
        right = (left + max_width as u32).min(w);
    }
    let sw = (right - left) as usize;
    // A pale panel or bevel can connect to a brighter readout. Do not join
    // distinct surfaces into one component merely because both are light.
    // Four local tone hypotheses keep discovery bounded and independent of
    // the dominant color of the entire source document.
    let mut counts = [0usize; 256];
    for y in top..bottom {
        for x in left..right {
            let p = rgb.get_pixel(x, y).0;
            if crate::pixel_ops::px_sat(p) <= 18 && crate::pixel_ops::luma(p) >= 180 {
                counts[crate::pixel_ops::luma(p) as usize] += 1;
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
            crate::pixel_ops::px_sat(p) <= 18 && crate::pixel_ops::luma(p).abs_diff(tone) <= 4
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

/// In a failed readout the value is replaced by several red dashes, followed
/// by BAD. The area outside those two marks must be clear, with four intact
/// walls. A continuous line, a signal into the cell or an extra unit fails.
pub(crate) fn failed_readout(rgb: &RgbImage, bad: BoxN) -> Option<BoxN> {
    let (w, h) = rgb.dimensions();
    let frame = bright_frame(rgb, bad)?;
    let (a, b, c, d) = bad.to_pixel_rect(w, h);
    let g = d - b;
    let (l, t) = (
        (frame.x * w as f32).round() as u32,
        (frame.y * h as f32).round() as u32,
    );
    let r = l + (frame.w * w as f32).round() as u32;
    let u = t + (frame.h * h as f32).round() as u32;
    if !(16..=110).contains(&g)
        || l == 0
        || t == 0
        || r >= w
        || u >= h
        || a < l + (r - l) / 2
        || c > r
        || r - c > g / 2
        || b < t
        || d > u
        || !(g..=g * 4).contains(&(c - a))
    {
        return None;
    }
    let wall = |x, y| {
        let q = rgb.get_pixel(x, y).0;
        crate::pixel_ops::px_sat(q) < 12 && (60..=180).contains(&crate::pixel_ops::luma(q))
    };
    if !(l..r).all(|x| wall(x, t - 1) && wall(x, u))
        || !(t..u).all(|y| wall(l - 1, y) && wall(r, y))
    {
        return None;
    }
    let paper = rgb.get_pixel(l, t).0;
    if crate::pixel_ops::px_sat(paper) > 10 || crate::pixel_ops::luma(paper) < 205 {
        return None;
    }
    let mut baseline = None;
    let mut thickness = 0;
    let mut ink = 0;
    for y in t..u {
        let mut cores = Vec::new();
        let mut colored = false;
        for x in l..r {
            let p = rgb.get_pixel(x, y).0;
            if p.iter().zip(paper).all(|(&v, q)| v.abs_diff(q) <= 4) {
                continue;
            }
            if (a.saturating_sub(2)..c + 2).contains(&x) && (b..d).contains(&y) {
                if crate::pixel_ops::luma(p) < 125 {
                    ink += 1;
                }
                continue;
            }
            if x < l + g / 2
                || x + g / 2 >= a
                || !(b + g / 3..d - g / 8).contains(&y)
                || p[0] < 210
                || p[1] > 150
                || p[2] > 175
            {
                return None;
            }
            colored = true;
            if p[1] < 24 && p[2] < 24 {
                cores.push(x);
            }
        }
        if !colored {
            continue;
        }
        let runs = cores.chunk_by(|a, b| b - a == 1).collect::<Vec<_>>();
        if !(3..=8).contains(&runs.len())
            || runs.iter().any(|s| {
                !(g / 3..=g).contains(&(s.len() as u32)) || s.len().abs_diff(runs[0].len()) > 2
            })
            || runs
                .windows(2)
                .any(|s| !(2..=g / 2).contains(&(s[1][0] - s[0][s[0].len() - 1])))
        {
            return None;
        }
        let first = *baseline.get_or_insert(y);
        if y != first + thickness {
            return None;
        }
        thickness += 1;
    }
    (ink >= g && (1..=g / 6).contains(&thickness)).then_some(frame)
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
            && normalize_tag(&p.text).is_some_and(|tag| PumpContext::ModePair.matches(&tag))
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
    if d.confidence < 0.85 || (numeric::discrete_state_key(&text).is_none() && text != "TRIF") {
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
        crate::pixel_ops::px_sat(p) <= 18 && (75..=145).contains(&crate::pixel_ops::luma(p))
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

fn weaker_word_fragment(d: &Detection, target: BoxN, confidence: f32, (w, h): (u32, u32)) -> bool {
    let text = d.text.trim();
    if !matches!(classify(text), Kind::Label | Kind::Status)
        || text.chars().count() != 1
        || !text.chars().any(|c| c.is_alphabetic() && !c.is_ascii())
        || confidence < d.confidence + 0.05
    {
        return false;
    }
    let dx = target.h * h as f32 / w.max(1) as f32 * 0.35;
    let dy = target.h * 0.35;
    let (x, y) = ((target.x - dx).max(0.), (target.y - dy).max(0.));
    let padded = BoxN {
        x,
        y,
        w: (target.w + dx * 2.).min(1. - x),
        h: (target.h + dy * 2.).min(1. - y),
    };
    padded.contains_center(d.rect)
        && d.rect.h <= target.h * 2.
        && d.rect.w * w as f32 <= target.h * h as f32 * 1.6
}

/// A weak OCR letter on a source-proved warning can remain beside an otherwise
/// confirmed word. Retire it only when the actual alert eraser removed that
/// source ink in this recognition copy; a real adjacent caption survives.
fn erased_alert_fragment(
    d: &Detection,
    frame: BoxN,
    confidence: f32,
    original: &RgbImage,
    cleaned: &RgbImage,
    origin: (u32, u32),
) -> bool {
    // A cyan warning can be read as the voltage unit V or a small t. Only
    // this very weak, compact hint inside an independently reread digital
    // field is eligible; actual colored alert ink must also have disappeared.
    let marker_hint = (d.text.trim() == "V" && d.confidence < 0.5
        || (d.text.trim() == "t"
            && d.confidence < 0.7
            && d.engine != Engine::PdfNative
            && d.rect.x + d.rect.w <= frame.x + frame.w * 0.35))
        && confidence >= d.confidence + 0.05
        && frame.contains_center(d.rect)
        && d.rect.h <= frame.h * 2.
        && d.rect.w * original.width() as f32 <= frame.h * original.height() as f32 * 1.6;
    if !marker_hint
        && (d.confidence >= 0.85
            || !weaker_word_fragment(d, frame, confidence, original.dimensions()))
    {
        return false;
    }
    let (a, b, c, e) = d.rect.to_pixel_rect(original.width(), original.height());
    let mut changed = 0usize;
    let mut changed_color = 0usize;
    let mut ink = 0usize;
    let background = crate::pixel_ops::dominant(cleaned);
    let changed_tone = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).any(|(a, b)| a.abs_diff(b) >= 12);
    for y in b..e {
        for x in a..c {
            let before = original.get_pixel(x, y).0;
            if changed_tone(before, background) {
                ink += 1;
                if let (Some(xx), Some(yy)) = (x.checked_sub(origin.0), y.checked_sub(origin.1)) {
                    if xx < cleaned.width() && yy < cleaned.height() {
                        let erased = changed_tone(before, cleaned.get_pixel(xx, yy).0);
                        changed += usize::from(erased);
                        changed_color +=
                            usize::from(erased && crate::pixel_ops::px_sat(before) >= 38);
                    }
                }
            }
        }
    }
    changed >= 6 && changed * 5 >= ink * 3 && (!marker_hint || changed_color >= 6)
}

pub(super) fn recover(
    models: &Path,
    rgb: &RgbImage,
    detections: &mut Vec<Detection>,
    cancel: &AtomicBool,
) -> Result<()> {
    let windows = windows(rgb, detections);
    if windows.is_empty() {
        return Ok(());
    }
    let context: Vec<_> = detections
        .iter()
        .map(|d| Region {
            uid: crate::model::new_region_id(),
            text: d.text.clone(),
            rect: d.rect,
            kind: classify(&d.text),
            confidence: Some(d.confidence),
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            independently_confirmed: false,
            removal_requested: false,
            review_choice: None,
        })
        .collect();
    let alerts = crate::ocr::valve_alarms::SourceAlerts::capture(rgb, &context);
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
        let (x, y, right, bottom) = if pair {
            (a, b, c, d)
        } else {
            // A clipped hint such as AVAILABLE must not omit the printed N_
            // at the left of the same proved field. Fresh OCR sees the full
            // interior, with source captions and the enclosing grid outside.
            let inset = ((d - b) / 12).clamp(1, 4);
            (a + inset, b + inset, c - inset, d - inset)
        };
        // PDF rasterizers can retain very different contrast in the white R
        // of a gray AR cell. Reuse the bounded mode-recognition transform;
        // the actual source glyph coverage supplies every transformed pixel.
        let mut source = image::imageops::crop_imm(rgb, x, y, right - x, bottom - y).to_image();
        if pair {
            let Some(prepared) = pair_for_recognition(&source) else {
                continue;
            };
            source = prepared;
        } else {
            // Keep the complete text field, including a clipped N_ prefix,
            // while removing only source-proved warning glyphs from this
            // recognition copy. The source raster is never edited here.
            alerts.erase_patch(&mut source, (x, y));
            let page = Page::new(
                0,
                "OCR field".into(),
                crate::model::Source::Image(PathBuf::new()),
            );
            crate::experion_theme::remove_warning_triangles(&mut source, &page);
        }
        // The detector expands its text box beyond the glyphs. A complete
        // quiet margin keeps that expansion inside the recognition image,
        // including a one-pixel rounding difference in a full display crop.
        let quiet = 64;
        let (patch, mut transform) = prepare_clean_ocr_patch(
            &source,
            (0, 0, source.width(), source.height()),
            3,
            quiet,
            (896, 360),
        );
        if !pair {
            transform.x0 = x as usize;
            transform.y0 = y as usize;
            transform.w = rgb.width() as usize;
            transform.h = rgb.height() as usize;
        }
        #[cfg(test)]
        if let Some(directory) = std::env::var_os("HMI_TEST_DISCRETE_CAPTURE").map(PathBuf::from) {
            patch.save(directory.join(format!("field-{}-{}.png", a, b)))?;
        }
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
            if pair {
                (word == "AR").then_some(word)
            } else {
                numeric::discrete_state_key(text)
            }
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
        let target = if pair {
            frame
        } else {
            let Some(target) = transform
                .map(proof.rect)
                .and_then(|r| r.clipped_local(frame))
                .map(|r| r.global(frame))
            else {
                continue;
            };
            target
        };
        let output_word = if pair {
            word.clone()
        } else {
            proof
                .text
                .trim()
                .trim_start_matches('!')
                .trim()
                .to_ascii_uppercase()
        };
        let proof_confidence = line.confidence.min(proof.confidence);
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
                    // G18 10.3.4. Two new agreeing reads of the same
                    // digital field may retire a clipped raster hint. Neither
                    // proximity nor the spelling TRIF supplies the word TRIP.
                    (word == "TRIP"
                        && d.engine != Engine::PdfNative
                        && d.text.trim().eq_ignore_ascii_case("TRIF")
                        && d.confidence < proof_confidence
                        && d.rect.iou(target) >= 0.6)
                        || d.text.trim().eq_ignore_ascii_case(seed.text.trim())
                        || (matches!(classify(&d.text), Kind::Label | Kind::Status)
                            && alerts.has_marker_in(d.rect)
                            && numeric::discrete_marker_hint(&d.text).is_some_and(|hint| {
                                hint.len() < d.text.trim().len()
                                    && (hint.eq_ignore_ascii_case(seed.text.trim())
                                        || numeric::discrete_state_key(hint).as_deref()
                                            == Some(word.as_str()))
                            }))
                        || weaker_word_fragment(d, target, proof_confidence, rgb.dimensions())
                        || erased_alert_fragment(d, frame, proof_confidence, rgb, &source, (x, y))
                        || (matches!(classify(&d.text), Kind::Label | Kind::Status)
                            && target.contains_center(d.rect)
                            && {
                                let fragment = d
                                    .text
                                    .chars()
                                    .filter(|c| !c.is_whitespace() && *c != '_')
                                    .collect::<String>()
                                    .to_ascii_uppercase();
                                !fragment.is_empty()
                                    && fragment.chars().all(|c| c.is_ascii_alphabetic())
                                    && word.contains(&fragment)
                            })
                }))
        });
        for original in [line, proof] {
            let mut output = original.clone();
            output.text = output_word.clone();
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
    fn only_an_erased_source_alert_retires_a_weak_letter_beside_the_word() {
        let mut original = RgbImage::from_pixel(400, 160, image::Rgb([221; 3]));
        for y in 70..100 {
            for x in 100..125 {
                original.put_pixel(x, y, image::Rgb([240, 190, 0]));
            }
        }
        let mut cleaned = original.clone();
        for y in 70..100 {
            for x in 100..125 {
                cleaned.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        let frame = BoxN {
            x: 80. / 400.,
            y: 60. / 160.,
            w: 240. / 400.,
            h: 50. / 160.,
        };
        let mut hint = Detection {
            text: "à".into(),
            rect: BoxN {
                x: 100. / 400.,
                y: 70. / 160.,
                w: 25. / 400.,
                h: 30. / 160.,
            },
            char_boxes: vec![],
            confidence: 0.55,
            engine: Engine::Paddle,
        };
        assert!(erased_alert_fragment(
            &hint,
            frame,
            0.999,
            &original,
            &cleaned,
            (0, 0)
        ));
        let clipped = image::imageops::crop_imm(&cleaned, 80, 72, 240, 38).to_image();
        assert!(
            erased_alert_fragment(&hint, frame, 0.999, &original, &clipped, (80, 72)),
            "OCR-box margins outside the recognition inset must not restore the erased alert"
        );
        assert!(!erased_alert_fragment(
            &hint,
            frame,
            0.999,
            &original,
            &original,
            (0, 0)
        ));
        for text in ["A", "R", "U", "O", "T", "mm", "MOS"] {
            hint.text = text.into();
            assert!(!erased_alert_fragment(
                &hint,
                frame,
                0.999,
                &original,
                &cleaned,
                (0, 0)
            ));
        }
        hint.text = "à".into();
        hint.confidence = 0.95;
        assert!(!erased_alert_fragment(
            &hint,
            frame,
            0.999,
            &original,
            &cleaned,
            (0, 0)
        ));
        hint.text = "V".into();
        hint.confidence = 0.3;
        assert!(erased_alert_fragment(
            &hint,
            frame,
            0.999,
            &original,
            &cleaned,
            (0, 0)
        ));
        assert!(!erased_alert_fragment(
            &hint,
            frame,
            0.999,
            &original,
            &original,
            (0, 0)
        ));
        let monochrome = RgbImage::from_pixel(400, 160, image::Rgb([0; 3]));
        assert!(
            !erased_alert_fragment(&hint, frame, 0.999, &monochrome, &cleaned, (0, 0)),
            "Monochrome voltage glyphs cannot be treated as colored warnings"
        );
        hint.confidence = 0.9;
        assert!(!erased_alert_fragment(
            &hint,
            frame,
            0.999,
            &original,
            &cleaned,
            (0, 0)
        ));
    }
    #[test]
    fn a_stronger_complete_word_retires_only_its_overlapping_garbled_fragment() {
        let target = BoxN {
            x: 0.4,
            y: 0.4,
            w: 0.2,
            h: 0.1,
        };
        let mut fragment = Detection {
            text: "à".into(),
            rect: BoxN {
                x: 0.59,
                y: 0.38,
                w: 0.025,
                h: 0.13,
            },
            char_boxes: vec![],
            confidence: 0.91,
            engine: Engine::Paddle,
        };
        assert!(weaker_word_fragment(&fragment, target, 0.999, (1000, 500)));
        fragment.confidence = 0.99;
        assert!(!weaker_word_fragment(&fragment, target, 0.999, (1000, 500)));
        fragment.confidence = 0.91;
        for text in ["A", "R", "U", "O", "T", "LL", "%", "MOS", "PSD"] {
            fragment.text = text.into();
            assert!(
                !weaker_word_fragment(&fragment, target, 0.999, (1000, 500)),
                "{text}"
            );
        }
        fragment.text = "à".into();
        fragment.rect.x = 0.75;
        assert!(!weaker_word_fragment(&fragment, target, 0.999, (1000, 500)));
    }
    #[test]
    fn dark_glyphs_on_both_edge_probes_do_not_choose_the_status_surface() {
        let mut source = RgbImage::from_pixel(600, 240, image::Rgb([192; 3]));
        for y in 110..151 {
            for x in 140..460 {
                source.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        for y in 116..145 {
            for x in [146, 453] {
                source.put_pixel(x, y, image::Rgb([0; 3]));
            }
        }
        let rect = BoxN {
            x: 300. / 600.,
            y: 114. / 240.,
            w: 90. / 600.,
            h: 30. / 240.,
        };
        let anchor = BoxN {
            x: 230. / 600.,
            y: 74. / 240.,
            w: 180. / 600.,
            h: 25. / 240.,
        };
        assert!(digital_state_field(&source, "ALARM", rect, std::iter::once(anchor)).is_some());
        assert!(digital_state_field(&source, "ALARM", rect, std::iter::empty()).is_none());
    }
    #[test]
    fn an_inflated_word_box_keeps_a_bounded_field_search_with_the_same_memory_limit() {
        let mut image = RgbImage::from_pixel(2400, 1200, image::Rgb([192; 3]));
        for y in 400..460 {
            for x in 780..1220 {
                image.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        let hint = BoxN {
            x: 930. / 2400.,
            y: 401. / 1200.,
            w: 260. / 2400.,
            h: 68. / 1200.,
        };
        let anchor = BoxN {
            x: 850. / 2400.,
            y: 355. / 1200.,
            w: 300. / 2400.,
            h: 28. / 1200.,
        };
        let field =
            bright_frame(&image, hint).expect("The bounded light field survives a tall OCR hint");
        assert!(field.contains_center(hint));
        assert!(digital_state_field(&image, "ACTVTD", hint, std::iter::once(anchor)).is_some());
        assert!(bright_frame(
            &RgbImage::from_pixel(2400, 1200, image::Rgb([221; 3])),
            hint
        )
        .is_none());
    }
    #[test]
    fn a_status_table_matches_its_point_in_the_same_row_and_keeps_the_caption() {
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        let mut source = RgbImage::from_pixel(800, 400, image::Rgb([192; 3]));
        for y in 160..211 {
            for x in 540..751 {
                source.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        for (text, x, y) in [
            ("HS-1001-31", 80, 175),
            ("ALM ACK REM", 280, 173),
            ("N_ACK", 600, 168),
        ] {
            imageproc::drawing::draw_text_mut(
                &mut source,
                image::Rgb([0; 3]),
                x,
                y,
                24.,
                &font,
                text,
            );
        }
        let rect = |x: f32, y: f32, w: f32, h: f32| BoxN {
            x: x / 800.,
            y: y / 400.,
            w: w / 800.,
            h: h / 400.,
        };
        let make = |text: &str, rect, engine| Detection {
            text: text.into(),
            rect,
            char_boxes: vec![],
            confidence: 0.99,
            engine,
        };
        let tag = make("HS-1001-31", rect(80., 175., 150., 24.), Engine::Paddle);
        let caption = make("ALM ACK REM", rect(280., 173., 220., 25.), Engine::Paddle);
        let reading = make("N_ACK", rect(600., 168., 120., 30.), Engine::Paddle);
        assert!(
            digital_state_field(&source, "N_ACK", reading.rect, std::iter::once(tag.rect))
                .is_some()
        );
        let proof = Detection {
            engine: Engine::LineRecognition,
            ..reading.clone()
        };
        let regions = fuse_detections_with_verifier(
            vec![tag.clone(), caption.clone(), reading.clone(), proof],
            &source,
            &[],
        );
        assert!(regions.iter().any(|r| r.text == "N_ACK"
            && r.kind == Kind::Status
            && r.remove
            && r.independently_confirmed));
        assert!(regions
            .iter()
            .any(|r| r.text == "ALM ACK REM" && r.kind == Kind::Label && !r.remove));
        assert!(regions
            .iter()
            .any(|r| r.text == "HS-1001-31" && r.kind == Kind::Tag && !r.remove));
        let single =
            fuse_detections_with_verifier(vec![tag.clone(), reading.clone()], &source, &[]);
        assert!(!single.iter().any(|r| r.text == "N_ACK" && r.remove));
        let other_row = BoxN {
            y: tag.rect.y + 0.2,
            ..tag.rect
        };
        assert!(
            digital_state_field(&source, "N_ACK", reading.rect, std::iter::once(other_row))
                .is_none()
        );
        let wrong_tag = make("PI-1001-31", tag.rect, Engine::Paddle);
        let proof = Detection {
            engine: Engine::LineRecognition,
            ..reading.clone()
        };
        let wrong =
            fuse_detections_with_verifier(vec![wrong_tag, caption, reading, proof], &source, &[]);
        assert!(!wrong.iter().any(|r| r.text == "N_ACK" && r.remove));
    }
    #[test]
    fn discrete_panel_states_require_their_own_tag_and_closed_source_field() {
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        for (tag, text) in [
            ("XA-1001-83", "N_AVAILABLE"),
            ("HS-1001-93", "STOP"),
            ("HS-1001-96", "DISABLE"),
            ("PS-1001-01", "ALARM"),
            ("LALL-1132-07", "NORMAL"),
            ("LALL-1132-08", "ACTVTD"),
            ("PDAL-1001-03", "NORMAL"),
            ("XI-1001-97", "N_RUN"),
            ("II-1001-83", "UNAVAIL"),
            ("HS-1001-99", "E_STOP"),
            ("XI-1001-01", "STBY"),
            ("XI-1001-01", "SEL_A"),
            ("XI-1001-01", "SEL B"),
            ("XI-1001-01", "SEL_C"),
            ("HS-1001-31", "N_ACK"),
            ("HS-1001-30", "RESET"),
            ("SY-1001-11-OP", "N_SEL"),
            ("HS-1001-96", "PERM"),
            ("HS-1001-96", "PERMI"),
            ("HS-1001-96", "PERMIT"),
            ("HS-1001-52", "GAS"),
            ("XA-1001-52", "LIQUID"),
            ("HS-1001-72", "MAN"),
            ("HS-1001-89", "LOCAL"),
            ("6S-1001-OPT-MOD", "MAN"),
        ] {
            let mut source = RgbImage::from_pixel(600, 240, image::Rgb([192; 3]));
            for y in 110..151 {
                for x in 140..460 {
                    source.put_pixel(x, y, image::Rgb([221; 3]));
                }
            }
            imageproc::drawing::draw_text_mut(
                &mut source,
                image::Rgb([0; 3]),
                230,
                114,
                24.,
                &font,
                text,
            );
            let rect = BoxN {
                x: 230. / 600.,
                y: 114. / 240.,
                w: imageproc::drawing::text_size(24., &font, text).0 as f32 / 600.,
                h: 30. / 240.,
            };
            let anchor = BoxN {
                x: 225. / 600.,
                y: 74. / 240.,
                w: 180. / 600.,
                h: 25. / 240.,
            };
            assert!(is_digital_state_tag(tag), "{tag}");
            assert!(
                digital_state_field(&source, text, rect, std::iter::once(anchor)).is_some(),
                "{tag} {text}"
            );
            let first = Detection {
                text: text.into(),
                rect,
                char_boxes: vec![],
                confidence: 0.99,
                engine: Engine::Paddle,
            };
            let tag = Detection {
                text: tag.into(),
                rect: anchor,
                char_boxes: vec![],
                confidence: 0.99,
                engine: Engine::Paddle,
            };
            let second = Detection {
                engine: Engine::LineRecognition,
                ..first.clone()
            };
            let fused = fuse_detections_with_verifier(
                vec![first.clone(), second, tag.clone()],
                &source,
                &[],
            );
            assert!(
                fused.iter().any(|r| r.text == text
                    && r.kind == Kind::Status
                    && r.remove
                    && r.independently_confirmed),
                "{text}: {fused:?}"
            );
            let single = fuse_detections_with_verifier(vec![first, tag], &source, &[]);
            assert!(
                !single.iter().any(|r| r.text == text && r.remove),
                "One read cannot remove {text}"
            );
            assert!(digital_state_field(&source, text, rect, std::iter::empty()).is_none());
            let canvas = RgbImage::from_pixel(600, 240, image::Rgb([221; 3]));
            assert!(digital_state_field(&canvas, text, rect, std::iter::once(anchor)).is_none());
        }
        for prose in [
            "REMOTE START/STOP",
            "START ENABLE",
            "PURGE FAILURE ALARM",
            "NOT A NORMAL VALUE",
            "SEL",
            "SEL_D",
            "SEL_A COMMAND",
            "FUEL GAS",
            "FUEL SELECTED STATUS",
            "START PERMISSIVE",
            "ALM ACK REM",
        ] {
            assert!(numeric::discrete_state_key(prose).is_none(), "{prose}");
        }
        for tag in ["SY-1001-11", "SY-1001-11-PV", "SY-PUMP-11-OP"] {
            assert!(!is_digital_state_tag(tag), "Unproved output tag {tag}");
        }
    }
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
                    crate::pixel_ops::luma(prepared.get_pixel(x, y).0) <= 30,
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
        let rgb = crate::image_geometry::crop(&native, page.crop).to_rgb8();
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
