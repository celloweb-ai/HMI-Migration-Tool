"""Provision offline OCR assets from the tracked manifest; verify every SHA256."""
import argparse
import hashlib
import io
import json
import shutil
from pathlib import Path
import urllib.request
import zipfile
from asset_paths import relative_path

ROOT = Path(__file__).resolve().parents[1]


def checked(data, expected, name):
    if hashlib.sha256(data).hexdigest() != expected:
        raise RuntimeError(f"SHA256 mismatch: {name}")
    return data


def provision_optional(destination, manifest):
    """Local assets never participate in remote downloads or become required offline."""
    if manifest.get("optional_segmentation"):
        from model_contract import optional_files
        source = destination if any((destination / n).exists() for n in ("hmi_canvas_seg.onnx", "hmi_canvas_seg.json")) else ROOT / "runtime/models"
        for available in optional_files(source):
            target = destination / available.name
            if available.resolve() != target.resolve():
                shutil.copy2(available, target)
            print(f"Verified optional local asset: {available.name}")
    for asset in manifest.get("local_optional_assets", []):
        name = asset["name"]
        if Path(name).name != name or name in (".", ".."):
            raise RuntimeError(f"Invalid optional filename: {name}")
        target = destination / name
        source = ROOT / "runtime/models" / name
        available = target if target.is_file() else source
        if not available.is_file():
            print(f"Optional local asset absent: {name}")
            continue
        checked(available.read_bytes(), asset["sha256"], name)
        if available.resolve() != target.resolve():
            shutil.copy2(available, target)
        print(f"Verified optional local asset: {name}")


def provision(destination, offline=False):
    manifest = json.loads((ROOT / "runtime/asset-manifest.json").read_text(encoding="utf-8"))
    destination.mkdir(parents=True, exist_ok=True)
    archives = {}
    for asset in manifest["assets"]:
        name = asset["name"]
        if Path(name).name != name or name in (".", ".."):
            raise RuntimeError(f"Invalid asset filename: {name}")
        target = destination / relative_path(asset)
        target.parent.mkdir(parents=True, exist_ok=True)
        if target.is_file() and hashlib.sha256(target.read_bytes()).hexdigest() == asset["sha256"]:
            print(f"Verified: {name}")
            continue
        if offline:
            raise RuntimeError(f"Missing or corrupt offline asset: {name}")
        url = asset["url"]
        if "archive_member" in asset:
            if url not in archives:
                req = urllib.request.Request(url, headers={"User-Agent": "HMI-Migration-Tool-asset-provisioner"})
                with urllib.request.urlopen(req, timeout=120) as response:
                    archives[url] = checked(response.read(), asset["archive_sha256"], url)
            with zipfile.ZipFile(io.BytesIO(archives[url])) as archive:
                data = archive.read(asset["archive_member"])
        else:
            req = urllib.request.Request(url, headers={"User-Agent": "HMI-Migration-Tool-asset-provisioner"})
            with urllib.request.urlopen(req, timeout=120) as response:
                data = response.read()
        checked(data, asset["sha256"], name)
        temporary = target.with_suffix(target.suffix + ".partial")
        temporary.write_bytes(data)
        temporary.replace(target)
        print(f"Downloaded and verified: {name}")
    provision_optional(destination, manifest)
    (destination / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(f"Ready: {destination}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--destination", type=Path, default=ROOT / "runtime/models")
    parser.add_argument("--offline", action="store_true", help="Verify existing files without network access")
    parser.add_argument("--verify-optional", action="store_true", help="Only validate/copy optional local models; never download")
    args = parser.parse_args()
    if args.verify_optional:
        args.destination.mkdir(parents=True, exist_ok=True)
        provision_optional(args.destination, json.loads((ROOT / "runtime/asset-manifest.json").read_text(encoding="utf-8")))
    else:
        provision(args.destination, args.offline)
