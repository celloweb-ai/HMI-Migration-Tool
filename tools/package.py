"""Build current sources and package the portable Windows app."""
from pathlib import Path
import hashlib
import filecmp
import json
import os
import shutil
import subprocess
import zipfile
import struct
import tomllib
import tempfile
try:
    from .windows_icon import embed_icon
except ImportError:
    from windows_icon import embed_icon

ROOT = Path(__file__).resolve().parents[1]
def main():
    CARGO_HOME = Path(os.environ.get("CARGO_HOME", ROOT / ".dev/cargo-home" if (ROOT / ".dev/cargo-home").is_dir() else Path.home() / ".cargo"))
    VERSION=tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
    subprocess.run(["powershell.exe", "-NoProfile", "-File", str(ROOT / "tools/build.ps1"), "-ReleaseOnly"],
                   cwd=ROOT, env={**os.environ, "CARGO_HOME": str(CARGO_HOME)}, check=True)
    DEST = ROOT / "release" / f"HMI_Migration_Tool_{VERSION}_Windows_x64"
    DEST.mkdir(parents=True, exist_ok=True)
    executable=ROOT / "target/release/hmi-migration-tool.exe"
    packaged_executable=DEST / "HMI_Migration_Tool.exe"
    icon=ROOT / "assets/app-icon.ico"
    stamp_path=DEST.parent / f".hmi-{VERSION}-packaged-build.json"
    build_identity={"source":hashlib.sha256(executable.read_bytes()).hexdigest(),"icon":hashlib.sha256(icon.read_bytes()).hexdigest()}
    try:
        prior_identity=json.loads(stamp_path.read_text(encoding="utf-8"))
    except (OSError,ValueError):
        prior_identity={}
    actual_identity={**build_identity,"packaged":hashlib.sha256(packaged_executable.read_bytes()).hexdigest() if packaged_executable.exists() else None}
    if actual_identity != prior_identity:
        shutil.copy2(executable,packaged_executable)
        embed_icon(packaged_executable,icon)
        stamp_path.write_text(json.dumps({**build_identity,"packaged":hashlib.sha256(packaged_executable.read_bytes()).hexdigest()}),encoding="utf-8")
    pdfium=ROOT / "runtime/pdfium.dll"
    if not (DEST / "pdfium.dll").exists() or not filecmp.cmp(pdfium,DEST / "pdfium.dll",shallow=False):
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
    local_manifest = json.loads((ROOT / "runtime/asset-manifest.json").read_text(encoding="utf-8"))
    try:
        from .model_contract import optional_files
    except ImportError:
        from model_contract import optional_files
    for optional in optional_files(models, redistribution=True):
        shutil.copy2(optional, DEST / "models" / optional.name)
    shutil.copytree(ROOT / "docs", DEST / "docs", dirs_exist_ok=True)
    shutil.copy2(ROOT / "assets/Demo_Separacao.jpg", DEST / "Demo_Separacao.jpg")
    shutil.copy2(icon,DEST / "HMI_Migration_Tool.ico")
    (DEST / "Abrir_HMI_Migration_Tool.cmd").write_text('@echo off\r\nstart "HMI Migration Tool" "%~dp0HMI_Migration_Tool.exe"\r\n', encoding="ascii")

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
    notices.append("\n## Modelos OCR e Runtime\n\nPaddleOCR PP-OCRv6 Medium multilíngue: Apache-2.0 (models/LICENSE-Paddle.txt). ONNX Runtime: MIT e avisos de terceiros (models/ORT-LICENSE.txt, models/ORT-ThirdPartyNotices.txt). DirectML: termos Microsoft de redistribuição para aplicações no Windows (models/directml/DirectML-LICENSE.txt), LICENSE-CODE e avisos de terceiros também incluídos. Hashes fixados em models/manifest.json.\n\n## Dependências Rust\n\n")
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
                            creationflags=subprocess.CREATE_NO_WINDOW)
    if result.returncode:
        raise RuntimeError(f"Portable acceptance failed ({result.returncode}): {result.stderr}")
    report = json.loads((acceptance / "self-test.json").read_text(encoding="utf-8"))
    if not report.get("passed") or report.get("version") != VERSION or report.get("app") != "HMI Migration Tool":
        raise RuntimeError("Portable acceptance report does not match this build")
    shutil.copy2(acceptance / "self-test.json", DEST / "self-test.json")
    benchmark=ROOT / "evidence" / f"benchmark-{VERSION}" / "benchmark.json"
    if benchmark.is_file():shutil.copy2(benchmark,DEST / "pdf-cache-benchmark.json")
    ocr_validation = ROOT / "evidence" / "ocr-performance" / f"validation-{VERSION}.json"
    if ocr_validation.is_file():
        proof = json.loads(ocr_validation.read_text(encoding="utf-8"))
        if not proof.get("passed") or proof.get("version") != VERSION:
            raise RuntimeError("OCR performance validation does not match this build")
        shutil.copy2(ocr_validation, DEST / "ocr-performance.json")
    ui_evidence=ROOT / "evidence" / f"interface-final-{VERSION}" / "ui-smoke.json"
    if ui_evidence.is_file():shutil.copy2(ui_evidence,DEST / "ui-smoke.json")
    for name in ("batch-check.json","real-pdf-check.json"):
        evidence=ROOT / "evidence" / f"batch-{VERSION}" / name
        if evidence.is_file():shutil.copy2(evidence,DEST / name)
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

    for pe_file in (packaged_executable, DEST / "pdfium.dll", DEST / "models" / "onnxruntime.dll"):
        for dll in pe_imports(pe_file):
            if dll in std_win_dlls or dll.startswith(import_sys_prefixes):
                continue
            if not (pe_file.parent / dll).is_file() and not (DEST / dll).is_file():
                raise RuntimeError(f"Unbundled non-system DLL dependency for {pe_file.name}: {dll}")

    archive = ROOT / "release" / f"{DEST.name}_Portatil.zip"
    with zipfile.ZipFile(archive,"w",zipfile.ZIP_DEFLATED,compresslevel=6,strict_timestamps=False) as z:
        for file in sorted(DEST.rglob("*")):
            if file.is_file(): z.write(file,file.relative_to(DEST.parent))
    print(json.dumps({"exe":str(packaged_executable),"zip":str(archive),"zip_bytes":archive.stat().st_size},indent=2))


if __name__ == "__main__":
    main()
