"""Create a distributable v12 asset by changing identification metadata only."""
import argparse
from copy import deepcopy
import hashlib
import json
from pathlib import Path

import onnx


def _read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def check_comparison(summary, split, samples, frozen):
    from report import paired_page_bootstrap, relevance_gate

    rows = summary["results"]
    expected = {item["id"] for item in samples if item["split"] == split}
    if (not expected or summary.get("threshold") != .95 or summary["split"] != split or summary["screens"] != len(rows)
            or len(rows) != len(expected) or {r["sample"] for r in rows} != expected):
        raise ValueError(f"Incomplete {split} coverage")
    for row in rows:
        for key in ("model_sha256", "controller_sha256", "dependencies_sha256", "reference_model_sha256"):
            if row[key] != frozen[key]:
                raise ValueError(f"Different {key} during {split}")
        for key in ("extra_changes_on_preserve_pixels", "extra_changes_on_dark_ink",
                    "extra_changes_on_protected_pixels"):
            if row[key] != 0:
                raise ValueError(f"Preservation damage in {row['sample']}")
        if not all(0 <= row[key] <= row["target_pixels"]
                   for key in ("current_cleared_pixels", "candidate_cleared_pixels")):
            raise ValueError("Invalid cleared pixel count")
    totals = {key: sum(r[key] for r in rows) for key in summary["sums"]}
    if totals != summary["sums"] or totals["target_pixels"] <= 0:
        raise ValueError("Inconsistent comparison totals")
    if split == "test":
        before = totals["current_cleared_pixels"]
        gain = totals["candidate_cleared_pixels"] - before
        checked = dict(summary, improved_screens=sum(
            r["candidate_cleared_pixels"] > r["current_cleared_pixels"] for r in rows),
            relative_residual_reduction=gain / max(totals["target_pixels"] - before, 1))
        if not relevance_gate(checked, paired_page_bootstrap(rows))["passed"]:
            raise ValueError("Held-out improvement gate failed")


def require_evidence(source, root, protocol):
    from freeze_evaluation import sha
    from compare import dependency_hashes
    from split_audit import validate_partitions

    run = source.parent
    freeze_file = run / "evaluation-frozen.json"
    frozen = _read(freeze_file)
    checks = {
        "status": "frozen_before_final_test", "schema": 3, "run_sha256": sha(run / "run.json"),
        "model_sha256": sha(source), "controller_sha256": sha(Path(__file__).with_name("compare.py")),
        "dependencies_sha256": dependency_hashes(), "protocol_sha256": sha(protocol),
        "annotations_sha256": sha(root / "annotations.json"), "manifest_sha256": sha(root / "manifest.json"),
        "split_audit_sha256": sha(root / "split-audit.json"),
        "novelty_audit_sha256": sha(root / "novelty-audit.json"),
        "parity_sha256": sha(run / "parity/report.json"),
        "validation_summary_sha256": sha(run / "comparison-validation/summary.json"),
    }
    if any(frozen.get(k) != v for k, v in checks.items()):
        raise ValueError("Stale or incomplete evaluation freeze")
    samples = _read(root / "manifest.json")["samples"]
    validate_partitions(samples)
    split = _read(root / "split-audit.json")
    novelty = _read(root / "novelty-audit.json")
    parity = _read(run / "parity/report.json")
    errors = parity.get("errors", {})
    if not errors or any(not metrics or not all(0 <= e < 1e-4 for e in metrics.values())
                         for metrics in errors.values()):
        raise ValueError("Missing or invalid parity measurements")
    if (not split["test_document_held_out"] or split["near_duplicate_candidates"]
            or split["manifest_sha256"] != checks["manifest_sha256"]
            or novelty["manifest_sha256"] != checks["manifest_sha256"] or not novelty["passed"]
            or {r["sample"] for r in novelty["comparisons"]} != {s["id"] for s in samples if s["split"] == "test"}
            or not parity["passed"] or not parity["original_weights_identical"]
            or parity["model_sha256"] != checks["model_sha256"]):
        raise ValueError("Invalid split, novelty or ONNX parity")
    expected = {}
    for partition in ("validation", "test"):
        folder = run / ("comparison-" + partition)
        summary = _read(folder / "summary.json")
        if partition == "test" and summary["freeze_sha256"] != sha(freeze_file):
            raise ValueError("Test comparison predates this freeze")
        check_comparison(summary, partition, samples, frozen)
        for row in summary["results"]:
            sid = row["sample"]
            digest = sha(folder / sid / "candidate-native.png")
            if digest != row["candidate_native_sha256"]:
                raise ValueError("Candidate render changed")
            expected[partition, sid] = digest
    for result in _read(run / "final-render-parity.json"):
        key = result["split"], result["sample"]
        if (not result["baseline_preview_pixel_exact"] or result["extra_protected_final_changes"]
                or key not in expected or expected.pop(key) != result["candidate_native_sha256"]):
            raise ValueError("Invalid final render parity")
    if expected:
        raise ValueError("Missing final renders")
    return sha(freeze_file)


def promote(source, destination, expected_sha256, *, root=None, protocol=None):
    if hashlib.sha256(source.read_bytes()).hexdigest() != expected_sha256:
        raise ValueError("Unexpected trained model digest")
    if root is None or protocol is None:
        raise ValueError("Frozen evaluation evidence is required")
    freeze_digest = require_evidence(source, root, protocol)
    return _rewrite_metadata(source, destination, expected_sha256, freeze_digest)


def _rewrite_metadata(source, destination, expected_sha256, freeze_digest):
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
    report={"schema":1,"freeze_sha256":freeze_digest,"model":"neutral_fill_v12", "trained_sha256":expected_sha256,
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
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--protocol", type=Path, required=True)
    args=parser.parse_args()
    print(json.dumps(promote(args.source,args.destination,args.sha256,root=args.root,protocol=args.protocol),indent=2))


if __name__=="__main__":main()
