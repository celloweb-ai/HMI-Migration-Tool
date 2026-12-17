//! Content identity cached only while the OS file-change stamp is unchanged.
use super::SourceVersion;
use sha2::{Digest, Sha256};
use std::{
    cell::RefCell,
    collections::VecDeque,
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, PartialEq, Eq)]
struct Stamp {
    length: u64,
    modified: Option<SystemTime>,
    changed: i128,
}
thread_local! {static CACHE:RefCell<VecDeque<(PathBuf,Stamp,SourceVersion)>>=const {RefCell::new(VecDeque::new())};}

fn cacheable(stamp: &Stamp) -> bool {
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
        if let Some(found) = CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            let index = cache.iter().position(|(p, s, _)| p == path && s == stamp)?;
            let entry = cache.remove(index)?;
            let version = entry.2;
            cache.push_back(entry);
            Some(version)
        }) {
            return Ok(found);
        }
    }
    let metadata = file.metadata()?;
    if metadata.len() > crate::ingest::MAX_SOURCE_BYTES {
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
        if total > crate::ingest::MAX_SOURCE_BYTES {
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
        CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            cache.retain(|(p, _, _)| p != path);
            cache.push_back((path.to_owned(), stamp, version));
            while cache.len() > 16 {
                cache.pop_front();
            }
        });
    }
    Ok(version)
}

#[cfg(test)]
mod tests {
    use super::*;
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
