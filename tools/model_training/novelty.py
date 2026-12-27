"""Audit final-test novelty against every previously inspected pilot canvas."""
import argparse
import hashlib
import json
from pathlib import Path

import cv2
import numpy as np
from PIL import Image


def fingerprint(root,sample):
    with Image.open(root / sample["image"]) as source:
        if (source.format != "PNG" or source.mode != "RGB" or source.height <= 100
                or source.size != (sample["width"], sample["height"])
                or hashlib.sha256(source.tobytes()).hexdigest() != sample["rgb_sha256"]):
            raise ValueError("Invalid or modified raster " + sample["id"])
        image = np.asarray(source.convert("L"))
    edges=cv2.Canny(image[100:],45,100).astype(np.float32)/255
    return cv2.resize(edges,(96,64),interpolation=cv2.INTER_AREA)


def main():
    p=argparse.ArgumentParser()
    p.add_argument("root",type=Path)
    p.add_argument("prior_root",type=Path)
    p.add_argument("--threshold",type=float,default=.65)
    a=p.parse_args()
    manifest=json.loads((a.root/"manifest.json").read_text())
    previous=json.loads((a.prior_root/"manifest.json").read_text())
    if not 0 < a.threshold <= 1 or not previous["samples"]:
        raise ValueError("Require a valid threshold and a nonempty prior corpus")
    old=[(s,fingerprint(a.prior_root,s)) for s in previous["samples"]]
    rows=[]
    for sample in manifest["samples"]:
        if sample["split"]!="test":continue
        image=fingerprint(a.root,sample)
        pairs=[]
        for prior,fp in old:
            score=float(np.minimum(image,fp).sum()/max(np.maximum(image,fp).sum(),1e-9))
            pairs.append({"prior":prior["id"],"overlap":score,"same_rgb":sample["rgb_sha256"]==prior["rgb_sha256"]})
        best=max(pairs,key=lambda r:(r["same_rgb"], r["overlap"]))
        rows.append({"sample":sample["id"],**best})
    if not rows:
        raise ValueError("Require a nonempty test set")
    rejected=[r for r in rows if r["overlap"]>=a.threshold or r["same_rgb"]]
    report={"passed":not rejected,"threshold":a.threshold,
            "manifest_sha256":hashlib.sha256((a.root/"manifest.json").read_bytes()).hexdigest(),
            "prior_manifest_sha256":hashlib.sha256((a.prior_root/"manifest.json").read_bytes()).hexdigest(),
            "comparisons":rows,"rejected":rejected}
    (a.root/"novelty-audit.json").write_text(json.dumps(report,indent=2))
    print(json.dumps(report,indent=2),flush=True)
    if rejected:raise ValueError("Final test contains previously inspected layouts")


if __name__=="__main__":main()
