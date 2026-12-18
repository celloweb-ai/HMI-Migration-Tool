//! Optional automatic caches; explicit session/inventory exports remain user actions.
use anyhow::Result;
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};
static RAM_ONLY: AtomicBool = AtomicBool::new(false);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static DISK_IO: std::sync::Mutex<()> = std::sync::Mutex::new(());
// Cache invalidation is process-wide. Tests that clear it or assert reuse must
// not change the generation underneath another test's recognition fixture.
#[cfg(test)]
pub(crate) fn cache_test_lock() -> std::sync::MutexGuard<'static, ()> {
    static TEST_CACHE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    TEST_CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
pub fn disk_io() -> std::sync::MutexGuard<'static, ()> {
    DISK_IO
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
pub fn ram_only() -> bool {
    RAM_ONLY.load(Ordering::Acquire)
}
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}
pub fn configure(enabled: bool) {
    if RAM_ONLY.swap(enabled, Ordering::AcqRel) != enabled {
        GENERATION.fetch_add(1, Ordering::AcqRel);
    }
}
fn root() -> PathBuf {
    std::env::var_os("HMI_MIGRATION_CACHE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::preferences::app_data_dir().join("cache"))
}
pub(crate) fn thumbnail_root() -> PathBuf {
    root().join("thumbnails-v5")
}
fn clear_directory(directory: &Path, extension: &str, digits: &[usize]) -> Result<usize> {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error.into()),
    };
    let mut count = 0;
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let Some(name) = path.file_stem().and_then(|name| name.to_str()) else {
            continue;
        };
        if digits.contains(&name.len())
            && name.bytes().all(|c| c.is_ascii_hexdigit())
            && path.extension().is_some_and(|value| value == extension)
            && entry.file_type()?.is_file()
        {
            std::fs::remove_file(path)?;
            count += 1;
        }
    }
    Ok(count)
}
pub fn clear_ocr() -> Result<usize> {
    let _io = disk_io();
    GENERATION.fetch_add(1, Ordering::AcqRel);
    crate::ocr::clear_memory_cache();
    let root = root();
    Ok(clear_directory(&root.join("ocr-v1"), "json", &[16])?
        + clear_directory(&root.join("ocr-v3"), "json", &[64])?)
}
pub fn clear_automatic() -> Result<usize> {
    let mut count = clear_ocr()?;
    let _io = disk_io();
    // Only the old dedicated default namespace is known to belong to the app.
    // Never infer ownership of legacy PNGs in a user-configured shared root.
    if std::env::var_os("HMI_MIGRATION_CACHE_DIR").is_none() {
        count += clear_directory(&root().join("thumbnails-v4"), "png", &[16])?;
    }
    let entries = match std::fs::read_dir(thumbnail_root()) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(count),
        Err(error) => return Err(error.into()),
    };
    let mut removed = count;
    for entry in entries {
        let entry = entry?;
        if entry.file_type()?.is_file() && crate::cache::owned_thumbnail(&entry.path()) {
            std::fs::remove_file(entry.path())?;
            removed += 1;
        }
    }
    Ok(removed)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clearing_cache_never_removes_unrelated_files_or_directories() {
        let directory = std::env::temp_dir().join(format!(
            "hmi-private-cache-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&directory).unwrap();
        std::fs::write(directory.join(format!("{}.json", "a".repeat(64))), b"cache").unwrap();
        std::fs::write(directory.join("important.json"), b"user data").unwrap();
        std::fs::create_dir(directory.join("b".repeat(64))).unwrap();
        assert_eq!(clear_directory(&directory, "json", &[64]).unwrap(), 1);
        assert!(directory.join("important.json").exists());
        assert!(directory.join("b".repeat(64)).is_dir());
        std::fs::remove_dir_all(directory).unwrap();
    }
}
