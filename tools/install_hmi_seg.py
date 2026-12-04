"""Install the user-supplied v10 ZIP locally, checking the tracked hashes first."""
import argparse
import json
import os
from pathlib import Path
import zipfile
from fetch_assets import ROOT, checked, provision_optional

def install(bundle, destination):
    manifest = json.loads((ROOT / "runtime/asset-manifest.json").read_text(encoding="utf-8"))
    assets = manifest["local_optional_assets"]
    with zipfile.ZipFile(bundle) as archive:
        contents = [(asset["name"], checked(archive.read(asset["name"]), asset["sha256"], asset["name"])) for asset in assets]
    destination.mkdir(parents=True, exist_ok=True)
    for name, data in contents:
        target = destination / name
        temporary = target.with_suffix(target.suffix + f".{os.getpid()}.partial")
        temporary.write_bytes(data)
        temporary.replace(target)
    provision_optional(destination, manifest)

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bundle", type=Path)
    parser.add_argument("--destination", type=Path, default=ROOT / "runtime/models")
    args = parser.parse_args()
    install(args.bundle, args.destination)
