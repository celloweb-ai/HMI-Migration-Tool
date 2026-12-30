//! Local verification of canvas override badges. A clipped spelling or a closed
//! instrument-adjacent frame schedules recognition; two agreeing canonical
//! readings establish the occurrence and its rim, independently of removal.
use super::*;
use crate::domain_profile::{is_suo, PumpContext, ASUO, LCP, MOS, MSUO, UCP};

const LIMIT: usize = 16;
const CANDIDATE_LIMIT: usize = 64;
const MARGIN: u32 = 40;
const MAX_SEARCH_AREA: usize = 256_000;
// Preserve the old worst-case work (128 full-size searches), without
// charging the entire allowance for every small or duplicate tag.
const SEARCH_BUDGET: usize = 128 * MAX_SEARCH_AREA;

struct Window {
    frame: BoxN,
}

fn canonical(text: &str) -> Option<String> {
    let text = text.trim().to_ascii_uppercase();
    matches!(text.as_str(), MOS | UCP | LCP | ASUO | MSUO | "SBY" | "DTY").then_some(text)
}

fn context(rect: BoxN, detections: &[Detection], (w, h): (u32, u32)) -> bool {
    let glyph = rect.h * h as f32;
    let near = |d: &Detection| {
        (d.rect.x + d.rect.w * 0.5 - rect.x - rect.w * 0.5).abs() * w as f32 <= glyph * 6.
            && (d.rect.y + d.rect.h * 0.5 - rect.y - rect.h * 0.5).abs() * h as f32 <= glyph * 4.
    };
    let tag = detections.iter().any(|d| {
        d.confidence >= 0.9
            && normalize_tag(&d.text).is_some()
            && d.rect.y <= rect.y + rect.h * 0.75
            && near(d)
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
    let pump_state = detections.iter().any(|d| {
        d.confidence >= 0.9
            && PumpContext::Override.matches(d.text.trim())
            && d.rect.y < rect.y
            && (d.rect.x + d.rect.w * 0.5 - rect.x - rect.w * 0.5).abs() * w as f32 <= glyph * 7.
            && (d.rect.y + d.rect.h * 0.5 - rect.y - rect.h * 0.5).abs() * h as f32 <= glyph * 7.
    });
    if (tag && ((reading && unit) || timer)) || pump_state {
        return true;
    }
    // A compact SUO row can lack an individually visible tag. Require
    // the limit to its left, timer and MOS to its right, and a
    // readout above. This only schedules recognition inside a closed frame.
    if !(timer && reading && unit) {
        return false;
    }
    let same_row = |d: &Detection| {
        d.confidence >= 0.9
            && near(d)
            && (d.rect.y + d.rect.h * 0.5 - rect.y - rect.h * 0.5).abs() * h as f32 <= glyph * 0.55
    };
    let limit = detections.iter().any(|d| {
        same_row(d)
            && d.rect.x + d.rect.w <= rect.x + rect.w * 0.1
            && numeric::parse_numeric_reading(&d.text).is_some_and(|p| !p.has_unit_suffix)
    });
    let mos = detections
        .iter()
        .any(|d| same_row(d) && d.rect.x > rect.x + rect.w && d.text.trim() == MOS);
    limit
        && mos
        && detections.iter().any(|d| {
            d.confidence >= 0.9
                && near(d)
                && d.rect.y + d.rect.h * 0.5 < rect.y
                && numeric::parse_numeric_reading(&d.text).is_some()
        })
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
    let background = crate::pixel_ops::dominant(&patch);
    if crate::pixel_ops::px_sat(background) > 18 || crate::pixel_ops::luma(background) < 160 {
        return None;
    }
    let (sw, sh) = (patch.width() as usize, patch.height() as usize);
    let ink = |x: usize, y: usize| {
        let p = patch.get_pixel(x as u32, y as u32).0;
        crate::pixel_ops::px_sat(p) <= 18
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
    if canonical(text).is_none() || !target.valid() {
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

pub(super) fn framed_word(rgb: &RgbImage, seed: BoxN) -> Option<(BoxN, RgbImage, BoxN)> {
    let (frame, background) = source_frame(rgb, seed)?;
    let (w, h) = rgb.dimensions();
    let (left, top, right, bottom) = frame.to_pixel_rect(w, h);
    // The white first stem can begin six pixels from a 53px frame edge.
    // A height/8 inset clipped M into H before either recognizer saw it.
    let inset = (bottom - top).div_ceil(16).clamp(2, 6);
    if right <= left + inset * 2 || bottom <= top + inset * 2 {
        return None;
    }
    let mut body = BoxN {
        x: inset as f32 / (right - left) as f32,
        y: inset as f32 / (bottom - top) as f32,
        w: (right - left - inset * 2) as f32 / (right - left) as f32,
        h: (bottom - top - inset * 2) as f32 / (bottom - top) as f32,
    };
    let mut surface =
        image::imageops::crop_imm(rgb, left, top, right - left, bottom - top).to_image();
    // Recognition-only contrast on this already proved body. Peel the border
    // before component localization so it cannot be read as another letter.
    let (a, b, c, d) = body.to_pixel_rect(surface.width(), surface.height());
    let interior = image::imageops::crop_imm(&surface, a, b, c - a, d - b).to_image();
    let fill = crate::pixel_ops::dominant(&interior);
    let luminance = crate::pixel_ops::luma(fill) as f32;
    let inverted = luminance < f32::from(crate::pixel_ops::luma(background)) - 24.
        && interior.pixels().any(|p| {
            crate::pixel_ops::px_sat(p.0) <= 18
                && f32::from(crate::pixel_ops::luma(p.0)) > luminance + 32.
        });
    // Filled state plates do not necessarily have a bevel. Their white D/T
    // caps can touch the first inner pixel; the normal inset cut them into U/I.
    // Contrast inversion makes a dark outer rim light, so it need not be cut.
    let (a, b, c, d) = if inverted {
        body = BoxN {
            x: 1. / surface.width() as f32,
            y: 1. / surface.height() as f32,
            w: (surface.width() - 2) as f32 / surface.width() as f32,
            h: (surface.height() - 2) as f32 / surface.height() as f32,
        };
        body.to_pixel_rect(surface.width(), surface.height())
    } else {
        (a, b, c, d)
    };
    for (x, y, p) in surface.enumerate_pixels_mut() {
        let value = if x >= a && x < c && y >= b && y < d {
            // Preserve the antialiasing of white letters. A fixed sixfold
            // inversion merged the diagonal strokes of M into an apparent H.
            let gain = if inverted {
                -235. / (255. - luminance).max(32.)
            } else {
                6.
            };
            let delta = (crate::pixel_ops::luma(p.0) as f32 - luminance) * gain;
            (235. + delta).clamp(0., 255.) as u8
        } else {
            235
        };
        *p = image::Rgb([value; 3]);
    }
    if inverted {
        return Some((frame, surface, body));
    }
    let readout = crate::cv::readout::Readout::new(&surface, body, [235; 3], Some(bottom - top));
    let words = readout.word_boxes(surface.dimensions());
    let word = match words.as_slice() {
        [word] => *word,
        _ => {
            // Low-contrast strokes can be split or inadvertently discarded by
            // connected-component selection. Re-read the *closed* field only.
            // This crop schedules inference, not a positive recognition.
            let span = (b..d)
                .filter(|&y| {
                    (a..c).filter(|&x| surface.get_pixel(x, y)[0] < 140).count() * 10
                        >= (c - a) as usize
                })
                .count();
            if span * 2 < (d - b) as usize {
                return None;
            }
            body
        }
    };
    Some((frame, surface, word))
}

/// Locate bounded neutral frames near instrument tags even when their faint
/// letters were not detected. Geometry only schedules OCR; it never removes.
fn unread_frames(
    rgb: &RgbImage,
    detections: &[Detection],
    cancel: &AtomicBool,
) -> Result<Vec<BoxN>> {
    let (w, h) = rgb.dimensions();
    let canvas = crate::pixel_ops::dominant(rgb);
    let mut frames: Vec<BoxN> = Vec::new();
    let mut flood = crate::cv::components::FloodFill::default();
    let mut remaining = SEARCH_BUDGET;
    let mut searched = std::collections::HashSet::new();
    for tag in detections {
        check_cancel(cancel)?;
        if !(tag.confidence >= 0.9 && normalize_tag(&tag.text).is_some()) {
            continue;
        }
        let (a, b, c, d) = tag.rect.to_pixel_rect(w, h);
        let glyph = d - b;
        if !(8..=96).contains(&glyph) {
            continue;
        }
        let (x0, y0, x1, y1) = (
            a.saturating_sub(glyph * 4),
            b.saturating_sub(glyph * 2),
            (c + glyph * 4).min(w),
            (d + glyph * 6).min(h),
        );
        let (sw, sh) = ((x1 - x0) as usize, (y1 - y0) as usize);
        // The component size checks below depend on glyph height. Only
        // identical searches are redundant, even when tags share a name.
        let area = sw * sh;
        if area > MAX_SEARCH_AREA || !searched.insert((x0, y0, x1, y1, glyph)) {
            continue;
        }
        remaining = remaining
            .checked_sub(area)
            .context("Limite de área da revisão de inibições atingido")?;
        let ink = |x: usize, y: usize| {
            let p = rgb.get_pixel(x0 + x as u32, y0 + y as u32).0;
            crate::pixel_ops::px_sat(p) <= 18
                && p.iter().zip(canvas).any(|(a, b)| a.abs_diff(b) >= 18)
        };
        let mut seen = vec![false; sw * sh];
        for y in 0..sh {
            for x in 0..sw {
                if seen[y * sw + x] || !ink(x, y) {
                    continue;
                }
                let cc = flood.take((sw, sh), (x, y), &mut seen, 1, |xx, yy, _, _| ink(xx, yy));
                let (l, t, r, bot) = cc.bounds;
                let (bw, bh) = (r - l + 1, bot - t + 1);
                if l == 0
                    || t == 0
                    || r + 1 == sw
                    || bot + 1 == sh
                    || bw * 10 < bh * 18
                    || bw > bh * 4
                    || bh * 10 < glyph as usize * 6
                    || bh * 10 > glyph as usize * 24
                {
                    continue;
                }
                let frame = BoxN {
                    x: (x0 + l as u32) as f32 / w as f32,
                    y: (y0 + t as u32) as f32 / h as f32,
                    w: bw as f32 / w as f32,
                    h: bh as f32 / h as f32,
                };
                // Reuse the full four-side proof and reject ambiguous nested frames.
                if !context(frame, detections, (w, h))
                    || !source_frame(rgb, frame).is_some_and(|(found, _)| found.iou(frame) >= 0.95)
                    || frames.iter().any(|previous| previous.iou(frame) > 0.5)
                {
                    continue;
                }
                frames.push(frame);
                ensure!(
                    frames.len() <= CANDIDATE_LIMIT,
                    "Limite de quadros da revisão de inibições atingido"
                );
            }
        }
    }
    Ok(frames)
}

fn windows(rgb: &RgbImage, detections: &[Detection], cancel: &AtomicBool) -> Result<Vec<Window>> {
    let mut output: Vec<Window> = Vec::new();
    let seeds = detections
        .iter()
        .filter(|d| {
            d.engine != Engine::LineRecognition
                && d.confidence >= 0.85
                && (matches!(d.text.trim().to_ascii_uppercase().as_str(), "MSU" | "OTY")
                    || canonical(&d.text).is_some())
        })
        .map(|d| d.rect)
        .chain(unread_frames(rgb, detections, cancel)?);
    for seed in seeds {
        let Some((frame, _, _)) = framed_word(rgb, seed) else {
            continue;
        };
        if !context(frame, detections, rgb.dimensions())
            || output
                .iter()
                .any(|previous| overlaps(previous.frame, frame))
        {
            continue;
        }
        output.push(Window { frame });
        ensure!(
            output.len() <= CANDIDATE_LIMIT,
            "Limite da revisão de inibições atingido"
        );
    }
    Ok(output)
}

fn agrees(line: &Detection, proof: &Detection) -> bool {
    line.engine == Engine::LineRecognition
        && proof.engine == Engine::Paddle
        && line.confidence >= 0.9
        && proof.confidence >= 0.9
        && canonical(&line.text).is_some()
        && canonical(&line.text) == canonical(&proof.text)
}

pub(super) fn recover(
    models: &Path,
    rgb: &RgbImage,
    detections: &[Detection],
    cancel: &AtomicBool,
) -> Result<Vec<Detection>> {
    check_cancel(cancel)?;
    let windows = windows(rgb, detections, cancel)?;
    if windows.is_empty() {
        return Ok(vec![]);
    }
    let mut out = Vec::new();
    // Keep the original resident-patch/atlas limit even when a screen has many
    // faint badges. Descriptor discovery does not allocate recognition images.
    for batch in windows.chunks(LIMIT) {
        check_cancel(cancel)?;
        let patches: Vec<_> = batch
            .iter()
            .filter_map(|window| {
                let (_, surface, word) = framed_word(rgb, window.frame)?;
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
                Some((window.frame, patch, content))
            })
            .collect();
        if patches.is_empty() {
            continue;
        }
        let width = patches.iter().map(|(_, p, _)| p.width()).max().unwrap_or(1);
        let height: u32 = patches.iter().map(|(_, p, _)| p.height()).sum();
        let mut atlas = RgbImage::from_pixel(width, height, image::Rgb([235; 3]));
        let mut locations = Vec::new();
        let mut y = 0;
        for (_, patch, content) in &patches {
            image::imageops::replace(&mut atlas, patch, 0, i64::from(y));
            let frame = BoxN {
                x: 0.,
                y: y as f32 / height as f32,
                w: patch.width() as f32 / width as f32,
                h: patch.height() as f32 / height as f32,
            };
            locations.push((frame, content.global(frame)));
            y += patch.height();
        }
        let rectangles: Vec<_> = locations.iter().map(|(_, content)| *content).collect();
        let lines = paddle::lines_cancellable(models, &atlas, &rectangles, cancel)?;
        #[cfg(test)]
        if std::env::var_os("HMI_DEBUG_FIELD_MODES").is_some() {
            for line in &lines {
                eprintln!("CANVAS OVERRIDE LINE {line:?}");
            }
        }
        for ((frame, patch, content), (location, _)) in patches.iter().zip(locations) {
            check_cancel(cancel)?;
            let initial_line = lines.iter().find(|line| {
                location.contains_center(line.rect)
                    && line.confidence >= 0.9
                    && canonical(&line.text).is_some()
            });
            let _timing = timing::stage("canvas_override_recovery");
            let mut proofs = paddle::page(models, patch, &[], cancel)?;
            // A faint stroke sometimes disappears at 3x. Only retry a closed
            // badge that the line reader identified, never a competing word.
            if let Some(line) = initial_line.filter(|line| {
                proofs
                    .iter()
                    .all(|p| p.confidence < 0.9 || !content.contains_center(p.rect))
                    && is_suo(line.text.trim())
            }) {
                let reduced = image::imageops::resize(
                    patch,
                    patch.width() / 2,
                    patch.height() / 2,
                    image::imageops::FilterType::Triangle,
                );
                let mut retry = paddle::page(models, &reduced, &[], cancel)?;
                retry.retain(|p| agrees(line, p));
                proofs.extend(retry);
            }
            for mut proof in proofs {
                #[cfg(test)]
                if std::env::var_os("HMI_DEBUG_FIELD_MODES").is_some() {
                    eprintln!("CANVAS OVERRIDE PAGE {proof:?}");
                }
                if proof.confidence < 0.9
                    || canonical(&proof.text).is_none()
                    || !content.contains_center(proof.rect)
                {
                    continue;
                }
                let mut line = if let Some(line) = initial_line.filter(|line| agrees(line, &proof))
                {
                    line.clone()
                } else {
                    // A filled plaque can have excess body/bevel padding.
                    // Its detector-proved word supplies a second, tighter
                    // line crop; both recognizers must still agree exactly.
                    let retries = paddle::lines_cancellable(models, patch, &[proof.rect], cancel)?;
                    let Some(line) = retries.into_iter().find(|line| agrees(line, &proof)) else {
                        continue;
                    };
                    line
                };
                line.text = canonical(&line.text).expect("canonical override");
                line.rect = *frame;
                line.char_boxes.clear();
                proof.text = line.text.clone();
                proof.rect = *frame;
                proof.char_boxes.clear();
                out.extend([proof, line]);
                break;
            }
        }
    }
    Ok(out)
}

pub(super) fn apply(regions: &mut Vec<Region>, detections: &[Detection], rgb: &RgbImage) {
    let mut verified: Vec<Region> = Vec::new();
    for line in detections.iter().filter(|d| {
        d.engine == Engine::LineRecognition && d.confidence >= 0.9 && canonical(&d.text).is_some()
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
        let text = canonical(&line.text).expect("canonical override");
        verified.push(Region {
            remove: matches!(text.as_str(), "SBY" | "DTY"),
            text,
            rect: frame,
            kind: Kind::Status,
            manual: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(line.confidence),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        });
    }
    regions.retain(|region| {
        region.manual
            || !verified.iter().any(|status| {
                matches!(region.kind, Kind::Label | Kind::Status | Kind::Value)
                    && status.rect.contains_center(region.rect)
                    && region.rect.w <= status.rect.w * 1.1
                    && region.rect.h <= status.rect.h * 1.1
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
    fn small_searches_still_find_a_badge_beyond_the_first_128_instruments() {
        let (rgb, mut detections) = fixture();
        detections.remove(0); // No badge word in the first OCR pass.
        let cancel = AtomicBool::new(false);
        let expected = unread_frames(&rgb, &detections, &cancel).unwrap();
        assert_eq!(expected.len(), 1);
        let mut crowded: Vec<_> = (410..538)
            .map(|x| {
                let mut tag = detections[0].clone();
                tag.rect.x = x as f32 / 640.;
                tag
            })
            .collect();
        // These search windows are all to the right of the badge.
        assert!(unread_frames(&rgb, &crowded, &cancel).unwrap().is_empty());
        crowded.extend(detections);
        assert_eq!(unread_frames(&rgb, &crowded, &cancel).unwrap(), expected);
    }

    #[test]
    fn duplicate_windows_do_not_spend_search_budget_and_cancel_stops_discovery() {
        let (rgb, mut detections) = fixture();
        detections.remove(0);
        let cancel = AtomicBool::new(false);
        let expected = unread_frames(&rgb, &detections, &cancel).unwrap();
        detections.extend(vec![detections[0].clone(); 1000]);
        assert_eq!(unread_frames(&rgb, &detections, &cancel).unwrap(), expected);
        cancel.store(true, Ordering::Relaxed);
        assert!(unread_frames(&rgb, &detections, &cancel).is_err());
    }

    #[test]
    fn white_override_keeps_the_first_stem_next_to_a_narrow_source_bevel() {
        let (mut rgb, mut detections) = fixture();
        detections.remove(0);
        for y in 100..154 {
            for x in 150..280 {
                let edge = !(154..276).contains(&x) || !(104..150).contains(&y);
                rgb.put_pixel(x, y, image::Rgb([if edge { 150 } else { 128 }; 3]));
            }
        }
        for y in 113..143 {
            for x in 156..160 {
                rgb.put_pixel(x, y, image::Rgb([255; 3]));
            }
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(
            &mut rgb,
            image::Rgb([255; 3]),
            162,
            110,
            28.,
            &font,
            "MOS",
        );
        let agenda = windows(&rgb, &detections, &AtomicBool::new(false)).unwrap();
        assert_eq!(agenda.len(), 1);
        let (_, surface, word) = framed_word(&rgb, agenda[0].frame).unwrap();
        let (a, b, c, d) = word.to_pixel_rect(surface.width(), surface.height());
        assert!(a <= 6 && b <= 13 && c > 10 && d > 40);
        assert!(
            surface.get_pixel(6, 25)[0] < 80,
            "The first white stem must reach recognition intact"
        );
    }

    #[test]
    fn override_agenda_requires_a_closed_source_frame_and_instrument_context() {
        let (mut rgb, detections) = fixture();
        let agenda = windows(&rgb, &detections, &AtomicBool::new(false)).unwrap();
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
        assert!(windows(&rgb, &detections[..1], &AtomicBool::new(false))
            .unwrap()
            .is_empty());
        let no_tag: Vec<_> = detections
            .iter()
            .filter(|d| d.text != "PI-1001")
            .cloned()
            .collect();
        assert!(windows(&rgb, &no_tag, &AtomicBool::new(false))
            .unwrap()
            .is_empty());
        for y in 100..154 {
            for x in 150..154 {
                rgb.put_pixel(x, y, image::Rgb([192; 3]));
            }
        }
        assert!(
            windows(&rgb, &detections, &AtomicBool::new(false))
                .unwrap()
                .is_empty(),
            "A loose line is not a closed badge"
        );
    }

    #[test]
    fn a_compact_override_row_without_tag_needs_all_its_neighbors() {
        let line = |text: &str, x: f32, y: f32, w: f32| Detection {
            text: text.into(),
            rect: BoxN {
                x: x / 600.,
                y: y / 300.,
                w: w / 600.,
                h: 33. / 300.,
            },
            char_boxes: vec![],
            confidence: 0.99,
            engine: Engine::Paddle,
        };
        let frame = BoxN {
            x: 150. / 600.,
            y: 150. / 300.,
            w: 112. / 600.,
            h: 48. / 300.,
        };
        let evidence = [
            line("6.4", 85., 156., 50.),
            line("0.0", 195., 95., 55.),
            line("Barg", 265., 95., 75.),
            line("00:30", 290., 156., 80.),
            line("MOS", 405., 156., 70.),
        ];
        assert!(context(frame, &evidence, (600, 300)));
        for i in 0..evidence.len() {
            let mut short = evidence.to_vec();
            short.remove(i);
            assert!(!context(frame, &short, (600, 300)));
        }
    }
    #[test]
    fn msu_never_becomes_a_global_spelling_replacement() {
        let (rgb, mut detections) = fixture();
        detections[0].text = "MSU CONTROL".into();
        // The source frame may still schedule a retry; a prose spelling is
        // never canonical proof and cannot authorize any removal by itself.
        assert!(canonical(&detections[0].text).is_none());
        assert_eq!(classify("MSU"), Kind::Label);
        let mut regions = Vec::new();
        apply(&mut regions, &detections, &rgb);
        assert!(regions.is_empty());
    }

    #[test]
    fn unread_faint_and_filled_override_frames_only_schedule_independent_recognition() {
        for (text, fill, ink) in [
            ("MOS", 192, 166),
            ("MOS", 128, 255),
            ("MSUO", 192, 166),
            ("ASUO", 128, 255),
            ("DTY", 128, 255),
            ("SBY", 192, 166),
        ] {
            let (mut rgb, mut detections) = fixture();
            detections.remove(0); // The page detector did not find the badge letters.
            for y in 100..154 {
                for x in 150..280 {
                    let rim = !(154..276).contains(&x) || !(104..150).contains(&y);
                    rgb.put_pixel(x, y, image::Rgb([if rim { 150 } else { fill }; 3]));
                }
            }
            let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
                "../../runtime/models/NotoSans-Regular.ttf"
            ))
            .unwrap();
            imageproc::drawing::draw_text_mut(
                &mut rgb,
                image::Rgb([ink; 3]),
                162,
                110,
                28.,
                &font,
                text,
            );
            let agenda = windows(&rgb, &detections, &AtomicBool::new(false)).unwrap();
            assert_eq!(agenda.len(), 1, "Missed {text} on {fill}");
            let frame = agenda[0].frame;
            let (_, surface, _) = framed_word(&rgb, frame).unwrap();
            assert!(
                surface.pixels().any(|p| crate::pixel_ops::luma(p.0) < 80),
                "Recognition lost low-contrast or white letters"
            );
            let mut regions = vec![Region {
                uid: crate::model::new_region_id(),
                kind: Kind::Value,
                text: "5".into(),
                rect: BoxN {
                    x: 200. / 640.,
                    y: 110. / 320.,
                    w: 10. / 640.,
                    h: 25. / 320.,
                },
                manual: false,
                remove: false,
                numeric_only: true,
                number_bbox: None,
                confidence: Some(0.49),
                independently_confirmed: false,
                removal_requested: false,
                review_choice: None,
            }];
            apply(&mut regions, &detections, &rgb);
            assert_eq!(regions.len(), 1, "Geometry alone cannot remove a region");
            let proof = Detection {
                text: text.into(),
                rect: frame,
                char_boxes: vec![],
                confidence: 0.99,
                engine: Engine::Paddle,
            };
            let line = Detection {
                engine: Engine::LineRecognition,
                ..proof.clone()
            };
            detections.extend([proof, line]);
            apply(&mut regions, &detections, &rgb);
            assert_eq!(regions.len(), 1);
            assert_eq!(regions[0].text, text);
            assert!(regions[0].independently_confirmed);
            assert_eq!(regions[0].remove, matches!(text, "SBY" | "DTY"));
            assert!(!regions[0].removal_requested);
            assert!(canvas_override_frame(&rgb, regions[0].rect, text).is_some());
            let mut no_context = detections.clone();
            no_context.retain(|d| normalize_tag(&d.text).is_none());
            assert!(windows(&rgb, &no_context, &AtomicBool::new(false))
                .unwrap()
                .is_empty());
        }
        for protected in ["LL", "HH", "Barg", "MOS CONTROL"] {
            assert!(canonical(protected).is_none());
        }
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
        let frame = windows(&rgb, &detections, &AtomicBool::new(false)).unwrap()[0].frame;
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
        assert!(!status.remove && status.independently_confirmed);
        assert_eq!(status.review_choice, Some(crate::model::ReviewChoice::Keep));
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
            windows(&rgb, &detections, &AtomicBool::new(false))
                .unwrap()
                .len()
        );
        if std::env::var_os("HMI_DEBUG_FIELD_MODES").is_some() {
            let out = directory.join("ocr-patches");
            std::fs::create_dir_all(&out).unwrap();
            for (i, window) in windows(&rgb, &detections, &AtomicBool::new(false))
                .unwrap()
                .iter()
                .enumerate()
            {
                let (_, surface, word) = framed_word(&rgb, window.frame).unwrap();
                surface.save(out.join(format!("{i}-surface.png"))).unwrap();
                let (a, b, c, d) = word.to_pixel_rect(surface.width(), surface.height());
                image::imageops::crop_imm(&surface, a, b, c - a, d - b)
                    .to_image()
                    .save(out.join(format!("{i}-word.png")))
                    .unwrap();
                eprintln!("FRAME {i}: {:?} word {word:?}", window.frame);
            }
        }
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
        let expected = directory.join("expected-words.json");
        let expected: Vec<String> = if expected.is_file() {
            serde_json::from_slice(&std::fs::read(expected).unwrap()).unwrap()
        } else {
            vec!["MSUO".into()]
        };
        for word in &expected {
            for engine in [Engine::Paddle, Engine::LineRecognition] {
                assert!(
                    proofs.iter().any(|d| d.engine == engine && d.text == *word),
                    "Missing independent {engine:?} proof for {word}"
                );
            }
        }
        let proof = proofs.iter().find(|d| d.text == expected[0]).unwrap();
        let (frame, background) = canvas_override_frame(&rgb, proof.rect, &proof.text).unwrap();
        assert!(frame.iou(proof.rect) >= 0.97);
        eprintln!("Verified source override frame: {frame:?}, background: {background:?}");
    }
}
