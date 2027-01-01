"""Reproduce build.rs's compiled source identity without building or inference."""
import hashlib
from pathlib import Path


def source_names(repository):
    repository = Path(repository)
    sources = repository / "src"
    if any(path.is_symlink() for path in sources.rglob("*")):
        raise ValueError("Rust sources must not be symlinks")
    return sorted({path.relative_to(repository).as_posix() for path in sources.rglob("*.rs") if path.is_file()} | {"Cargo.toml", "Cargo.lock", "build.rs"})


def render_source_digest(repository=None):
    repository = Path(repository) if repository is not None else Path(__file__).resolve().parents[2]
    digest = hashlib.sha256(b"hmi-render-source-v1\0")
    for name in source_names(repository):
        encoded = name.encode("utf-8")
        path = repository / name
        digest.update(len(encoded).to_bytes(8, "little"))
        digest.update(encoded)
        digest.update(path.stat().st_size.to_bytes(8, "little"))
        with path.open("rb") as file:
            for block in iter(lambda: file.read(65536), b""): digest.update(block)
    return digest.hexdigest()


if __name__ == "__main__":
    print(render_source_digest())
