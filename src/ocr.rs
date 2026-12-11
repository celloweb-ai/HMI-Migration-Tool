use crate::{
    ingest::{self, PdfTextToken},
    model::{BoxN, Kind, Page, Region},
    numeric::{self, ParsedNumeric},
    processing,
};
use anyhow::{bail, Context, Result};
use image::{DynamicImage, RgbImage};
use regex::Regex;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};

mod engine_cache;
mod recognition_cache;
mod timing;
pub(crate) use timing::last_report as last_timing_report;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Engine {
    Paddle,
    Ocrs,
    PdfNative,
    WindowsFallback,
}

#[derive(Clone, Debug)]
struct Detection {
    text: String,
    rect: BoxN,
    char_boxes: Vec<BoxN>,
    confidence: f32,
    engine: Engine,
}

fn tag_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b[A-Z0-9]{1,7}[-_][A-Z0-9]{1,7}(?:[-_][A-Z0-9]+)?(?:[./][A-Z0-9]+)?\b")
            .unwrap()
    })
}

pub fn normalize_tag(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.contains(" - ") || trimmed.contains(" – ") || trimmed.contains(" — ") {
        // Avoid joining separated prose phrases like "STAGE 1 - PUMP A" into "STAGE1-PUMPA".
        let normalized_only = trimmed.replace(['–', '—', '−'], "-");
        if numeric::parse_numeric_reading(&normalized_only).is_some() {
            return None;
        }
        return tag_re().find_iter(&normalized_only).find_map(|m| {
            let cand = m.as_str().to_uppercase().replace('_', "-");
            (cand.chars().any(|c| c.is_ascii_alphabetic())
                && cand.chars().any(|c| c.is_ascii_digit()))
            .then_some(cand)
        });
    }
    let t = trimmed.replace(['–', '—', '−'], "-").replace(' ', "");
    if numeric::parse_numeric_reading(&t).is_some() {
        return None;
    }
    tag_re().find_iter(&t).find_map(|m| {
        let cand = m.as_str().to_uppercase().replace('_', "-");
        // Exclude pure numeric ranges like `1042-17` or dates: require at least 1 letter and 1 digit.
        if cand.chars().any(|c| c.is_ascii_alphabetic()) && cand.chars().any(|c| c.is_ascii_digit())
        {
            Some(cand)
        } else {
            None
        }
    })
}

pub(crate) fn classify(s: &str) -> Kind {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return Kind::Label;
    }
    let clean = trimmed
        .trim_matches(|c: char| matches!(c, ';' | ','))
        .trim();
    let unparen = clean
        .strip_prefix('(')
        .and_then(|inner| inner.strip_suffix(')'))
        .map(str::trim)
        .unwrap_or(clean);
    if unparen.is_empty() {
        return Kind::Label;
    }
    if let Some(kind) = crate::safety::semantic_kind(unparen) {
        return kind;
    }
    if numeric::parse_numeric_reading(unparen).is_some() {
        return Kind::Value;
    }
    if numeric::is_dynamic_status_text(unparen) {
        return Kind::Status;
    }
    if normalize_tag(unparen).is_some() {
        return Kind::Tag;
    }
    if numeric::is_operational_state(unparen) {
        return Kind::Label;
    }
    if numeric::is_known_unit(clean) || numeric::is_known_unit(unparen) {
        return Kind::Unit;
    }
    Kind::Label
}

pub fn models_dir() -> Option<PathBuf> {
    model_directories().into_iter().find(|d| {
        d.join("onnxruntime.dll").is_file()
            && d.join("pp-ocrv5_mobile_det.onnx").is_file()
            && d.join("en_pp-ocrv5_mobile_rec.onnx").is_file()
            && d.join("ppocrv5_en_dict.txt").is_file()
            && d.join("ocrs-detection.rten").is_file()
            && d.join("ocrs-recognition.rten").is_file()
    })
}

fn model_directories() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("models"));
        }
    }
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("runtime/models"));
    candidates
}

pub fn hmi_seg_model_path() -> Option<PathBuf> {
    model_directories()
        .into_iter()
        .map(|dir| dir.join("hmi_canvas_seg.onnx"))
        .find(|path| path.is_file())
}

pub fn verify_runtime() -> Result<()> {
    let models = models_dir().context("Modelos OCR ausentes; execute tools/fetch_assets.py")?;
    let _ = paddle_engine(&models)?;
    let _ = ocrs_engine(&models)?;
    Ok(())
}

pub fn shared_ort_environment(models: &Path) -> Result<ort::environment::Environment> {
    static ENV: OnceLock<ort::environment::Environment> = OnceLock::new();
    static INITIALIZING: Mutex<()> = Mutex::new(());
    if let Some(env) = ENV.get() {
        return Ok(env.clone());
    }
    let _initializing = INITIALIZING
        .lock()
        .map_err(|_| anyhow::anyhow!("Inicialização ONNX Runtime interrompida"))?;
    if let Some(env) = ENV.get() {
        return Ok(env.clone());
    }
    let dll = models.join("onnxruntime.dll");
    let env = ort::init_from(&dll)
        .map_err(|e| anyhow::anyhow!("Falha ao carregar ONNX Runtime {}: {e}", dll.display()))?
        .build()
        .map_err(|e| anyhow::anyhow!("Falha ao inicializar ambiente ONNX Runtime: {e}"))?;
    let _ = oar_ocr::core::inference::set_ort_environment(env.clone());
    let _ = ENV.set(env.clone());
    Ok(env)
}

fn paddle_engine(models: &Path) -> Result<Arc<Mutex<oar_ocr::oarocr::OAROCR>>> {
    static ENGINE: OnceLock<engine_cache::EngineCache<Mutex<oar_ocr::oarocr::OAROCR>>> =
        OnceLock::new();
    let key = engine_cache::ModelKey::read(
        models,
        &[
            "pp-ocrv5_mobile_det.onnx",
            "en_pp-ocrv5_mobile_rec.onnx",
            "ppocrv5_en_dict.txt",
        ],
    )?;
    ENGINE.get_or_init(Default::default).get(key, || {
        let _env = shared_ort_environment(models)?;

        let ocr = oar_ocr::oarocr::OAROCRBuilder::new(
            models.join("pp-ocrv5_mobile_det.onnx"),
            models.join("en_pp-ocrv5_mobile_rec.onnx"),
            models.join("ppocrv5_en_dict.txt"),
        )
        .return_word_box(true)
        // These mobile models process many tiny value patches. Large default thread
        // pools spend more time synchronizing and spinning than doing useful work,
        // and contend with OCRS. Keep inference bounded while the UI stays responsive.
        .ort_session(
            oar_ocr::core::config::OrtSessionConfig::new()
                .with_intra_threads(
                    std::thread::available_parallelism().map_or(1, |n| n.get().min(2)),
                )
                .with_inter_threads(1)
                .with_parallel_execution(false)
                .add_config_entry("session.intra_op.allow_spinning", "0")
                .add_config_entry("session.inter_op.allow_spinning", "0"),
        )
        .build()
        .map_err(|e| anyhow::anyhow!("Falha ao inicializar Paddle PP-OCRv5: {e}"))?;
        Ok(Mutex::new(ocr))
    })
}

fn ocrs_engine(models: &Path) -> Result<Arc<ocrs::OcrEngine>> {
    static ENGINE: OnceLock<engine_cache::EngineCache<ocrs::OcrEngine>> = OnceLock::new();
    let key =
        engine_cache::ModelKey::read(models, &["ocrs-detection.rten", "ocrs-recognition.rten"])?;
    ENGINE.get_or_init(Default::default).get(key, || {
        let det_path = models.join("ocrs-detection.rten");
        let rec_path = models.join("ocrs-recognition.rten");
        let det = rten::Model::load_file(&det_path)
            .map_err(|e| anyhow::anyhow!("Falha ao carregar {}: {e}", det_path.display()))?;
        let rec = rten::Model::load_file(&rec_path)
            .map_err(|e| anyhow::anyhow!("Falha ao carregar {}: {e}", rec_path.display()))?;
        let engine = ocrs::OcrEngine::new(ocrs::OcrEngineParams {
            detection_model: Some(det),
            recognition_model: Some(rec),
            ..Default::default()
        })
        .map_err(|e| anyhow::anyhow!("Falha ao inicializar OCRS: {e}"))?;
        Ok(engine)
    })
}

fn run_paddle_single(models: &Path, rgb: &RgbImage) -> Result<Vec<Detection>> {
    let _timing = timing::stage("paddle_inference");
    let engine = paddle_engine(models)?;
    let (w, h) = (rgb.width().max(1) as f32, rgb.height().max(1) as f32);
    let results = {
        let guard = engine
            .lock()
            .map_err(|_| anyhow::anyhow!("Paddle OCR mutex poisoned"))?;
        guard
            .predict(vec![rgb.clone()])
            .map_err(|e| anyhow::anyhow!("Falha na inferência Paddle PP-OCRv5: {e}"))?
    };

    let mut out = Vec::new();
    let Some(res) = results.into_iter().next() else {
        return Ok(out);
    };

    for tr in res.text_regions {
        let Some(text) = tr.text.as_deref().map(str::trim).filter(|t| !t.is_empty()) else {
            continue;
        };
        let x0 = (tr.bounding_box.x_min() / w).clamp(0., 1.);
        let y0 = (tr.bounding_box.y_min() / h).clamp(0., 1.);
        let x1 = (tr.bounding_box.x_max() / w).clamp(0., 1.);
        let y1 = (tr.bounding_box.y_max() / h).clamp(0., 1.);
        let rect = BoxN {
            x: x0,
            y: y0,
            w: (x1 - x0).max(0.0002),
            h: (y1 - y0).max(0.0002),
        };
        if !rect.valid() {
            continue;
        }
        let char_boxes: Vec<BoxN> = tr
            .word_boxes
            .as_ref()
            .map(|boxes| {
                boxes
                    .iter()
                    .filter_map(|b| {
                        let bx0 = (b.x_min() / w).clamp(0., 1.);
                        let by0 = (b.y_min() / h).clamp(0., 1.);
                        let bx1 = (b.x_max() / w).clamp(0., 1.);
                        let by1 = (b.y_max() / h).clamp(0., 1.);
                        let r = BoxN {
                            x: bx0,
                            y: by0,
                            w: (bx1 - bx0).max(0.0001),
                            h: (by1 - by0).max(0.0001),
                        };
                        r.valid().then_some(r)
                    })
                    .collect()
            })
            .unwrap_or_default();

        out.push(Detection {
            text: text.to_owned(),
            rect,
            char_boxes,
            confidence: tr.confidence.unwrap_or(0.85).clamp(0., 1.),
            engine: Engine::Paddle,
        });
    }
    Ok(out)
}

fn detection_score(d: &Detection) -> (u8, i32) {
    let num_rank = match numeric::parse_numeric_reading(d.text.trim()) {
        Some(p) if p.has_unit_suffix => 3,
        Some(_) => 2,
        None if numeric::is_dynamic_status_text(d.text.trim()) => 2,
        None => 0,
    };
    (num_rank, (d.confidence * 1000.0).round() as i32)
}

struct PatchTransform {
    x0: usize,
    y0: usize,
    cw: u32,
    ch: u32,
    up_w: u32,
    up_h: u32,
    margin: u32,
    canv_w: f32,
    canv_h: f32,
    w: usize,
    h: usize,
}

impl PatchTransform {
    fn map(&self, b: BoxN) -> Option<BoxN> {
        let cx0 = (b.x * self.canv_w - self.margin as f32).clamp(0., self.up_w as f32);
        let cy0 = (b.y * self.canv_h - self.margin as f32).clamp(0., self.up_h as f32);
        let cx1 = ((b.x + b.w) * self.canv_w - self.margin as f32).clamp(0., self.up_w as f32);
        let cy1 = ((b.y + b.h) * self.canv_h - self.margin as f32).clamp(0., self.up_h as f32);
        if cx1 <= cx0 || cy1 <= cy0 {
            return None;
        }
        let fx0 = (self.x0 as f32 + cx0 * self.cw as f32 / self.up_w as f32) / self.w as f32;
        let fy0 = (self.y0 as f32 + cy0 * self.ch as f32 / self.up_h as f32) / self.h as f32;
        let fx1 = (self.x0 as f32 + cx1 * self.cw as f32 / self.up_w as f32) / self.w as f32;
        let fy1 = (self.y0 as f32 + cy1 * self.ch as f32 / self.up_h as f32) / self.h as f32;
        let mapped = BoxN {
            x: fx0.clamp(0., 0.999),
            y: fy0.clamp(0., 0.999),
            w: (fx1 - fx0).clamp(0.0002, 1. - fx0.clamp(0., 0.999)),
            h: (fy1 - fy0).clamp(0.0002, 1. - fy0.clamp(0., 0.999)),
        };
        mapped.valid().then_some(mapped)
    }
}

fn prepare_clean_ocr_patch(
    rgb: &RgbImage,
    crop_rect: (usize, usize, u32, u32),
    scale: u32,
    margin: u32,
    max_dims: (u32, u32),
) -> (RgbImage, PatchTransform) {
    let (x0, y0, cw, ch) = crop_rect;
    let (max_w, max_h) = max_dims;
    let sub = image::imageops::crop_imm(rgb, x0 as u32, y0 as u32, cw, ch).to_image();
    let up_w = (cw * scale).clamp(4, max_w);
    let up_h = (ch * scale).clamp(4, max_h);
    let mut upscaled =
        image::imageops::resize(&sub, up_w, up_h, image::imageops::FilterType::Lanczos3);

    // Center-band per-channel median quiet background so borders/outer canvas never poison padding.
    let mid_y0 = (up_h / 4).min(up_h.saturating_sub(1));
    let mid_y1 = ((up_h * 3) / 4).max(mid_y0 + 1).min(up_h);
    let mut ch_samples = [Vec::new(), Vec::new(), Vec::new()];
    for y in mid_y0..mid_y1 {
        for x in 0..up_w {
            let p = upscaled.get_pixel(x, y).0;
            for (c, ch_vec) in ch_samples.iter_mut().enumerate() {
                ch_vec.push(p[c]);
            }
        }
    }
    let mut quiet = [220u8; 3];
    for (c, ch_vec) in ch_samples.iter_mut().enumerate() {
        if !ch_vec.is_empty() {
            ch_vec.sort_unstable();
            quiet[c] = ch_vec[ch_vec.len() / 2];
        }
    }
    let top_band = up_h / 5;
    let bot_band = up_h.saturating_sub(up_h / 5);
    if up_h >= 24 && up_w >= up_h * 2 {
        for y in 0..up_h {
            if y < top_band || y >= bot_band {
                let border_px = (0..up_w)
                    .filter(|&x| {
                        let p = upscaled.get_pixel(x, y).0;
                        let d = (p[0] as f32 - quiet[0] as f32)
                            .abs()
                            .max((p[1] as f32 - quiet[1] as f32).abs())
                            .max((p[2] as f32 - quiet[2] as f32).abs());
                        d >= 28.0
                    })
                    .count();
                if border_px * 100 >= (up_w as usize) * 65 {
                    for x in 0..up_w {
                        upscaled.put_pixel(x, y, image::Rgb(quiet));
                    }
                }
            }
        }
    }
    let mut canvas = RgbImage::from_pixel(up_w + margin * 2, up_h + margin * 2, image::Rgb(quiet));
    image::imageops::replace(&mut canvas, &upscaled, margin as i64, margin as i64);
    let xform = PatchTransform {
        x0,
        y0,
        cw,
        ch,
        up_w,
        up_h,
        margin,
        canv_w: canvas.width() as f32,
        canv_h: canvas.height() as f32,
        w: rgb.width() as usize,
        h: rgb.height() as usize,
    };
    (canvas, xform)
}

fn rescue_low_conf_paddle_detections(models: &Path, rgb: &RgbImage, dets: &mut [Detection]) {
    let (w_u32, h_u32) = rgb.dimensions();
    let (w, h) = (w_u32 as usize, h_u32 as usize);
    if w < 32 || h < 32 {
        return;
    }
    for d in dets.iter_mut() {
        let trimmed = d.text.trim();
        let has_label_word = trimmed.split_whitespace().any(|tok| {
            let clean = tok.trim_matches(|c: char| matches!(c, ':' | '.' | '-' | '(' | ')' | '#'));
            is_header_or_nav_keyword(clean)
                || (clean.chars().count() >= 3
                    && clean.chars().all(|c| c.is_ascii_alphabetic())
                    && !numeric::is_known_unit(clean)
                    && !numeric::is_dynamic_status_text(clean))
        });
        if has_label_word {
            continue;
        }
        let suspicious_num = trimmed.chars().any(|c| c.is_ascii_digit())
            && numeric::parse_numeric_reading(trimmed).is_none()
            && (trimmed.contains('/') || trimmed.contains('|') || trimmed.contains(' '));
        let low_conf_small = d.confidence < 0.78 && d.rect.h <= 0.06 && d.rect.w <= 0.20;
        if !(low_conf_small || suspicious_num) || d.rect.h > 0.08 || d.rect.w > 0.25 {
            continue;
        }
        let (rx0, ry0, rx1, ry1) = d.rect.to_pixel_rect(w_u32, h_u32);
        let (rx0, ry0, rx1, ry1) = (rx0 as usize, ry0 as usize, rx1 as usize, ry1 as usize);
        let bh = (ry1 - ry0).max(4);
        let pad_x = (bh * 3 / 4).clamp(4, 24);
        let pad_y = (bh / 3).clamp(3, 12);
        let x0 = rx0.saturating_sub(pad_x);
        let y0 = ry0.saturating_sub(pad_y);
        let x1 = (rx1 + pad_x).min(w);
        let y1 = (ry1 + pad_y).min(h);
        let cw = x1.saturating_sub(x0) as u32;
        let ch = y1.saturating_sub(y0) as u32;
        if cw < 4 || ch < 4 {
            continue;
        }
        let (canvas, xform) = prepare_clean_ocr_patch(rgb, (x0, y0, cw, ch), 3, 18, (760, 240));

        let local_dets = run_paddle_single(models, &canvas).unwrap_or_default();
        if let Some(best) = local_dets
            .into_iter()
            .filter(|ld| numeric::parse_numeric_reading(ld.text.trim()).is_some())
            .max_by_key(detection_score)
        {
            if detection_score(&best) > detection_score(d) {
                if let Some(mapped) = xform.map(best.rect) {
                    if overlaps(mapped, d.rect)
                        && (!trimmed.contains(' ') || mapped.w >= d.rect.w * 0.70)
                    {
                        d.text = best.text;
                        d.confidence = best.confidence.max(d.confidence);
                        d.rect = mapped;
                        d.char_boxes.clear();
                    }
                }
            }
        }
    }
}

/// Detect light neutral SCADA indicator value pills & totalizer frames by geometry (2x grid BFS)
/// so missed or degraded numeric readouts (`28 DegC`, `0.33 Barg`, `0 MMSCF`) can be rescued
/// at 3x resolution independently of first-pass whole-page OCR sensitivity.
fn detect_indicator_pill_boxes(rgb: &RgbImage) -> Vec<(usize, usize, usize, usize)> {
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    if w < 120 || h < 80 {
        return Vec::new();
    }
    let luma = processing::luma;
    let sat = processing::px_sat;

    let mut lums = Vec::new();
    let mut sy = 0usize;
    while sy < h {
        let mut sx = 0usize;
        while sx < w {
            lums.push(luma(rgb.get_pixel(sx as u32, sy as u32).0));
            sx += 4;
        }
        sy += 4;
    }
    let dom_lum = if lums.is_empty() {
        192u8
    } else {
        lums.sort_unstable();
        lums[lums.len() / 2]
    };
    let min_bright = dom_lum.saturating_add(14).max(206);

    let w2 = w / 2;
    let h2 = h / 2;
    let mut bright = vec![false; w2 * h2];
    for y2 in 0..h2 {
        for x2 in 0..w2 {
            let p = rgb.get_pixel((x2 * 2) as u32, (y2 * 2) as u32).0;
            let lum = luma(p);
            bright[y2 * w2 + x2] = lum >= min_bright && lum <= 248 && sat(p) <= 14;
        }
    }

    let mut vis = vec![false; w2 * h2];
    let mut q = std::collections::VecDeque::new();
    let mut pills = Vec::new();
    for y0 in 0..h2 {
        for x0 in 0..w2 {
            let idx = y0 * w2 + x0;
            if !bright[idx] || vis[idx] {
                continue;
            }
            vis[idx] = true;
            q.push_back((x0, y0));
            let (mut minx, mut maxx, mut miny, mut maxy) = (x0, x0, y0, y0);
            let mut cnt = 0usize;
            while let Some((cx, cy)) = q.pop_front() {
                cnt += 1;
                minx = minx.min(cx);
                maxx = maxx.max(cx);
                miny = miny.min(cy);
                maxy = maxy.max(cy);
                for (dx, dy) in [(-1i32, 0), (1, 0), (0, -1), (0, 1)] {
                    let nx = cx as i32 + dx;
                    let ny = cy as i32 + dy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < w2 && (ny as usize) < h2 {
                        let nidx = ny as usize * w2 + nx as usize;
                        if bright[nidx] && !vis[nidx] {
                            vis[nidx] = true;
                            q.push_back((nx as usize, ny as usize));
                        }
                    }
                }
            }
            let bx0 = minx * 2;
            let by0 = miny * 2;
            let bx1 = ((maxx + 1) * 2).min(w);
            let by1 = ((maxy + 1) * 2).min(h);
            let bw = bx1 - bx0;
            let bh = by1 - by0;
            let fill = cnt as f32 / ((maxx - minx + 1) * (maxy - miny + 1)).max(1) as f32;
            if by0 >= (h * 7 / 100)
                && bx0 >= (w * 2 / 100)
                && bx1 <= (w * 98 / 100)
                && (75..=420).contains(&bw)
                && (18..=105).contains(&bh)
                && fill >= 0.45
                && bw * 10 >= bh * 14
            {
                let ink_thresh = dom_lum.saturating_sub(45);
                let mut ink = 0usize;
                for yy in (by0 + 2)..by1.saturating_sub(2) {
                    for xx in (bx0 + 2)..bx1.saturating_sub(2) {
                        if luma(rgb.get_pixel(xx as u32, yy as u32).0) < ink_thresh {
                            ink += 1;
                        }
                    }
                }
                if ink >= 12 {
                    pills.push((bx0, by0, bx1, by1));
                }
            }
        }
    }
    pills
}

fn upsert_paddle_rescue(dets: &mut Vec<Detection>, td: Detection) {
    if let Some(pos) = dets.iter().position(|ed| {
        ed.engine == Engine::Paddle
            && (ed.rect.iou(td.rect) >= 0.35
                || ((ed.rect.contains_center(td.rect) || td.rect.contains_center(ed.rect))
                    && (ed.rect.w - td.rect.w).abs() <= ed.rect.w.max(td.rect.w) * 0.55))
    }) {
        if detection_score(&td) > detection_score(&dets[pos]) {
            dets[pos] = td;
        }
    } else {
        dets.push(td);
    }
}

fn rescue_scada_variable_boxes(
    models: &Path,
    rgb: &RgbImage,
    dets: &mut Vec<Detection>,
    win_corroborators: &[Detection],
    pills: &[(usize, usize, usize, usize)],
) {
    let (w_u32, h_u32) = rgb.dimensions();
    let (w, h) = (w_u32 as usize, h_u32 as usize);
    if w < 120 || h < 80 {
        return;
    }
    let luma = processing::luma;
    let sat = processing::px_sat;

    // 1) Indicator pill interior 3x zoomed OCR rescue (recovers missed/merged pill readings and removes
    // saturated left-side alarm triangles in the scratch crop so they never corrupt leading digits).
    for &(bx0, by0, bx1, by1) in pills {
        let pill_rect = BoxN {
            x: bx0 as f32 / w as f32,
            y: by0 as f32 / h as f32,
            w: (bx1 - bx0) as f32 / w as f32,
            h: (by1 - by0) as f32 / h as f32,
        };
        let already_ok = dets.iter().any(|d| {
            if d.engine != Engine::Paddle || d.confidence < 0.85 {
                return false;
            }
            if !(pill_rect.contains_center(d.rect)
                || d.rect.contains_center(pill_rect)
                || pill_rect.iou(d.rect) >= 0.08)
            {
                return false;
            }
            let Some(p) = numeric::parse_numeric_reading(d.text.trim()) else {
                return false;
            };
            if !p.has_unit_suffix {
                return true;
            }
            let Some(u) = p.unit_suffix.as_deref() else {
                return false;
            };
            let nc = p
                .numeric_text
                .chars()
                .filter(|c| !c.is_whitespace())
                .count();
            let uc = u.chars().filter(|c| !c.is_whitespace()).count();
            processing::split_number_unit_by_ink_projection(rgb, d.rect, nc, uc).is_some()
        });
        if already_ok {
            continue;
        }
        let ix0 = (bx0 + 2).min(bx1.saturating_sub(1));
        let iy0 = (by0 + 2).min(by1.saturating_sub(1));
        let ix1 = bx1.saturating_sub(2).max(ix0 + 1);
        let iy1 = by1.saturating_sub(2).max(iy0 + 1);
        let cw = (ix1 - ix0) as u32;
        let ch = (iy1 - iy0) as u32;
        if cw < 12 || ch < 6 {
            continue;
        }
        let mut sub = image::imageops::crop_imm(rgb, ix0 as u32, iy0 as u32, cw, ch).to_image();
        let mut neut_ch = [Vec::new(), Vec::new(), Vec::new()];
        for p in sub.pixels() {
            if sat(p.0) <= 18 && luma(p.0) >= 195 {
                for (c, ch_vec) in neut_ch.iter_mut().enumerate() {
                    ch_vec.push(p.0[c]);
                }
            }
        }
        let mut fill_bg = [221u8; 3];
        for (c, ch_vec) in neut_ch.iter_mut().enumerate() {
            if !ch_vec.is_empty() {
                ch_vec.sort_unstable();
                fill_bg[c] = ch_vec[ch_vec.len() / 2];
            }
        }
        for p in sub.pixels_mut() {
            if sat(p.0) >= 30 {
                *p = image::Rgb(fill_bg);
            }
        }
        let up_w = (cw * 3).clamp(4, 960);
        let up_h = (ch * 3).clamp(4, 300);
        let upscaled =
            image::imageops::resize(&sub, up_w, up_h, image::imageops::FilterType::Lanczos3);
        let margin = 20u32;
        let mut canvas =
            RgbImage::from_pixel(up_w + margin * 2, up_h + margin * 2, image::Rgb(fill_bg));
        image::imageops::replace(&mut canvas, &upscaled, margin as i64, margin as i64);
        let xform = PatchTransform {
            x0: ix0,
            y0: iy0,
            cw,
            ch,
            up_w,
            up_h,
            margin,
            canv_w: canvas.width() as f32,
            canv_h: canvas.height() as f32,
            w,
            h,
        };
        if let Ok(local_dets) = run_paddle_single(models, &canvas) {
            for mut ld in local_dets {
                let t = ld.text.trim();
                let keep = numeric::parse_numeric_reading(t).is_some()
                    || numeric::is_dynamic_status_text(t)
                    || t.split_once(char::is_whitespace)
                        .is_some_and(|(hd, _)| numeric::parse_numeric_reading(hd.trim()).is_some());
                if !keep {
                    continue;
                }
                if let Some(mapped) = xform.map(ld.rect) {
                    ld.rect = mapped;
                    ld.char_boxes.clear();
                    upsert_paddle_rescue(dets, ld);
                }
            }
        }
    }

    // 2) Pill adjacent limit-number rescue (`1.80`, `0.30`, `2.80`, `90.00`, `10.00`, `6.50`, `11.00`).
    let scan_strip = |sx0: usize, sy0: usize, sx1: usize, sy1: usize, out: &mut Vec<Detection>| {
        if sx1 <= sx0 + 8 || sy1 <= sy0 + 6 {
            return;
        }
        let strip_rect = BoxN {
            x: sx0 as f32 / w as f32,
            y: sy0 as f32 / h as f32,
            w: (sx1 - sx0) as f32 / w as f32,
            h: (sy1 - sy0) as f32 / h as f32,
        };
        let has_existing = out.iter().any(|d| {
            overlaps(d.rect, strip_rect)
                && (numeric::parse_numeric_reading(d.text.trim()).is_some()
                    || normalize_tag(&d.text).is_some())
        });
        if has_existing {
            return;
        }
        let mut ink = 0usize;
        for yy in (sy0 + 2)..sy1.saturating_sub(2) {
            for xx in (sx0 + 2)..sx1.saturating_sub(2) {
                let p = rgb.get_pixel(xx as u32, yy as u32).0;
                if luma(p) < 125 && sat(p) < 22 {
                    ink += 1;
                }
            }
        }
        if ink < 18 {
            return;
        }
        let cw = (sx1 - sx0) as u32;
        let ch = (sy1 - sy0) as u32;
        let (canvas, xform) = prepare_clean_ocr_patch(rgb, (sx0, sy0, cw, ch), 3, 18, (720, 220));
        if let Ok(local_dets) = run_paddle_single(models, &canvas) {
            for mut ld in local_dets {
                let t = ld.text.trim();
                let is_num = numeric::parse_numeric_reading(t).is_some()
                    || t.split_once(char::is_whitespace)
                        .is_some_and(|(hd, _)| numeric::parse_numeric_reading(hd.trim()).is_some());
                if !is_num {
                    continue;
                }
                if let Some(mapped) = xform.map(ld.rect) {
                    ld.rect = mapped;
                    ld.char_boxes.clear();
                    upsert_paddle_rescue(out, ld);
                }
            }
        }
    };
    for &(bx0, by0, _bx1, by1) in pills {
        let bh = by1 - by0;
        if !(20..=44).contains(&bh) {
            continue;
        }
        let lx0 = bx0.saturating_sub(8);
        let lx1 = (bx0 + 108).min(w);
        if by0 >= 30 {
            scan_strip(lx0, by0 - 30, lx1, by0 - 3, dets);
        }
        if by1 + 30 <= h {
            scan_strip(lx0, by1 + 3, lx1, by1 + 30, dets);
        }
    }

    // 3) Orphan valve-tag `0%` rescue (e.g. `PDV-1131-02`, `FV-1133-06A`).
    let valve_tags: Vec<BoxN> = dets
        .iter()
        .filter(|d| {
            normalize_tag(&d.text).is_some_and(|tag| {
                [
                    "FV-", "PV-", "PDV-", "TV-", "LV-", "PCV-", "FCV-", "LCV-", "TCV-", "XV-",
                ]
                .iter()
                .any(|p| tag.starts_with(p))
            })
        })
        .map(|d| d.rect)
        .collect();
    for tr in valve_tags {
        let tcx = tr.x + tr.w * 0.5;
        let tcy = tr.y + tr.h * 0.5;
        let has_val_below = dets.iter().any(|d| {
            if numeric::parse_numeric_reading(d.text.trim()).is_none() {
                return false;
            }
            if !d.text.contains('%') && (d.confidence < 0.70 || d.rect.h > 0.024) {
                return false;
            }
            let dcx = d.rect.x + d.rect.w * 0.5;
            let dcy = d.rect.y + d.rect.h * 0.5;
            dcy > tcy && dcy - tcy <= 0.085 && dcx >= tcx - 0.072 && dcx <= tcx + 0.045
        });
        if has_val_below {
            continue;
        }
        let windows = [
            (
                tcx - 0.045,
                tcx + 0.045,
                tr.y + tr.h * 1.1,
                tr.y + tr.h * 4.5,
            ),
            (
                tr.x - 0.015,
                tr.x - 0.003,
                tr.y + tr.h * 1.65,
                tr.y + tr.h * 2.18,
            ),
        ];
        for (wx0, wx1, wy0, wy1) in windows {
            let sx0 = (wx0 * w as f32).floor().clamp(0., (w - 1) as f32) as usize;
            let sx1 = (wx1 * w as f32).ceil().clamp((sx0 + 1) as f32, w as f32) as usize;
            let sy0 = (wy0 * h as f32).floor().clamp(0., (h - 1) as f32) as usize;
            let sy1 = (wy1 * h as f32).ceil().clamp((sy0 + 1) as f32, h as f32) as usize;
            let cw = sx1.saturating_sub(sx0) as u32;
            let ch = sy1.saturating_sub(sy0) as u32;
            if cw < 12 || ch < 8 {
                continue;
            }
            let (mut canvas, xform) =
                prepare_clean_ocr_patch(rgb, (sx0, sy0, cw, ch), 3, 32, (720, 260));
            let canvas_bg = *canvas.get_pixel(0, 0);
            for px in canvas.pixels_mut() {
                if sat(px.0) >= 35 {
                    *px = canvas_bg;
                }
            }
            let mut found_in_win = false;
            if let Ok(local_dets) = run_paddle_single(models, &canvas) {
                for mut ld in local_dets {
                    let t = ld.text.trim();
                    let compact: String = t.chars().filter(|c| !c.is_whitespace()).collect();
                    if compact.eq_ignore_ascii_case("O%") {
                        ld.text = "0%".into();
                    }
                    if numeric::parse_numeric_reading(ld.text.trim()).is_none() {
                        continue;
                    }
                    let is_confident_pct = ld.text.contains('%') && ld.confidence >= 0.70;
                    if let Some(mapped) = xform.map(ld.rect) {
                        ld.rect = mapped;
                        ld.char_boxes.clear();
                        upsert_paddle_rescue(dets, ld);
                        if is_confident_pct {
                            found_in_win = true;
                        }
                    }
                }
            }
            if !found_in_win {
                if let Ok((win_local, _)) =
                    run_windows_ocr(&DynamicImage::ImageRgb8(canvas.clone()))
                {
                    for mut ld in win_local {
                        let t = ld.text.trim();
                        let compact: String = t.chars().filter(|c| !c.is_whitespace()).collect();
                        if compact.eq_ignore_ascii_case("O%") {
                            ld.text = "0%".into();
                        }
                        if !ld.text.contains('%')
                            || numeric::parse_numeric_reading(ld.text.trim()).is_none()
                        {
                            continue;
                        }
                        if let Some(mapped) = xform.map(ld.rect) {
                            ld.rect = mapped;
                            ld.engine = Engine::WindowsFallback;
                            ld.char_boxes.clear();
                            dets.push(ld);
                            found_in_win = true;
                        }
                    }
                }
            }
            if found_in_win {
                break;
            }
        }
    }

    // 4) Windows-OCR-only numeric rescue: run 3x Paddle patch on any numeric Windows OCR box
    // that has no overlapping Paddle detection yet.
    for wd in win_corroborators {
        let t = wd.text.trim();
        let compact: String = t.chars().filter(|c| !c.is_whitespace()).collect();
        if numeric::parse_numeric_reading(t).is_none() && !compact.eq_ignore_ascii_case("O%") {
            continue;
        }
        if dets
            .iter()
            .any(|d| d.engine == Engine::Paddle && overlaps(d.rect, wd.rect))
        {
            continue;
        }
        let (rx0, ry0, rx1, ry1) = wd.rect.to_pixel_rect(w_u32, h_u32);
        let (rx0, ry0, rx1, ry1) = (rx0 as usize, ry0 as usize, rx1 as usize, ry1 as usize);
        let bh = (ry1 - ry0).max(4);
        let x0 = rx0.saturating_sub((bh * 2).clamp(8, 60));
        let y0 = ry0.saturating_sub((bh / 2).clamp(3, 14));
        let x1 = (rx1 + (bh * 2).clamp(8, 60)).min(w);
        let y1 = (ry1 + (bh / 2).clamp(3, 14)).min(h);
        let cw = x1.saturating_sub(x0) as u32;
        let ch = y1.saturating_sub(y0) as u32;
        if cw < 6 || ch < 4 {
            continue;
        }
        let (canvas, xform) = prepare_clean_ocr_patch(rgb, (x0, y0, cw, ch), 3, 18, (760, 240));
        if let Ok(local_dets) = run_paddle_single(models, &canvas) {
            for mut ld in local_dets {
                let compact_ld: String = ld
                    .text
                    .trim()
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .collect();
                if compact_ld.eq_ignore_ascii_case("O%") {
                    ld.text = "0%".into();
                }
                if numeric::parse_numeric_reading(ld.text.trim()).is_none() {
                    continue;
                }
                if let Some(mapped) = xform.map(ld.rect) {
                    ld.rect = mapped;
                    ld.char_boxes.clear();
                    upsert_paddle_rescue(dets, ld);
                }
            }
        }
    }
}

fn run_paddle_ocr(models: &Path, rgb: &RgbImage) -> Result<Vec<Detection>> {
    let _timing = timing::stage("paddle_page");
    let mut out = run_paddle_single(models, rgb)?;
    let (w, h) = (rgb.width(), rgb.height());
    // 2x2 overlapping tile pass on high-res SCADA screens improves recall on small pill readouts.
    if w >= 1400 || h >= 900 {
        let tiles = [
            (0.0f32, 0.0f32, 0.54f32, 0.54f32),
            (0.46f32, 0.0f32, 0.54f32, 0.54f32),
            (0.0f32, 0.46f32, 0.54f32, 0.54f32),
            (0.46f32, 0.46f32, 0.54f32, 0.54f32),
        ];
        for (tx, ty, tw, th) in tiles {
            let x0 = (tx * w as f32).floor() as u32;
            let y0 = (ty * h as f32).floor() as u32;
            let x1 = ((tx + tw) * w as f32).ceil().min(w as f32) as u32;
            let y1 = ((ty + th) * h as f32).ceil().min(h as f32) as u32;
            let cw = x1.saturating_sub(x0);
            let ch = y1.saturating_sub(y0);
            if cw < 64 || ch < 64 {
                continue;
            }
            let sub = image::imageops::crop_imm(rgb, x0, y0, cw, ch).to_image();
            if let Ok(tile_dets) = run_paddle_single(models, &sub) {
                let gx0 = x0 as f32 / w as f32;
                let gy0 = y0 as f32 / h as f32;
                let gw = cw as f32 / w as f32;
                let gh = ch as f32 / h as f32;
                let map_r = |r: BoxN| BoxN {
                    x: (gx0 + r.x * gw).clamp(0., 0.9999),
                    y: (gy0 + r.y * gh).clamp(0., 0.9999),
                    w: (r.w * gw).clamp(0.0002, 1. - (gx0 + r.x * gw).clamp(0., 0.9999)),
                    h: (r.h * gh).clamp(0.0002, 1. - (gy0 + r.y * gh).clamp(0., 0.9999)),
                };
                for mut td in tile_dets {
                    // Ignore partial detections clipped against an internal tile seam
                    let touch_seam = (x0 > 0 && td.rect.x <= 0.004)
                        || (x1 < w && td.rect.x + td.rect.w >= 0.996)
                        || (y0 > 0 && td.rect.y <= 0.004)
                        || (y1 < h && td.rect.y + td.rect.h >= 0.996);
                    if touch_seam {
                        continue;
                    }
                    td.rect = map_r(td.rect);
                    if !td.rect.valid() {
                        continue;
                    }
                    td.char_boxes = td
                        .char_boxes
                        .into_iter()
                        .map(map_r)
                        .filter(|b| b.valid())
                        .collect();
                    if let Some(pos) = out.iter().position(|ed| {
                        ed.rect.iou(td.rect) >= 0.42
                            || ((ed.rect.contains_center(td.rect)
                                || td.rect.contains_center(ed.rect))
                                && (ed.rect.w - td.rect.w).abs() <= ed.rect.w.max(td.rect.w) * 0.45)
                    }) {
                        if detection_score(&td) > detection_score(&out[pos]) {
                            out[pos] = td;
                        }
                    } else {
                        out.push(td);
                    }
                }
            }
        }
    }
    rescue_low_conf_paddle_detections(models, rgb, &mut out);
    Ok(out)
}

fn run_ocrs(models: &Path, rgb: &RgbImage) -> Result<Vec<Detection>> {
    let _timing = timing::stage("ocrs_page");
    use ocrs::TextItem;
    let engine = ocrs_engine(models)?;
    let (w, h) = (rgb.width().max(1) as f32, rgb.height().max(1) as f32);
    let source = ocrs::ImageSource::from_bytes(rgb.as_raw(), rgb.dimensions())
        .map_err(|e| anyhow::anyhow!("Falha ao preparar imagem OCRS: {e}"))?;
    let input = engine
        .prepare_input(source)
        .map_err(|e| anyhow::anyhow!("Falha no pré-processamento OCRS: {e}"))?;
    let words = engine
        .detect_words(&input)
        .map_err(|e| anyhow::anyhow!("Falha na detecção OCRS: {e}"))?;
    let lines = engine.find_text_lines(&input, &words);
    let line_texts = engine
        .recognize_text(&input, &lines)
        .map_err(|e| anyhow::anyhow!("Falha no reconhecimento OCRS: {e}"))?;

    let mut out = Vec::new();
    for line in line_texts.into_iter().flatten() {
        for word in line.words() {
            let text = word.to_string();
            let text = text.trim();
            if text.is_empty() {
                continue;
            }
            let b = word.bounding_rect();
            let x0 = (b.left() as f32 / w).clamp(0., 1.);
            let y0 = (b.top() as f32 / h).clamp(0., 1.);
            let x1 = (b.right() as f32 / w).clamp(x0, 1.);
            let y1 = (b.bottom() as f32 / h).clamp(y0, 1.);
            let rect = BoxN {
                x: x0.min(1. - 0.0002),
                y: y0.min(1. - 0.0002),
                w: (x1 - x0).max(0.0002).min(1. - x0.min(1. - 0.0002)),
                h: (y1 - y0).max(0.0002).min(1. - y0.min(1. - 0.0002)),
            };
            if !rect.valid()
                || (text.chars().count() <= 4 && rect.w > rect.h * 8.0 && rect.w > 0.08)
            {
                continue;
            }
            let char_boxes: Vec<BoxN> = word
                .chars()
                .iter()
                .filter(|tc| !tc.char.is_whitespace())
                .filter_map(|tc| {
                    let cb = tc.rect;
                    let cx0 = (cb.left() as f32 / w).clamp(0., 1.);
                    let cy0 = (cb.top() as f32 / h).clamp(0., 1.);
                    let cx1 = (cb.right() as f32 / w).clamp(cx0, 1.);
                    let cy1 = (cb.bottom() as f32 / h).clamp(cy0, 1.);
                    let cx = cx0.min(1. - 0.0001);
                    let cy = cy0.min(1. - 0.0001);
                    let r = BoxN {
                        x: cx,
                        y: cy,
                        w: (cx1 - cx0).max(0.0001).min(1. - cx),
                        h: (cy1 - cy0).max(0.0001).min(1. - cy),
                    };
                    r.valid().then_some(r)
                })
                .collect();

            out.push(Detection {
                text: text.to_owned(),
                rect,
                char_boxes,
                confidence: 0.86,
                engine: Engine::Ocrs,
            });
        }
    }
    Ok(out)
}

#[cfg(windows)]
fn run_windows_ocr(img: &DynamicImage) -> Result<(Vec<Detection>, f32)> {
    let _timing = timing::stage("windows_inference");
    use std::sync::{mpsc, OnceLock};
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    use windows::{
        core::HSTRING,
        Globalization::Language,
        Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap},
        Media::Ocr::OcrEngine,
        Storage::Streams::DataWriter,
    };

    type WinOcrReq = (
        Vec<u8>,
        u32,
        u32,
        mpsc::SyncSender<Result<(Vec<Detection>, f32)>>,
    );

    enum WinWorkerInit {
        Ready(Mutex<mpsc::SyncSender<WinOcrReq>>, u32),
        Err(String),
    }

    static WORKER: OnceLock<WinWorkerInit> = OnceLock::new();
    let (tx_lock, max_dim) = match WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<WinOcrReq>(4);
        let (dim_tx, dim_rx) = mpsc::sync_channel::<Result<u32>>(1);
        match std::thread::Builder::new()
            .name("win-ocr-mta".into())
            .spawn(move || {
                // Initialize MTA COM + OcrEngine once on a dedicated persistent thread so
                // repeated patch checks never tear down active WinRT threadpool COM objects.
                let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
                let engine_res: std::result::Result<(OcrEngine, u32), String> = (|| {
                    let eng = OcrEngine::TryCreateFromLanguage(&Language::CreateLanguage(
                        &HSTRING::from("en-US"),
                    )?)
                    .or_else(|_| OcrEngine::TryCreateFromUserProfileLanguages())
                    .context(
                        "OCR local indisponível. Instale um idioma com OCR nas Configurações do Windows",
                    )?;
                    let max_dim = OcrEngine::MaxImageDimension()?;
                    Ok((eng, max_dim))
                })()
                .map_err(|e: anyhow::Error| format!("{e:#}"));
                let _ = dim_tx.send(match &engine_res {
                    Ok((_, d)) => Ok(*d),
                    Err(msg) => Err(anyhow::anyhow!("{msg}")),
                });

                while let Ok((bgra, w, h, reply)) = rx.recv() {
                    let res = (|| -> Result<(Vec<Detection>, f32)> {
                        if !com_ok {
                            bail!("Falha ao inicializar COM MTA para Windows OCR");
                        }
                        let (engine, _) = match &engine_res {
                            Ok(v) => v,
                            Err(msg) => bail!("{msg}"),
                        };
                        let writer = DataWriter::new()?;
                        writer.WriteBytes(&bgra)?;
                        let buffer = writer.DetachBuffer()?;
                        let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
                            &buffer,
                            BitmapPixelFormat::Bgra8,
                            w as i32,
                            h as i32,
                            BitmapAlphaMode::Ignore,
                        )?;
                        let result = engine.RecognizeAsync(&bitmap)?.get()?;
                        let angle =
                            result.TextAngle().and_then(|a| a.Value()).unwrap_or(0.) as f32;
                        let mut out = vec![];
                        for line in result.Lines()? {
                            for word in line.Words()? {
                                let text = word.Text()?.to_string();
                                let b = word.BoundingRect()?;
                                let x0 = (b.X / w as f32).clamp(0., 1.);
                                let y0 = (b.Y / h as f32).clamp(0., 1.);
                                let x1 = ((b.X + b.Width) / w as f32).clamp(x0, 1.);
                                let y1 = ((b.Y + b.Height) / h as f32).clamp(y0, 1.);
                                let rx = x0.min(1. - 0.0002);
                                let ry = y0.min(1. - 0.0002);
                                let rect = BoxN {
                                    x: rx,
                                    y: ry,
                                    w: (x1 - x0).max(0.0002).min(1. - rx),
                                    h: (y1 - y0).max(0.0002).min(1. - ry),
                                };
                                if rect.valid() && !text.trim().is_empty() {
                                    out.push(Detection {
                                        text,
                                        rect,
                                        char_boxes: vec![],
                                        confidence: 0.80,
                                        engine: Engine::WindowsFallback,
                                    });
                                }
                            }
                        }
                        Ok((out, angle))
                    })();
                    let _ = reply.send(res);
                }
            }) {
            Ok(_) => {
                let max_dim = dim_rx
                    .recv()
                    .ok()
                    .and_then(|r| r.ok())
                    .unwrap_or(2600)
                    .clamp(1, 2600);
                WinWorkerInit::Ready(Mutex::new(tx), max_dim)
            }
            Err(e) => WinWorkerInit::Err(format!("Falha ao iniciar thread Windows OCR: {e}")),
        }
    }) {
        WinWorkerInit::Ready(lock, d) => (lock, *d),
        WinWorkerInit::Err(msg) => bail!("{msg}"),
    };

    let mut rgba = if img.width() > max_dim || img.height() > max_dim {
        img.resize(max_dim, max_dim, image::imageops::FilterType::Lanczos3)
            .to_rgba8()
    } else {
        img.to_rgba8()
    };
    let (w, h) = (rgba.width(), rgba.height());
    for p in rgba.pixels_mut() {
        p.0.swap(0, 2);
    }
    let (rtx, rrx) = mpsc::sync_channel(1);
    {
        let guard = tx_lock
            .lock()
            .map_err(|_| anyhow::anyhow!("Windows OCR mutex poisoned"))?;
        guard
            .send((rgba.into_raw(), w, h, rtx))
            .map_err(|_| anyhow::anyhow!("Worker Windows OCR encerrado"))?;
    }
    rrx.recv()
        .map_err(|_| anyhow::anyhow!("Worker Windows OCR não respondeu"))?
}

#[cfg(not(windows))]
fn run_windows_ocr(_img: &DynamicImage) -> Result<(Vec<Detection>, f32)> {
    bail!("Windows OCR indisponível fora do Windows")
}

fn union_boxes(boxes: &[BoxN]) -> Option<BoxN> {
    if boxes.is_empty() {
        return None;
    }
    let x0 = boxes.iter().map(|b| b.x).fold(1.0_f32, f32::min);
    let y0 = boxes.iter().map(|b| b.y).fold(1.0_f32, f32::min);
    let x1 = boxes.iter().map(|b| b.x + b.w).fold(0.0_f32, f32::max);
    let y1 = boxes.iter().map(|b| b.y + b.h).fold(0.0_f32, f32::max);
    let r = BoxN {
        x: x0.clamp(0., 1.),
        y: y0.clamp(0., 1.),
        w: (x1 - x0).max(0.0002).min(1. - x0.clamp(0., 1.)),
        h: (y1 - y0).max(0.0002).min(1. - y0.clamp(0., 1.)),
    };
    r.valid().then_some(r)
}

fn split_number_unit_with_upscale_fallback(
    rgb: &RgbImage,
    rect: BoxN,
    num_non_ws: usize,
    unit_non_ws: usize,
) -> Option<(BoxN, BoxN)> {
    if let Some(split) =
        processing::split_number_unit_by_ink_projection(rgb, rect, num_non_ws, unit_non_ws)
    {
        return Some(split);
    }
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    if w < 16 || h < 16 || !rect.valid() {
        return None;
    }
    let x0 = ((rect.x * w as f32).floor() as isize - 2).clamp(0, w as isize - 1) as usize;
    let y0 = ((rect.y * h as f32).floor() as isize - 2).clamp(0, h as isize - 1) as usize;
    let x1 = (((rect.x + rect.w) * w as f32).ceil() as isize + 2).clamp(x0 as isize + 1, w as isize)
        as usize;
    let y1 = (((rect.y + rect.h) * h as f32).ceil() as isize + 2).clamp(y0 as isize + 1, h as isize)
        as usize;
    let cw = (x1 - x0) as u32;
    let ch = (y1 - y0) as u32;
    if cw < 6 || ch < 4 {
        return None;
    }
    let sub = image::imageops::crop_imm(rgb, x0 as u32, y0 as u32, cw, ch).to_image();
    let up_w = (cw * 3).min(1200);
    let up_h = (ch * 3).min(240);
    let upscaled = image::imageops::resize(&sub, up_w, up_h, image::imageops::FilterType::Lanczos3);
    let (nb_up, ub_up) = processing::split_number_unit_by_ink_projection(
        &upscaled,
        BoxN::default(),
        num_non_ws,
        unit_non_ws,
    )?;
    let map_x = |fx: f32| -> f32 { ((x0 as f32 + fx * cw as f32) / w as f32).clamp(0., 0.999) };
    let map_y = |fy: f32| -> f32 { ((y0 as f32 + fy * ch as f32) / h as f32).clamp(0., 0.999) };
    let nb_x = map_x(nb_up.x);
    let nb_y = map_y(nb_up.y);
    let ub_x = map_x(ub_up.x);
    let ub_y = map_y(ub_up.y);
    let nb = BoxN {
        x: nb_x,
        y: nb_y,
        w: (nb_up.w * cw as f32 / w as f32)
            .max(0.0004)
            .min((ub_x - nb_x).max(0.0001))
            .min(1.0 - nb_x),
        h: (nb_up.h * ch as f32 / h as f32).max(0.0004).min(1.0 - nb_y),
    };
    let ub = BoxN {
        x: ub_x,
        y: ub_y,
        w: (ub_up.w * cw as f32 / w as f32).max(0.0004).min(1.0 - ub_x),
        h: (ub_up.h * ch as f32 / h as f32).max(0.0004).min(1.0 - ub_y),
    };
    if nb.valid() && ub.valid() && nb.x + nb.w <= ub.x + 0.0005 {
        Some((nb, ub))
    } else {
        None
    }
}

fn find_non_ws_char_range(
    haystack: &str,
    needle: &str,
    min_start: usize,
) -> Option<(usize, usize)> {
    let h_nws: Vec<char> = haystack.chars().filter(|c| !c.is_whitespace()).collect();
    let n_nws: Vec<char> = needle.chars().filter(|c| !c.is_whitespace()).collect();
    if n_nws.is_empty() || h_nws.len() < min_start + n_nws.len() {
        return None;
    }
    for i in min_start..=(h_nws.len() - n_nws.len()) {
        if h_nws[i..i + n_nws.len()] == n_nws[..] {
            return Some((i, i + n_nws.len()));
        }
    }
    None
}

/// Separate a numeric prefix and unit suffix ONLY when backed by real character boxes
/// or geometric ink-column projection (with 3x upscaled fallback); never guesses proportionally.
fn split_number_and_unit_geometry(
    det: &Detection,
    rgb: &RgbImage,
    parsed: &ParsedNumeric,
) -> Option<(BoxN, BoxN)> {
    let unit_text = parsed.unit_suffix.as_deref()?;
    let norm_full = numeric::normalize_minus(det.text.trim());
    let text_non_ws = norm_full.chars().filter(|c| !c.is_whitespace()).count();
    let (num_start, num_end) = find_non_ws_char_range(&norm_full, &parsed.numeric_text, 0)?;
    let (unit_start, unit_end) = find_non_ws_char_range(&norm_full, unit_text, num_end)?;
    let num_non_ws = num_end - num_start;
    let unit_non_ws = unit_end - unit_start;
    if num_non_ws == 0 || unit_non_ws == 0 {
        return None;
    }

    // Exact character-box or word-box boundary when prefix/badge was trimmed or PDF native.
    let split_by_char_boxes = || -> Option<(BoxN, BoxN)> {
        if det.char_boxes.is_empty() {
            return None;
        }
        let full_char_len = norm_full.chars().count();
        if det.char_boxes.len() == text_non_ws && unit_end <= det.char_boxes.len() {
            if let (Some(nb), Some(ub)) = (
                union_boxes(&det.char_boxes[num_start..num_end]),
                union_boxes(&det.char_boxes[unit_start..unit_end]),
            ) {
                if nb.x + nb.w <= ub.x + 0.002 {
                    return Some((nb, ub));
                }
            }
        } else if det.char_boxes.len() == full_char_len {
            let non_ws_boxes: Vec<BoxN> = norm_full
                .chars()
                .zip(det.char_boxes.iter())
                .filter(|(c, _)| !c.is_whitespace())
                .map(|(_, b)| *b)
                .collect();
            if unit_end <= non_ws_boxes.len() {
                if let (Some(nb), Some(ub)) = (
                    union_boxes(&non_ws_boxes[num_start..num_end]),
                    union_boxes(&non_ws_boxes[unit_start..unit_end]),
                ) {
                    if nb.x + nb.w <= ub.x + 0.002 {
                        return Some((nb, ub));
                    }
                }
            }
        } else if det.char_boxes.len() == 2 {
            let mut sorted = det.char_boxes.clone();
            sorted.sort_by(|a, b| a.x.total_cmp(&b.x));
            let ws_parts: Vec<&str> = norm_full.split_whitespace().collect();
            if ws_parts.len() == 2
                && ws_parts[0] == parsed.numeric_text
                && ws_parts[1] == unit_text
                && sorted[0].x + sorted[0].w <= sorted[1].x + 0.002
            {
                return Some((sorted[0], sorted[1]));
            }
        }
        None
    };

    if num_start > 0 {
        // A leading icon/prefix was stripped; only character boxes know where the number starts.
        return split_by_char_boxes();
    }

    // For raster OCR detections without a stripped prefix, prefer the exact geometric ink-column
    // valley from the rendered image so CTC grids never trim adjacent unit glyphs (`0.0 MMSCFD`).
    let right_chars = text_non_ws.saturating_sub(num_non_ws);
    if det.engine != Engine::PdfNative {
        if let Some(split) =
            split_number_unit_with_upscale_fallback(rgb, det.rect, num_non_ws, right_chars)
        {
            return Some(split);
        }
    }

    if let Some(split) = split_by_char_boxes() {
        return Some(split);
    }

    if det.engine == Engine::PdfNative {
        return split_number_unit_with_upscale_fallback(rgb, det.rect, num_non_ws, right_chars);
    }
    None
}

#[derive(Clone, Debug)]
struct Candidate {
    region: Region,
    parsed: Option<ParsedNumeric>,
    engine: Engine,
    from_unit_split: bool,
    parent_rect: Option<BoxN>,
}

fn expand_detection(det: &Detection, rgb: &RgbImage) -> Vec<Candidate> {
    let trimmed = det.text.trim();
    if trimmed.is_empty() {
        return vec![];
    }

    // Split numeric + unit when possible; otherwise keep for manual review if unprovable.
    if let Some(parsed) = numeric::parse_numeric_reading(trimmed) {
        if parsed.has_unit_suffix {
            if let (Some((num_box, unit_box)), Some(unit_str)) = (
                split_number_and_unit_geometry(det, rgb, &parsed),
                parsed.unit_suffix.as_ref(),
            ) {
                let standalone_parsed = numeric::parse_numeric_reading(&parsed.numeric_text);
                let tight_parent = union_boxes(&[num_box, unit_box]).or(Some(det.rect));
                return vec![
                    Candidate {
                        region: Region {
                            manual: false,
                            remove: false,
                            numeric_only: true,
                            number_bbox: Some(num_box),
                            confidence: Some(det.confidence),
                            engines_agreed: false,
                            text: parsed.numeric_text,
                            rect: num_box,
                            kind: Kind::Value,
                        },
                        parsed: standalone_parsed,
                        engine: det.engine,
                        from_unit_split: true,
                        parent_rect: tight_parent,
                    },
                    Candidate {
                        region: Region {
                            manual: false,
                            remove: false,
                            numeric_only: false,
                            number_bbox: None,
                            confidence: Some(det.confidence),
                            engines_agreed: false,
                            text: unit_str.clone(),
                            rect: unit_box,
                            kind: Kind::Unit,
                        },
                        parsed: None,
                        engine: det.engine,
                        from_unit_split: true,
                        parent_rect: tight_parent,
                    },
                ];
            } else {
                // Unable to prove clean separation between number and unit: do NOT mark `numeric_only`.
                return vec![Candidate {
                    region: Region {
                        manual: false,
                        remove: false,
                        numeric_only: false,
                        number_bbox: None,
                        confidence: Some(det.confidence),
                        engines_agreed: false,
                        text: trimmed.to_owned(),
                        rect: det.rect,
                        kind: Kind::Value,
                    },
                    parsed: Some(parsed),
                    engine: det.engine,
                    from_unit_split: false,
                    parent_rect: None,
                }];
            }
        }
        return vec![Candidate {
            region: Region {
                manual: false,
                remove: false,
                numeric_only: true,
                number_bbox: Some(det.rect),
                confidence: Some(det.confidence),
                engines_agreed: false,
                text: parsed.numeric_text.clone(),
                rect: det.rect,
                kind: Kind::Value,
            },
            parsed: Some(parsed),
            engine: det.engine,
            from_unit_split: false,
            parent_rect: None,
        }];
    }

    // Handle `<num> <BADGE>` or attached `<num>MSUO` / `<num>MOS` detections by splitting into a
    // numeric Value + preserved Label badge.
    let badge_split_opt: Option<(&str, &str)> = trimmed
        .split_once(char::is_whitespace)
        .and_then(|(head, tail)| {
            let tail_trimmed = tail.trim();
            let all_badges = !tail_trimmed.is_empty()
                && tail_trimmed
                    .split_whitespace()
                    .all(numeric::is_scada_mode_badge);
            all_badges.then_some((head.trim(), tail_trimmed))
        })
        .or_else(|| {
            let up = trimmed.to_ascii_uppercase();
            for suffix in ["ASUO", "MSUO", "MOS"] {
                if up.ends_with(suffix) && trimmed.len() > suffix.len() {
                    let split_at = trimmed.len() - suffix.len();
                    if trimmed.is_char_boundary(split_at) {
                        return Some((trimmed[..split_at].trim(), &trimmed[split_at..]));
                    }
                }
            }
            None
        });
    if let Some((head, tail_trimmed)) = badge_split_opt {
        if let Some(p_head) = numeric::parse_numeric_reading(head).filter(|p| !p.has_unit_suffix) {
            let num_nws = p_head
                .numeric_text
                .chars()
                .filter(|c| !c.is_whitespace())
                .count();
            let tail_nws = tail_trimmed.chars().filter(|c| !c.is_whitespace()).count();
            if let Some((num_box, badge_box)) =
                processing::find_dark_prefix_before_faint_suffix(rgb, det.rect).or_else(|| {
                    split_number_unit_with_upscale_fallback(rgb, det.rect, num_nws, tail_nws)
                })
            {
                let tight_parent = union_boxes(&[num_box, badge_box]).or(Some(det.rect));
                return vec![
                    Candidate {
                        region: Region {
                            manual: false,
                            remove: false,
                            numeric_only: true,
                            number_bbox: Some(num_box),
                            confidence: Some(det.confidence),
                            engines_agreed: false,
                            text: p_head.numeric_text.clone(),
                            rect: num_box,
                            kind: Kind::Value,
                        },
                        parsed: Some(p_head),
                        engine: det.engine,
                        from_unit_split: false,
                        parent_rect: tight_parent,
                    },
                    Candidate {
                        region: Region {
                            manual: false,
                            remove: false,
                            numeric_only: false,
                            number_bbox: None,
                            confidence: Some(det.confidence),
                            engines_agreed: false,
                            text: tail_trimmed.to_owned(),
                            rect: badge_box,
                            kind: Kind::Label,
                        },
                        parsed: None,
                        engine: det.engine,
                        from_unit_split: false,
                        parent_rect: tight_parent,
                    },
                ];
            }
        }
    }

    let kind = classify(trimmed);
    vec![Candidate {
        region: Region {
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(det.confidence),
            engines_agreed: false,
            text: trimmed.to_owned(),
            rect: det.rect,
            kind,
        },
        parsed: None,
        engine: det.engine,
        from_unit_split: false,
        parent_rect: None,
    }]
}

fn overlaps(a: BoxN, b: BoxN) -> bool {
    a.iou(b) >= 0.20 || a.contains_center(b) || b.contains_center(a)
}

fn is_header_or_nav_keyword(text: &str) -> bool {
    let up = text
        .trim()
        .trim_matches(|c: char| matches!(c, ':' | '.' | '-' | '(' | ')' | '#'))
        .to_uppercase();
    matches!(
        up.as_str(),
        "TELA"
            | "PAGE"
            | "PAG"
            | "PÁG"
            | "PAGINA"
            | "PÁGINA"
            | "REV"
            | "REVISION"
            | "REVISÃO"
            | "FIG"
            | "FIGURA"
            | "SHEET"
            | "FOLHA"
            | "DOC"
            | "ITEM"
            | "STEP"
            | "ETAPA"
            | "VER"
            | "UNIT"
            | "UNIDADE"
            | "SCALE"
    )
}

fn merge_split_tags(regions: &mut Vec<Region>) {
    regions.sort_by(|a, b| {
        a.rect
            .y
            .total_cmp(&b.rect.y)
            .then_with(|| a.rect.x.total_cmp(&b.rect.x))
    });
    let mut consumed = vec![false; regions.len()];
    let mut out = Vec::with_capacity(regions.len());
    for i in 0..regions.len() {
        if consumed[i] {
            continue;
        }
        if regions[i].kind != Kind::Label {
            out.push(regions[i].clone());
            continue;
        }
        let first = &regions[i];
        let y_tol = first.rect.h * 0.65;
        let mut row: Vec<usize> = (i..regions.len())
            .filter(|&j| {
                !consumed[j]
                    && regions[j].kind == Kind::Label
                    && (regions[j].rect.y - first.rect.y).abs() < y_tol
            })
            .collect();
        row.sort_by(|&a, &b| regions[a].rect.x.total_cmp(&regions[b].rect.x));
        let Some(pos) = row.iter().position(|&idx| idx == i) else {
            out.push(regions[i].clone());
            continue;
        };
        let mut merged_region = None;
        for n in (2..=3).rev() {
            if pos + n > row.len() {
                continue;
            }
            let ids = &row[pos..pos + n];
            let base_h = regions[ids[0]].rect.h;
            let consecutive_close = ids.windows(2).all(|w| {
                let gap = regions[w[1]].rect.x - (regions[w[0]].rect.x + regions[w[0]].rect.w);
                gap >= -base_h * 0.35 && gap <= base_h * 1.15
            });
            if consecutive_close {
                let joined: String = ids.iter().map(|&id| regions[id].text.as_str()).collect();
                let joined_norm = numeric::normalize_minus(joined.trim()).replace('_', "-");
                if let Some(tag) = normalize_tag(&joined) {
                    if tag.eq_ignore_ascii_case(&joined_norm) {
                        let rects: Vec<BoxN> = ids.iter().map(|&id| regions[id].rect).collect();
                        if let Some(rect) = union_boxes(&rects) {
                            merged_region = Some((
                                ids.to_vec(),
                                Region {
                                    manual: false,
                                    remove: false,
                                    numeric_only: false,
                                    number_bbox: None,
                                    confidence: regions[ids[0]].confidence,
                                    engines_agreed: ids
                                        .iter()
                                        .any(|&id| regions[id].engines_agreed),
                                    text: tag,
                                    rect,
                                    kind: Kind::Tag,
                                },
                            ));
                            break;
                        }
                    }
                }
            }
        }
        if let Some((ids, reg)) = merged_region {
            for id in ids {
                consumed[id] = true;
            }
            out.push(reg);
        } else {
            consumed[i] = true;
            out.push(regions[i].clone());
        }
    }
    *regions = out;
}

fn patch_token_agrees(expected: &ParsedNumeric, raw: &str, allow_extensions: bool) -> bool {
    let norm_raw = numeric::normalize_minus(raw);
    let trimmed = norm_raw
        .trim()
        .trim_matches(|c: char| matches!(c, ':' | ';' | ','));
    if let Some(p) = numeric::parse_numeric_reading(trimmed) {
        if numeric::numbers_agree(expected, &p) {
            return true;
        }
    }
    if allow_extensions
        && !expected.is_nan
        && expected.canonical_value == 0.0
        && expected.numeric_text == "0"
    {
        let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
        if compact.eq_ignore_ascii_case("O") || compact.eq_ignore_ascii_case("O%") {
            return true;
        }
        if let Some(after_o) = compact
            .strip_prefix('O')
            .or_else(|| compact.strip_prefix('o'))
        {
            if !after_o.is_empty()
                && !after_o.contains('-')
                && !after_o.contains(':')
                && (numeric::is_known_unit(after_o)
                    || matches!(after_o, "%" | "°" | "º")
                    || (after_o.starts_with('%')
                        && after_o[1..].chars().all(|c| c.is_ascii_alphabetic())))
            {
                return true;
            }
        }
    }
    // Accept slightly garbled OCR unit tails on confirmed parent_rect patches (e.g. `28DeqC`, `0.33Barq`).
    if allow_extensions && !trimmed.contains(':') {
        let mut idx = 0usize;
        let bytes = trimmed.as_bytes();
        if matches!(bytes.first(), Some(b'+' | b'-')) {
            idx = 1;
        }
        let num_start = idx;
        while idx < bytes.len()
            && (bytes[idx].is_ascii_digit() || matches!(bytes[idx], b'.' | b','))
        {
            idx += 1;
        }
        if idx > num_start && idx < bytes.len() {
            let tail = &trimmed[idx..];
            let unit_like = !tail.contains('-')
                && tail
                    .chars()
                    .any(|c| c.is_ascii_alphabetic() || c == '%' || c == '°')
                && tail.chars().all(|c| {
                    c.is_ascii_alphanumeric()
                        || matches!(c, '%' | '/' | '°' | 'º' | '²' | '³' | '.' | ' ')
                });
            if unit_like {
                if let Some(p) = numeric::parse_numeric_reading(&trimmed[..idx]) {
                    if numeric::numbers_agree(expected, &p) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn run_ocrs_patch_check(
    engine: &ocrs::OcrEngine,
    rgb: &RgbImage,
    rect: BoxN,
    expected: &ParsedNumeric,
    scale: u32,
    pad_ratio: (f32, f32),
    allow_extensions: bool,
) -> bool {
    let _timing = timing::stage("ocrs_patch");
    let (pad_y_ratio, pad_x_ratio) = pad_ratio;
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    let rx0 = (rect.x * w as f32).floor().clamp(0., (w - 1) as f32) as usize;
    let ry0 = (rect.y * h as f32).floor().clamp(0., (h - 1) as f32) as usize;
    let rx1 = ((rect.x + rect.w) * w as f32)
        .ceil()
        .clamp((rx0 + 1) as f32, w as f32) as usize;
    let ry1 = ((rect.y + rect.h) * h as f32)
        .ceil()
        .clamp((ry0 + 1) as f32, h as f32) as usize;

    let bh = (ry1 - ry0).max(4) as f32;
    let max_pad_x = if pad_x_ratio <= 0.02 {
        1.0
    } else if pad_x_ratio <= 0.15 {
        3.0
    } else {
        12.0
    };
    let max_pad_y = if pad_y_ratio <= 0.10 { 3.0 } else { 12.0 };
    let pad_x = if pad_x_ratio <= 0.0 {
        0usize
    } else {
        (bh * pad_x_ratio).round().clamp(1.0, max_pad_x) as usize
    };
    let pad_y = (bh * pad_y_ratio).round().clamp(1.0, max_pad_y) as usize;
    let x0 = rx0.saturating_sub(pad_x);
    let y0 = ry0.saturating_sub(pad_y);
    let x1 = (rx1 + pad_x).min(w);
    let y1 = (ry1 + pad_y).min(h);
    let cw = x1.saturating_sub(x0) as u32;
    let ch = y1.saturating_sub(y0) as u32;
    if cw < 3 || ch < 3 {
        return false;
    }

    let (canvas, _) = prepare_clean_ocr_patch(rgb, (x0, y0, cw, ch), scale, 20, (720, 260));

    let Ok(source) = ocrs::ImageSource::from_bytes(canvas.as_raw(), canvas.dimensions()) else {
        return false;
    };
    let Ok(input) = engine.prepare_input(source) else {
        return false;
    };
    let Ok(words) = engine.detect_words(&input) else {
        return false;
    };
    let lines = engine.find_text_lines(&input, &words);
    let Ok(line_texts) = engine.recognize_text(&input, &lines) else {
        return false;
    };

    for line in line_texts.into_iter().flatten() {
        let line_str = line.to_string();
        if patch_token_agrees(expected, &line_str, allow_extensions) {
            return true;
        }
        for w in line.words() {
            let wt_raw = w.to_string();
            if patch_token_agrees(expected, &wt_raw, allow_extensions) {
                return true;
            }
        }
    }
    false
}

fn verify_patch_with_windows_ocr(
    rgb: &RgbImage,
    rect: BoxN,
    parent_rect: Option<BoxN>,
    expected: &ParsedNumeric,
) -> bool {
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    if w < 16 || h < 16 || !rect.valid() {
        return false;
    }
    let check_target = |target: BoxN, allow_ext: bool, tighter_x: bool| -> bool {
        if !target.valid() {
            return false;
        }
        let rx0 = (target.x * w as f32).floor().clamp(0., (w - 1) as f32) as usize;
        let ry0 = (target.y * h as f32).floor().clamp(0., (h - 1) as f32) as usize;
        let rx1 = ((target.x + target.w) * w as f32)
            .ceil()
            .clamp((rx0 + 1) as f32, w as f32) as usize;
        let ry1 = ((target.y + target.h) * h as f32)
            .ceil()
            .clamp((ry0 + 1) as f32, h as f32) as usize;
        let bh = (ry1 - ry0).max(4);
        let pad_x = if tighter_x {
            2usize
        } else {
            (bh / 2).clamp(4, 18)
        };
        let pad_y = (bh / 3).clamp(3, 14);
        let x0 = rx0.saturating_sub(pad_x);
        let y0 = ry0.saturating_sub(pad_y);
        let x1 = (rx1 + pad_x).min(w);
        let y1 = (ry1 + pad_y).min(h);
        let cw = x1.saturating_sub(x0) as u32;
        let ch = y1.saturating_sub(y0) as u32;
        if cw < 4 || ch < 4 {
            return false;
        }
        let (canvas, _) = prepare_clean_ocr_patch(rgb, (x0, y0, cw, ch), 6, 24, (960, 360));
        let Ok((dets, _)) = run_windows_ocr(&DynamicImage::ImageRgb8(canvas)) else {
            return false;
        };
        dets.iter()
            .any(|wd| patch_token_agrees(expected, &wd.text, allow_ext))
    };

    if check_target(rect, parent_rect.is_some(), parent_rect.is_some()) {
        return true;
    }
    if let Some(pr) = parent_rect.filter(|b| b.valid()) {
        return check_target(pr, true, true);
    }
    false
}

fn verify_patch_with_paddle(
    models: &Path,
    rgb: &RgbImage,
    rect: BoxN,
    parent_rect: Option<BoxN>,
    expected: &ParsedNumeric,
) -> bool {
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    if w < 16 || h < 16 || !rect.valid() {
        return false;
    }
    let target = parent_rect.filter(|b| b.valid()).unwrap_or(rect);
    let rx0 = (target.x * w as f32).floor().clamp(0., (w - 1) as f32) as usize;
    let ry0 = (target.y * h as f32).floor().clamp(0., (h - 1) as f32) as usize;
    let rx1 = ((target.x + target.w) * w as f32)
        .ceil()
        .clamp((rx0 + 1) as f32, w as f32) as usize;
    let ry1 = ((target.y + target.h) * h as f32)
        .ceil()
        .clamp((ry0 + 1) as f32, h as f32) as usize;
    let bh = (ry1 - ry0).max(4);
    let pad_x = (bh / 3).clamp(2, 14);
    let pad_y = (bh / 4).clamp(2, 10);
    let x0 = rx0.saturating_sub(pad_x);
    let y0 = ry0.saturating_sub(pad_y);
    let x1 = (rx1 + pad_x).min(w);
    let y1 = (ry1 + pad_y).min(h);
    let cw = x1.saturating_sub(x0) as u32;
    let ch = y1.saturating_sub(y0) as u32;
    if cw < 4 || ch < 4 {
        return false;
    }
    let (canvas, _) = prepare_clean_ocr_patch(rgb, (x0, y0, cw, ch), 4, 20, (760, 260));
    let Ok(dets) = run_paddle_single(models, &canvas) else {
        return false;
    };
    dets.iter()
        .any(|d| patch_token_agrees(expected, &d.text, parent_rect.is_some()))
}

fn verify_patch_with_ocrs(
    engine: &ocrs::OcrEngine,
    rgb: &RgbImage,
    rect: BoxN,
    parent_rect: Option<BoxN>,
    expected: &ParsedNumeric,
) -> bool {
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    if w < 16 || h < 16 || !rect.valid() {
        return false;
    }
    if run_ocrs_patch_check(
        engine,
        rgb,
        rect,
        expected,
        4,
        (0.06, 0.08),
        parent_rect.is_some(),
    ) || run_ocrs_patch_check(
        engine,
        rgb,
        rect,
        expected,
        4,
        (0.25, 0.08),
        parent_rect.is_some(),
    ) || run_ocrs_patch_check(
        engine,
        rgb,
        rect,
        expected,
        5,
        (0.25, 0.06),
        parent_rect.is_some(),
    ) {
        return true;
    }
    if let Some(pr) = parent_rect.filter(|b| b.valid()) {
        if run_ocrs_patch_check(engine, rgb, pr, expected, 5, (0.20, 0.0), true)
            || run_ocrs_patch_check(engine, rgb, pr, expected, 4, (0.06, 0.14), true)
            || run_ocrs_patch_check(engine, rgb, pr, expected, 5, (0.30, 0.20), true)
        {
            return true;
        }
    }
    parent_rect.is_none()
        && run_ocrs_patch_check(engine, rgb, rect, expected, 3, (0.42, 0.38), false)
}

#[cfg(test)]
fn fuse_detections(detections: Vec<Detection>, rgb: &RgbImage) -> Vec<Region> {
    let pills = detect_indicator_pill_boxes(rgb);
    fuse_detections_with_verifier(detections, rgb, None, None, &[], &pills)
}

fn is_inside_status_cell(rgb: &RgbImage, rect: BoxN) -> bool {
    let (w_u32, h_u32) = rgb.dimensions();
    let (w, h) = (w_u32 as usize, h_u32 as usize);
    if w < 16 || h < 16 || !rect.valid() {
        return false;
    }
    let (rx0, ry0, rx1, ry1) = rect.to_pixel_rect(w_u32, h_u32);
    let (rx0, ry0, rx1, ry1) = (rx0 as usize, ry0 as usize, rx1 as usize, ry1 as usize);
    let bh = (ry1 - ry0).max(4);
    let cy = (ry0 + ry1) / 2;
    let pad_y = (bh * 2).clamp(8, 32);
    let y_top = cy.saturating_sub(pad_y);
    let y_bot = (cy + pad_y).min(h);
    let span_x0 = rx0.saturating_sub(4);
    let span_x1 = (rx1 + 4).min(w);
    if span_x1 <= span_x0 + 4 {
        return false;
    }

    let px_lum =
        |x: usize, y: usize| -> u8 { processing::luma(rgb.get_pixel(x as u32, y as u32).0) };
    let req_cols = ((span_x1 - span_x0) * 75) / 100;
    let has_top_border = (y_top..ry0.max(y_top + 1))
        .any(|y| (span_x0..span_x1).filter(|&x| px_lum(x, y) <= 95).count() >= req_cols);
    let has_bot_border = (ry1.min(y_bot)..y_bot)
        .any(|y| (span_x0..span_x1).filter(|&x| px_lum(x, y) <= 95).count() >= req_cols);
    // Also check cell interior background just beside text is darker status fill (~90..175) or bright box
    let mut bg_lums = Vec::new();
    for y in ry0..ry1 {
        for x in [rx0.saturating_sub(4), (rx1 + 3).min(w - 1)] {
            let l = px_lum(x, y);
            if l >= 75 {
                bg_lums.push(l);
            }
        }
    }
    let dark_status_fill = if !bg_lums.is_empty() {
        bg_lums.sort_unstable();
        bg_lums[bg_lums.len() / 2] <= 165
    } else {
        false
    };
    (has_top_border && has_bot_border) || dark_status_fill
}

fn fuse_detections_with_verifier(
    detections: Vec<Detection>,
    rgb: &RgbImage,
    ocrs_verifier: Option<&ocrs::OcrEngine>,
    paddle_models: Option<&Path>,
    win_corroborators: &[Detection],
    value_pills: &[(usize, usize, usize, usize)],
) -> Vec<Region> {
    let mut expanded = Vec::new();
    for det in &detections {
        expanded.extend(expand_detection(det, rgb));
    }

    // Order primary candidates: PdfNative > Paddle > Ocrs > WindowsFallback
    let rank = |e: Engine| match e {
        Engine::PdfNative => 0u8,
        Engine::Paddle => 1,
        Engine::Ocrs => 2,
        Engine::WindowsFallback => 3,
    };
    expanded.sort_by(|a, b| {
        rank(a.engine).cmp(&rank(b.engine)).then_with(|| {
            b.region
                .confidence
                .unwrap_or(0.)
                .total_cmp(&a.region.confidence.unwrap_or(0.))
        })
    });

    let has_primary = expanded
        .iter()
        .any(|d| matches!(d.engine, Engine::PdfNative | Engine::Paddle));
    let mut used = vec![false; expanded.len()];
    let mut fused: Vec<(Region, bool)> = Vec::new();

    for i in 0..expanded.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let primary = &expanded[i];
        let mut reg = primary.region.clone();
        let mut from_unit_split = primary.from_unit_split;

        // When primary (Paddle / native PDF) detections exist, drop full-page secondary noise words
        // (giant line/pipe hallucinations like "Sr"/"COO", labels, or misreads overlapping primary boxes).
        if has_primary && matches!(primary.engine, Engine::Ocrs | Engine::WindowsFallback) {
            let too_big_or_label =
                reg.kind == Kind::Label || reg.rect.w > 0.14 || reg.rect.h > 0.04;
            let overlaps_primary = fused.iter().any(|(fr, _)| overlaps(fr.rect, reg.rect));
            if too_big_or_label || overlaps_primary {
                continue;
            }
        }

        if reg.kind == Kind::Value && reg.numeric_only {
            if let Some(p_i) = primary.parsed.as_ref() {
                for j in (i + 1)..expanded.len() {
                    if used[j] {
                        continue;
                    }
                    let other = &expanded[j];
                    if !overlaps(reg.rect, other.region.rect) {
                        continue;
                    }
                    if other.region.kind == Kind::Value && other.region.numeric_only {
                        if let Some(p_j) = other.parsed.as_ref() {
                            let independent_engines = primary.engine != other.engine
                                && primary.engine != Engine::WindowsFallback
                                && other.engine != Engine::WindowsFallback;
                            if numeric::numbers_agree(p_i, p_j) {
                                used[j] = true;
                                from_unit_split |= other.from_unit_split;
                                if independent_engines {
                                    reg.engines_agreed = true;
                                    reg.confidence = Some(
                                        reg.confidence
                                            .unwrap_or(0.8)
                                            .max(other.region.confidence.unwrap_or(0.8)),
                                    );
                                }
                            }
                        }
                    }
                }
                // Reuse independent full-page confirmation before running up to seven
                // additional OCR passes over this same number. The acceptance rule stays
                // identical to the Windows corroboration previously checked after them.
                if !reg.engines_agreed
                    && has_primary
                    && matches!(primary.engine, Engine::Paddle | Engine::Ocrs)
                    && reg.confidence.unwrap_or(0.0) >= 0.60
                    && win_corroborators.iter().any(|wd| {
                        (overlaps(reg.rect, wd.rect)
                            || primary.parent_rect.is_some_and(|pr| overlaps(pr, wd.rect)))
                            && numeric::parse_numeric_reading(wd.text.trim())
                                .is_some_and(|pw| numeric::numbers_agree(p_i, &pw))
                    })
                {
                    reg.engines_agreed = true;
                    reg.confidence = Some(reg.confidence.unwrap_or(0.60).max(0.80));
                }
            }
        } else {
            // Deduplicate identical/overlapping non-numeric text across engines.
            for j in (i + 1)..expanded.len() {
                if used[j] {
                    continue;
                }
                let other = &expanded[j];
                if overlaps(reg.rect, other.region.rect)
                    && other.region.kind == reg.kind
                    && other.region.text.eq_ignore_ascii_case(&reg.text)
                {
                    used[j] = true;
                    reg.engines_agreed |= primary.engine != other.engine;
                }
            }
        }

        fused.push((reg, from_unit_split));
    }

    let mut regions: Vec<Region> = fused.iter().map(|(r, _)| r.clone()).collect();
    merge_split_tags(&mut regions);

    // Apply contextual qualification & dual-engine consensus gating for automatic removal.
    let snapshot = regions.clone();
    let mut patch_budget = 48usize;
    for reg in &mut regions {
        if reg.kind == Kind::Status {
            let cy = reg.rect.y + reg.rect.h * 0.5;
            let rx0 = reg.rect.x;
            let rx1 = reg.rect.x + reg.rect.w;
            let trimmed = numeric::normalize_minus(reg.text.trim());
            let trimmed = trimmed.trim();
            let norm_up = trimmed.trim_end_matches(':').to_ascii_uppercase();
            let long_state = norm_up == "SIM" || trimmed.len() >= 5;
            let is_timer = numeric::is_dynamic_timer_text(&reg.text);
            let inline_prose = !is_timer
                && snapshot.iter().any(|other| {
                    other.rect != reg.rect
                        && other.kind == Kind::Label
                        && !numeric::is_scada_mode_badge(other.text.trim())
                        && ((other.rect.y + other.rect.h * 0.5) - cy).abs()
                            <= reg.rect.h.max(other.rect.h) * 0.65
                        && ((other.rect.x + other.rect.w <= rx0
                            && rx0 - (other.rect.x + other.rect.w) <= reg.rect.h * 1.1)
                            || (other.rect.x >= rx1 && other.rect.x - rx1 <= reg.rect.h * 1.1))
                });
            let in_cell = is_inside_status_cell(rgb, reg.rect);
            let conf_ok = reg.confidence.unwrap_or(0.0) >= 0.72;
            reg.remove = conf_ok
                && !inline_prose
                && (long_state || is_timer || in_cell || reg.engines_agreed);
            continue;
        }
        if reg.kind != Kind::Value || !reg.numeric_only {
            reg.remove = false;
            continue;
        }
        let cy = reg.rect.y + reg.rect.h * 0.5;
        let rx0 = reg.rect.x;
        let rx1 = reg.rect.x + reg.rect.w;

        let preceded_by_nav_or_header = snapshot.iter().any(|other| {
            other.kind == Kind::Label
                && is_header_or_nav_keyword(&other.text)
                && ((other.rect.y + other.rect.h * 0.5) - cy).abs()
                    <= reg.rect.h.max(other.rect.h) * 1.1
                && other.rect.x + other.rect.w <= rx0 + 0.015
                && rx0 - (other.rect.x + other.rect.w) <= 0.14
        });

        let is_nan_value =
            numeric::parse_numeric_reading(&reg.text).is_some_and(|parsed| parsed.is_nan);
        let short_integer =
            !is_nan_value && !reg.text.contains(['.', ',', 'e', 'E']) && reg.text.len() <= 3;
        let adjacent_to_pagination_arrow = short_integer
            && snapshot.iter().any(|other| {
                let t = other.text.trim();
                (t.contains('<') || t.contains('>'))
                    && ((other.rect.y + other.rect.h * 0.5) - cy).abs()
                        <= reg.rect.h.max(other.rect.h) * 1.1
                    && ((other.rect.x + other.rect.w <= rx0 + 0.015
                        && rx0 - (other.rect.x + other.rect.w) <= 0.08)
                        || (other.rect.x >= rx1 - 0.015 && other.rect.x - rx1 <= 0.08))
            });

        let near_unit = fused
            .iter()
            .any(|(fr, split)| *split && overlaps(fr.rect, reg.rect))
            || snapshot.iter().any(|other| {
                other.kind == Kind::Unit
                    && ((other.rect.y + other.rect.h * 0.5) - cy).abs()
                        <= reg.rect.h.max(other.rect.h) * 1.2
                    && other.rect.x >= rx1 - 0.01
                    && other.rect.x - rx1 <= 0.14
            });

        let near_tag = snapshot.iter().any(|other| {
            if other.kind != Kind::Tag || other.text.len() > 16 {
                return false;
            }
            let ocy = other.rect.y + other.rect.h * 0.5;
            let dy = (ocy - cy).abs();
            let dx = if other.rect.x + other.rect.w <= rx0 {
                rx0 - (other.rect.x + other.rect.w)
            } else if other.rect.x >= rx1 {
                other.rect.x - rx1
            } else {
                0.0
            };
            let max_h = reg.rect.h.max(other.rect.h);
            (dx <= 0.09 && dy <= max_h * 5.2) || (dy <= max_h * 2.5 && dx <= 0.30)
        });

        let is_decimal_scada = (reg.text.contains('.') || reg.text.contains(','))
            && reg.rect.y >= 0.08
            && snapshot.iter().any(|other| {
                matches!(other.kind, Kind::Tag | Kind::Unit | Kind::Value)
                    && other.rect != reg.rect
                    && ((other.rect.x + other.rect.w * 0.5) - (rx0 + reg.rect.w * 0.5)).abs()
                        <= 0.18
                    && ((other.rect.y + other.rect.h * 0.5) - cy).abs()
                        <= reg.rect.h.max(other.rect.h) * 6.5
            });
        let near_indicator_cue = is_nan_value
            || is_decimal_scada
            || snapshot.iter().any(|other| {
                let up = other.text.trim().to_uppercase();
                let has_table_kw = up.split_whitespace().any(|w| {
                    matches!(
                        w,
                        "CUM"
                            | "DAY"
                            | "PV"
                            | "SV"
                            | "SP"
                            | "OP"
                            | "MV"
                            | "FO"
                            | "FC"
                            | "TIME"
                            | "REMAINING"
                            | "COUNT"
                            | "TOTAL"
                            | "FLUSH"
                            | "FLUSHES"
                            | "HOURS"
                            | "HRS"
                            | "RUN"
                            | "CIP"
                            | "RECOVERY"
                            | "TIMER"
                            | "TRIGGER"
                            | "LIMIT"
                            | "RATE"
                            | "DURATION"
                            | "CYCLE"
                            | "MOS"
                    )
                });
                let is_cue = has_table_kw
                    || (other.kind == Kind::Value && other.numeric_only && other.rect != reg.rect);
                if !is_cue {
                    return false;
                }
                let ocy = other.rect.y + other.rect.h * 0.5;
                let dy = (ocy - cy).abs();
                let dx = if other.rect.x + other.rect.w <= rx0 {
                    rx0 - (other.rect.x + other.rect.w)
                } else if other.rect.x >= rx1 {
                    other.rect.x - rx1
                } else {
                    0.0
                };
                let max_h = reg.rect.h.max(other.rect.h);
                (dx <= 0.10 && dy <= max_h * 3.5)
                    || (has_table_kw && dx <= 0.45 && dy <= max_h * 2.2)
            });

        let in_top_chrome = reg.rect.y < 0.055 && short_integer;
        // A valve/level-gauge stroke can look like "1" or "4" to both engines. A nearby tag
        // alone is not evidence of a numeric readout. Require its actual row or value chamber.
        let numeric_row = snapshot.iter().any(|other| {
            let dy = ((other.rect.y + other.rect.h * 0.5) - cy).abs();
            let h = reg.rect.h.max(other.rect.h);
            let gap = other.rect.x - rx1;
            (other.kind == Kind::Unit && dy <= h * 0.65 && (-0.003..=0.08).contains(&gap))
                || (matches!(
                    other.text.trim().to_uppercase().as_str(),
                    "PV" | "OP" | "SP" | "SV" | "MV"
                ) && dy <= h * 0.75
                    && rx0 >= other.rect.x + other.rect.w
                    && rx0 - (other.rect.x + other.rect.w) <= 0.12)
        });
        let center_x = (reg.rect.x + reg.rect.w * 0.5) * rgb.width() as f32;
        let center_y = cy * rgb.height() as f32;
        let in_value_pill = value_pills.iter().any(|&(x0, y0, x1, y1)| {
            center_x > x0 as f32
                && center_x < x1 as f32
                && center_y > y0 as f32
                && center_y < y1 as f32
                && (y1 - y0) as f32 <= reg.rect.h * rgb.height() as f32 * 3.0
        });
        let anchor = snapshot
            .iter()
            .filter(|other| other.kind == Kind::Tag && other.confidence.unwrap_or(0.) >= 0.85)
            .filter_map(|other| {
                let dx = (other.rect.x + other.rect.w * 0.5 - center_x / rgb.width() as f32).abs();
                let dy = (other.rect.y + other.rect.h * 0.5 - cy).abs();
                (dx <= 0.16 && dy <= 0.14).then_some((dx * dx + dy * dy, other.rect.h))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        // A whole valve body "recognized" as a single 0/4 must not become a removal mask.
        // Real readouts with unusually large fonts remain available for explicit review.
        let oversized_integer = short_integer && anchor.is_some_and(|(_, h)| reg.rect.h > h * 2.2);
        let context_qualified = !in_top_chrome
            && !preceded_by_nav_or_header
            && !adjacent_to_pagination_arrow
            && (near_unit || near_tag || near_indicator_cue)
            && (!short_integer || numeric_row || in_value_pill)
            && !oversized_integer;
        // Context is independent of patch recognition. Do not spend model passes on
        // valve outlines, gauge strokes, navigation numbers or other candidates that
        // cannot qualify for automatic removal even if a recognizer reads a digit.
        if context_qualified && !reg.engines_agreed && reg.confidence.unwrap_or(0.0) >= 0.60 {
            if let Some(primary) = expanded
                .iter()
                .find(|d| d.region.kind == Kind::Value && d.region.rect == reg.rect)
            {
                if let Some(p_i) = primary.parsed.as_ref() {
                    if !reg.engines_agreed
                        && patch_budget > 0
                        && primary.engine == Engine::Paddle
                        && reg.confidence.unwrap_or(0.0) >= 0.60
                    {
                        if let Some(verifier) = ocrs_verifier {
                            patch_budget -= 1;
                            if verify_patch_with_ocrs(
                                verifier,
                                rgb,
                                reg.rect,
                                primary.parent_rect,
                                p_i,
                            ) {
                                reg.engines_agreed = true;
                                reg.confidence = Some(reg.confidence.unwrap_or(0.60).max(0.80));
                            }
                        }
                    }
                    if !reg.engines_agreed
                        && has_primary
                        && matches!(primary.engine, Engine::Paddle | Engine::Ocrs)
                        && reg.confidence.unwrap_or(0.0) >= 0.60
                    {
                        let allow_heavy_patch = patch_budget > 0
                            && (primary.engine != Engine::Ocrs
                                || reg.text.len() >= 2
                                || reg.text == "0");
                        if allow_heavy_patch {
                            patch_budget -= 1;
                            if verify_patch_with_windows_ocr(
                                rgb,
                                reg.rect,
                                primary.parent_rect,
                                p_i,
                            ) || (primary.engine == Engine::Ocrs
                                && paddle_models.is_some_and(|m| {
                                    verify_patch_with_paddle(
                                        m,
                                        rgb,
                                        reg.rect,
                                        primary.parent_rect,
                                        p_i,
                                    )
                                }))
                            {
                                reg.engines_agreed = true;
                                reg.confidence = Some(reg.confidence.unwrap_or(0.60).max(0.80));
                            }
                        }
                    }
                }
            }
        }
        let conf_ok = reg.confidence.unwrap_or(0.0) >= 0.72;
        reg.remove = reg.numeric_only && reg.engines_agreed && context_qualified && conf_ok;
    }

    // Promote faceplate-adjacent mode/limit/interlock flags (`B`, `L`, `H`, `LL`, `HH`, `M`, `M*`,
    // `SI`, `MOS`, `MSUO`) for removal, skipping letters inside red interlock squares and trimming
    // merged `Tag + MOS` boxes so protected tags never shield trailing `MOS` badges.
    let (img_w, img_h) = rgb.dimensions();
    let inside_red_badge = |rect: BoxN| -> bool {
        if img_w < 8 || img_h < 8 || !rect.valid() {
            return false;
        }
        let (x0, y0, x1, y1) = rect.to_pixel_rect(img_w, img_h);
        let mut total = 0usize;
        let mut red = 0usize;
        for py in y0..y1 {
            for px in x0..x1 {
                total += 1;
                let [r, g, b] = rgb.get_pixel(px, py).0;
                if r > 135 && g < 95 && b < 95 && r > g.saturating_add(45) {
                    red += 1;
                }
            }
        }
        total > 0 && red * 100 >= total * 25
    };
    let flag_snapshot = regions.clone();
    for reg in &mut regions {
        if reg.kind != Kind::Label || reg.remove {
            continue;
        }
        let up = reg.text.trim().to_ascii_uppercase();
        let is_short_flag = matches!(up.as_str(), "B" | "M" | "M*" | "SI");
        let is_override_flag = matches!(up.as_str(), "MOS" | "ASUO" | "MSUO");
        if is_short_flag {
            if reg.rect.w > 0.032
                || reg.rect.h > 0.028
                || reg.confidence.unwrap_or(0.0) < 0.55
                || (matches!(up.as_str(), "L" | "H" | "LL" | "HH" | "M" | "B" | "SI")
                    && inside_red_badge(reg.rect))
            {
                continue;
            }
        } else if is_override_flag {
            if reg.rect.w > 0.042 || reg.rect.h > 0.028 || reg.confidence.unwrap_or(0.0) < 0.75 {
                continue;
            }
        } else {
            continue;
        }
        let adj_faceplate = flag_snapshot.iter().any(|other| {
            matches!(other.kind, Kind::Unit | Kind::Value | Kind::Tag)
                && other.rect != reg.rect
                && {
                    let dy = ((other.rect.y + other.rect.h * 0.5)
                        - (reg.rect.y + reg.rect.h * 0.5))
                        .abs();
                    let dx = if other.rect.x + other.rect.w <= reg.rect.x {
                        reg.rect.x - (other.rect.x + other.rect.w)
                    } else if reg.rect.x + reg.rect.w <= other.rect.x {
                        other.rect.x - (reg.rect.x + reg.rect.w)
                    } else {
                        0.0
                    };
                    dx <= 0.075 && dy <= 0.032
                }
        });
        let inside_multiword_label = flag_snapshot.iter().any(|other| {
            other.rect != reg.rect
                && other.text.trim().len() >= 4
                && ((other.kind == Kind::Label)
                    || (other.kind == Kind::Tag
                        && !(up == "MOS"
                            && other.text.trim().to_ascii_uppercase().ends_with("MOS"))))
                && overlaps(reg.rect, other.rect)
        });
        if adj_faceplate && !inside_multiword_label {
            reg.kind = Kind::Status;
            reg.remove = true;
            reg.engines_agreed = true;
        }
    }

    let removable_mos: Vec<BoxN> = regions
        .iter()
        .filter(|r| r.kind == Kind::Status && r.remove && r.text.trim().eq_ignore_ascii_case("MOS"))
        .map(|r| r.rect)
        .collect();
    for reg in &mut regions {
        if reg.kind != Kind::Tag {
            continue;
        }
        let trimmed = reg.text.trim_end();
        let upper = trimmed.to_ascii_uppercase();
        if !upper.ends_with("MOS") {
            continue;
        }
        if let Some(mos) = removable_mos
            .iter()
            .find(|&&m| overlaps(reg.rect, m) && m.x > reg.rect.x + 0.008)
        {
            let new_w = (mos.x - 0.001 - reg.rect.x).max(0.004);
            reg.rect.w = reg.rect.w.min(new_w);
            if let Some(prefix) = trimmed.get(..trimmed.len().saturating_sub(3)) {
                let stripped = prefix.trim_end();
                if !stripped.is_empty() {
                    reg.text = stripped.to_owned();
                }
            }
        }
    }

    regions
}

pub(crate) fn recognize_with_pdf(
    img: &DynamicImage,
    pdf_tokens: Vec<PdfTextToken>,
) -> Result<(Vec<Region>, f32)> {
    let _session = timing::start();
    let rgb = img.to_rgb8();
    let models = models_dir();
    let cache = models
        .as_deref()
        .and_then(|m| recognition_cache::Entry::for_input(&rgb, &pdf_tokens, m));
    if let Some(result) = cache.as_ref().and_then(|entry| entry.load()) {
        timing::cache_hit();
        return Ok(result);
    }
    let mut all_detections = Vec::new();
    let mut errors = Vec::new();

    if let Some(ref m) = models {
        match run_paddle_ocr(m, &rgb) {
            Ok(d) => all_detections.extend(d),
            Err(e) => errors.push(format!("Paddle PP-OCRv5: {e:#}")),
        }
        match run_ocrs(m, &rgb) {
            Ok(d) => all_detections.extend(d),
            Err(e) => errors.push(format!("OCRS: {e:#}")),
        }
    }

    for token in pdf_tokens {
        let char_boxes: Vec<BoxN> = token.chars.into_iter().map(|(_, b)| b).collect();
        if token.rect.valid() && !token.text.trim().is_empty() {
            all_detections.push(Detection {
                text: token.text,
                rect: token.rect,
                char_boxes,
                confidence: 1.0,
                engine: Engine::PdfNative,
            });
        }
    }

    let mut angle = 0.0_f32;
    let mut win_corroborators = Vec::new();
    match run_windows_ocr(img) {
        Ok((win_dets, win_angle)) => {
            angle = win_angle;
            if all_detections.is_empty() {
                all_detections.extend(win_dets);
            } else {
                win_corroborators = win_dets;
            }
        }
        Err(win_err) => {
            if all_detections.is_empty() {
                if errors.is_empty() {
                    return Err(win_err).context("Modelos OCR locais ausentes");
                }
                bail!("{}", errors.join(" | "));
            }
        }
    }

    if models.is_none() {
        timing::warning(
            "Modelos OCR locais indisponíveis; reconhecimento alternativo em uso.".into(),
        );
    }
    for error in &errors {
        timing::warning(format!("Reconhecimento parcial: {error}"));
    }
    let pills = detect_indicator_pill_boxes(&rgb);
    if let Some(ref m) = models {
        let _timing = timing::stage("scada_rescue");
        rescue_scada_variable_boxes(m, &rgb, &mut all_detections, &win_corroborators, &pills);
    }

    let verifier = models.as_deref().and_then(|m| ocrs_engine(m).ok());
    let _timing = timing::stage("fusion");
    let regions = fuse_detections_with_verifier(
        all_detections,
        &rgb,
        verifier.as_deref(),
        models.as_deref(),
        &win_corroborators,
        &pills,
    );
    // Never persist a degraded fallback result if a local model failed in this run.
    if errors.is_empty() {
        if let Some(cache) = cache {
            cache.store(&regions, angle);
        }
    }
    Ok((regions, angle))
}

pub fn analyze(page: &mut Page) -> Result<()> {
    let source_version = page.source.version()?;
    let original = ingest::load_native(&page.source)?;
    let cropped = processing::crop(&original, page.crop);
    let pdf_tokens = ingest::extract_pdf_text_tokens(&page.source, page.crop).unwrap_or_default();
    let (mut regions, angle) = recognize_with_pdf(&cropped, pdf_tokens)?;
    for r in &mut regions {
        r.rect = r.rect.global(page.crop);
        r.number_bbox = r.number_bbox.map(|b| b.global(page.crop));
    }
    anyhow::ensure!(
        page.source.version()? == source_version,
        "O arquivo de origem mudou durante o OCR. Tente novamente."
    );
    page.apply_ocr_result(regions, angle, source_version);
    if let Some(report) = timing::last_report() {
        page.warnings.extend(report.warnings);
    }
    Ok(())
}

pub type ManualUnitMatch = (String, BoxN);

/// Run focused local OCR on a user-drawn bounding box (`rect` in normalized full-image coordinates)
/// to recognize numeric values (including `NaN`/`NnN`) or split number + unit pairs without creating
/// unconfirmed generic rectangles.
pub fn recognize_manual_value_patch(
    rgb: &RgbImage,
    rect: BoxN,
) -> Option<(String, BoxN, Option<ManualUnitMatch>)> {
    let (w_u32, h_u32) = rgb.dimensions();
    let (w, h) = (w_u32 as usize, h_u32 as usize);
    if w < 16 || h < 16 || !rect.valid() {
        return None;
    }
    let (rx0, ry0, rx1, ry1) = rect.to_pixel_rect(w_u32, h_u32);
    let (rx0, ry0, rx1, ry1) = (rx0 as usize, ry0 as usize, rx1 as usize, ry1 as usize);
    let pad_x = (((rx1 - rx0) as f32) * 0.08).round().clamp(2.0, 10.0) as usize;
    let pad_y = (((ry1 - ry0) as f32) * 0.15).round().clamp(2.0, 10.0) as usize;
    let x0 = rx0.saturating_sub(pad_x);
    let y0 = ry0.saturating_sub(pad_y);
    let x1 = (rx1 + pad_x).min(w);
    let y1 = (ry1 + pad_y).min(h);
    let cw = x1.saturating_sub(x0) as u32;
    let ch = y1.saturating_sub(y0) as u32;
    if cw < 4 || ch < 4 {
        return None;
    }

    let (canvas, xform) = prepare_clean_ocr_patch(rgb, (x0, y0, cw, ch), 3, 24, (960, 360));
    let models = models_dir()?;
    let mut dets = run_paddle_single(&models, &canvas).unwrap_or_default();
    if !dets
        .iter()
        .any(|d| numeric::parse_numeric_reading(d.text.trim()).is_some())
    {
        dets.extend(run_ocrs(&models, &canvas).unwrap_or_default());
    }

    let (_, best_det, parsed, full_box) = dets
        .into_iter()
        .filter_map(|det| {
            let parsed = numeric::parse_numeric_reading(det.text.trim())?;
            let full_box = xform.map(det.rect)?;
            if !overlaps(full_box, rect) {
                return None;
            }
            let score = detection_score(&det);
            Some((score, det, parsed, full_box))
        })
        .max_by_key(|(score, ..)| *score)?;

    if parsed.has_unit_suffix {
        let mapped_det = Detection {
            rect: full_box,
            char_boxes: best_det
                .char_boxes
                .into_iter()
                .filter_map(|b| xform.map(b))
                .collect(),
            ..best_det
        };
        if let (Some(unit_str), Some((nb, ub))) = (
            parsed.unit_suffix.clone(),
            split_number_and_unit_geometry(&mapped_det, rgb, &parsed),
        ) {
            return Some((parsed.numeric_text, nb, Some((unit_str, ub))));
        }
        return None;
    }
    Some((parsed.numeric_text, full_box, None))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unqualified_valve_strokes_do_not_trigger_expensive_patch_recognition() {
        let image = RgbImage::from_pixel(400, 200, image::Rgb([217; 3]));
        let detections = vec![
            Detection {
                text: "LV-302".into(),
                rect: BoxN {
                    x: 0.5,
                    y: 0.3,
                    w: 0.18,
                    h: 0.03,
                },
                char_boxes: vec![],
                confidence: 0.99,
                engine: Engine::Paddle,
            },
            Detection {
                text: "1".into(),
                rect: BoxN {
                    x: 0.5,
                    y: 0.4,
                    w: 0.05,
                    h: 0.16,
                },
                char_boxes: vec![],
                confidence: 0.99,
                engine: Engine::Paddle,
            },
        ];
        let _session = timing::start();
        let regions = fuse_detections(detections, &image);
        assert!(!regions.iter().find(|r| r.text == "1").unwrap().remove);
        assert!(
            !last_timing_report()
                .unwrap()
                .stages
                .contains_key("windows_inference"),
            "A valve outline cannot qualify as a readout and must not schedule OCR patches"
        );
    }
    #[test]
    fn matching_integer_strokes_near_a_tag_require_a_real_readout_row() {
        let img = RgbImage::from_pixel(400, 200, image::Rgb([217, 217, 217]));
        let mut dets = Vec::new();
        for (text, rect) in [
            (
                "PT-201A",
                BoxN {
                    x: 0.5,
                    y: 0.30,
                    w: 0.18,
                    h: 0.06,
                },
            ),
            (
                "4",
                BoxN {
                    x: 0.5,
                    y: 0.5,
                    w: 0.05,
                    h: 0.1,
                },
            ),
            (
                "32",
                BoxN {
                    x: 0.20,
                    y: 0.7,
                    w: 0.06,
                    h: 0.06,
                },
            ),
            (
                "DegC",
                BoxN {
                    x: 0.28,
                    y: 0.7,
                    w: 0.1,
                    h: 0.06,
                },
            ),
            (
                "LV-302",
                BoxN {
                    x: 0.73,
                    y: 0.50,
                    w: 0.18,
                    h: 0.04,
                },
            ),
            (
                "0",
                BoxN {
                    x: 0.74,
                    y: 0.55,
                    w: 0.07,
                    h: 0.15,
                },
            ),
            (
                "%",
                BoxN {
                    x: 0.82,
                    y: 0.55,
                    w: 0.05,
                    h: 0.15,
                },
            ),
        ] {
            for engine in [Engine::Paddle, Engine::Ocrs] {
                dets.push(Detection {
                    text: text.into(),
                    rect,
                    char_boxes: vec![],
                    confidence: 0.99,
                    engine,
                });
            }
        }
        let regions = fuse_detections(dets, &img);
        assert!(
            !regions.iter().find(|r| r.text == "4").unwrap().remove,
            "A tag near a valve symbol must not authorize erasing its geometry"
        );
        assert!(
            regions.iter().find(|r| r.text == "32").unwrap().remove,
            "A genuine integer with an aligned engineering unit must remain removable"
        );
        assert!(
            !regions.iter().find(|r| r.text == "0").unwrap().remove,
            "An oversized valve-shaped integer must be reviewed even beside a percent sign"
        );
    }

    #[test]
    fn industrial_text_and_states_are_not_silently_erased() {
        for t in [
            "PT-201A",
            "TT-204",
            "P-201A",
            "FCV-205",
            "LIC-1042-17",
            "8P-UCP-1010",
        ] {
            assert_eq!(classify(t), Kind::Tag, "{t}");
        }
        for t in ["14.85", "-12.34", "+0,5", "1.2e-3", "−0.00"] {
            assert_eq!(classify(t), Kind::Value, "{t}");
        }
        // States and non-numeric identifiers must NEVER become removable Kind::Value
        for t in [
            "OPEN", "RUNNING", "BAD", "---", "CLOSED", "4P", "02:00:00", "50/100", "1.2.3",
        ] {
            assert_ne!(classify(t), Kind::Value, "{t}");
        }
        for t in ["barg", "°C", "m³/h", "%", "DegC", "m3/hr"] {
            assert_eq!(classify(t), Kind::Unit, "{t}");
        }
        for t in ["Vaso", "Caldeira", "U200", "Pressão"] {
            assert_eq!(classify(t), Kind::Label, "{t}");
        }
    }

    #[test]
    fn dual_engine_consensus_and_context_gate_auto_removal() {
        use image::Rgb;
        let img = RgbImage::from_pixel(400, 200, Rgb([217, 217, 217]));
        let dets = vec![
            // Instrument Tag + agreed reading + Unit -> auto remove = true
            Detection {
                text: "PT-201A".into(),
                rect: BoxN {
                    x: 0.10,
                    y: 0.20,
                    w: 0.12,
                    h: 0.06,
                },
                char_boxes: vec![],
                confidence: 0.95,
                engine: Engine::Paddle,
            },
            Detection {
                text: "14.85".into(),
                rect: BoxN {
                    x: 0.25,
                    y: 0.20,
                    w: 0.08,
                    h: 0.06,
                },
                char_boxes: vec![],
                confidence: 0.94,
                engine: Engine::Paddle,
            },
            Detection {
                text: "14,85".into(),
                rect: BoxN {
                    x: 0.25,
                    y: 0.20,
                    w: 0.08,
                    h: 0.06,
                },
                char_boxes: vec![],
                confidence: 0.90,
                engine: Engine::Ocrs,
            },
            Detection {
                text: "Bar".into(),
                rect: BoxN {
                    x: 0.35,
                    y: 0.20,
                    w: 0.05,
                    h: 0.06,
                },
                char_boxes: vec![],
                confidence: 0.95,
                engine: Engine::Paddle,
            },
            // Header/navigation number ("TELA 171"): even if agreed, NOT auto-removed!
            Detection {
                text: "TELA".into(),
                rect: BoxN {
                    x: 0.65,
                    y: 0.05,
                    w: 0.07,
                    h: 0.05,
                },
                char_boxes: vec![],
                confidence: 0.95,
                engine: Engine::Paddle,
            },
            Detection {
                text: "171".into(),
                rect: BoxN {
                    x: 0.73,
                    y: 0.05,
                    w: 0.05,
                    h: 0.05,
                },
                char_boxes: vec![],
                confidence: 0.95,
                engine: Engine::Paddle,
            },
            Detection {
                text: "171".into(),
                rect: BoxN {
                    x: 0.73,
                    y: 0.05,
                    w: 0.05,
                    h: 0.05,
                },
                char_boxes: vec![],
                confidence: 0.92,
                engine: Engine::Ocrs,
            },
            // Uncertain single-engine number ("99.9") near another unit -> remove = false for user review
            Detection {
                text: "99.9".into(),
                rect: BoxN {
                    x: 0.25,
                    y: 0.50,
                    w: 0.08,
                    h: 0.06,
                },
                char_boxes: vec![],
                confidence: 0.92,
                engine: Engine::Paddle,
            },
            Detection {
                text: "DegC".into(),
                rect: BoxN {
                    x: 0.35,
                    y: 0.50,
                    w: 0.06,
                    h: 0.06,
                },
                char_boxes: vec![],
                confidence: 0.92,
                engine: Engine::Paddle,
            },
        ];

        let regions = fuse_detections(dets, &img);
        let r14 = regions.iter().find(|r| r.text == "14.85").unwrap();
        assert!(r14.numeric_only);
        assert!(r14.engines_agreed);
        assert!(r14.remove);

        let r171 = regions.iter().find(|r| r.text == "171").unwrap();
        assert!(
            !r171.remove,
            "navigation number TELA 171 must stay protected"
        );

        let r99 = regions.iter().find(|r| r.text == "99.9").unwrap();
        assert!(r99.numeric_only);
        assert!(!r99.engines_agreed);
        assert!(
            !r99.remove,
            "single-engine candidate must stay unchecked for user review"
        );
    }

    #[test]
    #[ignore]
    fn validate_mp_separator_page_114() {
        use crate::model::{Settings, Source};
        let pdf_path = std::env::var_os("HMI_TEST_PDF")
            .map(PathBuf::from)
            .expect("Set HMI_TEST_PDF to the validation PDF before running ignored tests");
        if !pdf_path.is_file() {
            panic!("Missing PDF: {}", pdf_path.display());
        }
        let out_dir =
            std::env::temp_dir().join(format!("hmi-mp-separator-check-{}", std::process::id()));
        std::fs::create_dir_all(&out_dir).unwrap();

        let source = Source::Pdf {
            path: pdf_path,
            page: 113, // 1-based page 114
        };
        let mut page = Page::new(0, "MP SEPARATOR · Pág. 114".into(), source.clone());
        let thumb = ingest::load(&source, 1600).unwrap();
        let crop_box = ingest::largest_pdf_image_crop(&source)
            .ok()
            .flatten()
            .unwrap_or_else(|| processing::auto_crop(&thumb));
        page.set_crop(crop_box);

        analyze(&mut page).unwrap();

        let n_tag = page.regions.iter().filter(|r| r.kind == Kind::Tag).count();
        let n_unit = page.regions.iter().filter(|r| r.kind == Kind::Unit).count();
        let n_val_rm = page
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Value && r.remove)
            .count();
        let n_val_keep = page
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Value && !r.remove)
            .count();
        println!(
            "crop={:?} regions={} tags={} units={} values_remove={} values_review={}",
            page.crop,
            page.regions.len(),
            n_tag,
            n_unit,
            n_val_rm,
            n_val_keep
        );
        for r in &page.regions {
            println!(
                "  {:?} remove={} num_only={} agreed={} conf={:?} rect={:?} text={:?}",
                r.kind, r.remove, r.numeric_only, r.engines_agreed, r.confidence, r.rect, r.text
            );
        }

        let orig = ingest::load(&source, 3200).unwrap();
        let before = processing::crop(&orig, page.crop).to_rgb8();
        let settings = Settings {
            sharpness: false,
            deskew: false,
            ..Settings::default()
        };
        let processed = processing::clean_with_geometry(&orig, &page, &settings, None);
        let title_end = processed.geometry.title_end(processed.title_height);
        let after = processed.image;

        before.save(out_dir.join("before.png")).unwrap();
        after.save(out_dir.join("after.png")).unwrap();
        let fitted = processing::fit(
            &after,
            settings.size(),
            processing::dominant(&after),
            &settings,
        );
        let qa = crate::experion_theme::run_qa_gate(&fitted, settings.size(), title_end);
        println!("  qa_gate={qa:?}");
        fitted.save(out_dir.join("after_fitted.png")).unwrap();
        assert_eq!(qa.dimensions, (3072, 1806));
        assert!(!qa.experion_chrome_detected);
        assert!(qa.passed, "Page 114 QA Gate failed: {:?}", qa.reasons);

        let trim_dy = before.height().saturating_sub(after.height());
        let trim_dx = before.width().saturating_sub(after.width()) / 2;

        // Save zoomed comparison crops around key numeric fields (including -0.00 / Bar / DegC).
        let (bw, bh) = before.dimensions();
        for (crop_idx, r) in page
            .regions
            .iter()
            .filter(|r| {
                r.kind == Kind::Value
                    && (r.remove
                        || r.text.contains("0.00")
                        || r.text == "28"
                        || r.text == "13.28"
                        || r.text == "0.03"
                        || r.text == "0.98")
            })
            .take(12)
            .enumerate()
        {
            println!(
                "  crop field_{crop_idx}.png -> text={:?} remove={} agreed={}",
                r.text, r.remove, r.engines_agreed
            );
            let lr = r.rect.local(page.crop);
            let x0 = ((lr.x * bw as f32) as i32 - 30).clamp(0, bw as i32 - 1) as u32;
            let y0 = ((lr.y * bh as f32) as i32 - 20).clamp(0, bh as i32 - 1) as u32;
            let x1 =
                (((lr.x + lr.w) * bw as f32) as i32 + 95).clamp(x0 as i32 + 1, bw as i32) as u32;
            let y1 =
                (((lr.y + lr.h) * bh as f32) as i32 + 20).clamp(y0 as i32 + 1, bh as i32) as u32;
            let cw = x1 - x0;
            let ch = y1 - y0;
            let ax0 = x0
                .saturating_sub(trim_dx)
                .min(after.width().saturating_sub(1));
            let ay0 = y0
                .saturating_sub(trim_dy)
                .min(after.height().saturating_sub(1));
            let acw = cw.min(after.width() - ax0).max(1);
            let ach = ch.min(after.height() - ay0).max(1);
            let mut stacked = RgbImage::new(cw * 2 + 8, ch);
            let b_sub = image::imageops::crop_imm(&before, x0, y0, cw, ch).to_image();
            let a_sub = image::imageops::crop_imm(&after, ax0, ay0, acw, ach).to_image();
            image::imageops::replace(&mut stacked, &b_sub, 0, 0);
            image::imageops::replace(&mut stacked, &a_sub, cw as i64 + 8, 0);
            let resized = image::imageops::resize(
                &stacked,
                (stacked.width() * 3).min(1800),
                (stacked.height() * 3).min(900),
                image::imageops::FilterType::Nearest,
            );
            resized
                .save(out_dir.join(format!("field_{crop_idx}.png")))
                .unwrap();
        }
    }

    #[test]
    #[ignore]
    fn validate_electrostatic_treater_page_88() {
        use crate::model::{Settings, Source};
        let pdf_path = std::env::var_os("HMI_TEST_PDF")
            .map(PathBuf::from)
            .expect("Set HMI_TEST_PDF to the validation PDF before running ignored tests");
        if !pdf_path.is_file() {
            panic!("Missing PDF: {}", pdf_path.display());
        }
        let out_dir = std::env::temp_dir().join(format!("hmi-pro004-check-{}", std::process::id()));
        std::fs::create_dir_all(&out_dir).unwrap();

        let source = Source::Pdf {
            path: pdf_path,
            page: 87, // 1-based page 88: L2-11-PRO-004 ELECTROSTATIC TREATER
        };
        let mut page = Page::new(0, "ELECTROSTATIC TREATER · Pág. 88".into(), source.clone());
        let thumb = ingest::load(&source, 1600).unwrap();
        let crop_box = ingest::largest_pdf_image_crop(&source)
            .ok()
            .flatten()
            .unwrap_or_else(|| processing::auto_crop(&thumb));
        page.set_crop(crop_box);

        analyze(&mut page).unwrap();

        let n_tag = page.regions.iter().filter(|r| r.kind == Kind::Tag).count();
        let n_unit = page.regions.iter().filter(|r| r.kind == Kind::Unit).count();
        let n_val_rm = page
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Value && r.remove)
            .count();
        let n_val_keep = page
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Value && !r.remove)
            .count();
        println!(
            "crop={:?} regions={} tags={} units={} values_remove={} values_review={}",
            page.crop,
            page.regions.len(),
            n_tag,
            n_unit,
            n_val_rm,
            n_val_keep
        );
        for r in &page.regions {
            println!(
                "  {:?} remove={} num_only={} agreed={} conf={:?} rect={:?} text={:?}",
                r.kind, r.remove, r.numeric_only, r.engines_agreed, r.confidence, r.rect, r.text
            );
        }

        let orig = ingest::load(&source, 3200).unwrap();
        let before = processing::crop(&orig, page.crop).to_rgb8();
        let settings = Settings {
            sharpness: false,
            deskew: false,
            ..Settings::default()
        };
        let processed = processing::clean_with_geometry(&orig, &page, &settings, None);
        let title_end = processed.geometry.title_end(processed.title_height);
        let after = processed.image;

        before.save(out_dir.join("before.png")).unwrap();
        after.save(out_dir.join("after.png")).unwrap();
        let fitted = processing::fit(
            &after,
            settings.size(),
            processing::dominant(&after),
            &settings,
        );
        let qa = crate::experion_theme::run_qa_gate(&fitted, settings.size(), title_end);
        println!("  qa_gate={qa:?}");
        fitted.save(out_dir.join("after_fitted.png")).unwrap();
        assert_eq!(qa.dimensions, (3072, 1806));
        assert!(!qa.experion_chrome_detected);
        assert!(qa.passed, "Page 88 QA Gate failed: {:?}", qa.reasons);

        assert!(
            page.regions.iter().any(|r| r.kind == Kind::Value
                && r.numeric_only
                && r.remove
                && r.text.eq_ignore_ascii_case("nan")),
            "expected NaN reading to be confirmed for removal"
        );
        for expected in ["28", "-0", "0.28", "5", "3", "-1", "-4"] {
            assert!(
                page.regions.iter().any(|r| r.kind == Kind::Value
                    && r.numeric_only
                    && r.remove
                    && r.text == expected),
                "expected `{expected}` to be confirmed for removal"
            );
        }
        assert!(
            page.regions
                .iter()
                .filter(|r| r.kind == Kind::Unit)
                .all(|r| !r.remove),
            "engineering units must stay unremoved by default"
        );
        assert!(
            page.regions
                .iter()
                .all(|r| r.kind != Kind::Value || r.numeric_only),
            "all numeric readings on Page 88 must have confirmed bounds (no unbounded values)"
        );
    }

    #[test]
    #[ignore]
    fn validate_et_flash_vessel_page_119() {
        use crate::model::{Settings, Source};
        let pdf_path = std::env::var_os("HMI_TEST_PDF")
            .map(PathBuf::from)
            .expect("Set HMI_TEST_PDF to the validation PDF before running ignored tests");
        if !pdf_path.is_file() {
            panic!("Missing PDF: {}", pdf_path.display());
        }
        let out_dir =
            std::env::temp_dir().join(format!("hmi-et-flash-vessel-119-{}", std::process::id()));
        std::fs::create_dir_all(&out_dir).unwrap();

        let source = Source::Pdf {
            path: pdf_path,
            page: 118, // 1-based page 119: L3-11-PRO-004 ET FLASH VESSEL
        };
        let mut page = Page::new(0, "ET FLASH VESSEL · Pág. 119".into(), source.clone());
        let thumb = ingest::load(&source, 1600).unwrap();
        let crop_box = ingest::largest_pdf_image_crop(&source)
            .ok()
            .flatten()
            .unwrap_or_else(|| processing::auto_crop(&thumb));
        page.set_crop(crop_box);

        analyze(&mut page).unwrap();

        let n_tag = page.regions.iter().filter(|r| r.kind == Kind::Tag).count();
        let n_unit = page.regions.iter().filter(|r| r.kind == Kind::Unit).count();
        let n_val_rm = page
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Value && r.remove)
            .count();
        let n_val_keep = page
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Value && !r.remove)
            .count();
        let n_unbounded = page
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Value && !r.numeric_only)
            .count();
        println!(
            "crop={:?} regions={} tags={} units={} values_remove={} values_review={} unbounded={}",
            page.crop,
            page.regions.len(),
            n_tag,
            n_unit,
            n_val_rm,
            n_val_keep,
            n_unbounded
        );
        for r in &page.regions {
            println!(
                "  {:?} remove={} num_only={} agreed={} conf={:?} rect={:?} text={:?}",
                r.kind, r.remove, r.numeric_only, r.engines_agreed, r.confidence, r.rect, r.text
            );
        }

        let orig = ingest::load(&source, 3200).unwrap();
        let before = processing::crop(&orig, page.crop).to_rgb8();
        let settings = Settings {
            sharpness: false,
            deskew: false,
            ..Settings::default()
        };
        let processed = processing::clean_with_geometry(&orig, &page, &settings, None);
        let title_end = processed.geometry.title_end(processed.title_height);
        let after = processed.image;

        before.save(out_dir.join("before.png")).unwrap();
        after.save(out_dir.join("after.png")).unwrap();
        let fitted = processing::fit(
            &after,
            settings.size(),
            processing::dominant(&after),
            &settings,
        );
        let qa = crate::experion_theme::run_qa_gate(&fitted, settings.size(), title_end);
        println!("  qa_gate={qa:?}");
        fitted.save(out_dir.join("after_fitted.png")).unwrap();
        assert_eq!(qa.dimensions, (3072, 1806));
        assert!(!qa.experion_chrome_detected);
        assert!(qa.passed, "Page 119 QA Gate failed: {:?}", qa.reasons);

        assert_eq!(
            n_unbounded, 0,
            "Page 119 must have zero unbounded Kind::Value regions"
        );
        for expected in [
            "28", "0.33", "0.30", "1.80", "2.80", "0.15", "0.06", "0.28", "0.31", "0.0", "37",
            "4.01", "90.00", "10.00", "5", "0",
        ] {
            assert!(
                page.regions.iter().any(|r| r.kind == Kind::Value
                    && r.numeric_only
                    && r.remove
                    && r.text == expected),
                "expected `{expected}` to be confirmed for removal on Page 119"
            );
        }
        assert!(
            page.regions.iter().any(|r| r.kind == Kind::Value
                && r.numeric_only
                && r.remove
                && r.text.eq_ignore_ascii_case("nan")),
            "expected NaN reading to be confirmed for removal on Page 119"
        );
        assert!(
            page.regions
                .iter()
                .any(|r| r.kind == Kind::Status && r.remove && r.text.trim() == "02:00:00"),
            "expected dynamic timer `02:00:00` to be classified as removable Status on Page 119"
        );
        assert!(
            page.regions
                .iter()
                .filter(|r| matches!(
                    r.text.trim(),
                    "DegC" | "Barg" | "Bar" | "MMSCF" | "MMSCFD" | "ESD" | "PSD"
                ))
                .all(|r| !r.remove),
            "engineering units and static badges must stay unremoved"
        );
    }

    #[test]
    #[ignore]
    fn validate_compact_flotation_cell_1st_stage_c() {
        use crate::model::{Settings, Source};
        let pdf_path = std::env::var_os("HMI_TEST_PDF")
            .map(PathBuf::from)
            .expect("Set HMI_TEST_PDF to the validation PDF before running ignored tests");
        if !pdf_path.is_file() {
            panic!("Missing PDF: {}", pdf_path.display());
        }
        let out_dir =
            std::env::temp_dir().join(format!("hmi-cfc-1st-stage-c-{}", std::process::id()));
        std::fs::create_dir_all(&out_dir).unwrap();

        let source = Source::Pdf {
            path: pdf_path,
            page: 146, // 1-based page 147: L3-14-PRO-013 COMPACT FLOTATION CELL - 1ST STAGE C
        };
        let mut page = Page::new(
            0,
            "COMPACT FLOTATION CELL - 1ST STAGE C · Pág. 147".into(),
            source.clone(),
        );
        let thumb = ingest::load(&source, 1600).unwrap();
        let crop_box = ingest::largest_pdf_image_crop(&source)
            .ok()
            .flatten()
            .unwrap_or_else(|| processing::auto_crop(&thumb));
        page.set_crop(crop_box);

        analyze(&mut page).unwrap();

        let n_tag = page.regions.iter().filter(|r| r.kind == Kind::Tag).count();
        let n_unit = page.regions.iter().filter(|r| r.kind == Kind::Unit).count();
        let n_val_rm = page
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Value && r.remove)
            .count();
        let n_status_rm = page
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Status && r.remove)
            .count();
        let n_val_keep = page
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Value && !r.remove)
            .count();
        println!(
            "crop={:?} regions={} tags={} units={} values_remove={} status_remove={} values_review={}",
            page.crop,
            page.regions.len(),
            n_tag,
            n_unit,
            n_val_rm,
            n_status_rm,
            n_val_keep
        );
        for r in &page.regions {
            println!(
                "  {:?} remove={} num_only={} agreed={} conf={:?} rect={:?} text={:?}",
                r.kind, r.remove, r.numeric_only, r.engines_agreed, r.confidence, r.rect, r.text
            );
        }

        let orig = ingest::load(&source, 3200).unwrap();
        let before = processing::crop(&orig, page.crop).to_rgb8();
        let settings = Settings {
            sharpness: false,
            deskew: false,
            ..Settings::default()
        };
        let processed = processing::clean_with_geometry(&orig, &page, &settings, None);
        let title_end = processed.geometry.title_end(processed.title_height);
        let after = processed.image;

        before.save(out_dir.join("before.png")).unwrap();
        after.save(out_dir.join("after.png")).unwrap();
        let fitted = processing::fit(
            &after,
            settings.size(),
            processing::dominant(&after),
            &settings,
        );
        let qa = crate::experion_theme::run_qa_gate(&fitted, settings.size(), title_end);
        println!("  qa_gate={qa:?}");
        fitted.save(out_dir.join("after_fitted.png")).unwrap();
        assert_eq!(qa.dimensions, (3072, 1806));
        assert!(!qa.experion_chrome_detected);
        assert!(qa.passed, "Page 147 QA Gate failed: {:?}", qa.reasons);

        for expected in [
            "0", "0.0", "1.24", "1.17", "0.07", "0.88", "6.50", "11.00", "29", "60.00",
        ] {
            assert!(
                page.regions.iter().any(|r| r.kind == Kind::Value
                    && r.numeric_only
                    && r.remove
                    && r.text == expected),
                "expected `{expected}` to be confirmed for removal"
            );
        }
        let off_count = page
            .regions
            .iter()
            .filter(|r| r.kind == Kind::Status && r.remove && r.text.eq_ignore_ascii_case("OFF"))
            .count();
        assert!(
            off_count >= 3,
            "expected at least 3 removable OFF status boxes, got {off_count}"
        );
        assert!(
            page.regions
                .iter()
                .filter(|r| matches!(
                    r.text.trim(),
                    "STATUS" | "ABORT" | "EPCON TUNING" | "Barg" | "DegC" | "m3/hr" | "sm3/hr"
                ))
                .all(|r| !r.remove),
            "static buttons and engineering units must stay unremoved"
        );
        assert!(
            page.regions
                .iter()
                .all(|r| r.kind != Kind::Value || r.numeric_only),
            "all numeric readings on Page 147 must have confirmed bounds (no unbounded values)"
        );
    }

    #[test]
    #[ignore]
    fn validate_gas_dehydration_page_93() {
        use crate::model::{Settings, Source};
        let pdf_path = std::env::var_os("HMI_TEST_PDF")
            .map(PathBuf::from)
            .expect("Set HMI_TEST_PDF to the validation PDF before running ignored tests");
        if !pdf_path.is_file() {
            panic!("Missing PDF: {}", pdf_path.display());
        }
        let out_dir = std::env::temp_dir().join(format!("hmi-page93-check-{}", std::process::id()));
        std::fs::create_dir_all(&out_dir).unwrap();

        let source = Source::Pdf {
            path: pdf_path,
            page: 92, // 1-based page 93
        };
        let mut page = Page::new(0, "Page 93".into(), source.clone());
        let thumb = ingest::load(&source, 1600).unwrap();
        let crop_box = ingest::largest_pdf_image_crop(&source)
            .ok()
            .flatten()
            .unwrap_or_else(|| processing::auto_crop(&thumb));
        page.set_crop(crop_box);

        analyze(&mut page).unwrap();

        println!("crop={:?} regions={}", page.crop, page.regions.len());
        for r in &page.regions {
            println!(
                "  {:?} remove={} num_only={} agreed={} conf={:?} rect={:?} text={:?}",
                r.kind, r.remove, r.numeric_only, r.engines_agreed, r.confidence, r.rect, r.text
            );
        }

        let orig = ingest::load(&source, 3200).unwrap();
        let before = processing::crop(&orig, page.crop).to_rgb8();
        let settings = Settings::default();
        let processed = processing::clean_with_geometry(&orig, &page, &settings, None);
        let title_end = processed.geometry.title_end(processed.title_height);
        let after = processed.image;

        before.save(out_dir.join("before.png")).unwrap();
        after.save(out_dir.join("after.png")).unwrap();
        let fitted = processing::fit(
            &after,
            settings.size(),
            processing::dominant(&after),
            &settings,
        );
        let qa = crate::experion_theme::run_qa_gate(&fitted, settings.size(), title_end);
        println!("  full_qa_gate={qa:?}");
        fitted.save(out_dir.join("after_fitted.png")).unwrap();

        // Exercise the actual source-resolution review path, including title geometry.
        let preview_orig = ingest::load(&source, 4096).unwrap();
        let preview = crate::worker::render_preview(&page, preview_orig, &settings, false).unwrap();
        let proxy_clean = preview.normalized.as_ref().unwrap().to_rgb8();
        let proxy_qa = preview.qa_gate.unwrap();
        println!(
            "  proxy_dims={:?} proxy_qa_gate={proxy_qa:?}",
            proxy_clean.dimensions()
        );
        proxy_clean.save(out_dir.join("preview_after.png")).unwrap();
    }

    #[test]
    fn stage_label_not_joined_as_tag_and_zero_never_agrees_with_off_or_open() {
        assert_eq!(normalize_tag("STAGE 1 - PUMP A"), None);
        assert_eq!(
            normalize_tag("100-PT-101 A").as_deref(),
            Some("100-PT-101A")
        );
        assert_eq!(classify("bar(g)"), Kind::Unit);

        let zero = crate::numeric::parse_numeric_reading("0").unwrap();
        assert!(!patch_token_agrees(&zero, "OFF", true));
        assert!(!patch_token_agrees(&zero, "OPEN", true));
        assert!(patch_token_agrees(&zero, "0.0", true));
    }
}
