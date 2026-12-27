"""Reject exact split leakage and flag nearly identical foreground layouts."""
import argparse
import hashlib
import json
from pathlib import Path

import numpy as np
from novelty import fingerprint


def validate_partitions(samples):
    groups, ids, splits = {}, set(), set()
    for sample in samples:
        split = sample["split"]
        sid = sample["id"]
        if not sid or sid in ids or split not in {"train", "validation", "test"}:
            raise ValueError("Repeated screen or invalid split")
        ids.add(sid)
        splits.add(split)
        for key in ("document", "pdf_sha256", "family", "rgb_sha256", "scene"):
            if key == "scene" and key not in sample:
                continue
            group = sample[key].strip().casefold()
            if not group or groups.setdefault((key, group), split) != split:
                raise ValueError(f"Missing or cross-split {key} at {sid}")
    if len(splits) != 3:
        raise ValueError("Require nonempty training, validation and test sets")


def audit(root):
    manifest = json.loads((root / "manifest.json").read_text())
    samples = manifest["samples"]
    validate_partitions(samples)
    fingerprints = {}
    for sample in samples:
        fingerprints[sample["id"]] = fingerprint(root, sample)
    pairs = []
    for i, left in enumerate(samples):
        for right in samples[i+1:]:
            if left["split"] == right["split"]:
                continue
            if left["rgb_sha256"] == right["rgb_sha256"] or left["family"] == right["family"]:
                raise ValueError("Exact image or display family crosses splits")
            a, b = fingerprints[left["id"]], fingerprints[right["id"]]
            overlap = float(np.minimum(a,b).sum()/max(np.maximum(a,b).sum(),1e-9))
            pairs.append({"left": left["id"], "right": right["id"], "foreground_overlap": overlap})
    pairs.sort(key=lambda p: -p["foreground_overlap"])
    suspicious = [p for p in pairs if p["foreground_overlap"] >= .80]
    result = {"manifest_sha256": hashlib.sha256((root / "manifest.json").read_bytes()).hexdigest(),
              "exact_duplicates": 0, "family_leakage": 0, "near_duplicate_threshold": .80,
              "near_duplicate_candidates": suspicious, "closest_cross_split_pairs": pairs[:12],
              "test_document_held_out": not any(a["document"] == b["document"] and b["split"] != "test"
                                                for a in samples if a["split"] == "test" for b in samples)}
    (root / "split-audit.json").write_text(json.dumps(result, indent=2))
    if suspicious or not result["test_document_held_out"]:
        raise ValueError("Split requires manual near-duplicate review")
    print(json.dumps(result, indent=2), flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("root", type=Path)
    audit(p.parse_args().root)
