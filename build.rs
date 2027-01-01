use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

fn rust_sources(directory: &Path, output: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            return Err(std::io::Error::other("Rust sources must not be symlinks"));
        }
        if kind.is_dir() {
            rust_sources(&entry.path(), output)?;
        } else if kind.is_file() && entry.path().extension().is_some_and(|ext| ext == "rs") {
            output.push(entry.path());
        }
    }
    Ok(())
}

fn main() -> std::io::Result<()> {
    let root = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("Cargo manifest root"));
    let mut files = vec![
        root.join("Cargo.toml"),
        root.join("Cargo.lock"),
        root.join("build.rs"),
    ];
    rust_sources(&root.join("src"), &mut files)?;
    let mut files: Vec<_> = files
        .into_iter()
        .map(|path| {
            let relative = path
                .strip_prefix(&root)
                .expect("Source root")
                .to_str()
                .expect("UTF-8 source path")
                .replace('\\', "/");
            (relative, path)
        })
        .collect();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut digest = Sha256::new();
    digest.update(b"hmi-render-source-v1\0");
    println!("cargo:rerun-if-changed=src");
    for (relative, path) in files {
        println!("cargo:rerun-if-changed={relative}");
        let mut file = fs::File::open(path)?;
        digest.update((relative.len() as u64).to_le_bytes());
        digest.update(relative.as_bytes());
        digest.update(file.metadata()?.len().to_le_bytes());
        let mut bytes = [0u8; 65536];
        loop {
            let count = file.read(&mut bytes)?;
            if count == 0 {
                break;
            }
            digest.update(&bytes[..count]);
        }
    }
    println!(
        "cargo:rustc-env=HMI_RENDER_SOURCE_SHA256={:x}",
        digest.finalize()
    );
    Ok(())
}
