"""Build current sources and package the portable Windows app."""
from pathlib import Path
import hashlib
import json
import os
import shutil
import subprocess
import zipfile
import struct
import tomllib
import tempfile
import uuid
try:
    from .windows_icon import embed_icon
except ImportError:
    from windows_icon import embed_icon

ROOT = Path(__file__).resolve().parents[1]
def copy_unblock_scripts(destination):
    """Ship the destination-side MOTW helpers before hashing and archiving."""
    for filename in ("Desbloquear.ps1", "Desbloquear.cmd"):
        shutil.copy2(ROOT / "tools" / filename, destination / filename)

def publish_directory(staging, destination, release_root):
    """Publish a fresh tree; preserve older generated packages for recovery."""
    release_root = release_root.resolve()
    for path in (staging, destination):
        if path.resolve().parent != release_root:
            raise ValueError("Package paths must remain directly within the release directory")
    previous = None
    if destination.exists():
        previous = release_root / "previous-packages" / f"{destination.name}-{uuid.uuid4().hex}"
        if not previous.resolve().is_relative_to(release_root):
            raise ValueError("Previous package path escaped the release directory")
        previous.parent.mkdir(exist_ok=True)
        destination.rename(previous)
    try:
        staging.rename(destination)
    except OSError:
        if previous is not None:
            previous.rename(destination)
        raise

def main():
    CARGO_HOME = Path(os.environ.get("CARGO_HOME", ROOT / ".dev/cargo-home" if (ROOT / ".dev/cargo-home").is_dir() else Path.home() / ".cargo"))
    VERSION=tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
    subprocess.run(["powershell.exe", "-NoProfile", "-File", str(ROOT / "tools/build.ps1"), "-ReleaseOnly"],
                   cwd=ROOT, env={**os.environ, "CARGO_HOME": str(CARGO_HOME)}, check=True)
    release_root = ROOT / "release"
    release_root.mkdir(exist_ok=True)
    if not release_root.resolve().is_relative_to(ROOT.resolve()):
        raise ValueError("Release directory escaped the workspace")
    final_destination = release_root / f"HMI_Migration_Tool_{VERSION}_Windows_x64"
    DEST = Path(tempfile.mkdtemp(prefix=".hmi-package-", dir=release_root))
    executable=ROOT / "target/release/hmi-migration-tool.exe"
    packaged_executable=DEST / "HMI_Migration_Tool.exe"
    icon=ROOT / "assets/app-icon.ico"
    source_sha256 = hashlib.sha256(executable.read_bytes()).hexdigest()
    shutil.copy2(executable,packaged_executable)
    embed_icon(packaged_executable,icon)
    pdfium=ROOT / "runtime/pdfium.dll"
    shutil.copy2(pdfium, DEST / "pdfium.dll")
    # Bundle MSVC CRT DLLs locally alongside executable and ONNX Runtime so clean Windows 10/11
    # machines without VC++ Redistributable installed can launch without missing-DLL errors.
    sys32 = Path(os.environ.get("WINDIR", r"C:\Windows")) / "System32"
    vcredist_dir = ROOT / "runtime/vcredist"
    for dll_name in ("vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll", "msvcp140_1.dll"):
        src_dll = (vcredist_dir / dll_name) if (vcredist_dir / dll_name).is_file() else (sys32 / dll_name)
        if src_dll.is_file():
            shutil.copy2(src_dll, DEST / dll_name)
    for filename in ("LEIA-ME.md", "README.md", "CHANGELOG.md", "LICENSE", "Cargo.lock"):
        shutil.copy2(ROOT / filename, DEST / filename)
    copy_unblock_scripts(DEST)
    models = ROOT / "runtime/models"
    manifest = json.loads((models / "manifest.json").read_text(encoding="utf-8"))
    (DEST / "models").mkdir(exist_ok=True)
    for asset in manifest["assets"]:
        try:
            from .asset_paths import relative_path
        except ImportError:
            from asset_paths import relative_path
        relative = relative_path(asset)
        src_asset = models / relative
        if hashlib.sha256(src_asset.read_bytes()).hexdigest() != asset["sha256"]:
            raise RuntimeError(f'Model/runtime integrity failure: {asset["name"]}')
        target_asset = DEST / "models" / relative
        target_asset.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src_asset, target_asset)
    shutil.copy2(models / "manifest.json", DEST / "models" / "manifest.json")
    try:
        from .model_contract import optional_files
    except ImportError:
        from model_contract import optional_files
    for optional in optional_files(models, redistribution=True):
        shutil.copy2(optional, DEST / "models" / optional.name)
    shutil.copytree(ROOT / "docs", DEST / "docs", dirs_exist_ok=True)
    shutil.copytree(ROOT / "templates", DEST / "templates")
    shutil.copytree(ROOT / "assets/help", DEST / "assets/help")
    shutil.copy2(ROOT / "assets/Demo_Separacao.jpg", DEST / "Demo_Separacao.jpg")
    shutil.copy2(icon,DEST / "HMI_Migration_Tool.ico")
    (DEST / "Abrir_HMI_Migration_Tool.cmd").write_bytes(b'@echo off\r\nstart "HMI Migration Tool" "%~dp0HMI_Migration_Tool.exe"\r\n')

    env = {**os.environ, "CARGO_HOME": str(CARGO_HOME)}
    host = next(line.split(": ", 1)[1] for line in subprocess.check_output(
        ["rustc", "-vV"], text=True
    ).splitlines() if line.startswith("host: "))
    meta = json.loads(subprocess.check_output([
        "cargo", "metadata", "--locked", "--offline", "--format-version", "1",
        "--filter-platform", host, "--manifest-path", str(ROOT / "Cargo.toml")
    ], env=env))
    resolved = {n["id"] for n in meta["resolve"]["nodes"]}
    notices = ["# Bibliotecas Rust\n\nInventário da resolução de dependências para Windows x64.\n"]
    notices.append("\n## Modelos OCR e Runtime\n\nPaddleOCR PP-OCRv6 Tiny (detecção) + Small (reconhecimento multilíngue): Apache-2.0 (models/LICENSE-Paddle.txt). ONNX Runtime: MIT e avisos de terceiros (models/ORT-LICENSE.txt, models/ORT-ThirdPartyNotices.txt). DirectML: termos Microsoft de redistribuição para aplicações no Windows (models/directml/DirectML-LICENSE.txt), LICENSE-CODE e avisos de terceiros também incluídos. Hashes fixados em models/manifest.json.\n\n## Dependências Rust\n\n")
    for pkg in sorted(meta["packages"], key=lambda p: (p["name"], p["version"])):
        if pkg["id"] not in resolved or not pkg["source"]:
            continue
        base = Path(pkg["manifest_path"]).parent
        out = DEST / "licenses" / "rust" / f'{pkg["name"]}-{pkg["version"]}'
        out.mkdir(parents=True, exist_ok=True)
        notices.append(f'- {pkg["name"]} {pkg["version"]}: {pkg["license"] or "Consultar licença incluída"}\n')
        for entry in base.iterdir():
            if entry.is_file() and entry.name.lower().startswith(("license", "licence", "copying", "notice", "copyright")):
                shutil.copy2(entry, out / entry.name)
        if pkg.get("license_file"):
            file = base / pkg["license_file"]
            if file.is_file(): shutil.copy2(file, out / file.name)
        for file in base.rglob("*"):
            if file.is_file() and any(key in file.name.lower() for key in ("license", "licence", "copyright")):
                target=out / file.relative_to(base)
                target.parent.mkdir(parents=True,exist_ok=True)
                shutil.copy2(file,target)
        if not any(out.iterdir()):
            # Some crates place licensing in a subdirectory or README.
            for dirname in ("licenses", "LICENSES", "LICENSE"):
                if (base / dirname).is_dir(): shutil.copytree(base / dirname, out / dirname, dirs_exist_ok=True)
            for filename in ("README.md", "README", "Cargo.toml"):
                if (base / filename).is_file(): shutil.copy2(base / filename, out / filename)

    pdf_license = ROOT / "runtime" / "licenses"
    if not pdf_license.is_dir():
        raise RuntimeError("Licenças PDFium ausentes; não distribuir sem elas")
    shutil.copytree(pdf_license, DEST / "licenses/pdfium", dirs_exist_ok=True)
    (DEST / "THIRD_PARTY.md").write_text("".join(notices), encoding="utf-8")

    evidence_root = ROOT / "evidence"
    evidence_root.mkdir(exist_ok=True)
    acceptance_parent = Path(tempfile.mkdtemp(prefix=f"portable-{VERSION}-", dir=evidence_root))
    acceptance = acceptance_parent / "acceptance"
    result = subprocess.run([str(packaged_executable), "--self-test", str(acceptance)],
                            cwd=DEST, capture_output=True, text=True, errors="replace",
                            env={**os.environ,
                                 "HMI_MIGRATION_CACHE_DIR": str(acceptance_parent / "cache"),
                                 "HMI_MIGRATION_FORCE_CPU": "1"},
                            timeout=300,
                            creationflags=subprocess.CREATE_NO_WINDOW)
    if result.returncode:
        raise RuntimeError(f"Portable acceptance failed ({result.returncode}): {result.stderr}")
    report = json.loads((acceptance / "self-test.json").read_text(encoding="utf-8"))
    if not report.get("passed") or report.get("version") != VERSION or report.get("app") != "HMI Migration Tool":
        raise RuntimeError("Portable acceptance report does not match this build")
    shutil.copy2(acceptance / "self-test.json", DEST / "self-test.json")
    ocr_validation = ROOT / "evidence" / "ocr-performance" / f"validation-{VERSION}.json"
    if ocr_validation.is_file():
        proof = json.loads(ocr_validation.read_text(encoding="utf-8"))
        if (not proof.get("passed") or proof.get("version") != VERSION
                or proof.get("source_exe_sha256") != source_sha256):
            raise RuntimeError("OCR performance validation does not match this build")
        shutil.copy2(ocr_validation, DEST / "ocr-performance.json")
    ui_evidence=ROOT / "evidence" / f"interface-final-{VERSION}-validated" / "ui-smoke.json"
    if ui_evidence.is_file():
        proof = json.loads(ui_evidence.read_text(encoding="utf-8"))
        if (proof.get("version") != VERSION or proof.get("errors")
                or proof.get("preferences_written") is not False
                or len(proof.get("screenshots", [])) != 20
                or proof.get("source_exe_sha256") != source_sha256):
            raise RuntimeError("UI validation does not match this build")
        shutil.copy2(ui_evidence,DEST / "ui-smoke.json")
    lines=[]
    for file in sorted(DEST.rglob("*")):
        if file.is_file() and file.name != "SHA256SUMS.txt":
            lines.append(f'{hashlib.sha256(file.read_bytes()).hexdigest()}  {file.relative_to(DEST).as_posix()}')
    (DEST / "SHA256SUMS.txt").write_text("\n".join(lines)+"\n", encoding="utf-8")

    # Verify self-contained PE DLL dependencies (no external third-party runtime DLL missing)
    import_sys_prefixes = ("api-ms-win-", "ext-ms-win-")
    std_win_dlls = {
        "kernel32.dll", "ntdll.dll", "user32.dll", "gdi32.dll", "advapi32.dll",
        "shell32.dll", "ole32.dll", "oleaut32.dll", "combase.dll", "msvcrt.dll",
        "shlwapi.dll", "uxtheme.dll", "dwmapi.dll", "imm32.dll", "opengl32.dll",
        "psapi.dll", "bcryptprimitives.dll", "setupapi.dll", "dbghelp.dll", "dxgi.dll",
        "d3d12.dll",  # Windows 10/11 Direct3D runtime imported by optional DirectML.
    }
    def pe_imports(pe_path: Path):
        data = pe_path.read_bytes()
        pe = struct.unpack_from("<I", data, 0x3c)[0]
        nsec = struct.unpack_from("<H", data, pe + 6)[0]
        opt = struct.unpack_from("<H", data, pe + 20)[0]
        magic = struct.unpack_from("<H", data, pe + 24)[0]
        imp_rva = struct.unpack_from("<I", data, pe + 24 + (120 if magic == 0x20b else 104))[0]
        secs = []
        off = pe + 24 + opt
        for _ in range(nsec):
            va, vs, raw = struct.unpack_from("<III", data, off + 12)
            rp = struct.unpack_from("<I", data, off + 20)[0]
            secs.append((va, max(vs, raw), rp))
            off += 40
        def rva2off(r):
            for va, sz, rp in secs:
                if va <= r < va + sz:
                    return rp + (r - va)
            return None
        cur = rva2off(imp_rva)
        out = []
        while cur is not None:
            _, _, _, name_rva, _ = struct.unpack_from("<IIIII", data, cur)
            if name_rva == 0:
                break
            no = rva2off(name_rva)
            end = data.index(b"\x00", no)
            out.append(data[no:end].decode("ascii", "ignore").lower())
            cur += 20
        return out

    for pe_file in (packaged_executable, *sorted(DEST.glob("*.dll")), *sorted((DEST / "models").rglob("*.dll"))):
        for dll in pe_imports(pe_file):
            if dll in std_win_dlls or dll.startswith(import_sys_prefixes):
                continue
            if not (pe_file.parent / dll).is_file() and not (DEST / dll).is_file():
                raise RuntimeError(f"Unbundled non-system DLL dependency for {pe_file.name}: {dll}")

    subprocess.run(["python",str(ROOT / "tools/check_neutrality.py"),"--package-dir",str(DEST)],cwd=ROOT,check=True)
    archive = release_root / f"{final_destination.name}_Portatil.zip"
    with tempfile.NamedTemporaryFile(prefix=".hmi-archive-",suffix=".partial",dir=release_root,delete=False) as output:
        temporary_archive = Path(output.name)
    with zipfile.ZipFile(temporary_archive,"w",zipfile.ZIP_DEFLATED,compresslevel=6,strict_timestamps=False) as z:
        for file in sorted(DEST.rglob("*")):
            if file.is_file(): z.write(file,Path(final_destination.name) / file.relative_to(DEST))
    publish_directory(DEST,final_destination,release_root)
    temporary_archive.replace(archive)
    print(json.dumps({"exe":str(final_destination / packaged_executable.name),"zip":str(archive),"zip_bytes":archive.stat().st_size},indent=2))


if __name__ == "__main__":
    main()
