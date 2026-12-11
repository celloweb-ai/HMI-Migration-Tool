"""Install an authorized local segmentation model and its neutral integrity contract."""
import argparse
import hashlib
import os
from pathlib import Path
import zipfile
from fetch_assets import ROOT
from model_contract import MODEL, CONTRACT, validate_contract, optional_files

def install(bundle, destination):
    with zipfile.ZipFile(bundle) as archive:
        for name, maximum in [(MODEL, 512 * 1024 * 1024), (CONTRACT, 1024 * 1024)]:
            if archive.getinfo(name).file_size > maximum:
                raise ValueError(f"Asset exceeds the allowed size: {name}")
        metadata = archive.read(CONTRACT)
        contract = validate_contract(metadata)
        model = archive.read(MODEL)
        if hashlib.sha256(model).hexdigest() != contract["model_sha256"].lower():
            raise ValueError("Optional model SHA-256 mismatch")
        contents = [(MODEL, model), (CONTRACT, metadata)]
    destination.mkdir(parents=True, exist_ok=True)
    for name, data in contents:
        target = destination / name
        temporary = target.with_suffix(target.suffix + f".{os.getpid()}.partial")
        try:
            temporary.write_bytes(data)
            temporary.replace(target)
        finally:
            temporary.unlink(missing_ok=True)
    optional_files(destination)

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bundle", type=Path)
    parser.add_argument("--destination", type=Path, default=ROOT / "runtime/models")
    args = parser.parse_args()
    install(args.bundle, args.destination)
