//! A single multilingual Paddle backend: native tiles and batched line-only confirmation.
use super::*;
use oar_ocr::{
    core::{
        config::OrtSessionConfig,
        traits::{AdapterBuilder, OrtConfigurable},
    },
    domain::{
        adapters::{TextRecognitionAdapter, TextRecognitionAdapterBuilder},
        tasks::TextDetectionConfig,
    },
    models::recognition::crnn::{CtcDecoding, RecognitionPreprocessing},
    oarocr::{OAROCRBuilder, OAROCR},
    processors::LimitType,
};
use rayon::prelude::*;

pub(super) const ASSETS: [&str; 3] = [
    "pp-ocrv6_tiny_det.onnx",
    "pp-ocrv6_small_rec.onnx",
    "ppocrv6_dict.txt",
];
pub(super) const ENGINE_ID: &str = "PaddleOCR-PP-OCRv6-TinyDet-SmallRec/multilingual-50/PT-BR/v30";

struct Backend {
    pages: Vec<OAROCR>,
    lines: TextRecognitionAdapter,
    device: &'static str,
}

fn engine(models: &Path) -> Result<Arc<Backend>> {
    static CACHE: OnceLock<engine_cache::EngineCache<Backend>> = OnceLock::new();
    let key = engine_cache::ModelKey::read(models, &device::fingerprint_files(models))?;
    CACHE.get_or_init(Default::default).get(key, || {
        let _environment = shared_ort_environment(models)?;
        let configuration = if let Some(index) = device::accelerator(models) {
            OrtSessionConfig::new()
                .with_execution_providers(vec![
                    oar_ocr::core::config::OrtExecutionProvider::DirectML {
                        device_id: Some(index),
                    },
                    oar_ocr::core::config::OrtExecutionProvider::CPU,
                ])
                .with_memory_pattern(false)
        } else {
            OrtSessionConfig::new()
        };
        let device = if configuration
            .get_execution_providers()
            .iter()
            .any(|provider| {
                matches!(
                    provider,
                    oar_ocr::core::config::OrtExecutionProvider::DirectML { .. }
                )
            }) {
            "DirectML + CPU"
        } else {
            "CPU"
        };
        let build = |configuration: OrtSessionConfig, device| -> Result<Backend> {
            // OAR protects each ORT session internally. Independent CPU sessions
            // allow native tiles to infer concurrently without an outer mutex.
            let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
            let sessions = if device == "CPU" && cores >= 16 { 2 } else { 1 };
            let config = configuration
                .with_intra_threads((cores / (sessions * 2)).clamp(1, 8))
                .with_inter_threads(1)
                .with_parallel_execution(false)
                .add_config_entry("session.intra_op.allow_spinning", "0")
                .add_config_entry("session.inter_op.allow_spinning", "0");
            let mut pages = Vec::with_capacity(sessions);
            for _ in 0..sessions {
                pages.push(
                    OAROCRBuilder::new(
                        models.join(ASSETS[0]),
                        models.join(ASSETS[1]),
                        models.join(ASSETS[2]),
                    )
                    .return_word_box(true)
                    .region_batch_size(4)
                    .image_batch_size(1)
                    .text_detection_config(TextDetectionConfig {
                        limit_side_len: Some(2048),
                        limit_type: Some(LimitType::Max),
                        max_side_len: Some(2048),
                        ..Default::default()
                    })
                    .ort_session(config.clone())
                    .build()
                    .context("Falha ao inicializar PaddleOCR multilíngue")?,
                );
            }
            let dictionary = std::fs::read_to_string(models.join(ASSETS[2]))?
                .lines()
                .map(str::to_owned)
                .collect();
            let lines = TextRecognitionAdapterBuilder::new()
                .character_dict(dictionary)
                .return_word_box(true)
                .with_ort_config(config)
                .build(models.join(ASSETS[1]))
                .context("Falha ao inicializar reconhecimento de linhas")?;
            Ok(Backend {
                pages,
                lines,
                device,
            })
        };
        match build(configuration, device) {
            Ok(backend) => Ok(backend),
            Err(error) if device != "CPU" => {
                timing::warning(format!(
                    "DirectML indisponível para estes modelos; usando CPU: {error:#}"
                ));
                build(OrtSessionConfig::new(), "CPU")
            }
            Err(error) => Err(error),
        }
    })
}

pub(super) fn verify(models: &Path) -> Result<()> {
    let _ = engine(models)?;
    Ok(())
}

fn starts(length: u32) -> (u32, Vec<u32>) {
    if length <= 1024 {
        return (length, vec![0]);
    }
    let count = length.div_ceil(1792).max(2);
    // 15% overlap between neighboring tiles, independent of canvas size.
    // Prefer actual neighboring pixels to artificial padding at the detector stride.
    // Small, complete images still use native_tile's padding without any resizing.
    let tile = ((length as f64 / (count as f64 - (count - 1) as f64 * 0.15)).ceil() as u32)
        .div_ceil(32)
        .saturating_mul(32)
        .min(2048)
        .min(length);
    let starts = (0..count)
        .map(|index| ((length - tile) as f64 * index as f64 / (count - 1) as f64).round() as u32)
        .collect();
    (tile, starts)
}

fn inference_pool() -> Result<&'static rayon::ThreadPool> {
    static POOL: OnceLock<rayon::ThreadPool> = OnceLock::new();
    try_inference_pool(&POOL, || {
        rayon::ThreadPoolBuilder::new()
            .num_threads(std::thread::available_parallelism().map_or(1, |n| n.get().clamp(1, 4)))
            .build()
    })
}

fn try_inference_pool(
    pool: &OnceLock<rayon::ThreadPool>,
    build: impl FnOnce() -> Result<rayon::ThreadPool, rayon::ThreadPoolBuildError>,
) -> Result<&rayon::ThreadPool> {
    if let Some(existing) = pool.get() {
        return Ok(existing);
    }
    // Resource exhaustion can be transient. Only a successful pool is cached.
    static INITIALIZING: Mutex<()> = Mutex::new(());
    let _guard = INITIALIZING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(existing) = pool.get() {
        return Ok(existing);
    }
    let ready = build().context("Falha ao iniciar as threads de OCR")?;
    Ok(pool.get_or_init(|| ready))
}

fn native_tile(
    source: &RgbImage,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    background: [u8; 3],
) -> RgbImage {
    let tile = image::imageops::crop_imm(source, x, y, width, height).to_image();
    let padded = (width.div_ceil(32) * 32, height.div_ceil(32) * 32);
    if padded == (width, height) {
        return tile;
    }
    let mut output = RgbImage::from_pixel(padded.0, padded.1, image::Rgb(background));
    image::imageops::replace(&mut output, &tile, 0, 0);
    output
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Tile {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

/// Revisit only text near an internal tile boundary, with native pixels and
/// context on both sides. The second pass never resizes the complete page.
fn seam_window(tile: Tile, rect: BoxN, dimensions: (u32, u32)) -> Option<Tile> {
    let (w, h) = dimensions;
    let (x0, y0, x1, y1) = rect.to_pixel_rect(w, h);
    let margin = (y1 - y0).max(4);
    let near = (tile.x > 0 && x0 <= tile.x + margin)
        || (tile.y > 0 && y0 <= tile.y + margin)
        || (tile.x + tile.w < w && x1 + margin >= tile.x + tile.w)
        || (tile.y + tile.h < h && y1 + margin >= tile.y + tile.h);
    if !near {
        return None;
    }
    let width = ((x1 - x0) * 3 + margin * 4).clamp(512, 2048).min(w);
    let height = ((y1 - y0) * 4 + 64).clamp(128, 512).min(h);
    let x = ((x0 + x1) / 2).saturating_sub(width / 2).min(w - width);
    let y = ((y0 + y1) / 2).saturating_sub(height / 2).min(h - height);
    Some(Tile {
        x,
        y,
        w: width,
        h: height,
    })
}

pub(super) fn page(
    models: &Path,
    rgb: &RgbImage,
    native: &[PdfTextToken],
    cancel: &AtomicBool,
) -> Result<Vec<Detection>> {
    check_cancel(cancel)?;
    let _timing = timing::stage("paddle_native_tiles");
    let engine = engine(models)?;
    check_cancel(cancel)?;
    timing::device(engine.device);
    let background = crate::pixel_ops::dominant(rgb);
    // Detect on the untouched page. Native text may be invisible, clipped or
    // superimposed on a different raster word. Filling its box with the page
    // color could erase a reading or draw a false plate on a local surface.
    let raster = rgb;
    let (tw, xs) = starts(rgb.width());
    let (th, ys) = starts(rgb.height());
    let tiles: Vec<_> = ys
        .iter()
        .flat_map(|y| {
            xs.iter().map(move |x| Tile {
                x: *x,
                y: *y,
                w: tw,
                h: th,
            })
        })
        .collect();
    let pool = inference_pool()?;
    let infer = |tiles: &[Tile], recover: bool| -> Vec<Result<(Vec<Detection>, Vec<Tile>)>> {
        let progress = progress::Batch::new(
            if recover {
                "Blocos de texto"
            } else {
                "Junções entre blocos"
            },
            tiles.len(),
        );
        pool.install(|| {
            tiles
                .par_iter()
                .enumerate()
                .map(|(index, &tile_area)| {
                    let Tile { x, y, w: tw, h: th } = tile_area;
                    check_cancel(cancel)?;
                    let tile = native_tile(raster, x, y, tw, th, background);
                    let predictions = engine.pages[index % engine.pages.len()]
                        .predict(vec![tile])
                        .context("Falha na inferência PaddleOCR")?;
                    check_cancel(cancel)?;
                    progress.complete();
                    let mut detections = Vec::new();
                    let mut seams = Vec::new();
                    for region in predictions
                        .into_iter()
                        .flat_map(|prediction| prediction.text_regions)
                    {
                        let Some(raw) = region
                            .text
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        else {
                            continue;
                        };
                        let text = numeric::normalize_ocr_text(raw);
                        let rect = BoxN {
                            x: (x as f32 + region.bounding_box.x_min()) / rgb.width() as f32,
                            y: (y as f32 + region.bounding_box.y_min()) / rgb.height() as f32,
                            w: (region.bounding_box.x_max() - region.bounding_box.x_min())
                                / rgb.width() as f32,
                            h: (region.bounding_box.y_max() - region.bounding_box.y_min())
                                / rgb.height() as f32,
                        };
                        if !rect.valid() {
                            continue;
                        }
                        if recover {
                            if let Some(window) = seam_window(tile_area, rect, rgb.dimensions()) {
                                if !seams.contains(&window) {
                                    seams.push(window);
                                }
                            }
                        }
                        // Clipped fragments never enter the result; seam crops provide
                        // complete readings even when the text exceeds the overlap.
                        if (x > 0 && region.bounding_box.x_min() <= 2.)
                            || (y > 0 && region.bounding_box.y_min() <= 2.)
                            || (x + tw < rgb.width()
                                && region.bounding_box.x_max() >= tw as f32 - 2.)
                            || (y + th < rgb.height()
                                && region.bounding_box.y_max() >= th as f32 - 2.)
                        {
                            continue;
                        }
                        let char_boxes = if text != raw {
                            vec![]
                        } else {
                            region
                                .word_boxes
                                .as_ref()
                                .map(|boxes| {
                                    boxes
                                        .iter()
                                        .filter_map(|b| {
                                            let r = BoxN {
                                                x: (x as f32 + b.x_min()) / rgb.width() as f32,
                                                y: (y as f32 + b.y_min()) / rgb.height() as f32,
                                                w: (b.x_max() - b.x_min()) / rgb.width() as f32,
                                                h: (b.y_max() - b.y_min()) / rgb.height() as f32,
                                            };
                                            r.valid().then_some(r)
                                        })
                                        .collect()
                                })
                                .unwrap_or_default()
                        };
                        detections.push(Detection {
                            text,
                            rect,
                            char_boxes,
                            confidence: region.confidence.unwrap_or(0.).clamp(0., 1.),
                            engine: Engine::Paddle,
                        });
                    }
                    Ok((detections, seams))
                })
                .collect()
        })
    };
    let mut results = Vec::new();
    let mut seams: Vec<Tile> = Vec::new();
    for result in infer(&tiles, true) {
        let (detections, candidates) = result?;
        results.push(detections);
        for candidate in candidates {
            // Nearby hints on both sides of one seam share a single OCR crop.
            if !seams.iter().any(|other| {
                other.x <= candidate.x + 64
                    && candidate.x <= other.x + 64
                    && other.y <= candidate.y + 32
                    && candidate.y <= other.y + 32
                    && other.w >= candidate.w
                    && other.h >= candidate.h
            }) {
                seams.push(candidate);
            }
        }
    }
    for result in infer(&seams, false) {
        results.push(result?.0);
    }
    check_cancel(cancel)?;
    Ok(merge_tiles(results, native))
}

fn merge_tiles(results: Vec<Vec<Detection>>, native: &[PdfTextToken]) -> Vec<Detection> {
    use std::collections::HashMap;
    // PDFium returns individual words. Paddle may read the same words as a
    // single line, so an exact sequence must also refer to one physical row.
    let tokens: Vec<_> = native
        .iter()
        .map(|t| (numeric::normalize_ocr_text(t.text.trim()), t.rect))
        .collect();
    let mut words: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, (text, rect)) in tokens.iter().enumerate() {
        if rect.valid() && !text.is_empty() {
            words.entry(text).or_default().push(i);
        }
    }
    let duplicate = |d: &Detection| {
        if words
            .get(d.text.as_str())
            .is_some_and(|ids| ids.iter().any(|&i| same_occurrence(tokens[i].1, d.rect)))
        {
            return true;
        }
        if tokens.len() < 2 || !d.text.contains(char::is_whitespace) {
            return false;
        }
        let parts: Vec<_> = d.text.split_whitespace().take(25).collect();
        if !(2..=24).contains(&parts.len()) {
            return false;
        }
        words.get(parts[0]).is_some_and(|starts| {
            starts.iter().any(|&i| {
                let Some(row) = tokens.get(i..i + parts.len()) else {
                    return false;
                };
                if !row.iter().zip(&parts).all(|((word, rect), part)| {
                    word == part && rect.valid() && d.rect.contains_center(*rect)
                }) || !row.windows(2).all(|pair| {
                    let (a, b) = (pair[0].1, pair[1].1);
                    b.x >= a.x + a.w - a.w.min(b.w) * 0.1
                        && (a.y + a.h * 0.5 - b.y - b.h * 0.5).abs() < a.h.max(b.h) * 0.5
                }) {
                    return false;
                }
                let boxes: Vec<_> = row.iter().map(|(_, rect)| *rect).collect();
                union_boxes(&boxes).is_some_and(|bounds| same_occurrence(bounds, d.rect))
            })
        })
    };
    let mut output: Vec<Detection> = Vec::new();
    let mut candidates: HashMap<String, Vec<usize>> = HashMap::new();
    for detection in results.into_iter().flatten() {
        if duplicate(&detection) {
            continue;
        }
        let matching = candidates.entry(detection.text.clone()).or_default();
        if let Some(&i) = matching
            .iter()
            .find(|&&i| same_occurrence(output[i].rect, detection.rect))
        {
            let prior = &output[i];
            if detection.confidence > prior.confidence
                || (detection.confidence == prior.confidence
                    && detection.char_boxes.len() > prior.char_boxes.len())
            {
                output[i] = detection;
            }
        } else {
            matching.push(output.len());
            output.push(detection);
        }
    }
    output
}

pub(super) fn lines(models: &Path, rgb: &RgbImage, rectangles: &[BoxN]) -> Result<Vec<Detection>> {
    lines_cancellable(models, rgb, rectangles, &AtomicBool::new(false))
}
fn recognition_batches<T, U>(
    input: &[T],
    cancel: &AtomicBool,
    mut infer: impl FnMut(&[T]) -> Result<Vec<U>>,
) -> Result<Vec<U>> {
    let mut output = Vec::new();
    let progress = progress::Batch::new("Conferência de leituras", input.len().div_ceil(4));
    for chunk in input.chunks(4) {
        check_cancel(cancel)?;
        output.extend(infer(chunk)?);
        check_cancel(cancel)?;
        progress.complete();
    }
    Ok(output)
}
pub(super) fn lines_cancellable(
    models: &Path,
    rgb: &RgbImage,
    rectangles: &[BoxN],
    cancel: &AtomicBool,
) -> Result<Vec<Detection>> {
    check_cancel(cancel)?;
    let _timing = timing::stage("paddle_rec_only_batch");
    if rectangles.is_empty() {
        return Ok(vec![]);
    }
    let engine = engine(models)?;
    timing::device(engine.device);
    let mut crops = Vec::new();
    let mut locations = Vec::new();
    for rect in rectangles.iter().filter(|r| r.valid()) {
        check_cancel(cancel)?;
        let (x0, y0, x1, y1) = rect.to_pixel_rect(rgb.width(), rgb.height());
        crops.push(image::imageops::crop_imm(rgb, x0, y0, x1 - x0, y1 - y0).to_image());
        locations.push(BoxN {
            x: x0 as f32 / rgb.width() as f32,
            y: y0 as f32 / rgb.height() as f32,
            w: (x1 - x0) as f32 / rgb.width() as f32,
            h: (y1 - y0) as f32 / rgb.height() as f32,
        });
    }
    let readings = recognition_batches(&crops, cancel, |batch| {
        engine
            .lines
            .read_lines(
                batch,
                RecognitionPreprocessing::Standard,
                CtcDecoding::FrameSpans,
                4,
            )
            .context("Falha no lote de reconhecimento de linhas")
    })?;
    let mut output = Vec::new();
    for (reading, location) in readings.into_iter().zip(locations) {
        let text = numeric::normalize_ocr_text(reading.text.trim());
        if text.is_empty() {
            continue;
        }
        let char_boxes: Vec<_> = if text != reading.text.trim() {
            vec![]
        } else {
            reading
                .frames
                .unwrap_or_default()
                .iter()
                .filter_map(|frame| {
                    let box_ = BoxN {
                        x: location.x + frame.left as f32 * location.w,
                        y: location.y,
                        w: (frame.right - frame.left) as f32 * location.w,
                        h: location.h,
                    };
                    box_.valid().then_some(box_)
                })
                .collect()
        };
        let rect = union_boxes(&char_boxes).unwrap_or(location);
        output.push(Detection {
            text,
            rect,
            char_boxes,
            confidence: (reading.confidence as f32).clamp(0., 1.),
            engine: Engine::LineRecognition,
        });
    }
    Ok(output)
}

pub(super) fn missing_mode_boxes(rgb: &RgbImage, detections: &[Detection]) -> Vec<BoxN> {
    mode_boxes_filtered(rgb, detections, 32, |_| true)
}

/// Apply semantic/QA vetoes before counting a result. At most 33 accepted
/// boxes are retained, including the extra proof needed to report overflow.
pub(super) fn mode_boxes_filtered(
    rgb: &RgbImage,
    detections: &[Detection],
    limit: usize,
    mut accept: impl FnMut(BoxN) -> bool,
) -> Vec<BoxN> {
    let (w, h) = rgb.dimensions();
    let limit = limit.min(33);
    if limit == 0 {
        return Vec::new();
    }
    let mut boxes: Vec<BoxN> = Vec::new();
    for d in detections.iter().filter(|d| {
        d.confidence >= 0.85
            && (numeric::is_known_unit(&d.text)
                || numeric::parse_numeric_reading(&d.text).is_some_and(|p| p.has_unit_suffix))
    }) {
        let (x0, y0, x1, y1) = d.rect.to_pixel_rect(w, h);
        let glyph = (y1 - y0).max(4);
        if !(8..=128).contains(&glyph) {
            continue;
        }
        // The detector can include the mode square in its parent box while the
        // recognizer omits its white letter. Search both sides of that box end.
        let sx = x1.saturating_sub(glyph * 2).max(x0);
        let sy = y0.saturating_sub(glyph / 3);
        // field_anchor permits a quiet gap of six glyphs. Include the whole
        // square beyond that gap; a shorter search clips or misses a genuine
        // mode cell when the unit is placed far from the right field edge.
        let ex = (x1 + glyph * 8).min(w);
        let ey = (y1 + glyph / 3).min(h);
        let (sw, sh) = ((ex - sx) as usize, (ey - sy) as usize);
        if sw * sh > 262_144 {
            continue;
        }
        let gray = |x: usize, y: usize| {
            let p = rgb.get_pixel(sx + x as u32, sy + y as u32).0;
            crate::pixel_ops::px_sat(p) <= 18 && (75..=145).contains(&crate::pixel_ops::luma(p))
        };
        let mut visited = vec![false; sw * sh];
        let mut fill = crate::cv::components::FloodFill::default();
        for y in 0..sh {
            for x in 0..sw {
                if visited[y * sw + x] || !gray(x, y) {
                    continue;
                }
                let c = fill.take((sw, sh), (x, y), &mut visited, 1, |xx, yy, _, _| {
                    gray(xx, yy)
                });
                let (a, b, cx, cy) = c.bounds;
                let (bw, bh) = ((cx - a + 1) as u32, (cy - b + 1) as u32);
                if a == 0
                    || b == 0
                    || cx + 1 == sw
                    || cy + 1 == sh
                    || !(glyph / 2..=glyph * 2).contains(&bh)
                    || bw * 100 < bh * 55
                    || bw * 100 > bh * 160
                    || c.points.len() * 100 < (bw * bh) as usize * 35
                {
                    continue;
                }
                let rect = BoxN {
                    x: (sx + a as u32).saturating_sub(2) as f32 / w as f32,
                    y: (sy + b as u32).saturating_sub(2) as f32 / h as f32,
                    w: (bw + 4).min(w - (sx + a as u32).saturating_sub(2)) as f32 / w as f32,
                    h: (bh + 4).min(h - (sy + b as u32).saturating_sub(2)) as f32 / h as f32,
                };
                let outside = [
                    sx.saturating_add(a as u32).saturating_sub(4),
                    (sx + cx as u32 + 4).min(w - 1),
                ];
                let bright = outside.iter().any(|&xx| {
                    (sy + b as u32..=sy + cy as u32)
                        .filter(|&yy| crate::pixel_ops::luma(rgb.get_pixel(xx, yy).0) >= 200)
                        .count()
                        * 100
                        >= bh as usize * 70
                });
                if bright
                    && !boxes.iter().any(|b| b.iou(rect) > 0.5)
                    && !detections.iter().any(|d| {
                        d.confidence >= 0.85
                            && numeric::is_scada_mode_badge(&d.text)
                            && overlaps(d.rect, rect)
                    })
                {
                    if !accept(rect) {
                        continue;
                    }
                    boxes.push(rect);
                    if boxes.len() >= limit {
                        return boxes;
                    }
                }
            }
        }
    }
    boxes
}

pub(super) fn confirmations(
    models: &Path,
    rgb: &RgbImage,
    detections: &[Detection],
    pills: &[(usize, usize, usize, usize)],
    cancel: &AtomicBool,
) -> Result<Vec<Detection>> {
    let mut rectangles = Vec::new();
    for detection in detections {
        // Re-read the real number/unit span without asking OCR to interpret
        // the printed @ a second time. The prefix remains a separate label.
        let reading = super::setpoints::confirmation_rect(detection, rgb).unwrap_or(detection.rect);
        let digital_state = detection.confidence >= 0.85
            && digital_state_field(
                rgb,
                &detection.text,
                detection.rect,
                detections
                    .iter()
                    .filter(|d| d.confidence >= 0.9 && is_digital_state_tag(&d.text))
                    .map(|d| d.rect),
            )
            .is_some();
        if detection.engine != Engine::PdfNative
            && (numeric::parse_numeric_reading(&detection.text).is_some()
                || numeric::setpoint_reading(&detection.text).is_some()
                || super::recovery::position_reading(&detection.text).is_some()
                || digital_state)
            && detection.confidence >= 0.6
        {
            let narrow_digit = detection.text.len() == 1
                && detection.text.chars().all(|c| c.is_ascii_digit())
                && detection.rect.w * (rgb.width() as f32)
                    < detection.rect.h * rgb.height() as f32 * 0.35;
            let pad_x = reading.h * if narrow_digit { 0.6 } else { 0.15 } * rgb.height() as f32
                / rgb.width() as f32;
            let pad_y = reading.h * 0.15;
            let rect = BoxN {
                x: (reading.x - pad_x).max(0.),
                y: (reading.y - pad_y).max(0.),
                w: (reading.w + 2. * pad_x).min(1. - (reading.x - pad_x).max(0.)),
                h: (reading.h + 2. * pad_y).min(1. - (reading.y - pad_y).max(0.)),
            };
            if !rectangles.iter().any(|r: &BoxN| r.iou(rect) > 0.6) {
                rectangles.push(rect);
            }
        }
    }
    for &(x0, y0, x1, y1) in pills {
        let rect = BoxN {
            x: (x0 + 2) as f32 / rgb.width() as f32,
            y: (y0 + 2) as f32 / rgb.height() as f32,
            w: x1.saturating_sub(x0 + 4) as f32 / rgb.width() as f32,
            h: y1.saturating_sub(y0 + 4) as f32 / rgb.height() as f32,
        };
        if rect.valid()
            && !detections
                .iter()
                .any(|d| d.engine == Engine::PdfNative && rect.contains_center(d.rect))
            && !rectangles.iter().any(|r| r.iou(rect) > 0.8)
        {
            rectangles.push(rect);
        }
    }
    // This is a bounded recognition hint. The independent unread-cell audit
    // counts eligible cells after semantic vetoes and flags the 33rd.
    rectangles.extend(missing_mode_boxes(rgb, detections));
    let mut lines = lines_cancellable(models, rgb, &rectangles, cancel)?;
    lines.extend(super::side_readings::retry(
        models, rgb, detections, &lines, cancel,
    )?);
    // A detected gray cell is a search hint. Require a second localized
    // detector reading before a missed M/A can become an automatic removal.
    let candidates: Vec<_> = lines
        .iter()
        .filter(|d| {
            d.confidence >= 0.9
                && matches!(
                    d.text.trim().to_ascii_uppercase().as_str(),
                    "M" | "A" | "M*" | "A*"
                )
                && super::modes::field_anchor(rgb, d, detections)
                && !detections.iter().any(|p| {
                    p.engine != Engine::LineRecognition
                        && p.confidence >= 0.85
                        && overlaps(p.rect, d.rect)
                        && p.text.trim().eq_ignore_ascii_case(d.text.trim())
                })
        })
        .take(17)
        .cloned()
        .collect();
    ensure!(
        candidates.len() <= 16,
        "Limite da confirmação de modos atingido"
    );
    for candidate in candidates {
        check_cancel(cancel)?;
        let cell = crate::cv::mode_cell::gray_cell(rgb, candidate.rect).unwrap_or(candidate.rect);
        let (x0, y0, x1, y1) = cell.to_pixel_rect(rgb.width(), rgb.height());
        let pad = (y1 - y0).max(8);
        let (a, b, c, d) = (
            x0.saturating_sub(pad),
            y0.saturating_sub(pad),
            (x1 + pad).min(rgb.width()),
            (y1 + pad).min(rgb.height()),
        );
        let patch = image::imageops::crop_imm(rgb, a, b, c - a, d - b).to_image();
        let context = BoxN {
            x: a as f32 / rgb.width() as f32,
            y: b as f32 / rgb.height() as f32,
            w: (c - a) as f32 / rgb.width() as f32,
            h: (d - b) as f32 / rgb.height() as f32,
        };
        for mut proof in page(models, &patch, &[], cancel)? {
            if proof.confidence < 0.9
                || !proof
                    .text
                    .trim()
                    .eq_ignore_ascii_case(candidate.text.trim())
            {
                continue;
            }
            proof.rect = proof.rect.global(context);
            proof.char_boxes.clear();
            if overlaps(proof.rect, candidate.rect) {
                lines.push(proof);
                break;
            }
        }
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    #[test]
    fn inference_pool_reports_spawn_failure_and_can_retry() {
        let pool = OnceLock::new();
        let failed = try_inference_pool(&pool, || {
            rayon::ThreadPoolBuilder::new()
                .num_threads(1)
                .spawn_handler(|_| Err(std::io::Error::other("test failure")))
                .build()
        });
        assert!(failed.is_err());
        assert!(pool.get().is_none());
        let ready = try_inference_pool(&pool, || {
            rayon::ThreadPoolBuilder::new().num_threads(1).build()
        })
        .unwrap();
        assert_eq!(ready.current_num_threads(), 1);
    }

    #[test]
    fn native_pdf_words_replace_only_the_identical_raster_line() {
        use super::*;
        let word = |text: &str, x: f32, w: f32| PdfTextToken {
            text: text.into(),
            rect: BoxN {
                x,
                y: 0.33,
                w,
                h: 0.08,
            },
            chars: vec![],
        };
        let mut native = vec![
            word("PT-301A", 0.10, 0.18),
            word("12.5", 0.29, 0.08),
            word("barg", 0.39, 0.09),
        ];
        let line = |text: &str| Detection {
            text: text.into(),
            rect: BoxN {
                x: 0.09,
                y: 0.30,
                w: 0.4,
                h: 0.14,
            },
            char_boxes: vec![],
            confidence: 0.99,
            engine: Engine::Paddle,
        };
        let exact = "PT-301A 12.5 barg";
        let different = "PT-301A 12.8 barg";
        let merged = merge_tiles(vec![vec![line(exact), line(different)]], &native);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].text, different);
        native[2].rect.y += 0.1;
        assert_eq!(merge_tiles(vec![vec![line(exact)]], &native).len(), 1);
        native[2].rect.y = 0.33;
        native[1].rect.x = 0.11;
        assert_eq!(merge_tiles(vec![vec![line(exact)]], &native).len(), 1);
    }

    #[test]
    #[ignore = "Requires verified local OCR models and ONNX runtime"]
    fn native_pdf_box_cannot_hide_a_different_visible_raster_tag() {
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        let mut rgb = RgbImage::from_pixel(1000, 450, image::Rgb([192; 3]));
        imageproc::drawing::draw_text_mut(
            &mut rgb,
            image::Rgb([0; 3]),
            280,
            160,
            80.,
            &font,
            "FT-926",
        );
        let models = models_dir().unwrap();
        let cancel = AtomicBool::new(false);
        let raw = page(&models, &rgb, &[], &cancel).unwrap();
        let target = raw
            .iter()
            .find(|d| d.text == "FT-926")
            .expect("visible raster tag in control");
        let mut overlay = PdfTextToken {
            text: "PT-915".into(),
            rect: target.rect,
            chars: vec![],
        };
        let actual = page(&models, &rgb, std::slice::from_ref(&overlay), &cancel).unwrap();
        assert!(actual.iter().any(|r| r.text == "FT-926"), "{actual:?}");
        overlay.text = "FT-926".into();
        assert!(!page(&models, &rgb, &[overlay], &cancel)
            .unwrap()
            .iter()
            .any(|d| d.text == "FT-926"));
    }
    #[test]
    #[ignore = "Requires verified local PDFium and Paddle CPU assets"]
    fn hybrid_pdf_recovers_wide_and_small_tags_at_native_tile_seams() {
        use super::*;
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        for (name, size, center) in [
            ("wide-seam", 200., 1800u32),
            ("wide-control", 200., 600),
            ("small-seam", 36., 1952),
        ] {
            let mut raster = RgbImage::from_pixel(3600, 1000, image::Rgb([255; 3]));
            let (width, _) = imageproc::drawing::text_size(size, &font, "FT-926");
            let left = center - width / 2;
            imageproc::drawing::draw_text_mut(
                &mut raster,
                image::Rgb([0; 3]),
                left as i32,
                500,
                size,
                &font,
                "FT-926",
            );
            let content = b"q 432 0 0 120 0 0 cm /Im Do Q BT /F1 12 Tf 20 100 Td (PT-915) Tj ET";
            let objects = [
                b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
                b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
                b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 432 120] /Resources << /Font << /F1 4 0 R >> /XObject << /Im 6 0 R >> >> /Contents 5 0 R >>".to_vec(),
                b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
                [format!("<< /Length {} >>\nstream\n",content.len()).into_bytes(),content.to_vec(),b"\nendstream".to_vec()].concat(),
                [format!("<< /Type /XObject /Subtype /Image /Width 3600 /Height 1000 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length {} >>\nstream\n",raster.as_raw().len()).into_bytes(),raster.into_raw(),b"\nendstream".to_vec()].concat(),
            ];
            let mut pdf = b"%PDF-1.4\n".to_vec();
            let mut offsets = vec![0];
            for (i, obj) in objects.iter().enumerate() {
                offsets.push(pdf.len());
                pdf.extend(format!("{} 0 obj\n", i + 1).as_bytes());
                pdf.extend(obj);
                pdf.extend(b"\nendobj\n");
            }
            let xref = pdf.len();
            pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
            for offset in offsets.iter().skip(1) {
                pdf.extend(format!("{offset:010} 00000 n \n").as_bytes());
            }
            pdf.extend(
                format!(
                    "trailer << /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                    objects.len() + 1
                )
                .as_bytes(),
            );
            let path = std::env::temp_dir()
                .join(format!("hmi-hybrid-seam-{}-{name}.pdf", std::process::id()));
            std::fs::write(&path, pdf).unwrap();
            let source = crate::model::Source::Pdf {
                path: path.clone(),
                page: 0,
            };
            let image = ingest::load_native(&source).unwrap().to_rgb8();
            assert_eq!(image.dimensions(), (3600, 1000));
            let tokens = ingest::extract_pdf_text_tokens(&source, BoxN::default()).unwrap();
            let mut detections = page(
                &models_dir().unwrap(),
                &image,
                &tokens,
                &AtomicBool::new(false),
            )
            .unwrap();
            detections.extend(tokens.into_iter().map(|token| Detection {
                text: token.text,
                rect: token.rect,
                char_boxes: token.chars.into_iter().map(|(_, r)| r).collect(),
                confidence: 1.,
                engine: Engine::PdfNative,
            }));
            let regions = fuse_detections_with_verifier(detections, &image, &[]);
            for tag in ["PT-915", "FT-926"] {
                let found: Vec<_> = regions
                    .iter()
                    .filter(|r| {
                        r.kind == Kind::Tag && normalize_tag(&r.text).as_deref() == Some(tag)
                    })
                    .collect();
                assert_eq!(found.len(), 1, "{name}: {tag}; regions={regions:?}");
                if tag == "FT-926" {
                    assert!(
                        (found[0].rect.x + found[0].rect.w / 2. - center as f32 / 3600.).abs()
                            < 0.04
                    );
                }
            }
            ingest::release_thread_documents();
            std::fs::remove_file(path).unwrap();
        }
    }
    #[test]
    fn seam_recovery_contains_a_tag_wider_than_the_base_overlap() {
        let (tw, xs) = starts(3600);
        assert!(xs.len() > 1);
        let overlap = tw - xs[1];
        let left = xs[1].saturating_sub(80);
        let right = tw + 80;
        assert!(right - left > overlap);
        let clipped = BoxN {
            x: left as f32 / 3600.,
            y: 0.4,
            w: (tw - left - 1) as f32 / 3600.,
            h: 0.04,
        };
        let window = seam_window(
            Tile {
                x: 0,
                y: 0,
                w: tw,
                h: 1000,
            },
            clipped,
            (3600, 1000),
        )
        .unwrap();
        assert!(window.x < left && window.x + window.w > right);
        assert!(window.w <= 2048 && window.h < 1000);
        assert!(seam_window(
            Tile {
                x: 0,
                y: 0,
                w: tw,
                h: 1000
            },
            BoxN {
                x: 0.1,
                w: 0.04,
                ..clipped
            },
            (3600, 1000)
        )
        .is_none());
    }
    #[test]
    fn unrecognized_mode_square_schedules_ocr_but_a_thin_gray_line_does_not() {
        use super::*;
        let mut rgb = RgbImage::from_pixel(300, 120, image::Rgb([192; 3]));
        for y in 20..60 {
            for x in 20..190 {
                rgb.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        for y in 30..50 {
            for x in 150..170 {
                rgb.put_pixel(x, y, image::Rgb([128; 3]));
            }
        }
        let reading = Detection {
            text: "28Barg".into(),
            rect: BoxN {
                x: 100. / 300.,
                y: 30. / 120.,
                w: 45. / 300.,
                h: 20. / 120.,
            },
            char_boxes: vec![],
            confidence: 0.99,
            engine: Engine::Paddle,
        };
        let boxes = missing_mode_boxes(&rgb, std::slice::from_ref(&reading));
        assert_eq!(boxes.len(), 1);
        assert!(boxes[0].contains(160. / 300., 40. / 120.));
        let enclosing = Detection {
            rect: BoxN {
                w: 75. / 300.,
                ..reading.rect
            },
            ..reading.clone()
        };
        assert_eq!(
            missing_mode_boxes(&rgb, &[enclosing]).len(),
            1,
            "A mode visually inside the numeric parent must still be recognized"
        );
        let weak = Detection {
            text: "M".into(),
            rect: boxes[0],
            confidence: 0.2,
            ..reading.clone()
        };
        assert_eq!(missing_mode_boxes(&rgb, &[reading.clone(), weak]).len(), 1);
        let already_read = Detection {
            text: "M".into(),
            rect: boxes[0],
            ..reading.clone()
        };
        assert!(missing_mode_boxes(&rgb, &[reading.clone(), already_read]).is_empty());
        for y in 30..50 {
            for x in 150..170 {
                rgb.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        for y in 30..50 {
            rgb.put_pixel(150, y, image::Rgb([128; 3]));
        }
        assert!(missing_mode_boxes(&rgb, &[reading]).is_empty());
    }

    #[test]
    fn cancellation_between_recognition_batches_prevents_the_next_native_call() {
        use super::*;
        let cancel = AtomicBool::new(false);
        let mut calls = 0;
        let result = recognition_batches(&[1, 2, 3, 4, 5, 6, 7, 8], &cancel, |batch| {
            calls += 1;
            assert_eq!(batch.len(), 4);
            cancel.store(true, Ordering::Relaxed);
            Ok(batch.to_vec())
        });
        assert!(result.is_err());
        assert_eq!(calls, 1);
        assert!(lines_cancellable(
            Path::new("missing-models"),
            &RgbImage::new(32, 32),
            &[],
            &cancel
        )
        .is_err());
    }
    use super::*;
    #[test]
    fn detector_stride_padding_preserves_every_native_pixel() {
        let source = RgbImage::from_fn(127, 91, |x, y| {
            image::Rgb([x as u8, y as u8, (x + y) as u8])
        });
        let padded = native_tile(&source, 0, 0, 127, 91, [192; 3]);
        assert_eq!(padded.dimensions(), (128, 96));
        for (x, y, pixel) in source.enumerate_pixels() {
            assert_eq!(padded.get_pixel(x, y), pixel);
        }
        assert_eq!(padded.get_pixel(127, 95).0, [192; 3]);
    }
    #[test]
    fn native_tiles_cover_large_canvases_without_exceeding_model_limit() {
        for length in [64, 1024, 1973, 3590, 9000, 16000] {
            let (tile, starts) = starts(length);
            assert!(tile <= 2048 && starts[0] == 0 && starts.last().unwrap() + tile == length);
            if length > 1024 {
                assert_eq!(tile % 32, 0);
            }
            for pair in starts.windows(2) {
                assert!(pair[0] + tile >= pair[1]);
            }
        }
    }
}
