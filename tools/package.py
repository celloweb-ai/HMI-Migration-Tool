"""Package the existing release build; requires Python only during development."""
from pathlib import Path
import hashlib
import filecmp
import json
import os
import shutil
import subprocess
import zipfile
import tomllib
from windows_icon import embed_icon

ROOT = Path(__file__).resolve().parents[1]
CARGO_HOME = Path(os.environ.get("CARGO_HOME", ROOT / ".dev/cargo-home" if (ROOT / ".dev/cargo-home").is_dir() else Path.home() / ".cargo"))
VERSION=tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
DEST = ROOT / "release" / f"PI_Vision_Extractor_{VERSION}_Windows_x64"
DEST.mkdir(parents=True, exist_ok=True)
executable=ROOT / "target/release/pi-vision-extractor.exe"
packaged_executable=DEST / "PI_Vision_Extractor.exe"
icon=ROOT / "assets/app-icon.ico"
stamp_path=DEST.parent / f".{VERSION}-packaged-build.json"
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
for filename in ("LEIA-ME.md", "README.md", "CHANGELOG.md", "LICENSE", "Cargo.lock"):
    shutil.copy2(ROOT / filename, DEST / filename)
shutil.copy2(ROOT / "assets/Demo_Separacao.jpg", DEST / "Demo_Separacao.jpg")
shutil.copy2(icon,DEST / "PI_Vision_Extractor.ico")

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

for name in ("self-test.json", "independent-check.json"):
    evidence = ROOT / "evidence" / f"verified-{VERSION}" / name
    if evidence.is_file(): shutil.copy2(evidence, DEST / name)
benchmark=ROOT / "evidence" / f"benchmark-{VERSION}" / "benchmark.json"
if benchmark.is_file():shutil.copy2(benchmark,DEST / "pdf-cache-benchmark.json")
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
archive = ROOT / "release" / f"{DEST.name}_Portatil.zip"
with zipfile.ZipFile(archive,"w",zipfile.ZIP_DEFLATED,compresslevel=6,strict_timestamps=False) as z:
    for file in sorted(DEST.rglob("*")):
        if file.is_file(): z.write(file,file.relative_to(DEST.parent))
print(json.dumps({"exe":str(DEST / "PI_Vision_Extractor.exe"),"zip":str(archive),"zip_bytes":archive.stat().st_size},indent=2))
