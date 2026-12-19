"""Check a trained artifact against its frozen backbone and independent ORT."""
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
    p = argparse.ArgumentParser()
    p.add_argument("root", type=Path)
    p.add_argument("run", type=Path)
    p.add_argument("ort_python", type=Path)
    a = p.parse_args()
    torch.set_num_threads(4)
    torch.manual_seed(20261219)
    baseline = a.root / "baseline/canvas_v10.onnx"
    checkpoint = torch.load(a.run / "best.pt", map_location="cpu", weights_only=True)
    model = CanvasFCN(baseline).eval()
    model.load_state_dict(checkpoint["state_dict"])
    original = CanvasFCN(baseline, add_fill=False).eval()
    unchanged = all(torch.equal(v, original.layers.state_dict()[k]) for k,v in model.layers.state_dict().items())
    if not unchanged:
        raise ValueError("Frozen semantic weights changed")
    manifest = json.loads((a.root / "manifest.json").read_text())
    sample = next(s for s in manifest["samples"] if s["split"] == "train")
    source = Image.open(a.root / sample["image"]).convert("RGB")
    inputs = {"random": torch.rand(1,3,112,128),
              "canvas": rgb_tensor(source.crop((650,400,842,592)))[None],
              "rectangular": rgb_tensor(source.crop((100,150,356,278)))[None]}
    folder = a.run / "parity"
    folder.mkdir(exist_ok=True)
    np.savez(folder / "inputs.npz", **{k:v.numpy() for k,v in inputs.items()})
    subprocess.run([str(a.ort_python.resolve()), str(Path(__file__).with_name("ort_infer.py").resolve()),
                    str((a.run / "canvas_fill_candidate.onnx").resolve()),
                    str((folder / "inputs.npz").resolve()), str((folder / "outputs.npz").resolve())], check=True)
    outputs = np.load(folder / "outputs.npz", allow_pickle=False)
    errors = {}
    with torch.no_grad():
        for k,x in inputs.items():
            semantic, fill = model(x)
            errors[k] = {"semantic_max_error": float(np.abs(semantic.softmax(1).numpy()-outputs[k+"__probs"]).max()),
                         "fill_max_error": float(np.abs(fill.sigmoid().numpy()-outputs[k+"__fill_probs"]).max()),
                         "semantic_drift_from_original": float((original(x).softmax(1)-semantic.softmax(1)).abs().max())}
    passed = unchanged and all(max(v.values()) < 1e-4 for v in errors.values())
    result = {"passed": passed, "original_weights_identical": unchanged, "errors": errors,
              "source_sample":sample["id"],"source_rgb_sha256":sample["rgb_sha256"],
              "model_sha256": hashlib.sha256((a.run / "canvas_fill_candidate.onnx").read_bytes()).hexdigest()}
    (folder / "report.json").write_text(json.dumps(result, indent=2))
    print(json.dumps(result, indent=2), flush=True)
    if not passed:
        raise ValueError("Trained export parity failed")


if __name__ == "__main__":
    main()
