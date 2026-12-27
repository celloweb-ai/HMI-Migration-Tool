"""Compare actual app renders with a source-gated trained fill-head extension.

This offline candidate is not installed into the product by this program.
All inference is on render-prepared native input; OCR/protection and geometry
are held constant. Ground truth never participates in prediction/application.
"""
import argparse
from collections import Counter
import hashlib
import json
import math
from pathlib import Path
import subprocess
import time

import cv2
import numpy as np
from PIL import Image, ImageDraw

from annotate import neutral_components
from train import patch


THRESHOLD = .95


def dependency_hashes():
    """Bind preprocessing and inference helpers as well as the pixel controller."""
    folder=Path(__file__).parent
    return {name:hashlib.sha256((folder/name).read_bytes()).hexdigest()
            for name in ["compare.py","train.py","annotate.py","model.py","ort_infer.py","split_audit.py","novelty.py","report.py"]}


def require_frozen_dependencies(frozen):
    if frozen.get("dependencies_sha256")!=dependency_hashes():
        raise ValueError("Preprocessing/inference dependencies changed after evaluation freeze")


def protect_recognized_text(mask, regions, geometry):
    """A fill model cannot authorize text removal, even if OCR kept it pending.

    Protect every recognized textual occurrence, including numeric/status ones
    that are not in the app's final static mask. Only the existing OCR/review
    policy may remove their ink. Coordinates use the actual render crop.
    """
    sw,sh = geometry["source_size"]
    cx,cy,_,_ = geometry["crop"]
    rectangles = [region["rect"] for region in regions if region.get("text", "").strip()]
    if geometry.get("title_relocation") is not None:
        title, dx = geometry["title_relocation"]
        rectangles.extend([title, {**title, "x": title["x"] + dx}])
    for r in rectangles:
        if not all(math.isfinite(r[k]) for k in ["x","y","w","h"]) or r["w"] <= 0 or r["h"] <= 0:
            raise ValueError("Invalid recognized text box")
        x0 = max(0,math.floor(r["x"]*sw)-cx-1)
        y0 = max(0,math.floor(r["y"]*sh)-cy-1)
        x1 = min(mask.shape[1],math.ceil((r["x"]+r["w"])*sw)-cx+1)
        y1 = min(mask.shape[0],math.ceil((r["y"]+r["h"])*sh)-cy+1)
        if x1>x0 and y1>y0:
            mask[y0:y1,x0:x1] = True
    return mask


def candidates(rgb):
    _, labels, stats, _ = neutral_components(rgb)
    records = []
    for index in range(1, len(stats)):
        x,y,w,h,area = map(int, stats[index])
        if area < 40 or w < 6 or h < 6 or w > 100 or h > 160 or area < w*h*.4:
            continue
        component = (labels[y:y+h,x:x+w] == index).astype(np.uint8)
        core = cv2.erode(component, np.ones((5,5),np.uint8), borderType=cv2.BORDER_CONSTANT, borderValue=0)
        if core.sum() < 4 or core.sum() < area*.04:
            continue
        records.append({"component": index, "bbox": [x,y,w,h], "core": core})
    return labels, records


def apply_prediction(source, current, protected, labels, record, probability):
    """Use a confident solid core to fill its source component, never black ink.

    Unit/tag/protection masks from the app have precedence over the model.
    The neutral source predicate does not include black outlines or colors.
    """
    if probability.shape!=(192,192) or not np.isfinite(probability).all() or (probability<0).any() or (probability>1).any():
        raise ValueError("Invalid fill probability map; refuse to modify pixels")
    x,y,w,h = record["bbox"]
    local_core = record["core"] > 0
    cx,cy = x+w//2,y+h//2
    a,b = cx-96,cy-96
    view = probability[y-b:y-b+h,x-a:x-a+w]
    score = float(view[local_core].mean())
    if score < THRESHOLD:
        return score, 0
    editable,reason=edit_support(current,protected,labels,record)
    if reason!="eligible":
        return score, 0
    target = current[y:y+h,x:x+w]
    # Use a real light surface nearby; do not infer a color from dark ink.
    ring = source[max(0,y-20):y+h+20,max(0,x-20):x+w+20]
    samples = ring[(ring.min(2) >= 190) & (ring.max(2)-ring.min(2) <= 18)]
    fill = np.median(samples,axis=0).astype(np.uint8) if len(samples) >= 8 else np.full(3,192,np.uint8)
    target[editable] = fill
    return score, int(editable.sum())


def edit_support(current,protected,labels,record):
    """Resolve existing deterministic vetoes before spending neural inference.

    This is the same mask used by application, never a model/label-based filter.
    """
    x,y,w,h=record["bbox"]
    component=labels[y:y+h,x:x+w]==record["component"]
    if np.any(protected[y:y+h,x:x+w][component]):return None,"protected"
    interior=cv2.erode(component.astype(np.uint8),np.ones((3,3),np.uint8),
                      borderType=cv2.BORDER_CONSTANT,borderValue=0)>0
    target=current[y:y+h,x:x+w]
    lo,hi=target.min(2),target.max(2)
    editable=interior & (lo>=75) & (hi<=188) & (hi.astype(int)-lo<=18)
    return editable,"eligible" if editable.any() else "already_clear_or_no_editable_pixels"


def score_render(before, after, source, truth, records, crop):
    positive, negative = truth == 1, truth == 0
    def light(rgb):
        return (rgb.min(2) >= 190) & (rgb.max(2)-rgb.min(2) <= 18)
    cleared_before, cleared_after = light(before),light(after)
    difference = (after != before).any(2)
    objects = []
    xoff,yoff,_,_ = crop
    for record in records:
        if record["action"] == "skip":
            continue
        x,y,w,h = record["bbox"]
        x,y = x-xoff,y-yoff
        if x < 0 or y < 0 or x+w > truth.shape[1] or y+h > truth.shape[0]:
            continue
        if record["action"] == "fill":
            mask = truth[y:y+h,x:x+w] == 1
            objects.append({"id":record["id"], "pixels":int(mask.sum()),
                            "before":float(cleared_before[y:y+h,x:x+w][mask].mean()),
                            "after":float(cleared_after[y:y+h,x:x+w][mask].mean())})
    return {"target_pixels":int(positive.sum()),
            "current_cleared_pixels":int((cleared_before & positive).sum()),
            "candidate_cleared_pixels":int((cleared_after & positive).sum()),
            "preserve_pixels":int(negative.sum()),
            "extra_changes_on_preserve_pixels":int((difference & negative).sum()),
            "source_dark_ink_pixels":int((source.max(2)<75).sum()),
            "extra_changes_on_dark_ink":int((difference & (source.max(2)<75)).sum()),
            "extra_changes_total":int(difference.sum()), "objects": objects}


def main():
    p = argparse.ArgumentParser()
    p.add_argument("root", type=Path)
    p.add_argument("run", type=Path)
    p.add_argument("ort_python", type=Path)
    p.add_argument("--split", choices=["validation","test"], default="validation")
    p.add_argument("--reference-model",type=Path,help="Evaluate the previous candidate on exactly these same inputs")
    a = p.parse_args()
    root,run = a.root.resolve(),a.run.resolve()
    manifest = json.loads((root / "manifest.json").read_text())
    annotations = json.loads((root / "annotations.json").read_text())
    run_info = json.loads((run / "run.json").read_text())
    model_hash = hashlib.sha256((run / "canvas_fill_candidate.onnx").read_bytes()).hexdigest()
    reference_hash=hashlib.sha256(a.reference_model.read_bytes()).hexdigest() if a.reference_model else None
    if model_hash != run_info["onnx_sha256"] or hashlib.sha256((root / "annotations.json").read_bytes()).hexdigest() != run_info["annotations_sha256"]:
        raise ValueError("Model or annotations changed after training")
    if hashlib.sha256((root / "manifest.json").read_bytes()).hexdigest() != annotations["manifest_sha256"]:
        raise ValueError("Source manifest changed")
    if a.split == "test":
        frozen_path = run / "evaluation-frozen.json"
        if not frozen_path.exists():
            raise ValueError("Freeze model and validation/application policy before opening test results")
        frozen = json.loads(frozen_path.read_text())
        if frozen["model_sha256"] != model_hash or frozen["controller_sha256"] != hashlib.sha256(Path(__file__).read_bytes()).hexdigest():
            raise ValueError("Model/application policy changed after evaluation freeze")
        if frozen.get("reference_model_sha256")!=reference_hash:
            raise ValueError("Reference model changed after evaluation freeze")
        require_frozen_dependencies(frozen)
        if frozen.get("annotations_sha256")!=run_info["annotations_sha256"] or frozen.get("manifest_sha256")!=annotations["manifest_sha256"]:
            raise ValueError("Evaluation sources/annotations changed after freeze")
    output = run / ("comparison-" + a.split)
    output.mkdir(exist_ok=False)
    all_results = []
    for sample in [s for s in manifest["samples"] if s["split"] == a.split]:
        sid = sample["id"]
        original_rgb = Image.open(root / sample["image"]).convert("RGB")
        if hashlib.sha256(original_rgb.tobytes()).hexdigest() != sample["rgb_sha256"]:
            raise ValueError("Source changed after annotation freeze")
        baseline = root / "app-baseline" / sid
        complete = json.loads((baseline / "complete.json").read_text())
        if complete["rgb_sha256"] != sample["rgb_sha256"]:
            raise ValueError("Baseline used a different source")
        geometry = complete["geometry"]
        if abs(geometry["rotation"]) > 1e-6:
            raise ValueError("Native annotation projection cannot assume an unrotated frame")
        source_img = Image.open(baseline / "prepared.png").convert("RGB")
        source = np.asarray(source_img)
        before = np.asarray(Image.open(baseline / "current-native.png").convert("RGB"))
        after = before.copy()
        previous=before.copy()
        protected_path = baseline / "protected.png"
        protected = np.asarray(Image.open(protected_path)) > 0 if protected_path.exists() else np.zeros(source.shape[:2],bool)
        protected = protect_recognized_text(protected,complete["regions"],geometry)
        labels, found = candidates(source)
        reasons={r["component"]:edit_support(before,protected,labels,r)[1] for r in found}
        active=[r for r in found if reasons[r["component"]]=="eligible"]
        folder = output / sid
        folder.mkdir()
        inputs = {f"c{r['component']}":np.asarray(patch(source_img,r["bbox"]),np.float32).transpose(2,0,1)[None]/255 for r in active}
        np.savez(folder / "inputs.npz", **inputs)
        started = time.perf_counter()
        decisions=[{"bbox":r["bbox"],"confidence":None,"changed_pixels":0,"reason":reasons[r["component"]]}
                   for r in found if reasons[r["component"]]!="eligible"]
        if active:
            subprocess.run([str(a.ort_python.resolve()), str(Path(__file__).with_name("ort_infer.py").resolve()),
                            str(run / "canvas_fill_candidate.onnx"),str(folder / "inputs.npz"),str(folder / "predictions.npz"),
                            "--output","fill_probs"],check=True)
            predictions = np.load(folder / "predictions.npz",allow_pickle=False)
            for r in active:
                probability = predictions[f"c{r['component']}__fill_probs"][0,0]
                confidence,count = apply_prediction(source,after,protected,labels,r,probability)
                decisions.append({"bbox":r["bbox"],"confidence":confidence,"changed_pixels":count,
                                  "reason":"applied" if count else "below_confidence"})
        candidate_seconds=time.perf_counter()-started
        reference_started=time.perf_counter()
        if active and a.reference_model:
            subprocess.run([str(a.ort_python.resolve()),str(Path(__file__).with_name("ort_infer.py").resolve()),
                            str(a.reference_model.resolve()),str(folder/"inputs.npz"),str(folder/"reference-predictions.npz"),
                            "--output","fill_probs"],check=True)
            reference_predictions=np.load(folder/"reference-predictions.npz",allow_pickle=False)
            for r in active:
                apply_prediction(source,previous,protected,labels,r,reference_predictions[f"c{r['component']}__fill_probs"][0,0])
        reference_seconds=time.perf_counter()-reference_started
        x,y,w,h = geometry["crop"]
        label_path = root / "labels" / (sid+".png")
        if hashlib.sha256(label_path.read_bytes()).hexdigest() != annotations["label_sha256"][sid]:
            raise ValueError("Evaluation annotations changed")
        truth = np.asarray(Image.open(label_path))[y:y+h,x:x+w]
        records = [r for r in annotations["records"] if r["sample"] == sid]
        report = score_render(before,after,source,truth,records,geometry["crop"])
        if a.reference_model:
            report["previous_candidate"]=score_render(before,previous,source,truth,records,geometry["crop"])
            Image.fromarray(previous).save(folder/"previous-native.png")
        report.update({"sample":sid,"inference_plus_startup_seconds":time.perf_counter()-started,
                       "candidate_plus_startup_seconds":candidate_seconds,
                       "reference_plus_startup_seconds":reference_seconds,
                       "model_sha256":model_hash,
                       "reference_model_sha256":reference_hash,
                       "controller_sha256":hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                       "dependencies_sha256":dependency_hashes(),
                       "prepared_sha256":hashlib.sha256((baseline / "prepared.png").read_bytes()).hexdigest(),
                       "baseline_native_sha256":hashlib.sha256((baseline / "current-native.png").read_bytes()).hexdigest(),
                       "candidate_components":len(found),"decisions":decisions,
                       "inferred_components":len(active),"skipped_components":dict(Counter(reasons.values())),
                       "protected_pixels":int(protected.sum()),
                       "extra_changes_on_protected_pixels":int(((before != after).any(2)&protected).sum()),
                       "qa_current_passed":(complete.get("qa") or {}).get("passed")})
        Image.fromarray(after).save(folder / "candidate-native.png")
        report["candidate_native_sha256"] = hashlib.sha256((folder / "candidate-native.png").read_bytes()).hexdigest()
        (folder / "report.json").write_text(json.dumps(report,indent=2))
        all_results.append(report)
        print(json.dumps({k:v for k,v in report.items() if k not in {"decisions","objects","previous_candidate"}}),flush=True)
    sums = {key:sum(r[key] for r in all_results) for key in ["target_pixels","current_cleared_pixels","candidate_cleared_pixels",
            "preserve_pixels","extra_changes_on_preserve_pixels","extra_changes_on_dark_ink","extra_changes_on_protected_pixels","extra_changes_total"]}
    objects = [o for r in all_results for o in r["objects"]]
    result = {"split":a.split,"threshold":THRESHOLD,"sums":sums,"screens":len(all_results),
              "objects":len(objects),"current_objects_90pct":sum(o["before"]>=.9 for o in objects),
              "candidate_objects_90pct":sum(o["after"]>=.9 for o in objects),
              "current_pixel_clear_rate":sums["current_cleared_pixels"]/max(sums["target_pixels"],1),
              "candidate_pixel_clear_rate":sums["candidate_cleared_pixels"]/max(sums["target_pixels"],1),
              "scope":"Partially annotated neutral-fill regions, not exhaustive whole-screen fidelity certification.",
              "results":all_results}
    if a.split == "test":
        result["freeze_sha256"] = hashlib.sha256(frozen_path.read_bytes()).hexdigest()
    residual_before=sums["target_pixels"]-sums["current_cleared_pixels"]
    result["relative_residual_reduction"]=(sums["candidate_cleared_pixels"]-sums["current_cleared_pixels"])/max(residual_before,1)
    result["improved_screens"]=sum(r["candidate_cleared_pixels"]>r["current_cleared_pixels"] for r in all_results)
    if a.reference_model:
        previous_cleared=sum(r["previous_candidate"]["candidate_cleared_pixels"] for r in all_results)
        result["previous_candidate"]={"model_sha256":reference_hash,"cleared_pixels":previous_cleared,
            "pixel_clear_rate":previous_cleared/max(sums["target_pixels"],1),
            "objects_90pct":sum(o["after"]>=.9 for r in all_results for o in r["previous_candidate"]["objects"]),
            "extra_preserve_changes":sum(r["previous_candidate"]["extra_changes_on_preserve_pixels"] for r in all_results)}
    (output / "summary.json").write_text(json.dumps(result,indent=2))
    print(json.dumps({k:v for k,v in result.items() if k!="results"},indent=2),flush=True)


if __name__ == "__main__":
    main()
