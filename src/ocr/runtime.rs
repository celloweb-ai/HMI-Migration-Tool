//! Validate native libraries once, under the shared ORT initialization lock.
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

#[derive(serde::Deserialize)]
struct Manifest {
    assets: Vec<Asset>,
}

#[derive(serde::Deserialize)]
struct Asset {
    #[serde(default)]
    directory: String,
    name: String,
    sha256: String,
}

fn verified_directory(models: &Path, selected: &Path) -> Result<PathBuf> {
    let directory = fs::canonicalize(selected)?;
    ensure!(
        directory.is_absolute() && directory.is_dir(),
        "Diretório de runtime inválido"
    );
    // Debug fixtures can contain only stand-ins for the files they exercise.
    // A release always verifies against the embedded distribution manifest,
    // even when the copy next to the DLLs was removed or replaced.
    if cfg!(debug_assertions) && !models.join("manifest.json").try_exists()? {
        return Ok(directory);
    }
    let subdir = if selected == models { "" } else { "directml" };
    let manifest: Manifest =
        serde_json::from_slice(include_bytes!("../../runtime/asset-manifest.json"))?;
    for name in [
        "onnxruntime.dll",
        "onnxruntime_providers_shared.dll",
        "DirectML.dll",
    ] {
        if name == "DirectML.dll" && subdir.is_empty() {
            continue;
        }
        let entry = manifest
            .assets
            .iter()
            .find(|asset| asset.directory == subdir && asset.name == name)
            .context("DLL de OCR ausente no manifesto")?;
        let path = directory.join(name);
        let mut digest = Sha256::new();
        const LIMIT: u64 = 256 * 1024 * 1024;
        let mut file = File::open(path)?.take(LIMIT + 1);
        let n = io::copy(&mut file, &mut digest)?;
        ensure!(
            n <= LIMIT && format!("{:x}", digest.finalize()) == entry.sha256,
            "Falha de integridade na biblioteca de OCR {name}"
        );
    }
    Ok(directory)
}

pub(super) fn prepare(models: &Path) -> Result<PathBuf> {
    let selected = super::device::runtime_dir(models);
    let directory = verified_directory(models, &selected)?;
    #[cfg(windows)]
    if selected != models {
        if let Err(error) = load_directml(&directory) {
            super::timing::warning(format!(
                "Runtime DirectML indisponível; usando CPU: {error}"
            ));
            return Ok(verified_directory(models, models)?.join("onnxruntime.dll"));
        }
    }
    Ok(directory.join("onnxruntime.dll"))
}

#[cfg(windows)]
fn load_directml(directory: &Path) -> Result<()> {
    use std::{os::windows::ffi::OsStrExt, sync::OnceLock};
    use windows::{
        core::PCWSTR,
        Win32::System::LibraryLoader::{
            LoadLibraryExW, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
        },
    };
    static DIRECTML: OnceLock<usize> = OnceLock::new();
    if DIRECTML.get().is_none() {
        let path = fs::canonicalize(directory.join("DirectML.dll"))?;
        ensure!(path.is_absolute(), "Caminho DirectML inválido");
        let wide: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        // SAFETY: wide is a live, nul-terminated absolute path and the module
        // remains loaded for the entire lifetime of the shared ORT environment.
        let module = unsafe {
            LoadLibraryExW(
                PCWSTR(wide.as_ptr()),
                None,
                LOAD_LIBRARY_SEARCH_DEFAULT_DIRS | LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
            )
        }?;
        let _ = DIRECTML.set(module.0 as usize);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_rejects_replaced_library_even_with_local_manifest() {
        let root = std::env::temp_dir().join(format!(
            "runtime-{}-{}",
            std::process::id(),
            crate::model::new_region_id()
        ));
        fs::create_dir(&root).unwrap();
        let fake = b"invalid runtime";
        let manifest = serde_json::json!({
            "assets": [{"name":"onnxruntime.dll", "sha256":format!("{:x}", Sha256::digest(fake))}]
        });
        fs::write(root.join("manifest.json"), manifest.to_string()).unwrap();
        fs::write(root.join("onnxruntime.dll"), fake).unwrap();
        let error = verified_directory(&root, &root).unwrap_err();
        assert!(error.to_string().contains("integridade"));
        fs::remove_file(root.join("onnxruntime.dll")).unwrap();
        fs::remove_file(root.join("manifest.json")).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
