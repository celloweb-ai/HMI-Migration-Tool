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
    (destination / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(f"Ready: {destination}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--destination", type=Path, default=ROOT / "runtime/models")
    parser.add_argument("--offline", action="store_true", help="Verify existing files without network access")
    args = parser.parse_args()
    provision(args.destination, args.offline)
