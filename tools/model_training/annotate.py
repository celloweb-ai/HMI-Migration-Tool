"""Compile explicit, source-reviewed component decisions into partial labels.

255 means unannotated, 0 means preserve, 1 means neutral dynamic fill.
No model prediction or application output is accepted as a ground-truth label.
The review file and all resulting data are private, outside the source tree.
"""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path

import cv2
import numpy as np
from PIL import Image


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def neutral_components(rgb):
    low, high = rgb.min(2), rgb.max(2)
    neutral = ((low >= 75) & (high <= 188) & (high.astype(int) - low <= 18)).astype(np.uint8)
    return cv2.connectedComponentsWithStats(neutral, 8)


def compile_labels(root, review_path):
    manifest = json.loads((root / "manifest.json").read_text(encoding="utf-8"))
    proposals_path = root / "proposals-v2/components.json"
    proposals = json.loads(proposals_path.read_text(encoding="utf-8"))
    review = json.loads(review_path.read_text(encoding="utf-8"))
    if review["proposal_sha256"] != digest(proposals_path):
        raise ValueError("Proposals changed after source review")
    decisions = review["decisions"]
    if set(decisions) != {p["id"] for p in proposals}:
        raise ValueError("Every proposal needs an explicit reviewed decision")
    if not review.get("reviewer") or not review.get("source_only_review"):
        raise ValueError("Missing independent source review provenance")
    folder = root / "labels"
    folder.mkdir(exist_ok=True)
    records = []
    for sample in manifest["samples"]:
        rgb = np.asarray(Image.open(root / sample["image"]).convert("RGB"))
        if hashlib.sha256(rgb.tobytes()).hexdigest() != sample["rgb_sha256"]:
            raise ValueError("Source changed after extraction")
        _, components, stats, _ = neutral_components(rgb)
        labels = np.full(rgb.shape[:2], 255, np.uint8)
        for item in (p for p in proposals if p["sample"] == sample["id"]):
            decision = decisions[item["id"]]
            action = decision["action"]
            if action not in {"fill", "preserve", "skip"} or not decision.get("reason"):
                raise ValueError("Invalid annotation decision")
            if item["split"] != sample["split"]:
                raise ValueError("Split mismatch")
            component_id = item["component_id"]
            if list(map(int, stats[component_id])) != item["bbox"] + [item["area"]]:
                raise ValueError("Component identity changed")
            x, y, w, h = item["bbox"]
            roi = [max(x-2, 0), max(y-2, 0), min(x+w+2, rgb.shape[1]), min(y+h+2, rgb.shape[0])]
            record = {**item, **decision, "reviewer": review["reviewer"], "review_roi": roi}
            records.append(record)
            if action == "skip":
                continue
            a, b, c, d = roi
            block = labels[b:d, a:c]
            block[block == 255] = 0
            if action == "fill":
                if decision.get("preserve_component_rim") is not True:
                    raise ValueError("Fill annotation must explicitly preserve the component rim")
                component = (components[b:d, a:c] == component_id).astype(np.uint8)
                # A uniform gray rectangle can include its own structural
                # frame. Its one-pixel source rim is contour, not target fill.
                interior = cv2.erode(component, np.ones((3,3),np.uint8),
                                     borderType=cv2.BORDER_CONSTANT,borderValue=0)
                block[interior > 0] = 1
        Image.fromarray(labels).save(folder / (sample["id"] + ".png"))
    result = {
        "schema": 1, "label_values": {"preserve": 0, "fill": 1, "unannotated": 255},
        "manifest_sha256": digest(root / "manifest.json"),
        "review_sha256": digest(review_path), "reviewer": review["reviewer"],
        "limitation": "Assistant-reviewed source annotations; no independent domain-expert adjudication.",
        "records": records,
        "label_sha256": {s["id"]: digest(folder / (s["id"] + ".png")) for s in manifest["samples"]},
    }
    target = root / "annotations.json"
    target.write_text(json.dumps(result, indent=2), encoding="utf-8")
    print(json.dumps({split: dict(Counter(r["action"] for r in records if r["split"] == split))
                      for split in ["train", "validation", "test"]}), flush=True)
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("root", type=Path)
    parser.add_argument("review", type=Path)
    args = parser.parse_args()
    compile_labels(args.root, args.review)
