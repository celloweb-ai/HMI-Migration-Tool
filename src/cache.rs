//! Bounded, source-versioned thumbnail storage. GPU textures remain a separate small UI LRU.
use crate::model::Source;
use anyhow::Result;
use image::{DynamicImage, ImageFormat, ImageReader};
use std::{
    collections::hash_map::DefaultHasher,
    fs::{self, File, FileTimes, OpenOptions},
    hash::{Hash, Hasher},
    io::BufWriter,
    path::{Path, PathBuf},
    time::SystemTime,
};

pub const THUMB_WIDTH: u32 = 260;
const DISK_LIMIT: u64 = 256 * 1024 * 1024;
const FILE_LIMIT: usize = 5000;
#[cfg(test)]
#[derive(Clone, Copy, Default)]
pub struct CacheStats {
    pub hits: usize,
    pub renders: usize,
}

pub struct ThumbnailCache {
    root: PathBuf,
    limit: u64,
    #[cfg(test)]
    pub stats: CacheStats,
    pub warning: Option<String>,
}
impl ThumbnailCache {
    pub fn new(root: PathBuf) -> Self {
        let warning=fs::create_dir_all(&root).err().map(|e|format!("Cache local de miniaturas indisponível: {e}. A navegação continuará sem cache em disco."));
        Self {
            root,
            limit: DISK_LIMIT,
            #[cfg(test)]
            stats: CacheStats::default(),
            warning,
        }
    }
    pub fn local() -> Self {
        if let Some(root) = std::env::var_os("HMI_MIGRATION_CACHE_DIR")
            .or_else(|| std::env::var_os("PIVISION_CACHE_DIR"))
        {
            return Self::new(PathBuf::from(root));
        }
        Self::new(
            crate::preferences::app_data_dir()
                .join("cache")
                .join("thumbnails-v4"),
        )
    }
    fn key(&self, source: &Source) -> Result<PathBuf> {
        let metadata = source.path().metadata()?;
        let mut hash = DefaultHasher::new();
        "thumbnail-v4-rgb-260".hash(&mut hash);
        serde_json::to_string(source)?.hash(&mut hash);
        metadata.len().hash(&mut hash);
        metadata.modified().ok().hash(&mut hash);
        Ok(self.root.join(format!("{:016x}.png", hash.finish())))
    }
    pub fn load(
        &mut self,
        source: &Source,
        render: impl FnOnce() -> Result<DynamicImage>,
    ) -> Result<DynamicImage> {
        let path = self.key(source)?;
        if let Ok(image) = read_thumbnail(&path) {
            #[cfg(test)]
            {
                self.stats.hits += 1;
            }
            if let Ok(file) = OpenOptions::new().write(true).open(&path) {
                let _ = file.set_times(FileTimes::new().set_modified(SystemTime::now()));
            }
            return Ok(image);
        }
        let image = render()?;
        #[cfg(test)]
        {
            self.stats.renders += 1;
        }
        if let Err(error) = self.store(&path, &image) {
            self.warning=Some(format!("Não foi possível gravar o cache de miniaturas: {error}. As imagens continuam disponíveis nesta sessão."));
        }
        Ok(image)
    }
    fn store(&self, path: &Path, image: &DynamicImage) -> Result<()> {
        fs::create_dir_all(&self.root)?;
        let temporary = crate::preferences::unique_temp_path(path);
        let result = (|| -> Result<()> {
            let mut output = BufWriter::new(File::create(&temporary)?);
            image.write_to(&mut output, ImageFormat::Png)?;
            drop(output);
            fs::rename(&temporary, path)?;
            self.prune(path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
    fn prune(&self, current: &Path) -> Result<()> {
        let mut files = vec![];
        for entry in fs::read_dir(&self.root)?.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if path.extension().is_some_and(|e| e == "png") && file_type.is_file() {
                let Ok(metadata) = entry.metadata() else {
                    continue;
                };
                files.push((
                    metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                    metadata.len(),
                    path,
                ));
            }
        }
        let mut total: u64 = files.iter().map(|f| f.1).sum();
        let mut count = files.len();
        files.sort_by_key(|f| f.0);
        for (_, length, path) in files {
            if total <= self.limit && count <= FILE_LIMIT {
                break;
            }
            if path != current && fs::remove_file(path).is_ok() {
                total = total.saturating_sub(length);
                count -= 1;
            }
        }
        Ok(())
    }
}
fn read_thumbnail(path: &Path) -> Result<DynamicImage> {
    if path.metadata()?.len() > 8 * 1024 * 1024 {
        anyhow::bail!("Miniatura inválida");
    }
    let mut reader = ImageReader::open(path)?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(THUMB_WIDTH);
    limits.max_image_height = Some(6500);
    limits.max_alloc = Some(16 * 1024 * 1024);
    reader.limits(limits);
    Ok(reader.decode()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};
    fn fixture(name: &str) -> (PathBuf, Source) {
        let root =
            std::env::temp_dir().join(format!("hmi-cache-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let source = root.join("input.dat");
        fs::write(&source, b"original").unwrap();
        (root, Source::Image(source))
    }
    fn image() -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_pixel(260, 180, Rgb([50, 100, 150])))
    }
    #[test]
    fn revisiting_survives_new_cache_instance_and_source_changes_invalidate() {
        let (root, source) = fixture("reuse");
        let cache_root = root.join("cache");
        ThumbnailCache::new(cache_root.clone())
            .load(&source, || Ok(image()))
            .unwrap();
        let mut cache = ThumbnailCache::new(cache_root);
        cache
            .load(&source, || {
                panic!("A return visit must not rerender the PDF")
            })
            .unwrap();
        assert_eq!(cache.stats.hits, 1);
        fs::write(source.path(), b"changed source with different length").unwrap();
        cache.load(&source, || Ok(image())).unwrap();
        assert_eq!(cache.stats.renders, 1);
        let _ = fs::remove_dir_all(&root);
    }
    #[test]
    fn corrupt_cache_is_rebuilt_and_disk_budget_evicts_old_entries() {
        let (root, source) = fixture("corruption");
        let mut cache = ThumbnailCache::new(root.join("cache"));
        let first = cache.key(&source).unwrap();
        fs::write(&first, b"broken png").unwrap();
        cache.load(&source, || Ok(image())).unwrap();
        assert!(read_thumbnail(&first).is_ok());
        cache.limit = 1;
        let other_path = root.join("second.dat");
        fs::write(&other_path, b"second").unwrap();
        let other = Source::Image(other_path);
        cache.load(&other, || Ok(image())).unwrap();
        assert!(!first.exists());
        assert!(cache.key(&other).unwrap().exists());
        let _ = fs::remove_dir_all(&root);
    }
}
