//! Persist portable Windows paths without changing device/volume namespaces.
use serde::{Serialize, Serializer};
use std::path::{Path, PathBuf};

// Win32 also recognizes DOS devices inside ordinary-looking paths and before
// an extension, e.g. "folder\NUL.png". Check before any filesystem probe.
fn dos_device(component: &str) -> bool {
    let stem = component
        .split(['.', ':'])
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ');
    if ["NUL", "CON", "PRN", "AUX", "CONIN$", "CONOUT$"]
        .iter()
        .any(|name| stem.eq_ignore_ascii_case(name))
    {
        return true;
    }
    stem.split_at_checked(3).is_some_and(|(prefix, suffix)| {
        (prefix.eq_ignore_ascii_case("COM") || prefix.eq_ignore_ascii_case("LPT"))
            && matches!(
                suffix,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
    })
}

fn local_session_path(path: &Path) -> bool {
    let Some(name) = path.to_str() else {
        return false;
    };
    let local = if let Some(drive) = name.strip_prefix(r"\\?\") {
        // Allow only the verbatim drive form. UNC, volumes, pipes and other
        // device namespaces must not be resolved by the session loader.
        if !matches!(
            drive.as_bytes(),
            [b'a'..=b'z' | b'A'..=b'Z', b':', b'\\', ..]
        ) {
            return false;
        }
        drive
    } else {
        if matches!(
            name.as_bytes(),
            [b'\\' | b'/', b'\\' | b'/', ..] | [b'\\' | b'/', b'?', b'?', b'\\' | b'/', ..]
        ) {
            return false;
        }
        name
    };
    let tail = match local.as_bytes() {
        [b'a'..=b'z' | b'A'..=b'Z', b':', ..] => &local[2..],
        _ => local,
    };
    !tail.split(['/', '\\']).any(dos_device)
}

impl super::Source {
    /// Same representation as the session, including the extended drive
    /// prefix stripped on Windows. Never use a lossy UTF-8 conversion.
    pub(crate) fn approval_path_bytes(&self) -> Vec<u8> {
        portable(self.path()).into_os_string().into_encoded_bytes()
    }

    pub(crate) fn session_path_allowed(&self) -> bool {
        let path = self.path();
        if !local_session_path(path) {
            return false;
        }
        // A relative path can inherit a UNC working directory. Resolve it
        // lexically, never with canonicalize(), which probes the filesystem.
        #[cfg(windows)]
        if !path.is_absolute() {
            return std::path::absolute(path).is_ok_and(|full| local_session_path(&full));
        }
        true
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_paths_reject_unc_and_devices_but_allow_local_drive_and_relative_files() {
        for name in [
            r"\\server\share\screen.png",
            r"//server/share/screen.png",
            r"\/server\share\screen.pdf",
            r"\\?\UNC\server\share\screen.docx",
            r"\\.\pipe\input",
            r"\\?\Volume{abc}\file.pdf",
            r"\??\UNC\server\share\file.pdf",
            r"\\?\GLOBALROOT\Device\HarddiskVolume1\file.pdf",
            r"CON",
            r"C:NUL.txt",
            r"C:\input\prn .png",
            r"input\Com1.dat",
            r"input\lpt²",
        ] {
            assert!(!local_session_path(Path::new(name)), "{name}");
        }
        for name in [
            r"C:\Ação\pressão.png",
            r"\\?\C:\Ação\pressão.png",
            r"d:/input/CONSOLE.docx",
            r"..\input\Com10.png",
            r"figures/screen.png",
        ] {
            assert!(local_session_path(Path::new(name)), "{name}");
        }
    }

    #[cfg(windows)]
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
