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
pub(super) const ENGINE_ID: &str = "PaddleOCR-PP-OCRv6-TinyDet-SmallRec/multilingual-50/PT-BR/v3";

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

fn inference_pool() -> &'static rayon::ThreadPool {
    static POOL: OnceLock<rayon::ThreadPool> = OnceLock::new();
    POOL.get_or_init(|| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(std::thread::available_parallelism().map_or(1, |n| n.get().clamp(1, 4)))
            .build()
            .expect("OCR inference pool")
    })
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
    let background = processing::dominant(rgb);
    let mut masked;
    let raster = if native.is_empty() {
        rgb
    } else {
        masked = rgb.clone();
        for token in native {
            if !token.rect.valid() {
                continue;
            }
            let (x0, y0, x1, y1) = token.rect.to_pixel_rect(rgb.width(), rgb.height());
            for y in y0..y1 {
                for x in x0..x1 {
                    masked.put_pixel(x, y, image::Rgb(background));
                }
            }
        }
        &masked
    };
    let (tw, xs) = starts(rgb.width());
    let (th, ys) = starts(rgb.height());
    let tiles: Vec<_> = ys
        .iter()
        .flat_map(|y| xs.iter().map(move |x| (*x, *y)))
        .collect();
    let results: Vec<Result<Vec<Detection>>> = inference_pool().install(|| {
        tiles
            .par_iter()
            .enumerate()
            .map(|(index, &(x, y))| {
                check_cancel(cancel)?;
                let tile = native_tile(raster, x, y, tw, th, background);
                let predictions = engine.pages[index % engine.pages.len()]
                    .predict(vec![tile])
                    .context("Falha na inferência PaddleOCR")?;
                check_cancel(cancel)?;
                let mut detections = Vec::new();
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
                    // Overlap supplies the complete reading from its neighboring tile.
                    if (x > 0 && region.bounding_box.x_min() <= 2.)
                        || (y > 0 && region.bounding_box.y_min() <= 2.)
                        || (x + tw < rgb.width() && region.bounding_box.x_max() >= tw as f32 - 2.)
                        || (y + th < rgb.height() && region.bounding_box.y_max() >= th as f32 - 2.)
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
                Ok(detections)
            })
            .collect()
    });
    let mut output: Vec<Detection> = Vec::new();
    for result in results {
        for detection in result? {
            if let Some(previous) = output
                .iter_mut()
                .find(|r| r.rect.iou(detection.rect) > 0.45 && r.text == detection.text)
            {
                if detection.confidence > previous.confidence {
                    *previous = detection;
                }
            } else {
                output.push(detection);
            }
        }
    }
    Ok(output)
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
    for chunk in input.chunks(4) {
        check_cancel(cancel)?;
        output.extend(infer(chunk)?);
        check_cancel(cancel)?;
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

fn missing_mode_boxes(rgb: &RgbImage, detections: &[Detection]) -> Vec<BoxN> {
    let (w, h) = rgb.dimensions();
    let mut boxes: Vec<BoxN> = Vec::new();
    for d in detections.iter().filter(|d| {
        d.confidence >= 0.85
            && numeric::parse_numeric_reading(&d.text).is_some_and(|p| p.has_unit_suffix)
    }) {
        let (x0, y0, x1, y1) = d.rect.to_pixel_rect(w, h);
        let glyph = (y1 - y0).max(4);
        // The detector can include the mode square in its parent box while the
        // recognizer omits its white letter. Search both sides of that box end.
        let sx = x1.saturating_sub(glyph * 2).max(x0);
        let sy = y0.saturating_sub(glyph / 3);
        let ex = (x1 + glyph * 2).min(w);
        let ey = (y1 + glyph / 3).min(h);
        let (sw, sh) = ((ex - sx) as usize, (ey - sy) as usize);
        let gray = |x: usize, y: usize| {
            let p = rgb.get_pixel(sx + x as u32, sy + y as u32).0;
            processing::px_sat(p) <= 18 && (75..=145).contains(&processing::luma(p))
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
                if !(glyph / 2..=glyph * 2).contains(&bh)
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
                        .filter(|&yy| processing::luma(rgb.get_pixel(xx, yy).0) >= 200)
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
                    boxes.push(rect);
                    if boxes.len() >= 32 {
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
        if detection.engine != Engine::PdfNative
            && (numeric::parse_numeric_reading(&detection.text).is_some()
                || super::recovery::position_reading(&detection.text).is_some())
            && detection.confidence >= 0.6
        {
            let narrow_digit = detection.text.len() == 1
                && detection.text.chars().all(|c| c.is_ascii_digit())
                && detection.rect.w * (rgb.width() as f32)
                    < detection.rect.h * rgb.height() as f32 * 0.35;
            let pad_x =
                detection.rect.h * if narrow_digit { 0.6 } else { 0.15 } * rgb.height() as f32
                    / rgb.width() as f32;
            let pad_y = detection.rect.h * 0.15;
            let rect = BoxN {
                x: (detection.rect.x - pad_x).max(0.),
                y: (detection.rect.y - pad_y).max(0.),
                w: (detection.rect.w + 2. * pad_x).min(1. - (detection.rect.x - pad_x).max(0.)),
                h: (detection.rect.h + 2. * pad_y).min(1. - (detection.rect.y - pad_y).max(0.)),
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
    rectangles.extend(missing_mode_boxes(rgb, detections));
    lines_cancellable(models, rgb, &rectangles, cancel)
}

#[cfg(test)]
mod tests {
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
