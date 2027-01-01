//! Content identity cached only while the OS file-change stamp is unchanged.
use super::SourceVersion;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

/// Shared upper bound for files read to fingerprint or import a source.
pub(crate) const MAX_SOURCE_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize)]
pub(crate) struct Stamp {
    length: u64,
    modified: Option<SystemTime>,
    changed: i128,
}
// Metadata only: 4096 entries cover the supported multi-file batches. Digests
// are shared across worker/UI threads; no image/model bytes are retained.
const MAX_ENTRIES: usize = 4096;
#[derive(Default)]
struct Cache {
    tick: u64,
    entries: HashMap<PathBuf, (Stamp, SourceVersion, u64)>,
}
static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
fn cache() -> std::sync::MutexGuard<'static, Cache> {
    CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
#[cfg(test)]
thread_local! { static READ_BYTES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; }
#[cfg(test)]
pub(crate) fn read_bytes() -> u64 {
    READ_BYTES.with(|n| n.get())
}
pub(crate) fn fingerprint(path: &Path) -> io::Result<Option<Stamp>> {
    stamp(&File::open(path)?)
}

pub(crate) fn cacheable(stamp: &Stamp) -> bool {
    // ChangeTime can have coarser resolution than rapid writes (including on
    // Windows CI volumes). Never reuse a digest within the timestamp's settling
    // window, even when length and the restored modification time also agree.
    let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH) else {
        return false;
    };
    #[cfg(windows)]
    let changed_ns = (stamp.changed - 116_444_736_000_000_000) * 100;
    #[cfg(not(windows))]
    let changed_ns = stamp.changed;
    changed_ns > 0 && now.as_nanos() as i128 - changed_ns > 3_000_000_000
}

fn stamp(file: &File) -> io::Result<Option<Stamp>> {
    let metadata = file.metadata()?;
    #[cfg(windows)]
    let changed = {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::{
            Foundation::HANDLE,
            Storage::FileSystem::{FileBasicInfo, GetFileInformationByHandleEx, FILE_BASIC_INFO},
        };
        let mut info = FILE_BASIC_INFO::default();
        let result = unsafe {
            GetFileInformationByHandleEx(
                HANDLE(file.as_raw_handle()),
                FileBasicInfo,
                &mut info as *mut _ as *mut _,
                std::mem::size_of::<FILE_BASIC_INFO>() as u32,
            )
        };
        if result.is_err() || info.ChangeTime == 0 {
            return Ok(None);
        }
        i128::from(info.ChangeTime)
    };
    #[cfg(unix)]
    let changed = {
        use std::os::unix::fs::MetadataExt;
        i128::from(metadata.ctime()) * 1_000_000_000 + i128::from(metadata.ctime_nsec())
    };
    #[cfg(not(any(windows, unix)))]
    {
        let _ = metadata;
        return Ok(None);
    }
    #[cfg(any(windows, unix))]
    Ok(Some(Stamp {
        length: metadata.len(),
        modified: metadata.modified().ok(),
        changed,
    }))
}

pub(super) fn read(path: &Path) -> io::Result<SourceVersion> {
    let mut file = File::open(path)?;
    let before = stamp(&file)?;
    if let Some(stamp) = before.as_ref().filter(|s| cacheable(s)) {
        let mut cache = cache();
        cache.tick = cache.tick.wrapping_add(1);
        let tick = cache.tick;
        if let Some((old, version, used)) = cache
            .entries
            .get_mut(path)
            .filter(|(old, _, _)| old == stamp)
        {
            let _ = old;
            *used = tick;
            return Ok(*version);
        }
    }

    let metadata = file.metadata()?;
    if metadata.len() > MAX_SOURCE_BYTES {
        return Err(io::Error::other("Arquivo excede 512 MiB"));
    }
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 131072];
    let mut total = 0u64;
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        total += count as u64;
        #[cfg(test)]
        READ_BYTES.with(|n| n.set(n.get() + count as u64));
        if total > MAX_SOURCE_BYTES {
            return Err(io::Error::other("Arquivo excede 512 MiB"));
        }
        hash.update(&buffer[..count]);
    }
    if before != stamp(&file)? {
        return Err(io::Error::other(
            "A origem mudou durante a identificação de conteúdo",
        ));
    }
    let version = SourceVersion {
        length: metadata.len(),
        modified: metadata.modified().ok(),
        sha256: Some(hash.finalize().into()),
    };
    if let Some(stamp) = before.filter(cacheable) {
        let mut cache = cache();
        cache.tick = cache.tick.wrapping_add(1);
        let tick = cache.tick;
        cache
            .entries
            .insert(path.to_owned(), (stamp, version, tick));
        if cache.entries.len() > MAX_ENTRIES {
            if let Some(oldest) = cache
                .entries
                .iter()
                .min_by_key(|(_, (_, _, used))| *used)
                .map(|(p, _)| p.clone())
            {
                cache.entries.remove(&oldest);
            }
        }
    }

    Ok(version)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a07_repeated_batches_share_digests_across_threads_without_sixteen_file_thrashing() {
        let root = std::env::temp_dir().join(format!("hmi-digest-batch-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let paths: Vec<_> = (0..295)
            .map(|i| {
                let p = root.join(format!("{i}.dat"));
                std::fs::write(&p, vec![i as u8; 1024]).unwrap();
                p
            })
            .collect();
        std::thread::sleep(std::time::Duration::from_millis(3100));
        for p in &paths {
            read(p).unwrap();
        }
        let before = read_bytes();
        for n in [17, 100, 295] {
            for p in &paths[..n] {
                read(p).unwrap();
            }
        }
        assert_eq!(
            read_bytes(),
            before,
            "Stable batches must not reread/hash file bodies"
        );
        let other = paths.clone();
        std::thread::spawn(move || {
            let before = read_bytes();
            for p in other {
                read(&p).unwrap();
            }
            assert_eq!(read_bytes(), before);
        })
        .join()
        .unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn same_size_and_restored_mtime_do_not_hide_changed_content() {
        let path =
            std::env::temp_dir().join(format!("hmi-content-revision-{}.dat", std::process::id()));
        std::fs::write(&path, b"old bytes").unwrap();
        let modified = path.metadata().unwrap().modified().unwrap();
        let old = read(&path).unwrap();
        assert_eq!(read(&path).unwrap(), old);
        std::fs::write(&path, b"new bytes").unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_times(std::fs::FileTimes::new().set_modified(modified))
            .unwrap();
        let new = read(&path).unwrap();
        assert_ne!(old, new);
        assert_eq!(old.length, new.length);
        assert_eq!(old.modified, new.modified);
        std::fs::remove_file(path).unwrap();
    }
}
