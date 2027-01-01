"""Freeze a validated private candidate before any final-test inference."""
import argparse
from datetime import datetime,timezone
import hashlib
import json
from pathlib import Path

from compare import dependency_hashes
from render_identity import render_source_digest


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def require_safe_validation(summary):
    if summary["split"]!="validation" or not summary["screens"] or not summary["sums"]["target_pixels"]:
        raise ValueError("Require a nonempty completed validation comparison")
    if len(summary["results"])!=summary["screens"]:
        raise ValueError("Validation comparison is incomplete")
    for key in ["extra_changes_on_preserve_pixels","extra_changes_on_dark_ink","extra_changes_on_protected_pixels"]:
        if summary["sums"][key]:raise ValueError("Validation introduced preservation damage: "+key)


def freeze(root,run,protocol,reference_model):
    if (run/"comparison-test").exists():
        raise ValueError("Cannot freeze after test inference has started")
    run_info=json.loads((run/"run.json").read_text())
    model=run/"canvas_fill_candidate.onnx"
    if sha(model)!=run_info["onnx_sha256"] or sha(root/"annotations.json")!=run_info["annotations_sha256"]:
        raise ValueError("Candidate or annotations changed")
    if sha(root/"manifest.json")!=run_info["source_manifest_sha256"]:
        raise ValueError("Source split changed")
    if run_info.get("training_source_sha256")!=sha(Path(__file__).with_name("train.py")):
        raise ValueError("Training/preprocessing code changed after this run")
    novelty=json.loads((root/"novelty-audit.json").read_text())
    if not novelty["passed"] or novelty["manifest_sha256"]!=sha(root/"manifest.json"):
        raise ValueError("Require a current passing novelty audit")
    splits=json.loads((root/"split-audit.json").read_text())
    if (not splits["test_document_held_out"] or splits["near_duplicate_candidates"]
            or splits["manifest_sha256"] != sha(root/"manifest.json")
            or run_info["novelty_audit_sha256"] != sha(root/"novelty-audit.json")):
        raise ValueError("Split or novelty changed after training")
    parity=json.loads((run/"parity/report.json").read_text())
    if not parity["passed"] or parity["model_sha256"]!=sha(model):
        raise ValueError("Require independent export parity for this model")
    summary=json.loads((run/"comparison-validation/summary.json").read_text())
    require_safe_validation(summary)
    manifest=json.loads((root/"manifest.json").read_text())
    from split_audit import validate_partitions
    validate_partitions(manifest["samples"])
    expected={s["id"] for s in manifest["samples"] if s["split"]=="validation"}
    observed=[r["sample"] for r in summary["results"]]
    if len(observed)!=len(expected) or set(observed)!=expected:
        raise ValueError("Validation does not cover exactly the declared screens")
    reference_sha=sha(reference_model) if reference_model else None
    for report in summary["results"]:
        if report["model_sha256"]!=sha(model) or report["controller_sha256"]!=sha(Path(__file__).with_name("compare.py")):
            raise ValueError("Validation used a different candidate or controller")
        if report.get("reference_model_sha256")!=reference_sha:
            raise ValueError("Validation used a different reference candidate")
        if report.get("dependencies_sha256")!=dependency_hashes():
            raise ValueError("Validation used different preprocessing/inference dependencies")
    frozen={"render_source_sha256":render_source_digest(),
            "promotion_policy_sha256":{name:sha(Path(__file__).with_name(name)) for name in ("promotion_gate.py","report.py")},
            "schema":3,"run_sha256":sha(run/"run.json"),"parity_sha256":sha(run/"parity/report.json"),
            "split_audit_sha256":sha(root/"split-audit.json"),"frozen_utc":datetime.now(timezone.utc).isoformat(),
            "model_sha256":sha(model),"controller_sha256":sha(Path(__file__).with_name("compare.py")),
            "dependencies_sha256":dependency_hashes(),"reference_model_sha256":reference_sha,
            "annotations_sha256":sha(root/"annotations.json"),"manifest_sha256":sha(root/"manifest.json"),
            "novelty_audit_sha256":sha(root/"novelty-audit.json"),"protocol_sha256":sha(protocol),
            "validation_summary_sha256":sha(run/"comparison-validation/summary.json"),
            "status":"frozen_before_final_test"}
    with (run/"evaluation-frozen.json").open("x",encoding="utf-8") as file:
        json.dump(frozen,file,indent=2)
    return frozen


def main():
    p=argparse.ArgumentParser()
    p.add_argument("root",type=Path)
    p.add_argument("run",type=Path)
    p.add_argument("protocol",type=Path)
    p.add_argument("--reference-model",type=Path)
    a=p.parse_args()
    print(json.dumps(freeze(a.root,a.run,a.protocol,a.reference_model),indent=2),flush=True)


if __name__=="__main__":main()
