//! Bounded local recognition cache. Only automatic results are stored; manual decisions
//! are reapplied by Page::replace_ocr_regions every time a cached result is used.
use crate::{
    ingest::PdfTextToken,
    model::{BoxN, Region, PIPELINE_VERSION},
};
use image::RgbImage;
use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
};

const ENTRY_LIMIT: u64 = 2 * 1024 * 1024;
const DISK_LIMIT: u64 = 64 * 1024 * 1024;
const FILE_LIMIT: usize = 1000;
const MODEL_FILES: [&str; 6] = [
    "pp-ocrv5_mobile_det.onnx",
    "en_pp-ocrv5_mobile_rec.onnx",
    "ppocrv5_en_dict.txt",
    "ocrs-detection.rten",
    "ocrs-recognition.rten",
    "onnxruntime.dll",
];

#[derive(serde::Serialize, serde::Deserialize)]
struct CachedRecognition {
    regions: Vec<Region>,
    angle: f32,
}

pub(super) struct Entry(PathBuf);

fn hash_box(rect: BoxN, hash: &mut DefaultHasher) {
    for value in [rect.x, rect.y, rect.w, rect.h] {
        value.to_bits().hash(hash);
    }
}

impl Entry {
    pub(super) fn for_input(
        rgb: &RgbImage,
        tokens: &[PdfTextToken],
        models: &Path,
    ) -> Option<Self> {
        let root = std::env::var_os("HMI_MIGRATION_CACHE_DIR")
            .or_else(|| std::env::var_os("PIVISION_CACHE_DIR"))
            .map(PathBuf::from)
            .unwrap_or_else(|| crate::preferences::app_data_dir().join("cache"))
            .join("ocr-v1");
        Self::at(&root, rgb, tokens, models)
    }

    fn at(root: &Path, rgb: &RgbImage, tokens: &[PdfTextToken], models: &Path) -> Option<Self> {
        let mut hash = DefaultHasher::new();
        ("recognition-cache-v2", PIPELINE_VERSION, rgb.dimensions()).hash(&mut hash);
        rgb.as_raw().hash(&mut hash);
        for token in tokens {
            token.text.hash(&mut hash);
            hash_box(token.rect, &mut hash);
            for (ch, rect) in &token.chars {
                ch.hash(&mut hash);
                hash_box(*rect, &mut hash);
            }
        }
        // Replaced models invalidate the cache without retaining document paths or images.
        for name in MODEL_FILES {
            let metadata = models.join(name).metadata().ok()?;
            name.hash(&mut hash);
            metadata.len().hash(&mut hash);
            metadata.modified().ok().hash(&mut hash);
        }
        Some(Self(root.join(format!("{:016x}.json", hash.finish()))))
    }

    pub(super) fn load(&self) -> Option<(Vec<Region>, f32)> {
        if self.0.metadata().ok()?.len() > ENTRY_LIMIT {
            return None;
        }
        let cached: CachedRecognition = serde_json::from_slice(&fs::read(&self.0).ok()?).ok()?;
        if !cached.angle.is_finite()
            || cached.angle.abs() > 5.
            || cached.regions.len() > 10000
            || cached.regions.iter().any(|r| {
                r.manual
                    || !r.rect.valid()
                    || r.number_bbox.is_some_and(|b| !b.valid())
                    || r.confidence
                        .is_some_and(|c| !c.is_finite() || !(0.0..=1.0).contains(&c))
            })
        {
            return None;
        }
        if let Ok(file) = fs::OpenOptions::new().write(true).open(&self.0) {
            let _ = file.set_times(fs::FileTimes::new().set_modified(std::time::SystemTime::now()));
        }
        Some((cached.regions, cached.angle))
    }

    pub(super) fn store(&self, regions: &[Region], angle: f32) {
        if regions.is_empty() || regions.iter().any(|r| r.manual) {
            return;
        }
        let _ = self.try_store(regions, angle);
    }

    fn try_store(&self, regions: &[Region], angle: f32) -> anyhow::Result<()> {
        let root = self.0.parent().unwrap();
        fs::create_dir_all(root)?;
        let bytes = serde_json::to_vec(&CachedRecognition {
            regions: regions.to_vec(),
            angle,
        })?;
        if bytes.len() as u64 > ENTRY_LIMIT {
            return Ok(());
        }
        let temp = crate::preferences::unique_temp_path(&self.0);
        let write = fs::write(&temp, bytes).and_then(|()| fs::rename(&temp, &self.0));
        if write.is_err() {
            let _ = fs::remove_file(&temp);
        }
        write?;
        let mut files: Vec<_> = fs::read_dir(root)?
            .flatten()
            .filter_map(|e| {
                let path = e.path();
                let meta = e.metadata().ok()?;
                (meta.is_file() && path.extension().is_some_and(|e| e == "json")).then_some((
                    meta.modified().ok(),
                    meta.len(),
                    path,
                ))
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
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Kind, Page, Source};

    #[test]
    fn cached_recognition_invalidates_changed_pixels_tokens_models_and_preserves_manual_decisions()
    {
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
            engines_agreed: true,
            text: "28".into(),
            rect,
            kind: Kind::Value,
        };
        let entry = Entry::at(&root, &rgb, &[], &models).unwrap();
        entry.store(std::slice::from_ref(&region), 0.);
        let (regions, _) = entry.load().unwrap();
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
