"""Train a separate neutral-fill head on frozen, source-reviewed annotations.

Validation chooses a checkpoint at a predeclared 0.95 decision threshold.
Test labels are never loaded by this program. Original semantic weights freeze.
"""
import argparse
import hashlib
import json
import random
import time
from pathlib import Path

import numpy as np
from PIL import Image
import torch
from torch.nn import functional as F

from model import CanvasFCN, rgb_tensor


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def patch(image, bounds, size=192, fill=192):
    x, y, w, h = bounds
    cx, cy = x + w // 2, y + h // 2
    a, b = cx-size//2, cy-size//2
    output = Image.new(image.mode, (size, size), fill)
    source = (max(a, 0), max(b, 0), min(a+size, image.width), min(b+size, image.height))
    output.paste(image.crop(source), (source[0]-a, source[1]-b))
    return output


def cache_split(root, split, model, annotations, manifest):
    """Cache frozen backbone features, never test inputs or labels."""
    if split not in {"train", "validation"}:
        raise ValueError("Trainer cannot access test data")
    by_id = {s["id"]: s for s in manifest["samples"] if s["split"] == split}
    examples = []
    with torch.no_grad():
        for sid, source in by_id.items():
            image = Image.open(root / source["image"]).convert("RGB")
            if hashlib.sha256(image.tobytes()).hexdigest() != source["rgb_sha256"]:
                raise ValueError("Source changed after annotation freeze")
            labels = Image.open(root / "labels" / (sid + ".png"))
            if digest(root / "labels" / (sid + ".png")) != annotations["label_sha256"][sid]:
                raise ValueError("Labels changed after annotation freeze")
            for r in annotations["records"]:
                if r["sample"] != sid or r["action"] == "skip":
                    continue
                rgb = rgb_tensor(patch(image, r["bbox"]))[None]
                # Restrict the loss to this reviewed object, not unknown
                # neighbouring objects that happen to enter the image patch.
                mask_full = Image.new("L", labels.size, 255)
                roi = r["review_roi"]
                mask_full.paste(labels.crop(tuple(roi)), tuple(roi[:2]))
                target = torch.from_numpy(np.asarray(patch(mask_full, r["bbox"], fill=255)).copy())[None, None]
                _, features = model.backbone(rgb)
                joined = torch.cat((rgb, features), 1).half().squeeze(0)
                examples.append((joined, target.squeeze(0), r["id"], r["action"]))
            print(f"cache {split} {sid}: {len(examples)} objects", flush=True)
    return examples


def metrics(model, examples, threshold=.95):
    tp = fp = fn = tn = good = damaged = 0
    with torch.no_grad():
        for features, target, _, action in examples:
            probability = model.fill(features[None].float()).sigmoid()[0]
            valid = target != 255
            positive = target == 1
            prediction = probability >= threshold
            tp += int((prediction & positive).sum())
            fn += int((~prediction & positive).sum())
            fp += int((prediction & ~positive & valid).sum())
            tn += int((~prediction & ~positive & valid).sum())
            if action == "fill":
                good += int(float(prediction[positive].float().mean()) >= .9)
            elif prediction[valid].any():
                damaged += 1
    precision, recall = tp/max(tp+fp,1), tp/max(tp+fn,1)
    return {"tp": tp, "fp": fp, "fn": fn, "tn": tn, "precision": precision,
            "recall": recall, "iou": tp/max(tp+fp+fn,1),
            "f2": 5*precision*recall/max(4*precision+recall,1e-9),
            "objects_90pct": good, "negative_objects_touched": damaged}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("root", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--epochs", type=int, default=60)
    parser.add_argument("--seed", type=int, default=20261219)
    args = parser.parse_args()
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    torch.manual_seed(args.seed)
    random.seed(args.seed)
    np.random.seed(args.seed)
    torch.use_deterministic_algorithms(True)
    root, output = args.root.resolve(), args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    manifest = json.loads((root / "manifest.json").read_text())
    annotations = json.loads((root / "annotations.json").read_text())
    if annotations["manifest_sha256"] != digest(root / "manifest.json"):
        raise ValueError("Source split changed after annotation")
    baseline = root / "baseline/canvas_v10.onnx"
    parity = json.loads((root / "parity/report.json").read_text())
    split_audit = json.loads((root / "split-audit.json").read_text())
    if not parity["passed"] or parity["baseline_sha256"] != digest(baseline):
        raise ValueError("Require independent baseline reconstruction parity before training")
    if split_audit["manifest_sha256"] != digest(root / "manifest.json") or split_audit["near_duplicate_candidates"]:
        raise ValueError("Require a current split audit before training")
    model = CanvasFCN(baseline).eval()
    model.freeze_backbone()
    frozen = {k: v.detach().clone() for k, v in model.layers.state_dict().items()}
    started = time.perf_counter()
    training = cache_split(root, "train", model, annotations, manifest)
    validation = cache_split(root, "validation", model, annotations, manifest)
    cache_seconds = time.perf_counter()-started
    optimizer = torch.optim.AdamW(model.fill.parameters(), lr=.002, weight_decay=.001)
    history, best_score, best_epoch = [], -float("inf"), 0
    run = {"seed": args.seed, "torch": str(torch.__version__), "device": "cpu", "threads": 4,
           "source_manifest_sha256": digest(root / "manifest.json"),
           "annotations_sha256": digest(root / "annotations.json"),
           "baseline_sha256": digest(baseline), "threshold": .95,
           "training_objects": len(training), "validation_objects": len(validation),
           "cached_features_seconds": cache_seconds,
           "selection": "validation F2 minus 0.10 per negative object touched at fixed threshold 0.95",
           "trainable_parameters": sum(p.numel() for p in model.fill.parameters())}
    (output / "run.json").write_text(json.dumps(run, indent=2))
    for epoch in range(1, args.epochs+1):
        model.fill.train()
        order = torch.randperm(len(training)).tolist()
        loss_sum = 0.
        for start in range(0, len(order), 8):
            batch = [training[i] for i in order[start:start+8]]
            features = torch.stack([i[0] for i in batch]).float()
            target = torch.stack([i[1] for i in batch])
            valid = target != 255
            truth = (target == 1).float()
            optimizer.zero_grad(set_to_none=True)
            logits = model.fill(features)
            # Ignore all unreviewed pixels; preserve contour pixels in each ROI.
            bce = F.binary_cross_entropy_with_logits(logits, truth, reduction="none")
            weights = torch.where(truth > 0, 1.5, 1.)
            loss = (bce*weights)[valid].mean()
            loss.backward()
            torch.nn.utils.clip_grad_norm_(model.fill.parameters(), 3.)
            optimizer.step()
            loss_sum += float(loss.detach())
        model.fill.eval()
        report = metrics(model, validation)
        score = report["f2"] - .10*report["negative_objects_touched"]
        row = {"epoch": epoch, "loss": loss_sum/max((len(order)+7)//8,1),
               "seconds": time.perf_counter()-started, "validation": report, "selection_score": score}
        history.append(row)
        if score > best_score:
            best_score, best_epoch = score, epoch
            torch.save({"state_dict": model.state_dict(), "run": run, "epoch": epoch,
                        "validation": report}, output / "best.pt")
        (output / "history.json").write_text(json.dumps(history, indent=2))
        print(json.dumps(row), flush=True)
    checkpoint = torch.load(output / "best.pt", map_location="cpu", weights_only=True)
    model.load_state_dict(checkpoint["state_dict"])
    for key, value in model.layers.state_dict().items():
        if not torch.equal(value, frozen[key]):
            raise ValueError("Original semantic weights changed")
    model.eval().save_onnx(output / "canvas_fill_candidate.onnx")
    run.update({"selected_epoch": best_epoch, "validation": checkpoint["validation"],
                "seconds": time.perf_counter()-started,
                "onnx_sha256": digest(output / "canvas_fill_candidate.onnx"),
                "semantic_weights_unchanged": True})
    (output / "run.json").write_text(json.dumps(run, indent=2))
    print(json.dumps({"finished": True, **run}), flush=True)


if __name__ == "__main__":
    main()
