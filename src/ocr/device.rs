//! Keep the optimized CPU runtime independent of the optional DirectML build.
use super::*;
const DIRECTML_FILES: [&str; 2] = ["directml/onnxruntime.dll", "directml/DirectML.dll"];

fn complete_directml_runtime(models: &Path) -> bool {
    DIRECTML_FILES
        .iter()
        .all(|name| models.join(name).is_file())
}

pub(super) fn accelerator(models: &Path) -> Option<i32> {
    if std::env::var_os("HMI_MIGRATION_FORCE_CPU").is_some_and(|v| v == "1")
        || !complete_directml_runtime(models)
    {
        return None;
    }
    hardware_adapter()
}
#[cfg(windows)]
fn hardware_adapter() -> Option<i32> {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
    };
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
    let force = std::env::var_os("HMI_MIGRATION_DIRECTML").is_some_and(|v| v == "1");
    let mut best = None;
    for index in 0..32 {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
            break;
        };
        let Ok(descriptor) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        if descriptor.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            continue;
        }
        // Shared-memory integrated graphics performed worse than CPU in the local
        // acceptance probe. Automatic selection requires dedicated video memory.
        let bytes = descriptor.DedicatedVideoMemory;
        if (force || bytes >= 1024 * 1024 * 1024)
            && best.is_none_or(|(_, previous)| bytes > previous)
        {
            best = Some((index as i32, bytes));
        }
    }
    best.map(|(index, _)| index)
}
#[cfg(not(windows))]
fn hardware_adapter() -> Option<i32> {
    None
}

pub(super) fn runtime_dir(models: &Path) -> PathBuf {
    if accelerator(models).is_some() {
        models.join("directml")
    } else {
        models.to_owned()
    }
}
pub(super) fn fingerprint_files(models: &Path) -> Vec<&'static str> {
    let mut files = super::paddle::ASSETS.to_vec();
    // The CPU runtime is also a possible fallback on accelerated machines.
    files.push("onnxruntime.dll");
    if accelerator(models).is_some() {
        files.extend(DIRECTML_FILES);
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_directml_runtime_does_not_break_the_cpu_fingerprint() {
        let root = std::env::temp_dir().join(format!(
            "ocr-device-{}-{}",
            std::process::id(),
            crate::model::new_region_id()
        ));
        let gpu = root.join("directml");
        std::fs::create_dir_all(&gpu).unwrap();
        for name in fingerprint_files(&root) {
            std::fs::write(root.join(name), b"cpu").unwrap();
        }
        let cpu_files = fingerprint_files(&root);
        std::fs::write(root.join(DIRECTML_FILES[0]), b"provider").unwrap();
        assert!(!complete_directml_runtime(&root));
        assert_eq!(runtime_dir(&root), root);
        assert_eq!(fingerprint_files(&root), cpu_files);
        crate::ocr::engine_cache::ModelKey::read(&root, &cpu_files).unwrap();
        std::fs::write(root.join(DIRECTML_FILES[1]), b"directml").unwrap();
        assert!(complete_directml_runtime(&root));
        for name in cpu_files.into_iter().chain(DIRECTML_FILES) {
            std::fs::remove_file(root.join(name)).unwrap();
        }
        std::fs::remove_dir(gpu).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
