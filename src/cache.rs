//! Bounded, source-versioned thumbnail storage. GPU textures remain a separate small UI LRU.
use crate::model::Source;
use anyhow::Result;
use image::{DynamicImage, ImageFormat, ImageReader};
use std::{
    collections::hash_map::DefaultHasher,
    fs::{self, File, FileTimes, OpenOptions},
    hash::{Hash, Hasher},
    io::{BufWriter, Write},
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
    pub directory_scans: usize,
}

pub struct ThumbnailCache {
    root: PathBuf,
    limit: u64,
    #[cfg(test)]
    pub stats: CacheStats,
    pub warning: Option<String>,
    usage: Option<(u64, usize)>,
    writes_since_scan: usize,
}
impl ThumbnailCache {
    pub fn new(root: PathBuf) -> Self {
        let warning = if crate::privacy::ram_only() {
            None
        } else {
            fs::create_dir_all(&root).err().map(|e|format!("Cache local de miniaturas indisponível: {e}. A navegação continuará sem cache em disco."))
        };
        Self {
            root,
            limit: DISK_LIMIT,
            #[cfg(test)]
            stats: CacheStats::default(),
            warning,
            usage: None,
            writes_since_scan: 0,
        }
    }
    pub fn local() -> Self {
        Self::new(crate::privacy::thumbnail_root())
    }
    fn key(&self, source: &Source) -> Result<PathBuf> {
        let version = source.version()?;
        let mut hash = DefaultHasher::new();
        "thumbnail-v5-rgb-260".hash(&mut hash);
        crate::versions::THUMBNAIL_CACHE.hash(&mut hash);
        crate::privacy::generation().hash(&mut hash);
        serde_json::to_string(source)?.hash(&mut hash);
        version.hash(&mut hash);
        Ok(self
            .root
            .join(format!("hmi-thumb-{:016x}.png", hash.finish())))
    }
    pub fn load(
        &mut self,
        source: &Source,
        render: impl FnOnce() -> Result<DynamicImage>,
    ) -> Result<DynamicImage> {
        let generation = crate::privacy::generation();
        if crate::privacy::ram_only() {
            return render();
        }
        let path = self.key(source)?;
        if let Ok(image) = read_thumbnail(&path) {
            if crate::privacy::ram_only() || generation != crate::privacy::generation() {
                return render();
            }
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
        anyhow::ensure!(
            path == self.key(source)? || generation != crate::privacy::generation(),
            "A origem mudou durante a geração da miniatura"
        );
        if let Err(error) = self.store(&path, &image, generation) {
            self.warning=Some(format!("Não foi possível gravar o cache de miniaturas: {error}. As imagens continuam disponíveis nesta sessão."));
        }
        Ok(image)
    }
    fn store(&mut self, path: &Path, image: &DynamicImage, generation: u64) -> Result<()> {
        let _io = crate::privacy::disk_io();
        if crate::privacy::ram_only() || generation != crate::privacy::generation() {
            return Ok(());
        }
        fs::create_dir_all(&self.root)?;
        let old_size = path.metadata().ok().map(|m| m.len());
        let temporary = crate::preferences::unique_temp_path(path);
        let file = create_thumbnail_file(&temporary)?;
        let result = (|| -> Result<()> {
            let mut output = BufWriter::new(file);
            image.write_to(&mut output, ImageFormat::Png)?;
            output.flush()?;
            drop(output);
            if crate::privacy::ram_only() || generation != crate::privacy::generation() {
                fs::remove_file(&temporary)?;
                return Ok(());
            }
            fs::rename(&temporary, path)?;
            let size = path.metadata()?.len();
            if let Some((bytes, count)) = self.usage.as_mut() {
                *bytes = bytes
                    .saturating_sub(old_size.unwrap_or(0))
                    .saturating_add(size);
                *count += usize::from(old_size.is_none());
            }
            self.writes_since_scan += 1;
            // Avoid an O(pages²) metadata walk while generating an ordinary batch.
            // Budget crossings still prune immediately; periodic scans reconcile other processes.
            if self
                .usage
                .is_none_or(|(bytes, count)| bytes > self.limit || count > FILE_LIMIT)
                || self.writes_since_scan >= 64
            {
                self.prune(path)?;
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
    fn prune(&mut self, current: &Path) -> Result<()> {
        #[cfg(test)]
        {
            self.stats.directory_scans += 1;
        }
        let mut files = vec![];
        for entry in fs::read_dir(&self.root)?.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if owned_thumbnail(&path) && file_type.is_file() {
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
        self.usage = Some((total, count));
        self.writes_since_scan = 0;
        Ok(())
    }
}
pub(crate) fn owned_thumbnail(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "png")
        && path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("hmi-thumb-"))
            .is_some_and(|s| s.len() == 16 && s.bytes().all(|c| c.is_ascii_hexdigit()))
}
fn create_thumbnail_file(path: &Path) -> std::io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

fn read_thumbnail(path: &Path) -> Result<DynamicImage> {
    use std::io::{Cursor, Read};
    const LIMIT: u64 = 8 * 1024 * 1024;
    let file = File::open(path)?;
    anyhow::ensure!(file.metadata()?.len() <= LIMIT, "Miniatura inválida");
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    anyhow::ensure!(bytes.len() as u64 <= LIMIT, "Miniatura inválida");
    let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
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

    #[test]
    fn thumbnail_write_does_not_truncate_an_existing_temp_file() {
        let path =
            crate::preferences::unique_temp_path(&std::env::temp_dir().join("thumbnail-test"));
        crate::preferences::write_new(&path, b"preserved").unwrap();
        assert_eq!(
            create_thumbnail_file(&path).unwrap_err().kind(),
            std::io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(&path).unwrap(), b"preserved");
        fs::remove_file(path).unwrap();
    }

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
    fn generating_a_batch_does_not_rescan_the_directory_for_every_thumbnail() {
        let (root, _) = fixture("batch-scans");
        let mut cache = ThumbnailCache::new(root.join("cache"));
        for id in 0..120 {
            let source = root.join(format!("source-{id}.dat"));
            fs::write(&source, b"fixture").unwrap();
            cache.load(&Source::Image(source), || Ok(image())).unwrap();
        }
        assert_eq!(cache.stats.renders, 120);
        assert!(
            cache.stats.directory_scans <= 3,
            "Batch metadata work must be amortized"
        );
        assert!(cache.warning.is_none());
        fs::remove_dir_all(root).unwrap();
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
        let unrelated = cache.root.join("important_user_image.png");
        let hash_named = cache.root.join("0123456789abcdef.png");
        fs::write(&unrelated, b"user data").unwrap();
        fs::write(&hash_named, b"another user image").unwrap();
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
        assert!(unrelated.exists());
        assert!(hash_named.exists());
        let _ = fs::remove_dir_all(&root);
    }
}
