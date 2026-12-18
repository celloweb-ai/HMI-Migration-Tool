//! Cache successful model instances by file revision; transient failures have a short cooldown.
use anyhow::Result;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub(super) struct ModelKey {
    root: PathBuf,
    files: Vec<(PathBuf, crate::model::SourceVersion)>,
}
impl ModelKey {
    pub fn read(root: &Path, names: &[&str]) -> Result<Self> {
        let files = names
            .iter()
            .map(|name| {
                let path = root.join(name);
                let version = crate::model::Source::Image(path.clone()).version()?;
                Ok((path, version))
            })
            .collect::<std::io::Result<Vec<_>>>()?;
        Ok(Self {
            root: root.to_path_buf(),
            files,
        })
    }
}
struct Entry<T> {
    key: ModelKey,
    value: std::result::Result<Arc<T>, String>,
    attempted: Instant,
}
pub(super) struct EngineCache<T> {
    value: Mutex<Option<Entry<T>>>,
}
impl<T> Default for EngineCache<T> {
    fn default() -> Self {
        Self {
            value: Mutex::new(None),
        }
    }
}
impl<T> EngineCache<T> {
    pub fn get(&self, key: ModelKey, load: impl FnOnce() -> Result<T>) -> Result<Arc<T>> {
        let mut cache = self
            .value
            .lock()
            .map_err(|_| anyhow::anyhow!("Cache de motores OCR interrompido"))?;
        if let Some(entry) = cache.as_ref().filter(|e| e.key == key) {
            if entry.value.is_ok() || entry.attempted.elapsed() < Duration::from_secs(2) {
                return entry
                    .value
                    .as_ref()
                    .map(Arc::clone)
                    .map_err(|error| anyhow::anyhow!("{error}"));
            }
        }
        let value = load().map(Arc::new).map_err(|error| format!("{error:#}"));
        let result = value
            .as_ref()
            .map(Arc::clone)
            .map_err(|error| anyhow::anyhow!("{error}"));
        *cache = Some(Entry {
            key,
            value,
            attempted: Instant::now(),
        });
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;
    #[test]
    fn a11_same_size_and_restored_mtime_reload_the_engine_when_model_bytes_change() {
        let root = std::env::temp_dir().join(format!("hmi-engine-strong-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("model.bin");
        std::fs::write(&file, b"old-model").unwrap();
        let modified = file.metadata().unwrap().modified().unwrap();
        let old = ModelKey::read(&root, &["model.bin"]).unwrap();
        let cache = EngineCache::default();
        let first = cache.get(old.clone(), || Ok(1)).unwrap();
        std::fs::write(&file, b"new-model").unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(&file)
            .unwrap()
            .set_times(std::fs::FileTimes::new().set_modified(modified))
            .unwrap();
        let changed = ModelKey::read(&root, &["model.bin"]).unwrap();
        assert_ne!(old, changed);
        let next = cache.get(changed, || Ok(2)).unwrap();
        assert_eq!(*next, 2);
        assert!(!Arc::ptr_eq(&first, &next));
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn model_replacements_reload_and_transient_failures_do_not_poison_the_process() {
        let root = std::env::temp_dir().join(format!(
            "hmi-engine-cache-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let file = root.join("model.dat");
        std::fs::write(&file, b"original").unwrap();
        let key = ModelKey::read(&root, &["model.dat"]).unwrap();
        let cache = EngineCache::default();
        let first = cache.get(key.clone(), || Ok(1u32)).unwrap();
        let shared = cache
            .get(key, || panic!("Unchanged models must reuse the engine"))
            .unwrap();
        assert!(Arc::ptr_eq(&first, &shared));
        std::fs::write(&file, b"replacement model").unwrap();
        let changed = ModelKey::read(&root, &["model.dat"]).unwrap();
        assert!(cache
            .get(changed.clone(), || anyhow::bail!("temporary file lock"))
            .is_err());
        assert!(cache
            .get(changed.clone(), || panic!(
                "Failure cooldown must avoid a retry storm"
            ))
            .is_err());
        cache.value.lock().unwrap().as_mut().unwrap().attempted =
            Instant::now() - Duration::from_secs(3);
        let recovered = cache.get(changed, || Ok(2)).unwrap();
        assert_eq!(*recovered, 2);
        assert!(!Arc::ptr_eq(&first, &recovered));
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
