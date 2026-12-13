"""Bound remote assets to the model root or the isolated DirectML runtime."""
from pathlib import Path

def relative_path(asset):
    name = asset["name"]
    if not name or Path(name).name != name or name in (".", "..") or "\\" in name or "/" in name:
        raise ValueError(f"Invalid asset filename: {name}")
    directory = asset.get("directory", "")
    if directory not in ("", "directml"):
        raise ValueError(f"Invalid asset directory: {directory}")
    return Path(directory) / name
