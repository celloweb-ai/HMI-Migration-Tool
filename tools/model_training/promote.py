"""Create a distributable v12 asset by changing identification metadata only."""
import argparse
from copy import deepcopy
import hashlib
import json
from pathlib import Path

import onnx


def promote(source, destination, expected_sha256):
    original_bytes=source.read_bytes()
    if hashlib.sha256(original_bytes).hexdigest()!=expected_sha256:
        raise ValueError("Unexpected trained model digest")
    original=onnx.load_model_from_string(original_bytes)
    bundled=deepcopy(original)
    bundled.graph.name="neutral_fill_v12"
    bundled.doc_string="Neutral equipment fill segmentation v12; the application preserves text, colors and contours."
    bundled.domain=""
    bundled.model_version=12
    # Assert the complete computational graph is unchanged, not just its weights.
    restored=deepcopy(bundled)
    restored.graph.name=original.graph.name
    restored.doc_string=original.doc_string
    restored.domain=original.domain
    restored.model_version=original.model_version
    if restored.SerializeToString()!=original.SerializeToString():
        raise ValueError("Promotion changed computational model data")
    onnx.checker.check_model(bundled,full_check=True)
    destination.parent.mkdir(parents=True,exist_ok=True)
    if destination.exists():
        existing=onnx.load(destination)
        existing.graph.name=original.graph.name
        existing.doc_string=original.doc_string
        existing.domain=original.domain
        existing.model_version=original.model_version
        if existing.SerializeToString()!=original.SerializeToString():raise FileExistsError(destination)
    onnx.save(bundled,destination)
    report={"schema":1,"model":"neutral_fill_v12", "trained_sha256":expected_sha256,
            "bundled_sha256":hashlib.sha256(destination.read_bytes()).hexdigest(),
            "computational_graph_unchanged":True,"changes":["graph.name","doc_string","domain","model_version"],
            "input":{"name":"input","dtype":"float32","layout":"NCHW","shape":[1,3,192,192],"normalization":"RGB/255"},
            "output":{"name":"fill_probs","shape":[1,1,192,192]},
            "threshold":.95,"core_kernel":5,"source_rim_pixels":1,
            "policy":"source_neutral_component_core_with_all_recognized_text_and_app_protection_veto/v1"}
    destination.with_suffix(".json").write_text(json.dumps(report,indent=2)+"\n",encoding="utf-8")
    return report


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("source",type=Path)
    parser.add_argument("destination",type=Path)
    parser.add_argument("--sha256",required=True)
    args=parser.parse_args()
    print(json.dumps(promote(args.source,args.destination,args.sha256),indent=2))


if __name__=="__main__":main()
