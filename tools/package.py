"""Build current sources and package the portable Windows app."""
from pathlib import Path
import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import zipfile
import tomllib
import tempfile
import uuid
import struct
import zlib
try:
    from .windows_icon import embed_icon
except ImportError:
    from windows_icon import embed_icon

try:
    from .pe_imports import pe_imports
except ImportError:
    from pe_imports import pe_imports

ROOT = Path(__file__).resolve().parents[1]
UNBLOCK_SCRIPTS = ("Desbloquear.ps1", "Desbloquear.cmd")


def package_version():
    return tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]


def copy_unblock_scripts(destination):
    """Ship the destination-side MOTW helpers before hashing and archiving."""
    for filename in UNBLOCK_SCRIPTS:
        shutil.copy2(ROOT / "tools" / filename, destination / filename)


def check_portable(directory, version, archive=None):
    """Check the current release's self-test and both Windows helpers, including ZIP paths."""
    folder = f"HMI_Migration_Tool_{version}_Windows_x64"
    report = json.loads((directory / "self-test.json").read_text(encoding="utf-8"))
    if (report.get("passed") is not True or report.get("version") != version
            or report.get("app") != "HMI Migration Tool"):
        raise ValueError("Portable self-test does not match the application and version")
    if archive is None:
        if directory.name != folder:
            raise ValueError("Portable directory does not match the current release")
        archive = directory.parent / f"{folder}_Portatil.zip"
    with zipfile.ZipFile(archive) as bundle:
        names = bundle.namelist()
        for name in UNBLOCK_SCRIPTS:
            expected = (ROOT / "tools" / name).read_bytes()
            member = f"{folder}/{name}"
            if (directory / name).read_bytes() != expected:
                raise ValueError(f"Changed portable helper {name}")
            if names.count(member) != 1 or bundle.read(member) != expected:
                raise ValueError(f"Missing, duplicate or changed portable helper {member}")


def check_document_links(directory):
    """Resolve local inline Markdown links in the user guides, not third-party licenses."""
    root = directory.resolve()
    for folder in (root, root / "docs", root / "templates"):
        for file in folder.glob("*.md"):
            for link in re.findall(r"\]\(([^)\n]+)\)", file.read_text(encoding="utf-8")):
                if link.startswith(("https://", "http://", "mailto:", "#")):
                    continue
                relative = link.split("#", 1)[0]
                target = (folder / relative).resolve()
                if Path(relative).is_absolute() or not target.is_relative_to(root) or not target.is_file():
                    raise ValueError(f"Invalid portable link in {file.relative_to(root)} to {link}")


def copy_user_documents(directory):
    """Only ship end-user instructions and named examples. Never copy an entire source tree."""
    docs = directory / "docs"
    templates = directory / "templates"
    docs.mkdir()
    templates.mkdir()

    def section(path, start=None, end=None):
        # Missing delimiters must not accidentally include the following release history.
        text = (ROOT / path).read_text(encoding="utf-8")
        first = text.index(start) if start else 0
        last = text.index(end, first) if end else len(text)
        return text[first:last].strip() + "\n"

    for name in ("GUIA_DE_USO.md", "USER_GUIDE.md", "REVISAO_E_EXPORTACAO.md", "COBERTURA_OCR.md"):
        shutil.copy2(ROOT / "docs" / name, docs / name)
    (directory / "README.md").write_text(
        "# HMI Migration Tool\n\n"
        "- [User guide](docs/USER_GUIDE.md)\n"
        "- [Manual rápido](LEIA-ME.md)\n"
        "- [Instalação no Windows](docs/INSTALADORES_WINDOWS.md)\n"
        "- [Guia de uso](docs/GUIA_DE_USO.md)\n"
        "- [Revisão e exportação](docs/REVISAO_E_EXPORTACAO.md)\n"
        "- [Modelo de preenchimentos](docs/INTEGRACAO_MODELO_V12.md)\n",
        encoding="utf-8")
    (directory / "LEIA-ME.md").write_text(
        section("LEIA-ME.md", end="### Outros canais internos")
        + "\n" + section("LEIA-ME.md", "## Uso do aplicativo"), encoding="utf-8")
    (docs / "INSTALADORES_WINDOWS.md").write_text(
        "# Instalação no Windows 10 e 11 x64\n\n"
        + section("docs/INSTALADORES_WINDOWS.md", "## Usar um pacote", "## Gerar a partir do checkout"),
        encoding="utf-8")
    version = package_version()
    criteria = Path("docs") / f"QA_{version}.md"
    general = section(criteria, end="## Inspeção local")
    if (general.splitlines()[0] != f"# Verificação da versão {version}"
            or f"]({criteria.name})" not in (docs / "GUIA_DE_USO.md").read_text(encoding="utf-8")):
        raise ValueError(f"User guide and QA criteria must match version {version}")
    # Keep the portable inspection and export steps, excluding the development
    # environment instructions and the internal release procedure.
    (docs / criteria.name).write_text(
        general + "\n## Inspeção local\n\n"
        + section(criteria, "Para inspecionar uma página", "## Exportação e distribuição")
        + "\n## Exportação\n\n"
        + section(criteria, "Exporte duas vezes", "Para verificar o portátil e os instaladores"),
        encoding="utf-8")
    model = ROOT / "assets/models/neutral_fill_v12.onnx"
    digest = hashlib.sha256(model.read_bytes()).hexdigest()
    if digest != json.loads(model.with_suffix(".json").read_text(encoding="utf-8"))["bundled_sha256"]:
        raise ValueError("Embedded fill model differs from its manifest")
    (docs / "INTEGRACAO_MODELO_V12.md").write_text(
        "# Modelo de preenchimentos neutros v12\n\n"
        "O executável inclui o modelo de preenchimentos. Ele atua em áreas selecionadas pelo "
        "aplicativo e respeita as proteções de texto e geometria. Confira os avisos e o resultado "
        "na escala de destino antes de usar o fundo.\n\n"
        f"O arquivo `{model.name}` tem SHA-256 `{digest}`.\n\n"
        "Consulte os [avisos de terceiros](../THIRD_PARTY.md).\n", encoding="utf-8")
    for name in ("preferences.example.json", "session.example.pivision", "tag_map.example.csv"):
        shutil.copy2(ROOT / "templates" / name, templates / name)
    (templates / "README.md").write_text(
        "# Exemplos de sessão, preferências e inventário\n\n"
        "- Ajuste o caminho da imagem em uma cópia de `session.example.pivision`.\n"
        "- `preferences.example.json` mostra idioma, tema e a opção de cache em memória.\n"
        "- `tag_map.example.csv` mostra as colunas. Os identificadores de exemplo são fictícios.\n\n"
        + section("templates/README.md", "## Normalização e inventário", "## Compatibilidade das sessões"),
        encoding="utf-8")


def _publish_outputs(pairs, release_root):
    """Publish related outputs with rollback; retain old outputs for recovery."""
    release_root = Path(release_root).resolve(strict=True)
    checked, seen = [], set()
    for source, destination in pairs:
        source, destination = Path(source), Path(destination)
        for path in (source, destination):
            resolved = path.resolve()
            if resolved.parent != release_root or path.is_symlink():
                raise ValueError("Package paths must remain directly within the release directory")
            identity = os.path.normcase(str(resolved))
            if identity in seen:
                raise ValueError("Package publication paths must be distinct")
            seen.add(identity)
        if not source.exists():
            raise FileNotFoundError(source)
        checked.append((source.resolve(), destination.resolve()))
    backups = release_root / "previous-packages"
    if backups.resolve().parent != release_root or backups.is_symlink():
        raise ValueError("Previous package path escaped the release directory")
    token = uuid.uuid4().hex
    lock = release_root / ".hmi-package-publish.lock"
    try:
        descriptor = os.open(lock, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
    except FileExistsError as error:
        raise RuntimeError("Package publication is already active or needs recovery: " + str(lock)) from error
    previous, published = [], []
    rollback_failed = False
    try:
        os.write(descriptor, json.dumps({"pid": os.getpid(), "token": token,
                 "outputs": [str(destination) for _, destination in checked]}).encode("utf-8"))
        # Move the existing ZIP first: a Windows sharing lock then fails before
        # changing the portable directory. Any later failure restores both.
        for _, destination in reversed(checked):
            if destination.exists():
                backups.mkdir(exist_ok=True)
                backup = backups / f"{destination.name}-{token}"
                destination.rename(backup)
                previous.append((destination, backup))
        for source, destination in checked:
            source.rename(destination)
            published.append((source, destination))
    except BaseException as error:
        failures = []
        for source, destination in reversed(published):
            try:
                destination.rename(source)
            except OSError as failure:
                failures.append(str(failure))
        for destination, backup in reversed(previous):
            try:
                backup.rename(destination)
            except OSError as failure:
                failures.append(str(failure))
        if failures:
            rollback_failed = True
            raise RuntimeError("Package rollback could not finish. Previous outputs remain in "
                               + str(backups) + "; keep the publication lock for recovery. "
                               + " | ".join(failures)) from error
        raise
    finally:
        os.close(descriptor)
        if not rollback_failed:
            lock.unlink()


def publish_directory(staging, destination, release_root):
    """Compatibility helper for a single tree, using the same publication guards."""
    _publish_outputs([(staging, destination)], release_root)


def publish_package(staging, destination, temporary_archive, archive, release_root):
    if not Path(staging).is_dir() or not Path(temporary_archive).is_file():
        raise ValueError("A complete staged directory and ZIP are required")
    _publish_outputs([(staging, destination), (temporary_archive, archive)], release_root)


def ui_smoke_stages():
    """Use this source revision's native smoke contract, rather than a stale count."""
    contract = json.loads((ROOT / "assets/ui-smoke-stages.json").read_text(encoding="utf-8"))
    stages = [stage["name"] for stage in contract["stages"]]
    if not stages or len(stages) != len(set(stages)) or any(not re.fullmatch(r"\d{2}-[a-z0-9-]+", stage) for stage in stages):
        raise ValueError("Native UI smoke stage identities are incomplete or duplicated")
    return stages


def _png_capture(path):
    """Check the bounded PNG container and record the actual captured file."""
    if not path.is_file() or path.stat().st_size > 32 * 1024 * 1024:
        raise ValueError("UI capture is missing or exceeds the file limit: " + path.name)
    payload = path.read_bytes()
    try:
        from .ui_evidence import png_dimensions
    except ImportError:
        from ui_evidence import png_dimensions
    png_dimensions(payload)
    if not payload.startswith(b"\x89PNG\r\n\x1a\n"):
        raise ValueError("UI capture is not a PNG: " + path.name)
    offset, dimensions, has_image = 8, None, False
    while offset + 12 <= len(payload):
        size = int.from_bytes(payload[offset:offset + 4], "big")
        end = offset + 12 + size
        if end > len(payload):
            break
        kind = payload[offset + 4:offset + 8]
        data = payload[offset + 8:offset + 8 + size]
        crc = int.from_bytes(payload[end - 4:end], "big")
        if zlib.crc32(kind + data) & 0xffffffff != crc:
            break
        if offset == 8:
            if kind != b"IHDR" or size != 13:
                break
            dimensions = struct.unpack(">II", data[:8])
            if not all(0 < n <= 16384 for n in dimensions):
                break
        elif kind == b"IHDR":
            break
        has_image |= kind == b"IDAT"
        if kind == b"IEND":
            if size or end != len(payload) or not has_image:
                break
            return {"file": path.name, "bytes": len(payload), "dimensions": list(dimensions),
                    "sha256": hashlib.sha256(payload).hexdigest()}
        offset = end
    raise ValueError("UI capture has an invalid PNG container: " + path.name)


def validate_ui_evidence(path, version, source_sha256):
    try:
        from .ui_evidence import validate_ui_evidence as validate_shared
    except ImportError:
        from ui_evidence import validate_ui_evidence as validate_shared
    proof = json.loads(path.read_text(encoding="utf-8-sig"))
    stages = ui_smoke_stages()
    if (proof.get("version") != version or proof.get("errors") != []
            or proof.get("preferences_written") is not False
            or proof.get("screenshots") != stages
            or not re.fullmatch(r"[0-9a-f]{64}", source_sha256)
            or proof.get("source_exe_sha256") != source_sha256):
        raise ValueError("UI validation does not match this build and its native stages")
    captures = []
    for stage in stages:
        capture = path.parent / (stage + ".png")
        if capture.resolve().parent != path.parent.resolve() or capture.is_symlink():
            raise ValueError("UI capture escaped its validation folder")
        captures.append(_png_capture(capture))
    binding = proof.get("capture_sha256")
    if (not isinstance(binding, dict) or set(binding) != set(stages)
            or any(binding[stage] != image["sha256"] for stage, image in zip(stages, captures))
            or len({image["sha256"] for image in captures}) != len(stages)
            or any(w < 640 or h < 360 for w, h in (image["dimensions"] for image in captures))):
        raise ValueError("UI capture is missing its stage binding, repeated, swapped or too small")
    validate_shared(path, version, source_sha256)
    return dict(proof, verified_captures=captures)

def built_executable(report):
    artifact = json.loads(report.read_text(encoding="utf-8-sig"))
    path = Path(artifact["path"])
    if not path.is_absolute() or path.name != "hmi-migration-tool.exe" or not path.is_file():
        raise ValueError("Invalid Cargo executable")
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    if digest != artifact["sha256"]:
        raise ValueError("Cargo executable changed after build")
    return path, digest


def copy_local_licenses(pkg, dest):
    """Include notices for path dependencies without walking the source tree."""
    base = Path(pkg["manifest_path"]).resolve(strict=True).parent
    root = ROOT.resolve()
    if base == root or not base.is_relative_to(root):
        raise ValueError(f"Unexpected local dependency directory: {base}")
    out = dest / "licenses" / "rust" / f'{pkg["name"]}-{pkg["version"]}'
    terms = [entry for entry in base.iterdir()
             if entry.name.lower().startswith(("license", "licence", "copying", "notice", "copyright"))
             and entry.is_file()]
    if not any(path.name.lower().startswith(("license", "licence", "copying")) for path in terms):
        raise ValueError(f"Missing license for local dependency {pkg['name']}")
    out.mkdir(parents=True, exist_ok=True)
    for source in terms:
        if source.resolve(strict=True).parent != base:
            raise ValueError(f"Notice outside dependency directory: {source}")
        shutil.copy2(source, out / source.name)


def copy_verified_asset(source, destination, expected_sha256):
    """Revalidate canonical bytes on both sides of staging; never bless a local runtime."""
    if hashlib.sha256(source.read_bytes()).hexdigest() != expected_sha256:
        raise RuntimeError(f"Model/runtime integrity failure: {source.name}")
    shutil.copy2(source, destination)
    if hashlib.sha256(destination.read_bytes()).hexdigest() != expected_sha256:
        raise RuntimeError(f"Asset changed while staging: {source.name}")


def file_sha256(path):
    with Path(path).open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def create_ui_evidence_directory(version, requested=None):
    evidence = ROOT / "evidence"
    evidence.mkdir(exist_ok=True)
    if requested is None:
        return Path(tempfile.mkdtemp(prefix=f"windows-ui-{version}-", dir=evidence))
    directory = Path(requested).resolve()
    if not directory.is_relative_to(evidence.resolve()):
        raise ValueError("UI evidence must remain in this checkout's evidence directory")
    directory.mkdir(parents=True, exist_ok=False)
    return directory


def build_release_artifact(cargo_home, qa=None):
    """One Cargo build, with the effective path/hash retained for UI provenance."""
    with tempfile.TemporaryDirectory() as tmp:
        artifact = Path(tmp) / "build.json"
        subprocess.run(["powershell.exe", "-NoProfile", "-File", str(ROOT / "tools/build.ps1"),
                        "-ReleaseOnly", "-ArtifactReport", str(artifact), "-Python", sys.executable],
                       cwd=ROOT, env={**os.environ, "CARGO_HOME": str(cargo_home)}, check=True)
        executable, digest = built_executable(artifact)
        if qa is not None:
            shutil.copy2(artifact, qa / "build-artifact.json")
    return executable, digest


def stage_source_ui_runtime(executable, digest, packaged_directory, destination):
    """Run unchanged Cargo bytes with verified adjacent assets, outside target."""
    try:
        from .asset_paths import relative_path
        from .asset_readiness import wait_for_assets
        from .vc_runtime import FILES
    except ImportError:
        from asset_paths import relative_path
        from asset_readiness import wait_for_assets
        from vc_runtime import FILES
    manifest = json.loads((ROOT / "runtime/asset-manifest.json").read_text(encoding="utf-8"))
    if json.loads((packaged_directory / "models/manifest.json").read_text(encoding="utf-8")) != manifest:
        raise ValueError("Source UI runtime manifest differs from canonical assets")
    models = destination / "models"
    models.mkdir()
    copied = {}
    candidate = destination / executable.name
    copy_verified_asset(executable, candidate, digest)
    copied[candidate.name] = digest
    for asset in manifest["assets"]:
        relative = relative_path(asset)
        target = models / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        copy_verified_asset(packaged_directory / "models" / relative, target, asset["sha256"])
        copied[(Path("models") / relative).as_posix()] = asset["sha256"]
    expected_manifest = file_sha256(packaged_directory / "models/manifest.json")
    copy_verified_asset(packaged_directory / "models/manifest.json", models / "manifest.json", expected_manifest)
    copied["models/manifest.json"] = expected_manifest
    crt = json.loads((packaged_directory / "vc-runtime.json").read_text(encoding="utf-8"))
    if set(crt["files"]) != set(FILES):
        raise ValueError("Source UI requires the complete verified CRT payload")
    for name in FILES:
        expected = crt["files"][name]["sha256"]
        copy_verified_asset(packaged_directory / name, destination / name, expected)
        copied[name] = expected
    for name in ("pdfium.dll", "vc-runtime.json"):
        expected = file_sha256(packaged_directory / name)
        copy_verified_asset(packaged_directory / name, destination / name, expected)
        copied[name] = expected
    readiness = wait_for_assets(models)
    return candidate, copied, readiness


def assert_no_test_renderer(directory):
    """The official product always uses its host's OpenGL, never the CI test DLLs."""
    forbidden = {"opengl32.dll", "libgallium_wgl.dll", "renderer.json", ".mesa-test-licenses"}
    if any(path.name.lower() in forbidden for path in Path(directory).rglob("*")):
        raise ValueError("Test renderer must never enter the product payload")


def assert_ui_evidence_has_no_binary_payload(directory):
    """QA carries captures and text receipts; never the renderer or application runtime."""
    for path in Path(directory).rglob("*"):
        if path.is_symlink() or (path.is_file() and path.suffix.lower() not in {".png", ".jpg", ".json", ".log"}):
            raise ValueError("Unexpected binary/runtime payload in UI evidence: " + path.name)


def run_live_ui_acceptance(executable, source_digest, packaged_executable, qa, version, packaged_expected_sha256=None, *, test_renderer_directory=None):
    """Execute two real 23-stage GUI runs, isolating any explicit test renderer."""
    try:
        from .accept_ui import accept
        from . import windows_test_gl
    except ImportError:
        from accept_ui import accept
        import windows_test_gl
    original = Path(executable).resolve()
    packaged_executable, qa = Path(packaged_executable).resolve(), Path(qa).resolve()
    packaged_digest = packaged_expected_sha256 or file_sha256(packaged_executable)
    summary = {"version": version, "passed": False, "phase": "source-runtime",
               "source_executable": str(original), "source_exe_sha256": source_digest,
               "packaged_executable": str(packaged_executable), "packaged_exe_sha256": packaged_digest,
               "test_renderer_enabled": test_renderer_directory is not None}
    copies = []
    def record():
        (qa / "ui-acceptance.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    def unchanged():
        if file_sha256(original) != source_digest:
            raise ValueError("Cargo executable changed during acceptance")
        if file_sha256(packaged_executable) != packaged_digest:
            raise ValueError("Packaged executable changed during UI acceptance")
        for candidate, files in copies:
            for relative, expected in files.items():
                if file_sha256(candidate.parent / relative) != expected:
                    raise ValueError("Cargo executable or its UI copy/runtime changed during acceptance")
                if relative != candidate.name and file_sha256(packaged_executable.parent / relative) != expected:
                    raise ValueError("Canonical packaged runtime changed during UI acceptance")
            if test_renderer_directory is not None:
                windows_test_gl.verify_driver(candidate.parent, runtime=True)
                windows_test_gl.verify_driver(test_renderer_directory)
        assert_no_test_renderer(packaged_executable.parent)
    def private_copy(executable, expected, prefix):
        runtime = Path(tempfile.mkdtemp(prefix=prefix, dir=ROOT / "evidence"))
        candidate, copied, readiness = stage_source_ui_runtime(executable, expected, packaged_executable.parent, runtime)
        renderer = None
        if test_renderer_directory is not None:
            renderer = windows_test_gl.stage_driver(test_renderer_directory, runtime)
        copies.append((candidate, copied))
        proof = {"original_path": str(executable), "original_sha256": expected,
                 "copy_path": str(candidate), "copy_sha256": file_sha256(candidate),
                 "runtime_files_sha256": copied, "readiness": readiness}
        if renderer is not None:
            proof["test_renderer"] = renderer
        return candidate, proof
    record()
    try:
        assert_no_test_renderer(packaged_executable.parent)
        if file_sha256(packaged_executable) != packaged_digest:
            raise ValueError("Packaged executable differs from the post-icon build identity")
        if test_renderer_directory is not None:
            driver = Path(test_renderer_directory).resolve(strict=True)
            if any(driver.is_relative_to((ROOT / name).resolve()) for name in ("target", "release")) or driver.is_relative_to(qa):
                raise ValueError("Test renderer must remain outside target, product and QA directories")
            windows_test_gl.verify_driver(driver)
        source_copy, source_record = private_copy(original, source_digest, ".source-ui-runtime-")
        (qa / "source-executable.json").write_text(json.dumps(source_record, indent=2), encoding="utf-8")
        summary["source_copy"] = source_record
        packaged_copy = packaged_executable
        if test_renderer_directory is not None:
            packaged_copy, packaged_record = private_copy(packaged_executable, packaged_digest, ".packaged-ui-runtime-")
            summary["packaged_copy"] = packaged_record
        unchanged()
        summary["phase"] = "source-ui"; record()
        kwargs = {"test_renderer": True} if test_renderer_directory is not None else {}
        accept(source_copy, qa / "source-ui", **kwargs)
        source = validate_ui_evidence(qa / "source-ui/ui-smoke.json", version, source_digest)
        unchanged()
        summary["source_stages"] = len(source["screenshots"])
        summary["phase"] = "packaged-ui"; record()
        accept(packaged_copy, qa / "packaged-ui", **kwargs)
        packaged = validate_ui_evidence(qa / "packaged-ui/ui-smoke.json", version, packaged_digest)
        unchanged()
        summary["packaged_stages"] = len(packaged["screenshots"])
        assert_ui_evidence_has_no_binary_payload(qa)
        if test_renderer_directory is not None:
            summary["renderer_probes"] = {name: json.loads((qa / name / "renderer.json").read_text(encoding="utf-8")) for name in ("source-ui", "packaged-ui")}
        (packaged_executable.parent / "ui-smoke-source.json").write_text(json.dumps(source, indent=2), encoding="utf-8")
        (packaged_executable.parent / "ui-smoke.json").write_text(json.dumps(packaged, indent=2), encoding="utf-8")
        summary.update(passed=True, phase="complete"); record()
        return summary
    except BaseException as error:
        summary.update(error_type=type(error).__name__, error=str(error)); record()
        raise


def main(*, run_ui_acceptance=False, qa_directory=None, test_renderer_directory=None, renderer_preflight=None):
    if test_renderer_directory is not None and not run_ui_acceptance:
        raise ValueError("Test renderer requires both real UI acceptances")
    CARGO_HOME = Path(os.environ.get("CARGO_HOME", ROOT / ".dev/cargo-home" if (ROOT / ".dev/cargo-home").is_dir() else Path.home() / ".cargo"))
    VERSION = package_version()
    qa = create_ui_evidence_directory(VERSION, qa_directory) if run_ui_acceptance else None
    if test_renderer_directory is not None:
        try:
            from . import windows_test_gl
        except ImportError:
            import windows_test_gl
        windows_test_gl.verify_driver(test_renderer_directory)
        windows_test_gl.renderer_environment()
    if renderer_preflight is not None:
        if test_renderer_directory is None:
            raise ValueError("Preflight renderer evidence requires the explicit test renderer")
        try:
            from . import windows_test_gl
        except ImportError:
            import windows_test_gl
        source = Path(renderer_preflight).resolve(strict=True)
        report = json.loads(source.read_text(encoding="utf-8"))
        provenance = windows_test_gl.verify_driver(test_renderer_directory)
        if report.get("passed") is not True or report.get("native_execution") is not True or any(report.get(key) != value for key, value in provenance.items()):
            raise ValueError("Preflight renderer evidence does not match the pinned native test driver")
        windows_test_gl.check_renderer_strings(report)
        copy_verified_asset(source, qa / "preflight-renderer.json", file_sha256(source))
        log = source.with_suffix(".log")
        copy_verified_asset(log, qa / "preflight-renderer.log", file_sha256(log))
    executable, source_sha256 = build_release_artifact(CARGO_HOME, qa)
    release_root = ROOT / "release"
    release_root.mkdir(exist_ok=True)
    if not release_root.resolve().is_relative_to(ROOT.resolve()):
        raise ValueError("Release directory escaped the workspace")
    final_destination = release_root / f"HMI_Migration_Tool_{VERSION}_Windows_x64"
    DEST = Path(tempfile.mkdtemp(prefix=".hmi-package-", dir=release_root))
    packaged_executable=DEST / "HMI_Migration_Tool.exe"
    icon=ROOT / "assets/app-icon.ico"
    shutil.copy2(executable,packaged_executable)
    if hashlib.sha256(packaged_executable.read_bytes()).hexdigest() != source_sha256:
        raise ValueError("Cargo executable changed during copy")
    embed_icon(packaged_executable,icon)
    packaged_sha256 = file_sha256(packaged_executable)
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    (DEST / "build.json").write_text(json.dumps({
        "revision": revision, "version": VERSION, "profile": "release",
        "dirty": bool(subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT)),
        "source_exe_sha256": source_sha256,
        "packaged_exe_sha256": packaged_sha256,
        "cargo_lock_sha256": hashlib.sha256((ROOT / "Cargo.lock").read_bytes()).hexdigest(),
    }, indent=2), encoding="utf-8")
    pdfium=ROOT / "runtime/pdfium.dll"
    shutil.copy2(pdfium, DEST / "pdfium.dll")
    try:
        from .vc_runtime import copy_runtime
    except ImportError:
        from vc_runtime import copy_runtime
    copy_runtime(DEST)
    for filename in ("LICENSE", "Cargo.lock"):
        shutil.copy2(ROOT / filename, DEST / filename)
    copy_user_documents(DEST)
    copy_unblock_scripts(DEST)
    models = ROOT / "runtime/models"
    manifest = json.loads((ROOT / "runtime/asset-manifest.json").read_text(encoding="utf-8"))
    if json.loads((models / "manifest.json").read_text(encoding="utf-8")) != manifest:
        raise RuntimeError("Provisioned model manifest differs from the canonical asset manifest")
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
        copy_verified_asset(src_asset, target_asset, asset["sha256"])
    shutil.copy2(models / "manifest.json", DEST / "models" / "manifest.json")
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
    notices.append("\n## Microsoft Visual C++\n\nConsulte vc-runtime.json para versões, origem, lista de redistribuição e hashes dos arquivos com assinatura do fornecedor.\n")
    notices.append("\n## Modelo de preenchimentos incorporado\n\nO executável incorpora neutral_fill_v12.onnx. O asset e seu SHA-256 estão registrados em docs/INTEGRACAO_MODELO_V12.md e no código-fonte assets/models/. A promoção para distribuição altera somente metadados de identificação, mantendo operações e pesos validados. Documentos, imagens, anotações e checkpoints de treinamento não acompanham o pacote. A licença do código não altera os termos dos pesos de origem.\n")
    notices.append("\n## Modelos OCR e Runtime\n\nPaddleOCR PP-OCRv6 Tiny (detecção) + Small (reconhecimento multilíngue): Apache-2.0 (models/LICENSE-Paddle.txt). ONNX Runtime: MIT e avisos de terceiros (models/ORT-LICENSE.txt, models/ORT-ThirdPartyNotices.txt). DirectML: termos Microsoft de redistribuição para aplicações no Windows (models/directml/DirectML-LICENSE.txt), LICENSE-CODE e avisos de terceiros também incluídos. Hashes fixados em models/manifest.json.\n\n## Dependências Rust\n\n")
    for pkg in sorted(meta["packages"], key=lambda p: (p["name"], p["version"])):
        if pkg["id"] not in resolved or pkg["id"] == meta["resolve"]["root"]:
            continue
        if not pkg["source"]:
            copy_local_licenses(pkg, DEST)
            notices.append(f'- {pkg["name"]} {pkg["version"]} (adaptador local): {pkg["license"]}\n')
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
    check_document_links(DEST)

    evidence_root = ROOT / "evidence"
    evidence_root.mkdir(exist_ok=True)
    acceptance_parent = Path(tempfile.mkdtemp(prefix=f"portable-{VERSION}-", dir=evidence_root))
    acceptance = acceptance_parent / "acceptance"
    # Newly copied files can receive delayed Windows metadata updates. Preserve
    # the OCR revision guard: verify bytes and settle inputs before the original
    # self-test, without retrying, suppressing or changing its result.
    try:
        from .asset_readiness import wait_for_assets
    except ImportError:
        from asset_readiness import wait_for_assets
    readiness = wait_for_assets(DEST / "models")
    (acceptance_parent / "asset-readiness.json").write_text(json.dumps(readiness, indent=2), encoding="utf-8")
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
    if not run_ui_acceptance and ui_evidence.is_file():
        proof = validate_ui_evidence(ui_evidence, VERSION, source_sha256)
        (DEST / "ui-smoke.json").write_text(json.dumps(proof, indent=2), encoding="utf-8")
    ui_gate = None
    if run_ui_acceptance:
        ui_gate = lambda: run_live_ui_acceptance(executable, source_sha256, packaged_executable, qa, VERSION, packaged_sha256, test_renderer_directory=test_renderer_directory)
    finalize_package(DEST, final_destination, VERSION, ui_acceptance=ui_gate)


def finalize_package(DEST, final_destination, VERSION, *, ui_acceptance=None):
    """Commit staging only after any requested live GUI gates complete."""
    assert_no_test_renderer(DEST)
    if ui_acceptance is not None:
        ui_acceptance()
    assert_no_test_renderer(DEST)
    release_root = final_destination.parent
    packaged_executable = DEST / "HMI_Migration_Tool.exe"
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
        "uiautomationcore.dll",  # Windows UI Automation providers used by AccessKit.
    }
    for pe_file in (packaged_executable, *sorted(DEST.glob("*.dll")), *sorted((DEST / "models").rglob("*.dll"))):
        for dll in pe_imports(pe_file):
            if dll in std_win_dlls or dll.startswith(import_sys_prefixes):
                continue
            if not (pe_file.parent / dll).is_file() and not (DEST / dll).is_file():
                raise RuntimeError(f"Unbundled non-system DLL dependency for {pe_file.name}: {dll}")

    subprocess.run([sys.executable,str(ROOT / "tools/check_neutrality.py"),"--package-dir",str(DEST)],cwd=ROOT,check=True)
    archive = release_root / f"{final_destination.name}_Portatil.zip"
    with tempfile.NamedTemporaryFile(prefix=".hmi-archive-",suffix=".partial",dir=release_root,delete=False) as output:
        temporary_archive = Path(output.name)
    try:
        with zipfile.ZipFile(temporary_archive,"w",zipfile.ZIP_DEFLATED,compresslevel=6,strict_timestamps=False) as z:
            for file in sorted(DEST.rglob("*")):
                if file.is_file(): z.write(file,Path(final_destination.name) / file.relative_to(DEST))
        check_portable(DEST, VERSION, temporary_archive)
        publish_package(DEST, final_destination, temporary_archive, archive, release_root)
    finally:
        temporary_archive.unlink(missing_ok=True)
    print(json.dumps({"exe":str(final_destination / packaged_executable.name),"zip":str(archive),"zip_bytes":archive.stat().st_size},indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check-portable", type=Path, help="Check the existing portable folder and ZIP without rebuilding")
    parser.add_argument("--run-ui-acceptance", action="store_true", help="Execute and validate fresh native UI runs of source and packaged executables before publication")
    parser.add_argument("--ui-renderer-preflight", type=Path, help="Copy current early native probe JSON/log into new QA (requires --ui-test-renderer)")
    parser.add_argument("--ui-test-renderer", type=Path, help="Explicit Windows CI-only pinned Mesa directory; both GUIs run in private copies, never in the product")
    parser.add_argument("--qa-directory", type=Path, help="New evidence directory for live UI acceptance (must be within evidence/)")
    args = parser.parse_args()
    if args.ui_renderer_preflight is not None and args.ui_test_renderer is None:
        parser.error("--ui-renderer-preflight requires --ui-test-renderer")
    if args.ui_test_renderer is not None and not args.run_ui_acceptance:
        parser.error("--ui-test-renderer requires --run-ui-acceptance")
    if args.qa_directory is not None and not args.run_ui_acceptance:
        parser.error("--qa-directory requires --run-ui-acceptance")
    if args.check_portable and args.run_ui_acceptance:
        parser.error("--check-portable cannot execute new UI acceptance")
    if args.check_portable:
        current = package_version()
        check_document_links(args.check_portable)
        check_portable(args.check_portable, current)
        print("Verified portable self-test, documentation and both unblock helpers in the directory and ZIP")
    else:
        main(run_ui_acceptance=args.run_ui_acceptance, qa_directory=args.qa_directory, test_renderer_directory=args.ui_test_renderer, renderer_preflight=args.ui_renderer_preflight)
