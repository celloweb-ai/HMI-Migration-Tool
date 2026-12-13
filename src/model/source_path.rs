//! Persist portable Windows paths without changing device/volume namespaces.
use serde::{Serialize, Serializer};
use std::path::{Path, PathBuf};

fn portable(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        let units: Vec<u16> = path.as_os_str().encode_wide().collect();
        if units.starts_with(&[92, 92, 63, 92]) {
            let tail = &units[4..];
            if tail.len() >= 3
                && ((65..=90).contains(&tail[0]) || (97..=122).contains(&tail[0]))
                && tail[1..3] == [58, 92]
            {
                return PathBuf::from(std::ffi::OsString::from_wide(tail));
            }
            if tail.len() >= 4
                && [tail[0] | 32, tail[1] | 32, tail[2] | 32, tail[3]] == [117, 110, 99, 92]
            {
                let mut normal = vec![92, 92];
                normal.extend_from_slice(&tail[4..]);
                return PathBuf::from(std::ffi::OsString::from_wide(&normal));
            }
        }
    }
    path.to_path_buf()
}

pub(super) fn serialize<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
    portable(path).serialize(serializer)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn drive_and_unc_paths_preserve_unicode_and_device_paths_remain_untouched() {
        for (source, expected) in [
            (r"\\?\C:\Ação\pressão.png", r"C:\Ação\pressão.png"),
            (
                r"\\?\UNC\server\share\válvula.pdf",
                r"\\server\share\válvula.pdf",
            ),
            (r"\\?\Volume{abc}\file.pdf", r"\\?\Volume{abc}\file.pdf"),
            (r"C:\normal\tela.png", r"C:\normal\tela.png"),
        ] {
            assert_eq!(portable(Path::new(source)), PathBuf::from(expected));
            let source = crate::model::Source::Image(PathBuf::from(source));
            assert_eq!(serde_json::to_value(source).unwrap()["Image"], expected);
        }
    }
}
