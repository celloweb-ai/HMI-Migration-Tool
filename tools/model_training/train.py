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
import cv2
from PIL import Image
import torch
from torch.nn import functional as F

from model import CanvasFCN, rgb_tensor, from_checkpoint
from annotate import neutral_components


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def patch(image, bounds, size=192, fill=192):
    x, y, w, h = bounds
    cx, cy = x + w // 2, y + h // 2
    a, b = cx-size//2, cy-size//2
    # Pillow interprets an integer RGB color as a packed value (192,0,0).
    # Extend the canvas with neutral gray, never a red training-only border.
    color = (fill,)*3 if image.mode == "RGB" and isinstance(fill,int) else fill
    output = Image.new(image.mode, (size, size), color)
    source = (max(a, 0), max(b, 0), min(a+size, image.width), min(b+size, image.height))
    output.paste(image.crop(source), (source[0]-a, source[1]-b))
    return output


def component_mask_patch(components, component_id, bounds, kernel):
    """Erode the complete component in its bounds, preserving native geometry.

    The zero border is identical to eroding a full canvas. Avoid repeating
    multi-megapixel allocations for every tiny annotated source object.
    """
    x,y,w,h=bounds
    local=(components[y:y+h,x:x+w]==component_id).astype(np.uint8)
    eroded=cv2.erode(local,np.ones((kernel,kernel),np.uint8),
                     borderType=cv2.BORDER_CONSTANT,borderValue=0)
    return torch.from_numpy(np.asarray(patch(Image.fromarray(eroded),[0,0,w,h],fill=0)).copy())[None].bool()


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
            _,components,_,_=neutral_components(np.asarray(image))
            if digest(root / "labels" / (sid + ".png")) != annotations["label_sha256"][sid]:
                raise ValueError("Labels changed after annotation freeze")
            for r in annotations["records"]:
                if r["sample"] != sid or r["action"] == "skip":
                    continue
                rgb = rgb_tensor(patch(image, r["bbox"]))[None]
                # Restrict the loss to this reviewed object, not unknown
                # neighbouring objects that happen to enter the image patch.
                roi = r["review_roi"]
                x,y,w,h=r["bbox"]
                local_bounds=[x-roi[0],y-roi[1],w,h]
                target = torch.from_numpy(np.asarray(patch(labels.crop(tuple(roi)), local_bounds, fill=255)).copy())[None, None]
                _, features = model.backbone(rgb)
                joined = torch.cat((rgb, features), 1).half().squeeze(0)
                core=component_mask_patch(components,r["component_id"],r["bbox"],5)
                interior=component_mask_patch(components,r["component_id"],r["bbox"],3)
                if not core.any():raise ValueError("Reviewed object has no inference core")
                examples.append((joined,target.squeeze(0),r["id"],r["action"],core,interior))
            print(f"cache {split} {sid}: {len(examples)} objects", flush=True)
    return examples


def metrics(model, examples, threshold=.95):
    tp = fp = fn = tn = good = damaged = object_fn = 0
    with torch.no_grad():
      for start in range(0,len(examples),8):
        batch=examples[start:start+8]
        probabilities=model.fill_logits(torch.stack([x[0] for x in batch]).float()).sigmoid()
        for probability,(_,target,_,action,core,interior) in zip(probabilities,batch):
            valid = target != 255
            positive = target == 1
            prediction = probability >= threshold
            tp += int((prediction & positive).sum())
            fn += int((~prediction & positive).sum())
            fp += int((prediction & ~positive & valid).sum())
            tn += int((~prediction & ~positive & valid).sum())
            selected=float(probability[core].mean())>=threshold
            if action=="fill":
                good+=int(selected)
                object_fn+=int(not selected)
            else:damaged+=int(selected)
    precision, recall = tp/max(tp+fp,1), tp/max(tp+fn,1)
    op=good/max(good+damaged,1)
    ore=good/max(good+object_fn,1)
    return {"tp": tp, "fp": fp, "fn": fn, "tn": tn, "precision": precision,
            "recall": recall, "iou": tp/max(tp+fp+fn,1),
            "f2": 5*precision*recall/max(4*precision+recall,1e-9),
            "objects_selected":good,"object_precision":op,"object_recall":ore,
            "object_f2":5*op*ore/max(4*op+ore,1e-9),"negative_objects_touched":damaged}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("root", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--epochs", type=int, default=60)
    parser.add_argument("--seed", type=int, default=20261219)
    parser.add_argument("--wide",action="store_true")
    parser.add_argument("--normalize",action="store_true")
    parser.add_argument("--hard-reference",type=Path)
    parser.add_argument("--patience",type=int,default=0,help="Validation-only early stopping; 0 runs all epochs")
    parser.add_argument("--min-epochs",type=int,default=20)
    args = parser.parse_args()
    if args.epochs<1 or args.patience<0 or args.min_epochs<1:
        parser.error("Epoch counts must be positive and patience nonnegative")
    torch.set_num_threads(4)
    torch.set_num_interop_threads(1)
    torch.manual_seed(args.seed)
    random.seed(args.seed)
    np.random.seed(args.seed)
    torch.use_deterministic_algorithms(True)
    root, output = args.root.resolve(), args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    manifest = json.loads((root / "manifest.json").read_text())
    from split_audit import validate_partitions
    validate_partitions(manifest["samples"])
    annotations = json.loads((root / "annotations.json").read_text())
    if annotations["manifest_sha256"] != digest(root / "manifest.json"):
        raise ValueError("Source split changed after annotation")
    baseline = root / "baseline/canvas_v10.onnx"
    parity = json.loads((root / "parity/report.json").read_text())
    split_audit = json.loads((root / "split-audit.json").read_text())
    novelty_path=root/"novelty-audit.json"
    novelty=json.loads(novelty_path.read_text())
    if not novelty["passed"] or novelty["manifest_sha256"]!=digest(root/"manifest.json"):
        raise ValueError("Final-test novelty audit is stale or failed")
    if not parity["passed"] or parity["baseline_sha256"] != digest(baseline):
        raise ValueError("Require independent baseline reconstruction parity before training")
    if split_audit["manifest_sha256"] != digest(root / "manifest.json") or split_audit["near_duplicate_candidates"]:
        raise ValueError("Require a current split audit before training")
    model = CanvasFCN(baseline,head_channels=(32,16) if args.wide else (16,8)).eval()
    model.freeze_backbone()
    frozen = {k: v.detach().clone() for k, v in model.layers.state_dict().items()}
    started = time.perf_counter()
    training = cache_split(root, "train", model, annotations, manifest)
    validation = cache_split(root, "validation", model, annotations, manifest)
    cache_seconds = time.perf_counter()-started
    if args.normalize:
        mean=torch.zeros(23,dtype=torch.float64)
        second=mean.clone()
        count=0
        for features,*_ in training:
            features=features.float()
            mean+=features.sum((1,2)).double()
            second+=(features*features).sum((1,2)).double()
            count+=features.shape[1]*features.shape[2]
        mean/=count
        scale=(second/count-mean*mean).clamp_min(.0001).sqrt()
        model.fill_mean.copy_(mean.float()[None,:,None,None])
        model.fill_scale.copy_(scale.float()[None,:,None,None])
    reference=from_checkpoint(baseline,torch.load(args.hard_reference,map_location="cpu",weights_only=True)).eval() if args.hard_reference else None
    hard_weights=[]
    with torch.no_grad():
        for features,target,uid,action,core,interior in training:
            score=float(reference.fill_logits(features[None].float()).sigmoid()[0][core].mean()) if reference else None
            hard_weights.append(2. if action=="fill" and score is not None and score<.95 else 1.)
    del reference
    optimizer = torch.optim.AdamW(model.fill.parameters(), lr=.001, weight_decay=.001)
    scheduler=torch.optim.lr_scheduler.CosineAnnealingLR(optimizer,T_max=args.epochs,eta_min=.00005)
    history, best_score, best_epoch = [], -float("inf"), 0
    run = {"seed": args.seed, "torch": str(torch.__version__), "device": "cpu", "threads": 4,
           "source_manifest_sha256": digest(root / "manifest.json"),
           "annotations_sha256": digest(root / "annotations.json"),
           "baseline_sha256": digest(baseline), "threshold": .95,
           "training_objects": len(training), "validation_objects": len(validation),
           "cached_features_seconds": cache_seconds,
           "selection": "component F2 at 0.95 minus 2 per selected negative; pixel F2 tie-break 0.01",
           "feature_normalization_train_only":args.normalize,"head_channels":list((32,16) if args.wide else (16,8)),
           "hard_reference_sha256":digest(args.hard_reference) if args.hard_reference else None,
           "novelty_audit_sha256":digest(novelty_path),
           "hard_positive_objects":sum(x>1 for x in hard_weights),
           "configured_epochs":args.epochs,"patience":args.patience,"min_epochs":args.min_epochs,
           "training_source_sha256":digest(Path(__file__)),"patch_padding":"neutral_RGB_192",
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
            logits = model.fill_logits(features)
            # Ignore all unreviewed pixels; preserve contour pixels in each ROI.
            bce = F.binary_cross_entropy_with_logits(logits, truth, reduction="none")
            weights = torch.where(truth > 0, 1.5, 1.)
            pixel_loss=(bce*weights)[valid].mean()
            core=torch.stack([i[4] for i in batch])
            pooled=(logits.sigmoid()*core).sum((1,2,3))/core.sum((1,2,3)).clamp_min(1)
            object_truth=torch.tensor([float(i[3]=="fill") for i in batch])
            hard=torch.tensor([hard_weights[i] for i in order[start:start+8]])
            object_loss=(F.binary_cross_entropy(pooled.clamp(1e-6,1-1e-6),object_truth,reduction="none")*hard).mean()
            loss=pixel_loss+2*object_loss
            loss.backward()
            torch.nn.utils.clip_grad_norm_(model.fill.parameters(), 3.)
            optimizer.step()
            loss_sum += float(loss.detach())
        model.fill.eval()
        scheduler.step()
        report = metrics(model, validation)
        score = report["object_f2"] - 2*report["negative_objects_touched"]+.01*report["f2"]
        row = {"epoch": epoch, "loss": loss_sum/max((len(order)+7)//8,1),
               "seconds": time.perf_counter()-started, "validation": report, "selection_score": score}
        history.append(row)
        if score > best_score:
            best_score, best_epoch = score, epoch
            torch.save({"state_dict": model.state_dict(), "run": run, "epoch": epoch,
                        "validation": report}, output / "best.pt")
        (output / "history.json").write_text(json.dumps(history, indent=2))
        print(json.dumps(row), flush=True)
        if args.patience and epoch>=args.min_epochs and epoch-best_epoch>=args.patience:
            print(json.dumps({"early_stop":"validation_plateau","epoch":epoch,"best_epoch":best_epoch}),flush=True)
            break
    checkpoint = torch.load(output / "best.pt", map_location="cpu", weights_only=True)
    model.load_state_dict(checkpoint["state_dict"])
    for key, value in model.layers.state_dict().items():
        if not torch.equal(value, frozen[key]):
            raise ValueError("Original semantic weights changed")
    model.eval().save_onnx(output / "canvas_fill_candidate.onnx")
    run.update({"selected_epoch": best_epoch, "validation": checkpoint["validation"],
                "completed_epochs":len(history),"early_stop":len(history)<args.epochs,
                "seconds": time.perf_counter()-started,
                "onnx_sha256": digest(output / "canvas_fill_candidate.onnx"),
                "semantic_weights_unchanged": True})
    (output / "run.json").write_text(json.dumps(run, indent=2))
    print(json.dumps({"finished": True, **run}), flush=True)


if __name__ == "__main__":
    main()
