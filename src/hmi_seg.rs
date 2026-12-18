//! Optional, local cropped-canvas segmentation. OCR and heuristics remain independent.
use crate::{
    model::{BoxN, OnnxSegMode},
    ocr,
};
use anyhow::{ensure, Context, Result};
use image::RgbImage;
use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU8, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::SystemTime,
};

pub(crate) const MIN_CONFIDENCE: f32 = 0.95;
const TILE: u32 = 512;
const OVERLAP: u32 = 32;
const BORDER: u32 = OVERLAP / 2;
mod contract;
mod map_cache;
pub(crate) use contract::{Contract, SemanticClass};
use map_cache::MapCache;
pub(crate) const FILTER_DESCRIPTION: &str = "Segmentação ONNX local (CPU)";

pub struct HmiSegMap {
    pub width: u32,
    pub height: u32,
    pub class_ids: Vec<u8>,
    pub confidences: Vec<f32>,
}

impl HmiSegMap {
    pub fn is_protected_static(&self, x: u32, y: u32, min_conf: f32) -> bool {
        if x >= self.width || y >= self.height {
            return false;
        }
        let i = (y * self.width + x) as usize;
        SemanticClass::from_id(self.class_ids[i]).is_static() && self.confidences[i] >= min_conf
    }

    pub fn class_coverage(&self, rect: BoxN, class_id: u8, min_conf: f32) -> f32 {
        if !rect.valid()
            || self.width == 0
            || self.height == 0
            || class_id > SemanticClass::ProcessSymbol as u8
        {
            return 0.;
        }
        let (x0, y0, x1, y1) = rect.to_pixel_rect(self.width, self.height);
        let mut count = 0usize;
        for y in y0..y1 {
            for x in x0..x1 {
                let i = (y * self.width + x) as usize;
                count +=
                    usize::from(self.class_ids[i] == class_id && self.confidences[i] >= min_conf);
            }
        }
        count as f32 / ((x1 - x0) as f32 * (y1 - y0) as f32).max(1.)
    }

    pub fn render_debug_overlay(&self, original: &RgbImage) -> RgbImage {
        let mut out = original.clone();
        if out.dimensions() != (self.width, self.height) {
            return out;
        }
        let colors = [
            [105, 105, 105],
            [40, 220, 90],
            [35, 150, 255],
            [255, 145, 30],
            [180, 65, 230],
            [255, 40, 65],
            [40, 220, 220],
        ];
        for (i, p) in out.pixels_mut().enumerate() {
            if self.confidences[i] < 0.5 {
                continue;
            }
            let color = colors[self.class_ids[i].min(6) as usize];
            for c in 0..3 {
                p[c] = (p[c] as f32 * 0.55 + color[c] as f32 * 0.45).round() as u8;
            }
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ModelKey {
    path: PathBuf,
    size: u64,
    modified: Option<SystemTime>,
    contract_size: u64,
    contract_modified: Option<SystemTime>,
    model_version: crate::model::SourceVersion,
    contract_version: crate::model::SourceVersion,
}
impl ModelKey {
    fn read(path: &Path) -> Option<Self> {
        let metadata = path.metadata().ok()?;
        let contract = path.with_extension("json").metadata().ok()?;
        Some(Self {
            path: path.to_owned(),
            size: metadata.len(),
            modified: metadata.modified().ok(),
            contract_size: contract.len(),
            contract_modified: contract.modified().ok(),
            model_version: crate::model::Source::Image(path.to_owned())
                .version()
                .ok()?,
            contract_version: crate::model::Source::Image(path.with_extension("json"))
                .version()
                .ok()?,
        })
    }
}

pub(crate) fn model_identity() -> Option<Vec<u8>> {
    let path = ocr::hmi_seg_model_path()?;
    let key = ModelKey::read(&path)?;
    serde_json::to_vec(&(key.path, key.model_version, key.contract_version)).ok()
}
struct CachedSession {
    key: ModelKey,
    session: ort::session::Session,
    contract: Contract,
}
static SESSION: OnceLock<Mutex<Option<CachedSession>>> = OnceLock::new();
static MAP: OnceLock<Mutex<MapCache>> = OnceLock::new();
static STATUS: AtomicU8 = AtomicU8::new(0);
static MISSING_LOGGED: AtomicBool = AtomicBool::new(false);
static ERROR_LOGGED: AtomicBool = AtomicBool::new(false);
#[cfg(test)]
pub(crate) static TEST_INFERENCES: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// Contract validity is checked without initializing OCR or performing inference.
pub fn model_available() -> bool {
    ocr::hmi_seg_model_path().is_some_and(|path| Contract::read(&path).is_ok())
        && STATUS.load(Ordering::Relaxed) != 2
}

pub fn status_label() -> &'static str {
    if !model_available() {
        return "Modelo indisponível · heurísticas ativas";
    }
    match STATUS.load(Ordering::Relaxed) {
        1 => "local carregado · proteção colaborativa",
        2 => "Modelo indisponível · heurísticas ativas",
        _ => "local disponível · carregamento na revisão",
    }
}

fn tile_starts(length: u32) -> Vec<u32> {
    let mut starts = vec![0];
    while starts.last().copied().unwrap() + TILE < length {
        starts.push(starts.last().copied().unwrap() + TILE - OVERLAP);
    }
    starts
}

fn input_tensor(img: &RgbImage, x0: u32, y0: u32, w: u32, h: u32) -> Vec<f32> {
    let n = (w * h) as usize;
    let mut tensor = vec![0.; n * 3];
    for y in 0..h {
        for x in 0..w {
            let p = img.get_pixel(x0 + x, y0 + y).0;
            let i = (y * w + x) as usize;
            for c in 0..3 {
                tensor[c * n + i] = p[c] as f32 / 255.;
            }
        }
    }
    tensor
}

fn new_session(key: &ModelKey) -> Result<CachedSession> {
    let contract = Contract::read(&key.path)?;
    let directory = ocr::models_dir().context("Runtime OCR ausente")?;
    let env = ocr::shared_ort_environment(&directory).map_err(|e| anyhow::anyhow!("{e}"))?;
    let session = ort::session::Session::builder(&env)
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .with_intra_threads(std::thread::available_parallelism().map_or(1, |n| n.get().min(2)))
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .with_inter_threads(1)
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .with_config_entry("session.intra_op.allow_spinning", "0")
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .with_parallel_execution(false)
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .commit_from_file(&key.path)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(CachedSession {
        key: key.clone(),
        session,
        contract,
    })
}

fn tile_probabilities(
    session: &mut ort::session::Session,
    img: &RgbImage,
    contract: &Contract,
    tile: (u32, u32, u32, u32),
) -> Result<Vec<f32>> {
    let (x, y, w, h) = tile;
    let tensor = ort::value::Tensor::from_array((
        [1usize, 3, h as usize, w as usize],
        input_tensor(img, x, y, w, h),
    ))?;
    let outputs = session.run(ort::inputs![contract.input_name.as_str() => tensor])?;
    let output = outputs
        .get(contract.output_name.as_str())
        .context("Saída probs ausente no modelo local")?;
    let (shape, data) = output.try_extract_tensor::<f32>()?;
    ensure!(
        shape.as_ref() == [1, contract.classes.len() as i64, i64::from(h), i64::from(w)],
        "Shape probs inválido: {shape:?}"
    );
    Ok(data.to_vec())
}

fn reconstruct(
    img: &RgbImage,
    area: (u32, u32, u32, u32),
    contract: &Contract,
    mut infer: impl FnMut((u32, u32, u32, u32)) -> Result<Vec<f32>>,
) -> Result<HmiSegMap> {
    let (width, height) = img.dimensions();
    let count = u64::from(width) * u64::from(height);
    ensure!(
        count > 0 && count <= crate::ingest::MAX_PIXELS,
        "Imagem fora do limite de segmentação"
    );
    let mut map = HmiSegMap {
        width,
        height,
        class_ids: vec![0; count as usize],
        confidences: vec![0.; count as usize],
    };
    let (ox, oy, aw, ah) = area;
    ensure!(
        aw > 0 && ah > 0 && ox + aw <= width && oy + ah <= height,
        "Canvas local inválido"
    );
    for y in tile_starts(ah) {
        for x in tile_starts(aw) {
            let w = TILE.min(aw - x);
            let h = TILE.min(ah - y);
            let probs = infer((ox + x, oy + y, w, h))?;
            let n = (w * h) as usize;
            ensure!(
                probs.len() == contract.classes.len() * n,
                "Número de probabilidades inválido"
            );
            let x0 = if x > 0 { BORDER.min(w) } else { 0 };
            let y0 = if y > 0 { BORDER.min(h) } else { 0 };
            let x1 = if x + w < aw {
                w.saturating_sub(BORDER)
            } else {
                w
            };
            let y1 = if y + h < ah {
                h.saturating_sub(BORDER)
            } else {
                h
            };
            for ly in y0..y1 {
                for lx in x0..x1 {
                    let i = (ly * w + lx) as usize;
                    let mut best = (0u8, -1.0_f32);
                    let mut sum = 0.;
                    for c in 0..contract.classes.len() {
                        let p = probs[c * n + i];
                        ensure!(
                            p.is_finite() && (0.0..=1.001).contains(&p),
                            "Probabilidade local inválida"
                        );
                        sum += p;
                        if p > best.1 {
                            best = (c as u8, p);
                        }
                    }
                    ensure!((sum - 1.).abs() < 0.03, "Saída local sem Softmax válido");
                    let target = ((oy + y + ly) * width + ox + x + lx) as usize;
                    map.class_ids[target] = contract.role(best.0) as u8;
                    map.confidences[target] = best.1.clamp(0., 1.);
                }
            }
        }
    }
    Ok(map)
}

/// Missing or invalid optional assets fall back independently of canvas color.
pub fn segment(img: &RgbImage, mode: OnnxSegMode) -> Option<Arc<HmiSegMap>> {
    if mode == OnnxSegMode::Off || img.width() == 0 || img.height() == 0 {
        return None;
    }
    let path = match ocr::hmi_seg_model_path() {
        Some(path) => path,
        None => {
            if !MISSING_LOGGED.swap(true, Ordering::Relaxed) {
                eprintln!("Modelo local opcional ausente; normalização heurística mantida.");
            }
            return None;
        }
    };
    segment_selected(img, mode, &path)
}

fn segment_selected(img: &RgbImage, mode: OnnxSegMode, path: &Path) -> Option<Arc<HmiSegMap>> {
    if mode == OnnxSegMode::Off {
        return None;
    }
    segment_or_fallback(img, path)
}

fn segment_or_fallback(img: &RgbImage, path: &Path) -> Option<Arc<HmiSegMap>> {
    match segment_at(img, path) {
        Ok(map) => {
            STATUS.store(1, Ordering::Relaxed);
            ERROR_LOGGED.store(false, Ordering::Relaxed);
            Some(map)
        }
        Err(error) => {
            STATUS.store(2, Ordering::Relaxed);
            if !ERROR_LOGGED.swap(true, Ordering::Relaxed) {
                eprintln!("Segmentação local indisponível: {error:#}. Usando heurísticas.");
            }
            None
        }
    }
}

fn cached_map(fingerprint: u64) -> Option<Arc<HmiSegMap>> {
    MAP.get_or_init(|| Mutex::new(MapCache::default()))
        .lock()
        .ok()?
        .get(fingerprint)
}

fn segment_at(img: &RgbImage, path: &Path) -> Result<Arc<HmiSegMap>> {
    let key = ModelKey::read(path).context("Modelo local ausente")?;
    let area = crate::experion_theme::station_chrome_bounds(img);
    let mut hash = DefaultHasher::new();
    key.hash(&mut hash);
    area.hash(&mut hash);
    img.dimensions().hash(&mut hash);
    img.as_raw().hash(&mut hash);
    let fingerprint = hash.finish();
    if let Some(map) = cached_map(fingerprint) {
        return Ok(map);
    }
    let mut session = SESSION
        .get_or_init(|| Mutex::new(None))
        .lock()
        .map_err(|_| anyhow::anyhow!("Sessão local indisponível"))?;
    if session.as_ref().is_none_or(|cached| cached.key != key) {
        *session = Some(new_session(&key)?);
    }
    if let Some(map) = cached_map(fingerprint) {
        return Ok(map);
    }
    let cached = session.as_mut().unwrap();
    let contract = cached.contract.clone();
    let engine = &mut cached.session;
    #[cfg(test)]
    TEST_INFERENCES.fetch_add(1, Ordering::Relaxed);
    let map = Arc::new(reconstruct(img, area, &contract, |tile| {
        tile_probabilities(engine, img, &contract, tile)
    })?);
    MAP.get()
        .unwrap()
        .lock()
        .map_err(|_| anyhow::anyhow!("Cache local indisponível"))?
        .insert(fingerprint, Arc::clone(&map));
    Ok(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn test_contract() -> Contract {
        serde_json::from_str(include_str!(
            "../tests/fixtures/hmi_canvas_seg_synthetic.json"
        ))
        .unwrap()
    }
    #[test]
    fn rgb_is_normalized_to_nchw_without_swapping_channels() {
        let image = RgbImage::from_fn(2, 1, |x, _| {
            if x == 0 {
                image::Rgb([255, 128, 0])
            } else {
                image::Rgb([0, 64, 255])
            }
        });
        let tensor = input_tensor(&image, 0, 0, 2, 1);
        assert_eq!(tensor, vec![1., 0., 128. / 255., 64. / 255., 0., 1.]);
    }
    #[test]
    fn overlapping_tiles_reconstruct_every_pixel_once_without_seams() {
        for (w, h) in [(1, 1), (512, 512), (513, 513), (992, 992), (1537, 721)] {
            let image = RgbImage::new(w, h);
            let mut writes = vec![0u8; (w * h) as usize];
            let map = reconstruct(&image, (0, 0, w, h), &test_contract(), |(x, y, tw, th)| {
                assert!(tw <= 512 && th <= 512);
                let n = (tw * th) as usize;
                let mut probs = vec![0.; 7 * n];
                for ly in 0..th {
                    for lx in 0..tw {
                        // Deliberately corrupt internal tile borders; they must never leak into joins.
                        let seam = (x > 0 && lx < 16)
                            || (y > 0 && ly < 16)
                            || (x + tw < w && lx >= tw - 16)
                            || (y + th < h && ly >= th - 16);
                        let class = if seam {
                            6
                        } else {
                            ((x + lx + y + ly) % 7) as usize
                        };
                        probs[class * n + (ly * tw + lx) as usize] = 1.;
                        if !seam {
                            writes[((y + ly) * w + x + lx) as usize] += 1;
                        }
                    }
                }
                Ok(probs)
            })
            .unwrap();
            assert!(writes.iter().all(|&n| n == 1));
            for y in 0..h {
                for x in 0..w {
                    assert_eq!(map.class_ids[(y * w + x) as usize], ((x + y) % 7) as u8);
                }
            }
        }
    }
    #[test]
    fn missing_model_and_off_mode_fall_back_without_panicking() {
        let image = RgbImage::from_pixel(32, 32, image::Rgb([192; 3]));
        assert!(segment_or_fallback(&image, Path::new("missing-model-for-test.onnx")).is_none());
        assert!(segment(&image, OnnxSegMode::Off).is_none());
    }
    #[test]
    fn static_queries_coverage_and_overlay_are_bounded() {
        let map = HmiSegMap {
            width: 2,
            height: 1,
            class_ids: vec![2, 3],
            confidences: vec![0.9, 0.7],
        };
        assert!(map.is_protected_static(0, 0, 0.65));
        assert!(!map.is_protected_static(2, 0, 0.65));
        assert_eq!(map.class_coverage(BoxN::default(), 3, 0.65), 0.5);
        assert_eq!(map.class_coverage(BoxN::default(), 3, 0.8), 0.);
        assert_eq!(
            map.render_debug_overlay(&RgbImage::new(2, 1)).dimensions(),
            (2, 1)
        );
    }
    #[test]
    fn fixed_threshold_rejects_94_percent_and_accepts_95_percent() {
        let map = HmiSegMap {
            width: 2,
            height: 1,
            class_ids: vec![6, 6],
            confidences: vec![0.94, 0.95],
        };
        assert!(!map.is_protected_static(0, 0, MIN_CONFIDENCE));
        assert!(map.is_protected_static(1, 0, MIN_CONFIDENCE));
    }
    #[test]
    fn invalid_probabilities_and_shapes_are_rejected_before_cleanup() {
        let image = RgbImage::new(4, 4);
        assert!(
            reconstruct(&image, (0, 0, 4, 4), &test_contract(), |_| Ok(vec![
                0.;
                6 * 16
            ]))
            .is_err()
        );
        assert!(
            reconstruct(&image, (0, 0, 4, 4), &test_contract(), |_| Ok(vec![
                0.;
                7 * 16
            ]))
            .is_err()
        );
        assert!(
            reconstruct(&image, (0, 0, 4, 4), &test_contract(), |_| Ok(vec![
                f32::NAN;
                7 * 16
            ]))
            .is_err()
        );
    }
    #[test]
    #[ignore = "Requires the local ONNX Runtime; uses an untrained synthetic fixture"]
    fn real_model_contract_probabilities_and_cache() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/hmi_canvas_seg_synthetic.onnx");
        let key = ModelKey::read(&path).unwrap();
        let mut engine = new_session(&key).unwrap();
        let image = RgbImage::from_pixel(512, 512, image::Rgb([195, 204, 211]));
        let probs = tile_probabilities(
            &mut engine.session,
            &image,
            &engine.contract,
            (0, 0, 512, 512),
        )
        .unwrap();
        let n = 512 * 512;
        for i in 0..n {
            let sum: f32 = (0..7).map(|c| probs[c * n + i]).sum();
            assert!((sum - 1.).abs() < 0.001);
        }
        let first = segment_at(&image, &path).unwrap();
        let enabled = segment_selected(&image, OnnxSegMode::ForceOn, &path).unwrap();
        assert!(
            Arc::ptr_eq(&first, &enabled),
            "Enabled also infers on non-Silver canvases"
        );
        assert!(
            segment_selected(&image, OnnxSegMode::Off, Path::new("never-loaded.onnx")).is_none()
        );
        let second = segment_at(&image, &path).unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(first.confidences.len(), n);
        let partial_tiles = RgbImage::from_pixel(513, 513, image::Rgb([192; 3]));
        let partial_map = segment_at(&partial_tiles, &path).unwrap();
        assert_eq!(partial_map.confidences.len(), 513 * 513);
        assert!(partial_map.confidences.iter().all(|&p| p > 0.));
    }
}
