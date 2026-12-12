//! Controlled, CPU-only engine comparison on the same pixels and inference policy.
use anyhow::{Context, Result};
use oar_ocr::{
    core::config::OrtSessionConfig, domain::tasks::TextDetectionConfig, oarocr::OAROCRBuilder,
    processors::LimitType,
};
use rayon::prelude::*;
use serde::Serialize;
use std::{path::PathBuf, time::Instant};

#[derive(Clone, Serialize)]
struct Reading {
    text: String,
    confidence: f32,
    rect: [f32; 4],
}

fn main() -> Result<()> {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    anyhow::ensure!(
        arguments.len() == 7,
        "models runtime.dll det.onnx rec.onnx dict.txt input.png output.json"
    );
    let models = PathBuf::from(&arguments[0]);
    let runtime = PathBuf::from(&arguments[1]);
    let image = image::open(PathBuf::from(&arguments[5]))?.to_rgb8();
    let started = Instant::now();
    let environment = ort::init_from(runtime)?.build()?;
    let _ = oar_ocr::core::inference::set_ort_environment(environment);
    let threads = std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(1, 8));
    let engine = OAROCRBuilder::new(
        models.join(&arguments[2]),
        models.join(&arguments[3]),
        models.join(&arguments[4]),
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
    .ort_session(
        OrtSessionConfig::new()
            .with_intra_threads(threads)
            .with_inter_threads(1)
            .with_parallel_execution(false)
            .add_config_entry("session.intra_op.allow_spinning", "0")
            .add_config_entry("session.inter_op.allow_spinning", "0"),
    )
    .build()
    .context("OCR initialization failed")?;
    let initialization_ms = started.elapsed().as_secs_f64() * 1000.;
    let (width, height) = image.dimensions();
    let tiles: Vec<_> = if width <= 2048 && height <= 1024 {
        vec![(0, 0, width, height)]
    } else {
        [(0., 0.), (0.46, 0.), (0., 0.46), (0.46, 0.46)]
            .into_iter()
            .map(|(x, y)| {
                let x0 = (x * width as f32).floor() as u32;
                let y0 = (y * height as f32).floor() as u32;
                let x1 = ((x + 0.54) * width as f32).ceil().min(width as f32) as u32;
                let y1 = ((y + 0.54) * height as f32).ceil().min(height as f32) as u32;
                (x0, y0, x1 - x0, y1 - y0)
            })
            .collect()
    };
    let mut timings = Vec::new();
    let mut readings = Vec::new();
    for _ in 0..3 {
        let started = Instant::now();
        let predictions: Vec<Result<Vec<Reading>>> = tiles
            .par_iter()
            .map(|&(x, y, w, h)| {
                let tile = image::imageops::crop_imm(&image, x, y, w, h).to_image();
                let result = engine.predict(vec![tile])?;
                Ok(result
                    .into_iter()
                    .flat_map(|r| r.text_regions)
                    .filter_map(|r| {
                        let text = r.text?.trim().to_owned();
                        if text.is_empty() {
                            return None;
                        }
                        Some(Reading {
                            text,
                            confidence: r.confidence.unwrap_or(0.),
                            rect: [
                                (x as f32 + r.bounding_box.x_min()) / width as f32,
                                (y as f32 + r.bounding_box.y_min()) / height as f32,
                                (r.bounding_box.x_max() - r.bounding_box.x_min()) / width as f32,
                                (r.bounding_box.y_max() - r.bounding_box.y_min()) / height as f32,
                            ],
                        })
                    })
                    .collect())
            })
            .collect();
        readings.clear();
        for result in predictions {
            readings.extend(result?);
        }
        timings.push(started.elapsed().as_secs_f64() * 1000.);
    }
    let result = serde_json::json!({"policy":"CPU / identical native pixels / overlapping tiles / intra_threads / 3 runs", "threads":threads,"input_dimensions":[width,height],"tile_count":tiles.len(),"initialization_ms":initialization_ms,"inference_ms":timings,"readings":readings});
    std::fs::write(
        PathBuf::from(&arguments[6]),
        serde_json::to_vec_pretty(&result)?,
    )?;
    Ok(())
}
