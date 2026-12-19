"""Require native ONNX/PyTorch parity before training and after export."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess

import numpy as np
from PIL import Image
import torch

from model import CanvasFCN, rgb_tensor


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("root", type=Path)
    parser.add_argument("ort_python", type=Path)
    args = parser.parse_args()
    torch.set_num_threads(4)
    torch.manual_seed(20261219)
    root = args.root.resolve()
    baseline = root / "baseline/canvas_v10.onnx"
    model = CanvasFCN(baseline, add_fill=False).eval()
    manifest = json.loads((root / "manifest.json").read_text())
    source = next(s for s in manifest["samples"] if s["split"] == "train")
    sample = Image.open(root / source["image"]).convert("RGB")
    inputs = {
        "random": torch.rand(1, 3, 96, 112),
        "canvas": rgb_tensor(sample.crop((650, 400, 810, 528))).unsqueeze(0),
    }
    folder = root / "parity"
    folder.mkdir(exist_ok=True)
    np.savez(folder / "inputs.npz", **{key: value.numpy() for key, value in inputs.items()})
    command = [str(args.ort_python.resolve()), str(Path(__file__).with_name("ort_infer.py").resolve())]
    subprocess.run(command + [str(baseline), str(folder / "inputs.npz"), str(folder / "baseline.npz")], check=True)
    expected = np.load(folder / "baseline.npz", allow_pickle=False)
    errors = {}
    with torch.no_grad():
        for key, value in inputs.items():
            actual = model(value).softmax(1).numpy()
            error = float(np.abs(actual - expected[key + "__probs"]).max())
            errors[key] = error
            if error > 1e-4:
                raise ValueError(f"Baseline reconstruction failed: {key} error {error}")
    candidate = CanvasFCN(baseline).eval()
    candidate.save_onnx(folder / "untrained_extension.onnx")
    subprocess.run(command + [str(folder / "untrained_extension.onnx"), str(folder / "inputs.npz"), str(folder / "extended.npz")], check=True)
    exported = np.load(folder / "extended.npz", allow_pickle=False)
    with torch.no_grad():
        for key, value in inputs.items():
            semantic, fill = candidate(value)
            error = float(np.abs(fill.sigmoid().numpy() - exported[key + "__fill_probs"]).max())
            errors[key + "_fill"] = error
            unchanged = float(np.abs(expected[key + "__probs"] - exported[key + "__probs"]).max())
            errors[key + "_semantic_drift"] = unchanged
            if error > 1e-4 or unchanged > 1e-6:
                raise ValueError("Export changed the existing semantic output or the fill head")
    (folder / "report.json").write_text(json.dumps({
        "baseline_sha256": hashlib.sha256(baseline.read_bytes()).hexdigest(),
        "source_sample": source["id"], "source_rgb_sha256": source["rgb_sha256"],
        "max_probability_errors": errors, "passed": True,
    }, indent=2), encoding="utf-8")
    print(json.dumps(errors, indent=2), flush=True)


if __name__ == "__main__":
    main()
