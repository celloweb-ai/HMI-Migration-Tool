mod last_good;
pub(crate) mod valve_alarms;
#[cfg(test)]
use crate::processing;
use crate::{
    ingest::{self, PdfTextToken},
    model::{BoxN, Kind, Page, Region},
    numeric::{self, ParsedNumeric},
};
use anyhow::{ensure, Context, Result};
use image::{DynamicImage, RgbImage};
use regex::Regex;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock,
    },
};

mod alarm_slots;
mod banner;
pub(crate) use alarm_slots::measuring_point;
pub(crate) use alarm_slots::printed;
mod context;
pub(crate) use context::{badge_interior, enclosure};
mod counts;
mod deskew;
mod device;
pub(crate) mod discrete_fields;
mod engine_cache;
mod field_checks;
mod fire_zones;
mod fusion;
mod indicators;
mod paddle;
mod page;
use fusion::fuse_detections_with_verifier;
pub(crate) use fusion::proven_bad_field;
mod modes;
pub(crate) use modes::proven_unread_cells;
mod overrides;
pub(crate) use overrides::canvas_override_frame;
pub(crate) mod inverse_fields;
mod level_tables;
mod local_fields;
mod metering;
pub(crate) mod progress;
mod qualified_readings;
pub(crate) use qualified_readings::retire_value_fragments;
mod readouts;
mod recognition_cache;
mod recovery;
mod refine;
mod runtime;
mod safety_badges;
mod setpoints;
mod side_readings;
mod suo;
mod symbols;
mod tag_lines;
mod timing;
pub(crate) use timing::last_report as last_timing_report;
pub(crate) fn clear_memory_cache() {
    recognition_cache::clear_memory();
    invalidate_recognition_identity();
}

// A frame can ask for the same identity once per page. Only the metadata
// digest is memoized. Worker-side model content proofs are never skipped.
const IDENTITY_TTL: std::time::Duration = std::time::Duration::from_millis(500);
static IDENTITY_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
thread_local! {
    static IDENTITY: std::cell::RefCell<Option<RecognitionIdentity>> = const { std::cell::RefCell::new(None) };
}

#[derive(PartialEq, Eq)]
struct RecognitionConfig {
    force_cpu: Option<std::ffi::OsString>,
    directml: Option<std::ffi::OsString>,
    generation: u64,
}
struct RecognitionIdentity {
    checked: std::time::Instant,
    config: RecognitionConfig,
    digest: Vec<u8>,
}

pub(crate) fn invalidate_recognition_identity() {
    IDENTITY_GENERATION.fetch_add(1, Ordering::AcqRel);
}

pub(crate) fn recognition_identity() -> Vec<u8> {
    current_identity(false)
}

/// Refresh this thread before a correctness gate, regardless of the UI TTL.
pub(crate) fn fresh_recognition_identity() -> Vec<u8> {
    current_identity(true)
}

fn current_identity(force: bool) -> Vec<u8> {
    let config = RecognitionConfig {
        force_cpu: std::env::var_os("HMI_MIGRATION_FORCE_CPU"),
        directml: std::env::var_os("HMI_MIGRATION_DIRECTML"),
        generation: IDENTITY_GENERATION.load(Ordering::Acquire),
    };
    IDENTITY.with_borrow_mut(|slot| {
        identity_at(slot, config, std::time::Instant::now(), force, models_dir)
    })
}

fn identity_at(
    slot: &mut Option<RecognitionIdentity>,
    config: RecognitionConfig,
    now: std::time::Instant,
    force: bool,
    resolve: impl FnOnce() -> Option<PathBuf>,
) -> Vec<u8> {
    if let Some(hit) = slot {
        if !force && hit.config == config && now.duration_since(hit.checked) < IDENTITY_TTL {
            return hit.digest.clone();
        }
    }
    let digest = recognition_digest(
        resolve().as_deref(),
        config.force_cpu.as_deref(),
        config.directml.as_deref(),
    );
    *slot = Some(RecognitionIdentity {
        checked: now,
        config,
        digest: digest.clone(),
    });
    digest
}

// Only the digest may be persisted in a session. Use native path bytes, including
// unpaired UTF-16 surrogates on Windows. A missing variable differs from an empty one.
fn recognition_digest(
    root: Option<&Path>,
    force_cpu: Option<&std::ffi::OsStr>,
    directml: Option<&std::ffi::OsStr>,
) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(b"oar-ocr-0.11.0/recognition-4\0");
    hash.update(paddle::ENGINE_ID);
    for value in [root.map(Path::as_os_str), force_cpu, directml] {
        match value {
            Some(v) => {
                let bytes = v.as_encoded_bytes();
                hash.update((bytes.len() as u64).to_le_bytes());
                hash.update(bytes);
            }
            None => hash.update(u64::MAX.to_le_bytes()),
        }
    }
    for name in paddle::ASSETS.into_iter().chain([
        "onnxruntime.dll",
        "directml/onnxruntime.dll",
        "directml/DirectML.dll",
    ]) {
        hash.update(name);
        hash.update([0]);
        // Only the metadata stamp is serialized, never a path or environment value.
        let stamp = root
            .and_then(|dir| {
                crate::model::source_revision::fingerprint(&dir.join(name))
                    .ok()
                    .flatten()
            })
            .and_then(|stamp| serde_json::to_vec(&stamp).ok());
        if let Some(bytes) = stamp {
            hash.update(bytes);
        }
        hash.update([0]);
    }
    hash.finalize().to_vec()
}

/// Worker-side content proof. UI validity checks use metadata; reusable raw OCR
/// additionally binds to the actual bytes of the detector, recognizer and dictionary.
pub(crate) fn recognition_content_identity() -> Vec<u8> {
    let Some(root) = models_dir() else {
        return b"ocr-assets-unavailable".to_vec();
    };
    let files = device::fingerprint_files(&root);
    engine_cache::ModelKey::read(&root, &files)
        .ok()
        .and_then(|key| serde_json::to_vec(&key).ok())
        .unwrap_or_else(|| b"ocr-assets-unavailable".to_vec())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
pub(crate) enum Engine {
    Paddle,
    LineRecognition,
    PdfNative,
}

#[derive(Clone, Debug)]
#[cfg_attr(test, derive(serde::Serialize, serde::Deserialize))]
struct Detection {
    text: String,
    rect: BoxN,
    #[cfg_attr(test, serde(default))]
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
    let normalized = text.trim().replace(['–', '—', '−'], "-");
    if numeric::parse_numeric_reading(&normalized).is_some() {
        return None;
    }
    static SPACED: OnceLock<Regex> = OnceLock::new();
    let expression = if normalized.contains(" - ") {
        tag_re()
    } else {
        SPACED.get_or_init(||Regex::new(r"(?i)\b[A-Z0-9]{1,7}\s*[-_]\s*[A-Z0-9]{1,7}(?:\s*[-_]\s*[A-Z0-9]+)?(?:[./][A-Z0-9]+)?\b").unwrap())
    };
    for found in expression.find_iter(&normalized) {
        let mut tag = found
            .as_str()
            .to_ascii_uppercase()
            .replace('_', "-")
            .replace(char::is_whitespace, "");
        if !tag.chars().any(|c| c.is_ascii_alphabetic()) || !tag.chars().any(|c| c.is_ascii_digit())
        {
            continue;
        }
        let suffix = &normalized[found.end()..];
        let part = suffix.split_whitespace().next().unwrap_or("");
        if suffix.starts_with(char::is_whitespace)
            && part.len() == 1
            && part.chars().all(|c| c.is_ascii_uppercase())
            && !normalized.contains(" - ")
        {
            tag.push_str(part);
        }
        return Some(tag);
    }
    None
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
    model_directories().into_iter().find(|directory| {
        directory.join("onnxruntime.dll").is_file()
            && paddle::ASSETS
                .iter()
                .all(|name| directory.join(name).is_file())
    })
}

fn model_directories() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("models"));
        }
    }
    #[cfg(debug_assertions)]
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("runtime/models"));
    candidates
}

pub fn verify_runtime() -> Result<()> {
    let models = models_dir().context("Modelos OCR ausentes; execute tools/fetch_assets.py")?;
    paddle::verify(&models)?;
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
    let dll = runtime::prepare(models)?;
    let env = ort::init_from(&dll)
        .map_err(|e| anyhow::anyhow!("Falha ao carregar ONNX Runtime {}: {e}", dll.display()))?
        .build()
        .map_err(|e| anyhow::anyhow!("Falha ao inicializar ambiente ONNX Runtime: {e}"))?;
    let _ = oar_ocr::core::inference::set_ort_environment(env.clone());
    let _ = ENV.set(env.clone());
    Ok(env)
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

pub(crate) fn detect_indicator_pill_boxes(rgb: &RgbImage) -> Vec<(usize, usize, usize, usize)> {
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    let scale = crate::cv::Scale::for_viewport(w, h);
    if w < 120 || h < 80 {
        return Vec::new();
    }
    let luma = crate::pixel_ops::luma;
    let sat = crate::pixel_ops::px_sat;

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
                && (scale.pixels(75.)..=scale.pixels(420.)).contains(&bw)
                && (scale.pixels(14.)..=scale.pixels(105.)).contains(&bh)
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

/// A complete discrete readout below an instrument status/command tag. Words alone never turn
/// prose into removable status; the source must also prove a bright field.
pub(crate) fn digital_state_field(
    rgb: &RgbImage,
    text: &str,
    rect: BoxN,
    anchors: impl Iterator<Item = BoxN>,
) -> Option<BoxN> {
    numeric::discrete_state_key(text)?;
    let (w, h) = rgb.dimensions();
    let (a, b, c, d) = rect.to_pixel_rect(w, h);
    let glyph = d - b;
    if !(8..=128).contains(&glyph) {
        return None;
    }
    let canvas = crate::pixel_ops::dominant(rgb);
    let (left, top, right, bottom) = discrete_fields::bright_frame(rgb, rect)
        .map(|field| {
            let (a, b, c, d) = field.to_pixel_rect(w, h);
            (a as usize, b as usize, c as usize, d as usize)
        })
        .or_else(|| {
            crate::experion_theme::control_frame(
                rgb,
                (a as usize, b as usize, c as usize, d as usize),
                canvas,
            )
        })?;
    let (fw, fh) = (right - left, bottom - top);
    if fh > glyph as usize * 3 || fw > glyph as usize * 12 || fw < fh * 2 {
        return None;
    }
    let inset = (fh / 6).clamp(2, 12);
    // An icon on the left and a right-aligned letter can occupy both edge
    // probes. Use the dominant bounded interior, so glyphs cannot choose
    // the field's surface or hide an otherwise valid status chamber.
    let surface = crate::pixel_ops::dominant(
        &image::imageops::crop_imm(
            rgb,
            (left + inset) as u32,
            (top + inset) as u32,
            (fw - inset * 2) as u32,
            (fh - inset * 2) as u32,
        )
        .to_image(),
    );
    if crate::pixel_ops::luma(surface) < 180
        || surface.iter().zip(canvas).all(|(a, b)| a.abs_diff(b) < 10)
    {
        return None;
    }
    let field = BoxN {
        x: left as f32 / w as f32,
        y: top as f32 / h as f32,
        w: fw as f32 / w as f32,
        h: fh as f32 / h as f32,
    };
    let gap = glyph as f32 / h as f32;
    anchors
        .filter(|tag| tag.valid())
        .any(|tag| {
            let above = tag.y + tag.h <= field.y + gap * 0.5
                && field.y - tag.y - tag.h <= gap * 2.
                && (tag.x + tag.w * 0.5 - field.x - field.w * 0.5).abs()
                    <= field.w.max(tag.w) * 0.65;
            // Status tables put the point tag at the start of the same row,
            // a static description in the middle and its closed field last.
            let same_row = tag.x + tag.w <= field.x
                && field.x - tag.x - tag.w <= field.w * 3.
                && (tag.y + tag.h * 0.5 - field.y - field.h * 0.5).abs()
                    <= field.h.max(tag.h) * 0.35;
            above || same_row
        })
        .then_some(field)
}

pub(crate) fn is_digital_state_tag(text: &str) -> bool {
    normalize_tag(text).is_some_and(|tag| {
        matches!(
            tag.split('-').next(),
            Some(
                "XY" | "XA"
                    | "XS"
                    | "XI"
                    | "II"
                    | "HS"
                    | "PS"
                    | "LS"
                    | "LA"
                    | "LAL"
                    | "LALL"
                    | "LAH"
                    | "LAHH"
                    | "PDAL"
                    | "PDAH"
                    | "PDALL"
                    | "PDAHH"
            )
        ) || {
            // The generic tag reader may return only its first three parts.
            // These four-part operating-mode/output tags need their suffix.
            let literal = text.trim().to_ascii_uppercase().replace(' ', "");
            let parts: Vec<_> = literal.split('-').collect();
            let selector_output = parts.len() == 4
                && parts[0] == "SY"
                && parts[3] == "OP"
                && parts[1..3].iter().all(|part| {
                    !part.is_empty() && part.len() <= 7 && part.chars().all(|c| c.is_ascii_digit())
                });
            selector_output
                || parts.len() == 4
                    && parts[2] == "OPT"
                    && parts[3] == "MOD"
                    && parts[..2].iter().all(|part| {
                        !part.is_empty()
                            && part.len() <= 7
                            && part.chars().all(|c| c.is_ascii_alphanumeric())
                    })
        }
    })
}

pub(crate) fn is_measurement_tag(text: &str) -> bool {
    normalize_tag(text).is_some_and(|tag| {
        matches!(
            tag.split('-').next().unwrap_or(""),
            "PI" | "PIC"
                | "PDI"
                | "PDIC"
                | "PDRC"
                | "PRC"
                | "TI"
                | "TIC"
                | "FI"
                | "FIC"
                | "FQI"
                | "LI"
                | "LIC"
                | "LIT"
                | "LT"
                | "AI"
                | "AIC"
                | "VI"
                | "ZI"
                | "II"
                | "IIC"
                | "IC"
                | "EI"
                | "EIC"
                | "SI"
                | "PY"
        )
    })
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
        crate::cv::ink::split_number_unit_by_ink_projection(rgb, rect, num_non_ws, unit_non_ws)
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
    let (nb_up, ub_up) = crate::cv::ink::split_number_unit_by_ink_projection(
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
        if h_nws[i..i + n_nws.len()]
            .iter()
            .zip(&n_nws)
            .all(|(a, b)| a.eq_ignore_ascii_case(b))
        {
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
    let (unit_start, unit_end) =
        find_non_ws_char_range(&norm_full, unit_text, num_end).or_else(|| {
            if unit_text.eq_ignore_ascii_case("lph") {
                find_non_ws_char_range(&norm_full, "Iph", num_end)
            } else {
                None
            }
        })?;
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

    let character_boundary = || -> Option<(BoxN, BoxN)> {
        let boxes: Vec<_> = if det.char_boxes.len() == text_non_ws {
            det.char_boxes.clone()
        } else if det.char_boxes.len() == norm_full.chars().count() {
            norm_full
                .chars()
                .zip(&det.char_boxes)
                .filter_map(|(c, r)| (!c.is_whitespace()).then_some(*r))
                .collect()
        } else {
            return None;
        };
        let last = *boxes.get(num_end.checked_sub(1)?)?;
        let first = *boxes.get(unit_start)?;
        let pair = union_boxes(&[last, first])?;
        let (w, h) = rgb.dimensions();
        let (a, b, c, d) = pair.to_pixel_rect(w, h);
        if u64::from(c - a) * u64::from(d - b) > 65_536 {
            return None;
        }
        let patch = image::imageops::crop_imm(rgb, a, b, c - a, d - b).to_image();
        let background = crate::pixel_ops::dominant(&patch);
        let contrast = |p: [u8; 3]| p.iter().zip(background).any(|(a, b)| a.abs_diff(b) > 16);
        let left = (((last.x + last.w * 0.5) * w as f32).ceil() as u32).clamp(a, c);
        let right = (((first.x + first.w * 0.5) * w as f32).floor() as u32).clamp(a, c);
        if right <= left + 2 {
            return None;
        }
        let rows: Vec<_> = (b..d)
            .filter(|&y| {
                (a..c).filter(|&x| contrast(rgb.get_pixel(x, y).0)).count() * 10
                    < (c - a) as usize * 9
            })
            .collect();
        if rows.len() < 3 {
            return None;
        }
        let ink: Vec<_> = (left..right)
            .map(|x| {
                rows.iter()
                    .filter(|&&y| contrast(rgb.get_pixel(x, y).0))
                    .count()
            })
            .collect();
        let target = (last.x + last.w + first.x) * 0.5 * w as f32;
        let mut gaps = Vec::new();
        let mut start = 0;
        while start < ink.len() {
            if ink[start] != 0 {
                start += 1;
                continue;
            }
            let mut end = start + 1;
            while end < ink.len() && ink[end] == 0 {
                end += 1;
            }
            if ink[..start].iter().sum::<usize>() >= 3 && ink[end..].iter().sum::<usize>() >= 3 {
                gaps.push((left + start as u32, left + end as u32));
            }
            start = end;
        }
        let (numeric_right, unit_left) = gaps.into_iter().min_by(|&(a, b), &(c, d)| {
            (((a + b) as f32 * 0.5) - target)
                .abs()
                .total_cmp(&(((c + d) as f32 * 0.5) - target).abs())
        })?;
        #[cfg(test)]
        if std::env::var_os("HMI_DEBUG_FIELD_READOUTS").is_some() {
            eprintln!(
                "CHARACTER BOUNDARY {} {:?} gap {:?} background {:?}",
                det.text,
                pair,
                (numeric_right, unit_left),
                background
            );
        }
        let (mut number, mut unit) = split_by_char_boxes()?;
        number.w = numeric_right as f32 / w as f32 - number.x;
        let right = unit.x + unit.w;
        unit.x = unit_left as f32 / w as f32;
        unit.w = right - unit.x;
        (number.valid() && unit.valid() && number.x + number.w <= unit.x).then_some((number, unit))
    };

    // For raster OCR detections without a stripped prefix, prefer the exact geometric ink-column
    // valley from the rendered image so CTC grids never trim adjacent unit glyphs (`0.0 MMSCFD`).
    let right_chars = text_non_ws.saturating_sub(num_non_ws);
    if det.engine != Engine::PdfNative {
        if let Some((number, mut unit)) =
            split_number_unit_with_upscale_fallback(rgb, det.rect, num_non_ws, right_chars)
        {
            if unit_end == text_non_ws
                && split_by_char_boxes().is_some_and(|(_, characters)| {
                    (characters.x - unit.x).abs() * rgb.width() as f32
                        > det.rect.h * rgb.height() as f32 * 0.5
                })
            {
                // Touching letters within the unit can make an inter-digit
                // space look like the token boundary. Character boxes locate
                // the two bordering glyphs; their actual ink valley must agree.
                return character_boundary();
            }
            if unit_end < text_non_ws {
                // A trailing mode letter belongs to a separate badge, not to
                // the unit's protection mask. Require its actual ink boundary.
                let (_, badge) = split_number_unit_with_upscale_fallback(
                    rgb,
                    unit,
                    unit_non_ws,
                    text_non_ws - unit_end,
                )?;
                unit.w = badge.x - unit.x;
                if !unit.valid() {
                    return None;
                }
            }
            return Some((number, unit));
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

fn trailing_mode_badge(
    det: &Detection,
    rgb: &RgbImage,
    parsed: &ParsedNumeric,
) -> Option<Detection> {
    let text = numeric::normalize_minus(det.text.trim());
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let (_, end) = find_non_ws_char_range(&text, parsed.unit_suffix.as_deref()?, 0)?;
    let suffix: String = compact.chars().skip(end).collect();
    if suffix.is_empty() || !numeric::is_scada_mode_badge(&suffix) {
        return None;
    }
    let count = compact.chars().count();
    let rect = if det.char_boxes.len() == count {
        union_boxes(&det.char_boxes[end..])?
    } else {
        split_number_unit_with_upscale_fallback(rgb, det.rect, end, count - end)?.1
    };
    Some(Detection {
        text: suffix,
        rect,
        char_boxes: vec![],
        confidence: det.confidence,
        engine: det.engine,
    })
}

fn expand_detection(det: &Detection, rgb: &RgbImage) -> Vec<Candidate> {
    if let Some(parts) = setpoints::expand(det, rgb) {
        return parts;
    }
    expand_detection_with_reading(det, rgb, numeric::parse_numeric_reading(det.text.trim()))
}

fn expand_detection_with_reading(
    det: &Detection,
    rgb: &RgbImage,
    reading: Option<ParsedNumeric>,
) -> Vec<Candidate> {
    let trimmed = det.text.trim();
    if trimmed.is_empty() {
        return vec![];
    }

    // Split numeric + unit when possible; otherwise keep for manual review if unprovable.
    if let Some(parsed) = reading {
        if parsed.has_unit_suffix {
            if let (Some((num_box, unit_box)), Some(unit_str)) = (
                split_number_and_unit_geometry(det, rgb, &parsed),
                parsed.unit_suffix.as_ref(),
            ) {
                let standalone_parsed = numeric::parse_numeric_reading(&parsed.numeric_text);
                let tight_parent = union_boxes(&[num_box, unit_box]).or(Some(det.rect));
                let badge = trailing_mode_badge(det, rgb, &parsed);
                let mut parts = vec![
                    Candidate {
                        region: Region {
                            manual: false,
                            remove: false,
                            numeric_only: true,
                            number_bbox: Some(num_box),
                            confidence: Some(det.confidence),
                            independently_confirmed: false,
                            uid: crate::model::new_region_id(),
                            removal_requested: false,
                            review_choice: None,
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
                            independently_confirmed: false,
                            uid: crate::model::new_region_id(),
                            removal_requested: false,
                            review_choice: None,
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
                if let Some(badge) = badge {
                    parts.extend(expand_detection(&badge, rgb));
                }
                return parts;
            } else {
                // Unable to prove clean separation between number and unit: do NOT mark `numeric_only`.
                return vec![Candidate {
                    region: Region {
                        manual: false,
                        remove: false,
                        numeric_only: false,
                        number_bbox: None,
                        confidence: Some(det.confidence),
                        independently_confirmed: false,
                        uid: crate::model::new_region_id(),
                        removal_requested: false,
                        review_choice: None,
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
                independently_confirmed: false,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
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
            for suffix in crate::domain_profile::OVERRIDE_SUFFIXES {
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
                crate::cv::ink::find_dark_prefix_before_faint_suffix(rgb, det.rect).or_else(|| {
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
                            independently_confirmed: false,
                            uid: crate::model::new_region_id(),
                            removal_requested: false,
                            review_choice: None,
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
                            independently_confirmed: false,
                            uid: crate::model::new_region_id(),
                            removal_requested: false,
                            review_choice: None,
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
            independently_confirmed: false,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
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

/// Deduplication is stricter than the overlap used to find nearby evidence.
/// Two different labels can share padded detection margins at a tile edge.
fn same_occurrence(a: BoxN, b: BoxN) -> bool {
    a.iou(b) > 0.45
        || (a.contains_center(b)
            && b.contains_center(a)
            && a.w.min(b.w) >= a.w.max(b.w) * 0.5
            && a.h.min(b.h) >= a.h.max(b.h) * 0.5)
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
                                    uid: crate::model::new_region_id(),
                                    removal_requested: false,
                                    review_choice: None,
                                    independently_confirmed: ids
                                        .iter()
                                        .any(|&id| regions[id].independently_confirmed),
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

pub(crate) fn recognize_with_pdf(
    img: &DynamicImage,
    pdf_tokens: Vec<PdfTextToken>,
    cancel: &AtomicBool,
) -> Result<(Vec<Region>, Option<f32>)> {
    check_cancel(cancel)?;
    let _session = timing::start();
    let original_rgb = img.to_rgb8();
    let mut rgb = std::borrow::Cow::Borrowed(&original_rgb);
    let models = models_dir();
    let cache = models
        .as_deref()
        .and_then(|models| recognition_cache::Entry::for_input(&rgb, &pdf_tokens, models));
    if let Some(mut result) = cache.as_ref().and_then(|entry| entry.load()) {
        check_cancel(cancel)?;
        timing::cache_hit();
        if result.1.is_none() {
            timing::warning("Inclinação indeterminada: confira o ajuste manual.".into());
        }
        refine::apply(&rgb, &mut result.0, models.as_deref(), cancel)?;
        return Ok(result);
    }
    let mut detections = Vec::new();
    for token in &pdf_tokens {
        if token.rect.valid() && !token.text.trim().is_empty() {
            detections.push(Detection {
                text: numeric::normalize_ocr_text(&token.text),
                rect: token.rect,
                char_boxes: token.chars.iter().map(|(_, rect)| *rect).collect(),
                confidence: 1.,
                engine: Engine::PdfNative,
            });
        }
    }
    let pills;
    let mut complete = true;
    if let Some(models) = &models {
        match paddle::page(models, &rgb, &pdf_tokens, cancel) {
            Ok(raster) => detections.extend(raster),
            Err(error) if cancel.load(Ordering::Relaxed) => return Err(error),
            Err(error) if !detections.is_empty() => {
                complete = false;
                timing::warning(format!("OCR raster incompleto: {error:#}"));
            }
            Err(error) => return Err(error),
        }
        check_cancel(cancel)?;
        banner::recover(models, &original_rgb, &mut detections, cancel)?;
        let inverse = inverse_fields::Plan::from_detections(&original_rgb, &detections);
        if inverse.limited {
            complete = false;
            timing::warning("Revisão de campos invertidos excedeu o limite.".into());
        }
        inverse.apply(rgb.to_mut());
        pills = detect_indicator_pill_boxes(&rgb);
        // Look for missed rows from the source layout before deciding roles.
        // On inference failure this page must not enter the completed cache.
        detections.extend(
            indicators::recover(models, &rgb, &detections, &pills, cancel)
                .context("OCR parcial na conferência de indicadores")?,
        );
        if let Err(error) = counts::verify(models, &original_rgb, &mut detections, cancel) {
            check_cancel(cancel)?;
            complete = false;
            timing::warning(format!(
                "Releitura incompleta das legendas de MOS: {error:#}"
            ));
        }
        match safety_badges::recover(models, &rgb, &detections, cancel) {
            Ok(seals) => detections.extend(seals),
            Err(error) => {
                check_cancel(cancel)?;
                complete = false;
                timing::warning(format!("Revisão de selos incompleta: {error:#}"));
            }
        }
        fusion::normalize_volume_zeros(&mut detections, &rgb, &pills);
        match paddle::confirmations(models, &rgb, &detections, &pills, cancel) {
            Ok(lines) => detections.extend(lines),
            Err(error) => {
                check_cancel(cancel)?;
                complete = false;
                timing::warning(format!("Confirmação numérica incompleta: {error:#}"));
            }
        }
        match modes::recover(models, &rgb, &detections, cancel) {
            Ok(readings) => detections.extend(readings),
            Err(error) => {
                check_cancel(cancel)?;
                complete = false;
                timing::warning(format!("Revisão de modos incompleta: {error:#}"));
            }
        }
        match recovery::recover_percent_readings(models, &rgb, &detections, cancel) {
            Ok(readings) => detections.extend(readings),
            Err(error) => {
                check_cancel(cancel)?;
                complete = false;
                timing::warning(format!("Revisão de percentuais incompleta: {error:#}"));
            }
        }
        match readouts::recover(models, &rgb, &detections, &pills, cancel) {
            Ok(readings) => readings.apply(&mut detections),
            Err(error) => {
                check_cancel(cancel)?;
                complete = false;
                timing::warning(format!("Revisão de campos numéricos incompleta: {error:#}"));
            }
        }
        if let Err(error) = level_tables::recover(models, &rgb, &mut detections, cancel) {
            check_cancel(cancel)?;
            complete = false;
            timing::warning(format!("Revisão de tabelas de nível incompleta: {error:#}"));
        }
        if let Err(error) = discrete_fields::recover(models, &rgb, &mut detections, cancel) {
            check_cancel(cancel)?;
            complete = false;
            timing::warning(format!("Revisão de campos discretos incompleta: {error:#}"));
        }
        // Override badges can be absent from page OCR. Recover them after
        // numeric fields so the independent tag/readout context is available.
        match overrides::recover(models, &rgb, &detections, cancel) {
            Ok(readings) => detections.extend(readings),
            Err(error) => {
                check_cancel(cancel)?;
                complete = false;
                timing::warning(format!("Revisão de inibições incompleta: {error:#}"));
            }
        }
    } else {
        anyhow::bail!("OCR incompleto: modelos PaddleOCR ausentes; execute tools/fetch_assets.py");
    }
    check_cancel(cancel)?;
    if !complete {
        let warnings = timing::last_report()
            .map(|r| r.warnings.join(" · "))
            .unwrap_or_default();
        anyhow::bail!("OCR parcial. Repita a análise. {warnings}");
    }
    let regions = {
        check_cancel(cancel)?;
        let _timing = timing::stage("fusion");
        let mut rows = fuse_detections_with_verifier(detections, &rgb, &pills);
        field_checks::verify(
            models.as_deref().context("Modelos OCR ausentes")?,
            &rgb,
            &mut rows,
            cancel,
        )?;
        rows
    };
    let angle = {
        let _timing = timing::stage("deskew_cv");
        deskew::estimate(&rgb)
    };
    if angle.is_none() {
        timing::warning("Inclinação indeterminada: confira o ajuste manual.".into());
    }
    check_cancel(cancel)?;
    if let Some(cache) = cache {
        cache.store(&regions, angle);
    }
    let mut regions = regions;
    // Match the immutable source used by the cache-hit path. Contrast patches
    // are detection hints, not evidence of the original plate or unit geometry.
    refine::apply(&original_rgb, &mut regions, models.as_deref(), cancel)?;
    Ok((regions, angle))
}

pub fn analyze(page: &mut Page) -> Result<()> {
    analyze_with_cancel(page, &AtomicBool::new(false))
}
pub(super) fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    ensure!(!cancel.load(Ordering::Relaxed), "Processamento cancelado");
    Ok(())
}
pub fn analyze_with_cancel(page: &mut Page, cancel: &AtomicBool) -> Result<()> {
    #[cfg(test)]
    TEST_ANALYSES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    check_cancel(cancel)?;
    let source_version = page.source.version()?;
    let recognition = fresh_recognition_identity();
    let original = ingest::load_native(&page.source)?;
    check_cancel(cancel)?;
    let cropped = crate::image_geometry::crop(&original, page.crop);
    let pdf_tokens = ingest::extract_pdf_text_tokens(&page.source, page.crop)?;
    let (mut regions, angle) = recognize_with_pdf(&cropped, pdf_tokens, cancel)?;
    for r in &mut regions {
        r.rect = r.rect.global(page.crop);
        r.number_bbox = r.number_bbox.map(|b| b.global(page.crop));
    }
    anyhow::ensure!(
        page.source.version()? == source_version,
        "O arquivo de origem mudou durante o OCR. Tente novamente."
    );
    anyhow::ensure!(
        fresh_recognition_identity() == recognition,
        "O reconhecimento mudou durante o OCR. Tente novamente."
    );
    check_cancel(cancel)?;
    page.apply_ocr_result(regions, angle.unwrap_or(0.), source_version);
    if let Some(report) = timing::last_report() {
        page.warnings.extend(report.warnings);
    }
    Ok(())
}
#[cfg(test)]
pub(crate) static TEST_ANALYSES: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
#[test]
fn a_cancelled_ocr_request_never_reads_or_changes_the_page() {
    let mut page = Page::new(
        0,
        "cancelled".into(),
        crate::model::Source::Image("missing.bmp".into()),
    );
    let before = serde_json::to_vec(&page).unwrap();
    let cancel = AtomicBool::new(true);
    let error = analyze_with_cancel(&mut page, &cancel).unwrap_err();
    assert!(error.to_string().contains("cancelado"));
    assert_eq!(serde_json::to_vec(&page).unwrap(), before);
    assert!(recognize_with_pdf(&DynamicImage::new_rgb8(32, 32), vec![], &cancel).is_err());
}

pub type ManualUnitMatch = (String, BoxN);

/// Run focused local OCR on a user-drawn bounding box (`rect` in normalized full-image coordinates)
/// to recognize numeric values (including `NaN`/`NnN`) or split number + unit pairs without creating
/// unconfirmed generic rectangles.
pub fn recognize_manual_value_patch(
    original: &DynamicImage,
    rect: BoxN,
) -> Result<Option<(String, BoxN, Option<ManualUnitMatch>)>> {
    if !rect.valid() {
        return Ok(None);
    }
    let (x0, y0, x1, y1) = rect.to_pixel_rect(original.width(), original.height());
    let rgb = original.crop_imm(x0, y0, x1 - x0, y1 - y0).to_rgb8();
    let parent = BoxN {
        x: x0 as f32 / original.width() as f32,
        y: y0 as f32 / original.height() as f32,
        w: (x1 - x0) as f32 / original.width() as f32,
        h: (y1 - y0) as f32 / original.height() as f32,
    };
    let Some((text, number, unit)) = recognize_manual_rgb_patch(&rgb, BoxN::default())? else {
        return Ok(None);
    };
    Ok(Some((
        text,
        number.global(parent),
        unit.map(|(text, rect)| (text, rect.global(parent))),
    )))
}

fn recognize_manual_rgb_patch(
    rgb: &RgbImage,
    rect: BoxN,
) -> Result<Option<(String, BoxN, Option<ManualUnitMatch>)>> {
    let (w_u32, h_u32) = rgb.dimensions();
    let (w, h) = (w_u32 as usize, h_u32 as usize);
    if w < 16 || h < 16 || !rect.valid() {
        return Ok(None);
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
        return Ok(None);
    }

    let (canvas, xform) = prepare_clean_ocr_patch(rgb, (x0, y0, cw, ch), 3, 24, (960, 360));
    let models = models_dir().context("Modelos PaddleOCR indisponíveis")?;
    let dets = paddle::lines(&models, &canvas, &[BoxN::default()])?;

    let Some((_, best_det, parsed, full_box)) = dets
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
        .max_by_key(|(score, ..)| *score)
    else {
        return Ok(None);
    };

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
            return Ok(Some((parsed.numeric_text, nb, Some((unit_str, ub)))));
        }
        return Ok(None);
    }
    Ok(Some((parsed.numeric_text, full_box, None)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_model_lookup_has_no_checkout_fallback() {
        let dirs = model_directories();
        let exe = std::env::current_exe().unwrap();
        assert_eq!(dirs[0], exe.parent().unwrap().join("models"));
        assert!(dirs.iter().all(|d| d.is_absolute()));
        assert_eq!(dirs.len(), if cfg!(debug_assertions) { 2 } else { 1 });
    }

    #[test]
    fn ui_identity_skips_repeated_io_but_rechecks_expiry_settings_and_critical_gates() {
        let mut slot = None;
        let now = std::time::Instant::now();
        let scans = std::cell::Cell::new(0);
        let mut read = |at, generation, cpu: Option<&str>, force| {
            let config = RecognitionConfig {
                force_cpu: cpu.map(Into::into),
                directml: None,
                generation,
            };
            identity_at(&mut slot, config, at, force, || {
                scans.set(scans.get() + 1);
                None
            })
        };
        let initial = read(now, 1, None, false);
        for frame in 1..30 {
            assert_eq!(
                read(
                    now + std::time::Duration::from_millis(frame * 16),
                    1,
                    None,
                    false
                ),
                initial
            );
        }
        assert_eq!(scans.get(), 1);
        let expired = now + IDENTITY_TTL;
        assert_eq!(read(expired, 1, None, false), initial);
        assert_eq!(scans.get(), 2);
        let cpu = read(expired, 1, Some("1"), false);
        assert_ne!(cpu, initial);
        assert_eq!(scans.get(), 3);
        assert_eq!(read(expired, 2, Some("1"), false), cpu);
        assert_eq!(scans.get(), 4);
        assert_eq!(read(expired, 2, Some("1"), true), cpu);
        assert_eq!(scans.get(), 5);
    }

    #[test]
    fn saved_recognition_is_a_digest_without_model_paths() {
        use crate::{
            model::{Settings, Source},
            session,
        };
        let file = std::env::temp_dir().join(format!(
            "ocr-private-{}-{}.pivision",
            std::process::id(),
            crate::model::new_region_id()
        ));
        let page = Page::new(0, "Sample".into(), Source::Image("sample.png".into()));
        let expected = page.analysis_recognition.clone().unwrap();
        session::write_session_file(&file, &[page], &Settings::default()).unwrap();
        let session: session::Session =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        std::fs::remove_file(file).unwrap();
        let bytes = session.pages[0].analysis_recognition.as_deref().unwrap();
        assert_eq!(bytes.len(), 32);
        assert_eq!(bytes, expected);
        assert!(!bytes.windows(b"models".len()).any(|w| w == b"models"));
    }

    #[cfg(windows)]
    #[test]
    fn recognition_hash_preserves_non_unicode_path_and_environment_identity() {
        use std::{
            ffi::{OsStr, OsString},
            os::windows::ffi::OsStringExt,
        };
        let first = OsString::from_wide(&[0xd800]);
        let second = OsString::from_wide(&[0xd801]);
        let root = Path::new(&first);
        let bytes = recognition_digest(Some(root), Some(&first), None);
        assert_eq!(bytes.len(), 32);
        assert_ne!(
            bytes,
            recognition_digest(Some(Path::new(&second)), Some(&first), None)
        );
        assert_ne!(bytes, recognition_digest(Some(root), Some(&second), None));
        assert_ne!(
            bytes,
            recognition_digest(Some(root), Some(&first), Some(OsStr::new("")))
        );
    }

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
        let regions =
            fuse_detections_with_verifier(detections, &image, &detect_indicator_pill_boxes(&image));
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
            for engine in [Engine::Paddle, Engine::LineRecognition] {
                dets.push(Detection {
                    text: text.into(),
                    rect,
                    char_boxes: vec![],
                    confidence: 0.99,
                    engine,
                });
            }
        }
        let regions = fuse_detections_with_verifier(dets, &img, &detect_indicator_pill_boxes(&img));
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
    fn cropped_recognition_consensus_and_context_gate_auto_removal() {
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
                engine: Engine::LineRecognition,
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
                engine: Engine::LineRecognition,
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

        let regions = fuse_detections_with_verifier(dets, &img, &detect_indicator_pill_boxes(&img));
        let r14 = regions.iter().find(|r| r.text == "14.85").unwrap();
        assert!(r14.numeric_only);
        assert!(r14.independently_confirmed);
        assert!(r14.remove);

        let r171 = regions.iter().find(|r| r.text == "171").unwrap();
        assert!(
            !r171.remove,
            "navigation number TELA 171 must stay protected"
        );

        let r99 = regions.iter().find(|r| r.text == "99.9").unwrap();
        assert!(r99.numeric_only);
        assert!(!r99.independently_confirmed);
        assert!(
            !r99.remove,
            "single-engine candidate must stay unchecked for user review"
        );
    }

    // These five operator-selected fixtures validate a specific figure,
    // separate from the composite-page automatic crop regression tests.
    fn reference_figure(source: &crate::model::Source) -> crate::model::BoxN {
        ingest::suggest_pdf_figure_crop(source)
            .unwrap()
            .expect("Expected one dominant reference figure")
    }

    #[test]
    #[ignore = "Requires HMI_TEST_PDF with the external validation document and OCR assets"]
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
        page.set_crop(reference_figure(&source));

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
                r.kind,
                r.remove,
                r.numeric_only,
                r.independently_confirmed,
                r.confidence,
                r.rect,
                r.text
            );
        }

        let orig = ingest::load(&source, 3200).unwrap();
        let before = crate::image_geometry::crop(&orig, page.crop).to_rgb8();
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
            crate::pixel_ops::dominant(&after),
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
                r.text, r.remove, r.independently_confirmed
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
    #[ignore = "Requires HMI_TEST_PDF with the external validation document and OCR assets"]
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
        page.set_crop(reference_figure(&source));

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
                r.kind,
                r.remove,
                r.numeric_only,
                r.independently_confirmed,
                r.confidence,
                r.rect,
                r.text
            );
        }

        let orig = ingest::load(&source, 3200).unwrap();
        let before = crate::image_geometry::crop(&orig, page.crop).to_rgb8();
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
            crate::pixel_ops::dominant(&after),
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
    #[ignore = "Requires HMI_TEST_PDF with the external validation document and OCR assets"]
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
        page.set_crop(reference_figure(&source));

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
                r.kind,
                r.remove,
                r.numeric_only,
                r.independently_confirmed,
                r.confidence,
                r.rect,
                r.text
            );
        }

        let orig = ingest::load(&source, 3200).unwrap();
        let before = crate::image_geometry::crop(&orig, page.crop).to_rgb8();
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
            crate::pixel_ops::dominant(&after),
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
    #[ignore = "Requires HMI_TEST_PDF with the external validation document and OCR assets"]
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
        page.set_crop(reference_figure(&source));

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
                r.kind,
                r.remove,
                r.numeric_only,
                r.independently_confirmed,
                r.confidence,
                r.rect,
                r.text
            );
        }

        let orig = ingest::load(&source, 3200).unwrap();
        let before = crate::image_geometry::crop(&orig, page.crop).to_rgb8();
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
            crate::pixel_ops::dominant(&after),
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
    #[ignore = "Requires HMI_TEST_PDF with the external validation document and OCR assets"]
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
        page.set_crop(reference_figure(&source));

        analyze(&mut page).unwrap();

        println!("crop={:?} regions={}", page.crop, page.regions.len());
        for r in &page.regions {
            println!(
                "  {:?} remove={} num_only={} agreed={} conf={:?} rect={:?} text={:?}",
                r.kind,
                r.remove,
                r.numeric_only,
                r.independently_confirmed,
                r.confidence,
                r.rect,
                r.text
            );
        }

        let orig = ingest::load(&source, 3200).unwrap();
        let before = crate::image_geometry::crop(&orig, page.crop).to_rgb8();
        let settings = Settings::default();
        let processed = processing::clean_with_geometry(&orig, &page, &settings, None);
        let title_end = processed.geometry.title_end(processed.title_height);
        let after = processed.image;

        before.save(out_dir.join("before.png")).unwrap();
        after.save(out_dir.join("after.png")).unwrap();
        let fitted = processing::fit(
            &after,
            settings.size(),
            crate::pixel_ops::dominant(&after),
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
        assert_eq!(normalize_tag("CANAL RX-901").as_deref(), Some("RX-901"));
        assert_eq!(
            normalize_tag("CANAL 100-PT-101 A").as_deref(),
            Some("100-PT-101A")
        );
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
