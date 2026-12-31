//! Bounded local recognition cache. Only automatic results are stored; manual decisions
//! are reapplied by Page::replace_ocr_regions every time a cached result is used.
use crate::{
    ingest::PdfTextToken,
    model::{BoxN, Region},
};
use image::RgbImage;
use sha2::{Digest, Sha256};
use std::collections::{HashSet, VecDeque};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};

// Version of the cached detector + fusion result only. Bump when any
// operation preceding cache.store changes. Refinement always runs on hits.
const BASE_RECOGNITION_VERSION: u32 = 37;
const ENTRY_LIMIT: u64 = 2 * 1024 * 1024;
const DISK_LIMIT: u64 = 64 * 1024 * 1024;
const FILE_LIMIT: usize = 1000;
const SCAN_INTERVAL: usize = 32;

// One active cache directory per process. Stores and cache purges already hold
// privacy::disk_io(), so accounting follows the same ordering as publication.
static DISK_USAGE: Mutex<Option<DiskUsage>> = Mutex::new(None);

struct DiskUsage {
    root: PathBuf,
    generation: u64,
    bytes: u64,
    count: usize,
    writes: usize,
}

impl DiskUsage {
    fn needs_scan(&mut self, root: &Path, generation: u64, old: Option<u64>, new: u64) -> bool {
        if self.root != root || self.generation != generation {
            return true;
        }
        self.bytes = self
            .bytes
            .saturating_sub(old.unwrap_or(0))
            .saturating_add(new);
        self.count += usize::from(old.is_none());
        self.writes += 1;
        self.bytes > DISK_LIMIT || self.count > FILE_LIMIT || self.writes >= SCAN_INTERVAL
    }
}

#[cfg(test)]
const MODEL_FILES: [&str; 4] = [
    super::paddle::ASSETS[0],
    super::paddle::ASSETS[1],
    super::paddle::ASSETS[2],
    "onnxruntime.dll",
];

fn model_fingerprint(models: &Path) -> Option<Arc<Vec<u8>>> {
    static CACHE: OnceLock<super::engine_cache::EngineCache<Vec<u8>>> = OnceLock::new();
    let files = super::device::fingerprint_files(models);
    let key = super::engine_cache::ModelKey::read(models, &files).ok()?;
    CACHE
        .get_or_init(Default::default)
        .get(key.clone(), || Ok(serde_json::to_vec(&key)?))
        .ok()
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CachedRecognition {
    regions: Vec<Region>,
    angle: Option<f32>,
    // Older entries lack a binding to their input and must be recomputed.
    #[serde(skip_serializing_if = "Option::is_none")]
    seal: Option<[u8; 32]>,
}

#[derive(Default)]
struct Memory {
    generation: u64,
    entries: VecDeque<(PathBuf, Arc<Vec<u8>>)>,
}
static MEMORY: OnceLock<Mutex<Memory>> = OnceLock::new();
fn memory() -> std::sync::MutexGuard<'static, Memory> {
    let mut memory = MEMORY
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if memory.generation != crate::privacy::generation() {
        memory.entries.clear();
        memory.generation = crate::privacy::generation();
    }
    memory
}
pub(super) fn clear_memory() {
    if let Some(memory) = MEMORY.get() {
        memory
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entries
            .clear();
    }
}
fn memory_get(path: &Path) -> Option<Arc<Vec<u8>>> {
    let mut memory = memory();
    let index = memory.entries.iter().position(|entry| entry.0 == path)?;
    let entry = memory.entries.remove(index)?;
    let bytes = Arc::clone(&entry.1);
    memory.entries.push_back(entry);
    Some(bytes)
}
fn memory_put(path: PathBuf, bytes: Arc<Vec<u8>>, generation: u64) {
    let mut memory = memory();
    if generation != crate::privacy::generation() {
        return;
    }
    memory.entries.retain(|entry| entry.0 != path);
    memory.entries.push_back((path, bytes));
    while memory.entries.len() > 8 {
        memory.entries.pop_front();
    }
}
pub(super) struct Entry(PathBuf, u64);

fn hash_box(rect: BoxN, hash: &mut Sha256) {
    for value in [rect.x, rect.y, rect.w, rect.h] {
        hash.update(value.to_bits().to_le_bytes());
    }
}

impl Entry {
    pub(super) fn for_input(
        rgb: &RgbImage,
        tokens: &[PdfTextToken],
        models: &Path,
    ) -> Option<Self> {
        let root = std::env::var_os("HMI_MIGRATION_CACHE_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| crate::preferences::app_data_dir().join("cache"))
            .join("ocr-v3");
        Self::at(&root, rgb, tokens, models)
    }

    fn at(root: &Path, rgb: &RgbImage, tokens: &[PdfTextToken], models: &Path) -> Option<Self> {
        let mut hash = Sha256::new();
        hash.update(b"recognition-cache-v3\0");
        hash.update(super::paddle::ENGINE_ID.as_bytes());
        hash.update(BASE_RECOGNITION_VERSION.to_le_bytes());
        hash.update(rgb.width().to_le_bytes());
        hash.update(rgb.height().to_le_bytes());
        hash.update(rgb.as_raw());
        for token in tokens {
            hash.update((token.text.len() as u64).to_le_bytes());
            hash.update(token.text.as_bytes());
            hash_box(token.rect, &mut hash);
            hash.update((token.chars.len() as u64).to_le_bytes());
            for (character, rect) in &token.chars {
                hash.update((*character as u32).to_le_bytes());
                hash_box(*rect, &mut hash);
            }
        }
        hash.update(model_fingerprint(models)?.as_ref());
        Some(Self(
            root.join(format!("{:x}.json", hash.finalize())),
            crate::privacy::generation(),
        ))
    }

    fn payload_digest(&self, payload: &CachedRecognition) -> anyhow::Result<[u8; 32]> {
        let mut digest = Sha256::new();
        digest.update(b"ocr-payload-v1\0");
        digest.update(self.0.file_name().unwrap_or_default().as_encoded_bytes());
        serde_json::to_writer(&mut digest, payload)?;
        Ok(digest.finalize().into())
    }

    fn encode(&self, regions: Vec<Region>, angle: Option<f32>) -> anyhow::Result<Vec<u8>> {
        let mut payload = CachedRecognition {
            regions,
            angle,
            seal: None,
        };
        payload.seal = Some(self.payload_digest(&payload)?);
        Ok(serde_json::to_vec(&payload)?)
    }

    pub(super) fn load(&self) -> Option<(Vec<Region>, Option<f32>)> {
        if self.1 != crate::privacy::generation() {
            return None;
        }
        let bytes = if let Some(bytes) = memory_get(&self.0) {
            bytes
        } else {
            if crate::privacy::ram_only() {
                return None;
            }
            let file = fs::File::open(&self.0).ok()?;
            if file.metadata().ok()?.len() > ENTRY_LIMIT {
                return None;
            }
            let mut bytes = Vec::new();
            file.take(ENTRY_LIMIT + 1).read_to_end(&mut bytes).ok()?;
            if bytes.len() as u64 > ENTRY_LIMIT {
                return None;
            }
            Arc::new(bytes)
        };
        let mut cached: CachedRecognition = serde_json::from_slice(&bytes).ok()?;
        if cached.seal.take()? != self.payload_digest(&cached).ok()? {
            return None;
        }
        let mut ids = HashSet::new();
        if cached
            .angle
            .is_some_and(|angle| !angle.is_finite() || angle.abs() > 5.)
            || cached.regions.is_empty()
            || cached.regions.len() > 10000
            || cached.regions.iter().any(|region| {
                region.manual
                    || !ids.insert(region.uid)
                    || !region.rect.valid()
                    || region
                        .number_bbox
                        .is_some_and(|rect| !rect.valid() || rect.iou(region.rect) == 0.)
                    || region
                        .confidence
                        .is_some_and(|value| !value.is_finite() || !(0. ..=1.).contains(&value))
            })
        {
            return None;
        }
        if self.1 != crate::privacy::generation() {
            return None;
        }
        memory_put(self.0.clone(), bytes, self.1);
        if !crate::privacy::ram_only() {
            if let Ok(file) = fs::OpenOptions::new().write(true).open(&self.0) {
                let _ =
                    file.set_times(fs::FileTimes::new().set_modified(std::time::SystemTime::now()));
            }
        }
        Some((cached.regions, cached.angle))
    }

    pub(super) fn store(&self, regions: &[Region], angle: Option<f32>) {
        if regions.is_empty() || regions.iter().any(|r| r.manual) {
            return;
        }
        if let Err(error) = self.try_store(regions, angle) {
            super::timing::warning(format!("Cache de OCR em disco indisponível: {error}"));
        }
    }

    fn try_store(&self, regions: &[Region], angle: Option<f32>) -> anyhow::Result<()> {
        if self.1 != crate::privacy::generation() {
            return Ok(());
        }
        let root = self
            .0
            .parent()
            .ok_or_else(|| std::io::Error::other("Cache OCR sem diretório"))?;
        let bytes = self.encode(regions.to_vec(), angle)?;
        if bytes.len() as u64 > ENTRY_LIMIT {
            return Ok(());
        }
        memory_put(self.0.clone(), Arc::new(bytes.clone()), self.1);
        let _io = crate::privacy::disk_io();
        if crate::privacy::ram_only() || self.1 != crate::privacy::generation() {
            return Ok(());
        }
        fs::create_dir_all(root)?;
        let old = fs::symlink_metadata(&self.0)
            .ok()
            .filter(|m| m.is_file())
            .map(|m| m.len());
        let temp = crate::preferences::unique_temp_path(&self.0);
        publish_entry(&temp, &self.0, &bytes)?;
        let mut usage = DISK_USAGE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if usage
            .as_mut()
            .is_none_or(|u| u.needs_scan(root, self.1, old, bytes.len() as u64))
        {
            // Reconcile other processes periodically, or immediately at a budget boundary.
            // Invalidate first so a failed scan is retried at the next write.
            *usage = None;
            *usage = Some(self.prune(root)?);
        }
        Ok(())
    }

    fn prune(&self, root: &Path) -> std::io::Result<DiskUsage> {
        let mut files: Vec<_> = fs::read_dir(root)?
            .flatten()
            .filter_map(|e| {
                let path = e.path();
                let meta = e.metadata().ok()?;
                (meta.is_file()
                    && path.extension().is_some_and(|e| e == "json")
                    && path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())))
                .then_some((meta.modified().ok(), meta.len(), path))
            })
            .collect();
        files.sort_by_key(|f| f.0);
        let mut total: u64 = files.iter().map(|f| f.1).sum();
        let mut count = files.len();
        for (_, size, path) in files {
            if total <= DISK_LIMIT && count <= FILE_LIMIT {
                break;
            }
            if path != self.0 && fs::remove_file(path).is_ok() {
                total = total.saturating_sub(size);
                count -= 1;
            }
        }
        Ok(DiskUsage {
            root: root.to_owned(),
            generation: self.1,
            bytes: total,
            count,
            writes: 0,
        })
    }
}

fn publish_entry(temp: &Path, destination: &Path, bytes: &[u8]) -> std::io::Result<()> {
    crate::preferences::write_new(temp, bytes)?;
    if let Err(error) = fs::rename(temp, destination) {
        let _ = fs::remove_file(temp);
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Kind, Page, Source};

    #[test]
    fn ocr_scan_is_amortized_but_budget_and_namespace_changes_are_immediate() {
        let root = Path::new("cache");
        let mut usage = DiskUsage {
            root: root.into(),
            generation: 3,
            bytes: 500,
            count: 1,
            writes: 0,
        };
        for _ in 1..SCAN_INTERVAL {
            assert!(!usage.needs_scan(root, 3, None, 100));
        }
        assert!(usage.needs_scan(root, 3, None, 100));
        assert_eq!(usage.count, 1 + SCAN_INTERVAL);
        usage.writes = 0;
        usage.count = FILE_LIMIT;
        usage.bytes = DISK_LIMIT;
        assert!(!usage.needs_scan(root, 3, Some(100), 100));
        assert!(usage.needs_scan(root, 3, Some(100), 101));
        usage.bytes = 500;
        assert!(usage.needs_scan(root, 3, None, 1));
        usage.count = 1;
        assert!(usage.needs_scan(root, 4, None, 1));
        assert!(usage.needs_scan(Path::new("other"), 3, None, 1));
    }

    #[test]
    fn ocr_prune_keeps_the_published_entry_and_unrelated_files() {
        let root = std::env::temp_dir().join(format!(
            "ocr-prune-{}-{}",
            std::process::id(),
            crate::model::new_region_id()
        ));
        fs::create_dir(&root).unwrap();
        let current = Entry(root.join(format!("{:064x}.json", 1)), 3);
        let other = root.join(format!("{:064x}.json", 2));
        let unrelated = root.join("notes.json");
        fs::write(&current.0, b"current").unwrap();
        fs::write(&unrelated, b"mine").unwrap();
        fs::File::create(&other)
            .unwrap()
            .set_len(DISK_LIMIT)
            .unwrap();
        let usage = current.prune(&root).unwrap();
        assert!(!other.exists());
        assert_eq!(fs::read(&unrelated).unwrap(), b"mine");
        assert_eq!(fs::read(&current.0).unwrap(), b"current");
        assert_eq!((usage.bytes, usage.count, usage.writes), (7, 1, 0));
        fs::remove_file(current.0).unwrap();
        fs::remove_file(unrelated).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn cache_never_truncates_or_removes_a_foreign_temp_file() {
        let path = std::env::temp_dir().join(format!(
            "ocr-{}-{}.json",
            std::process::id(),
            crate::model::new_region_id()
        ));
        let temp = crate::preferences::unique_temp_path(&path);
        fs::write(&temp, b"previous").unwrap();
        let error = publish_entry(&temp, &path, b"new").unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&temp).unwrap(), b"previous");
        assert!(!path.exists());
        fs::remove_file(temp).unwrap();
    }

    #[test]
    fn cached_recognition_invalidates_changed_pixels_tokens_models_and_preserves_manual_decisions()
    {
        let _cache = crate::privacy::cache_test_lock();
        let root = std::env::temp_dir().join(format!(
            "hmi-ocr-cache-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let models = root.join("models");
        fs::create_dir_all(&models).unwrap();
        for name in MODEL_FILES {
            fs::write(models.join(name), b"model").unwrap();
        }
        let mut rgb = RgbImage::new(40, 20);
        let rect = BoxN {
            x: 0.1,
            y: 0.1,
            w: 0.2,
            h: 0.1,
        };
        let region = Region {
            manual: false,
            remove: true,
            numeric_only: true,
            number_bbox: Some(rect),
            confidence: Some(0.99),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "28".into(),
            rect,
            kind: Kind::Value,
        };
        let entry = Entry::at(&root, &rgb, &[], &models).unwrap();
        entry.store(std::slice::from_ref(&region), Some(0.));
        let (regions, _) = entry.load().unwrap();
        let valid = fs::read(&entry.0).unwrap();
        let mut altered: serde_json::Value = serde_json::from_slice(&valid).unwrap();
        altered["regions"][0]["text"] = "29".into();
        clear_memory();
        fs::write(&entry.0, serde_json::to_vec(&altered).unwrap()).unwrap();
        assert!(entry.load().is_none());
        let other = Entry::at(&root, &RgbImage::new(41, 20), &[], &models).unwrap();
        fs::write(&other.0, &valid).unwrap();
        assert!(other.load().is_none());
        fs::remove_file(other.0).unwrap();
        fs::write(&entry.0, &valid).unwrap();
        assert!(entry.load().is_some());
        let mut detached = region.clone();
        detached.number_bbox = Some(BoxN { x: 0.65, ..rect });
        for invalid in [vec![], vec![region.clone(), region.clone()], vec![detached]] {
            let bytes = entry.encode(invalid, None).unwrap();
            memory_put(entry.0.clone(), Arc::new(bytes), entry.1);
            assert!(entry.load().is_none());
        }
        entry.store(std::slice::from_ref(&region), Some(0.));
        assert!(entry.load().is_some());
        let mut page = Page::new(0, "test".into(), Source::Image(root.join("input.png")));
        let mut manual = region;
        manual.manual = true;
        manual.remove = false;
        page.regions.push(manual);
        page.replace_ocr_regions(regions);
        assert!(page
            .regions
            .iter()
            .any(|r| r.manual && !r.remove && r.text == "28"));
        rgb.put_pixel(0, 0, image::Rgb([255; 3]));
        assert!(Entry::at(&root, &rgb, &[], &models)
            .unwrap()
            .load()
            .is_none());
        let tokens = [PdfTextToken {
            text: "different".into(),
            rect,
            chars: vec![],
        }];
        assert_ne!(
            entry.0,
            Entry::at(&root, &RgbImage::new(40, 20), &tokens, &models)
                .unwrap()
                .0
        );
        fs::write(models.join(MODEL_FILES[0]), b"changed model").unwrap();
        assert_ne!(
            entry.0,
            Entry::at(&root, &RgbImage::new(40, 20), &[], &models)
                .unwrap()
                .0
        );
        assert!(Entry::at(&root, &rgb, &[], &root.join("missing-models")).is_none());
        clear_memory();
        fs::write(&entry.0, b"incomplete json").unwrap();
        assert!(entry.load().is_none());
        fs::remove_file(entry.0).unwrap();
        for name in MODEL_FILES {
            fs::remove_file(models.join(name)).unwrap();
        }
        fs::remove_dir(models).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
