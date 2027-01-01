"""Validate current, complete private evidence. Never infer approval from missing data."""
from datetime import datetime, timezone
import hashlib
import json
import math
import sys
from pathlib import Path

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent))
from compare import dependency_hashes
from freeze_evaluation import require_safe_validation
from report import paired_page_bootstrap, relevance_gate

SCOPE = "all_changed_components_and_final_screens"
DAMAGE = ("extra_changes_on_preserve_pixels", "extra_changes_on_dark_ink", "extra_changes_on_protected_pixels")
COUNTS = ("target_pixels", "current_cleared_pixels", "candidate_cleared_pixels", *DAMAGE)
CONTROLLER = Path(__file__).resolve().parents[2] / "src/processing/model_benchmark.rs"

from render_identity import render_source_digest


def sha(path):
    digest = hashlib.sha256()
    with Path(path).open("rb") as file:
        for block in iter(lambda: file.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def _json_object(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "Duplicate JSON evidence key")
        result[key] = value
    return result


def _invalid_constant(value):
    raise ValueError("Nonfinite JSON evidence: " + value)


def load(path):
    path = Path(path)
    if not path.is_file() or path.stat().st_size > 32 * 1024 * 1024:
        raise ValueError(f"Missing or excessive evidence: {path.name}")
    return json.loads(path.read_text(encoding="utf-8"), parse_constant=_invalid_constant, object_pairs_hook=_json_object)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def count(value):
    require(type(value) is int and value >= 0, "Invalid evidence counter")
    return value


def inside(root, relative):
    root = Path(root).resolve()
    path = (root / relative).resolve()
    require(path.is_relative_to(root), "Evidence path escapes its private root")
    return path


def utc(value):
    result = datetime.fromisoformat(value.replace("Z", "+00:00"))
    require(result.tzinfo is not None, "Evidence time requires timezone")
    return result.astimezone(timezone.utc)


def evidence_contract(root, run, protocol, model_sha, reference_model=None):
    """Check automatic gates and return the exact contract a reviewer must inspect.

    This is deliberately not approval: the returned review remains pending.
    """
    root, run, protocol = Path(root), Path(run), Path(protocol)
    candidate = run / "canvas_fill_candidate.onnx"
    require(sha(candidate) == model_sha, "Evidence belongs to a different candidate")
    frozen = load(run / "evaluation-frozen.json")
    info = load(run / "run.json")
    manifest = load(root / "manifest.json")
    annotations = load(root / "annotations.json")
    deps = dependency_hashes()
    render_sha = render_source_digest()
    controller_sha = sha(CONTROLLER)
    reference_sha = sha(reference_model) if reference_model else None
    require(frozen.get("schema") == 3 and frozen.get("status") == "frozen_before_final_test", "Require evaluation frozen before final test")
    utc(frozen["frozen_utc"])
    bindings = {
        "model_sha256": model_sha,
        "manifest_sha256": sha(root / "manifest.json"),
        "annotations_sha256": sha(root / "annotations.json"),
        "protocol_sha256": sha(protocol),
        "novelty_audit_sha256": sha(root / "novelty-audit.json"),
        "controller_sha256": deps["compare.py"],
        "dependencies_sha256": deps,
        "reference_model_sha256": reference_sha,
        "run_sha256": sha(run / "run.json"),
        "split_audit_sha256": sha(root / "split-audit.json"),
        "render_source_sha256": render_sha,
        "promotion_policy_sha256": {name: sha(Path(__file__).with_name(name)) for name in ("promotion_gate.py", "report.py")},
    }
    require(all(frozen.get(key) == value for key, value in bindings.items()), "Frozen evaluation is stale: model/data/protocol/dependencies/reference changed")
    require(info.get("onnx_sha256") == model_sha and info.get("annotations_sha256") == bindings["annotations_sha256"]
            and info.get("source_manifest_sha256") == bindings["manifest_sha256"]
            and info.get("training_source_sha256") == deps["train.py"]
            and info.get("semantic_weights_unchanged") is True, "Training identity is stale or semantic weights changed")
    require(annotations.get("manifest_sha256") == bindings["manifest_sha256"], "Annotations belong to another manifest")
    from split_audit import validate_partitions
    validate_partitions(manifest["samples"])
    split_audit = load(root / "split-audit.json")
    require(split_audit.get("test_document_held_out") is True and not split_audit.get("near_duplicate_candidates") and split_audit.get("manifest_sha256") == bindings["manifest_sha256"], "Require current independent split audit")
    require(info.get("novelty_audit_sha256") == bindings["novelty_audit_sha256"], "Training novelty audit changed")
    samples = manifest["samples"]
    require(isinstance(samples, list) and samples, "Empty source manifest")
    by_id = {}
    groups = {key: {} for key in ("document", "family", "rgb_sha256")}
    for sample in samples:
        sid, split = sample["id"], sample["split"]
        require(isinstance(sid, str) and sid and Path(sid).name == sid and sid not in (".", "..") and "\\" not in sid and sid not in by_id, "Invalid or duplicate sample identity")
        require(split in ("train", "validation", "test"), "Unknown evaluation split")
        by_id[sid] = sample
        for key, seen in groups.items():
            value = sample[key]
            require(value and seen.get(value, split) == split, f"Source {key} crosses evaluation splits")
            seen[value] = split
    expected = {split: {sid for sid, sample in by_id.items() if sample["split"] == split} for split in ("validation", "test")}
    require(all(expected.values()), "Validation and final test must both be nonempty")
    novelty = load(root / "novelty-audit.json")
    require(novelty.get("passed") is True and not novelty.get("rejected") and novelty.get("manifest_sha256") == bindings["manifest_sha256"], "Require current passing novelty audit")
    threshold = novelty["threshold"]
    require(isinstance(threshold, (int, float)) and not isinstance(threshold, bool) and 0 < threshold <= 1, "Invalid novelty threshold")
    novelty_rows = novelty["comparisons"]
    require(len(novelty_rows) == len(expected["test"]) and {row["sample"] for row in novelty_rows} == expected["test"], "Novelty audit omits final-test screens")
    require(all(row.get("same_rgb") is False and math.isfinite(row["overlap"]) and 0 <= row["overlap"] < threshold for row in novelty_rows), "Final-test novelty rejected")
    parity = load(run / "parity/report.json")
    require(parity.get("passed") is True and parity.get("original_weights_identical") is True and parity.get("model_sha256") == model_sha, "Require independent current model parity")
    require(bool(parity.get("errors")), "Empty model parity evidence")
    for error in parity["errors"].values():
        require(set(error) == {"semantic_max_error", "fill_max_error", "semantic_drift_from_original"}, "Incomplete parity measurement")
        require(all(isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v) and 0 <= v < 1e-4 for v in error.values())
                and error["semantic_drift_from_original"] == 0, "Model parity exceeded tolerance")
    # Recheck every frozen source/label, including train data; no inference is run.
    for sample in samples:
        with Image.open(inside(root, sample["image"])) as image:
            require(image.width * image.height <= 36_000_000, "Evaluation raster exceeds the app pixel budget")
            require(hashlib.sha256(image.convert("RGB").tobytes()).hexdigest() == sample["rgb_sha256"], "Source raster changed after evaluation")
        require(sha(root / "labels" / (sample["id"] + ".png")) == annotations["label_sha256"][sample["id"]], "Annotation raster changed after evaluation")
    summaries, screen_reviews = {}, []
    for split in ("validation", "test"):
        summary_path = run / f"comparison-{split}/summary.json"
        summary = load(summary_path)
        rows = summary["results"]
        require(summary.get("split") == split and summary.get("screens") == len(expected[split])
                and len(rows) == len(expected[split]) and {row["sample"] for row in rows} == expected[split], "Incomplete or duplicated evaluation screens")
        require(summary.get("threshold") == .95, "Evaluation application threshold changed")
        for key in COUNTS:
            require(count(summary["sums"][key]) == sum(count(row[key]) for row in rows), "Summary counters differ from per-screen evidence")
        require(summary["sums"]["target_pixels"] > 0 and all(summary["sums"][key] == 0 for key in DAMAGE), "Evaluation introduced preservation damage or has no targets")
        for row in rows:
            sid = row["sample"]
            require(row.get("candidate_native_sha256") == sha(run / f"comparison-{split}/{sid}/candidate-native.png"), "Candidate render changed")
            require(row.get("model_sha256") == model_sha and row.get("controller_sha256") == deps["compare.py"]
                    and row.get("dependencies_sha256") == deps and row.get("reference_model_sha256") == reference_sha, "Comparison used another model/controller/dependencies")
            require(row["current_cleared_pixels"] <= row["target_pixels"] and row["candidate_cleared_pixels"] <= row["target_pixels"], "Impossible cleared pixel counts")
            require(row == load(run / f"comparison-{split}/{sid}/report.json"), "Summary differs from frozen per-screen report")
            sample = by_id[sid]
            baseline = root / "app-baseline" / sid
            baseline_complete = load(baseline / "complete.json")
            require(baseline_complete.get("render_source_sha256") == render_sha, "Baseline rendered by another application revision")
            require(baseline_complete["rgb_sha256"] == sample["rgb_sha256"], "Baseline source changed")
            require(row.get("prepared_sha256") == sha(baseline / "prepared.png") and row.get("baseline_native_sha256") == sha(baseline / "current-native.png"), "Baseline raster changed after comparison")
        if split == "validation":
            require_safe_validation(summary)
            require(sha(summary_path) == frozen["validation_summary_sha256"], "Validation changed after evaluation freeze")
        else:
            require(summary.get("freeze_sha256") == sha(run / "evaluation-frozen.json"), "Test comparison predates this freeze")
            sums = summary["sums"]
            residual = sums["target_pixels"] - sums["current_cleared_pixels"]
            reduction = (sums["candidate_cleared_pixels"] - sums["current_cleared_pixels"]) / max(residual, 1)
            require(summary.get("relative_residual_reduction") == reduction and summary.get("improved_screens") == sum(row["candidate_cleared_pixels"] > row["current_cleared_pixels"] for row in rows), "Relevance counters differ from evidence")
            require(relevance_gate(summary, paired_page_bootstrap(rows))["passed"], "Candidate fails the predeclared relevance gate")
        summaries[split] = sha(summary_path)
    final_rows = load(run / "final-render-parity.json")
    required_keys = {(split, sid) for split, ids in expected.items() for sid in ids}
    require(isinstance(final_rows, list) and len(final_rows) == len(required_keys)
            and {(row["split"], row["sample"]) for row in final_rows} == required_keys, "Final-render evidence is incomplete or duplicated")
    for row in final_rows:
        sid, split = row["sample"], row["split"]
        baseline, comparison = root / "app-baseline" / sid, run / f"comparison-{split}" / sid
        files = {"prepared": baseline / "prepared.png", "baseline_native": baseline / "current-native.png", "candidate_native": comparison / "candidate-native.png",
                 "baseline_final": baseline / "current-final.png", "candidate_final": comparison / "candidate-final.png", "baseline_complete": baseline / "complete.json"}
        hashes = {key: sha(path) for key, path in files.items()}
        require(row.get("model_sha256") == model_sha and row.get("comparison_summary_sha256") == summaries[split]
                and row.get("controller_sha256") == controller_sha
                and row.get("render_source_sha256") == render_sha, "Final render used another model, summary or controller")
        require(all(row.get(key + "_sha256") == hashes[key] for key in ("candidate_native", "candidate_final", "baseline_final", "baseline_complete")), "Final-render raster evidence is stale")
        require(row.get("baseline_preview_pixel_exact") is True and count(row["protected_final_pixels"]) > 0
                and count(row["extra_protected_final_changes"]) == 0, "Final render lacks measured preservation or parity")
        with Image.open(files["candidate_final"]) as candidate, Image.open(files["baseline_final"]) as baseline_image:
            require(candidate.size == baseline_image.size == tuple(row["final_dimensions"]), "Final dimensions differ")
        screen_reviews.append({"sample": sid, "split": split, "files_sha256": hashes,
                               "reviewed_all_changes": False, "reviewed_final_screen": False, "findings": []})
    bindings.update({"evaluation_frozen_sha256": sha(run / "evaluation-frozen.json"), "run_sha256": sha(run / "run.json"),
                     "validation_summary_sha256": summaries["validation"], "test_summary_sha256": summaries["test"],
                     "parity_sha256": sha(run / "parity/report.json"), "final_render_parity_sha256": sha(run / "final-render-parity.json"),
                     "final_render_controller_sha256": controller_sha, "render_source_sha256": render_sha})
    require(render_source_digest() == render_sha, "Application sources changed during evidence validation")
    return {"schema": 1, "status": "pending", "scope": SCOPE, "reviewer": "", "reviewed_utc": "", "conclusion": "",
            "bindings": bindings, "screens": sorted(screen_reviews, key=lambda row: (row["split"], row["sample"]))}


def require_promotion_evidence(root, run, protocol, model_sha, reference_model=None):
    contract = evidence_contract(root, run, protocol, model_sha, reference_model)
    review = load(Path(run) / "visual-review.json")
    require(review.get("schema") == 1 and review.get("status") == "approved" and review.get("scope") == SCOPE
            and isinstance(review.get("reviewer"), str) and review["reviewer"].strip()
            and isinstance(review.get("conclusion"), str) and review["conclusion"].strip(), "Require explicit complete visual approval")
    require(review.get("bindings") == contract["bindings"], "Visual review is stale or belongs to other evidence")
    frozen_time = utc(load(Path(run) / "evaluation-frozen.json")["frozen_utc"])
    reviewed_time = utc(review["reviewed_utc"])
    require(frozen_time <= reviewed_time <= datetime.now(timezone.utc), "Visual review time is invalid")
    screens = review.get("screens", [])
    require(len(screens) == len(contract["screens"]), "Visual review omits screens")
    expected = {(row["split"], row["sample"]): row for row in contract["screens"]}
    seen = set()
    for row in screens:
        key = (row["split"], row["sample"])
        require(key in expected and key not in seen, "Visual review has duplicate or unknown screens")
        seen.add(key)
        require(row.get("files_sha256") == expected[key]["files_sha256"] and row.get("reviewed_all_changes") is True
                and row.get("reviewed_final_screen") is True and row.get("findings") == [], "Visual review is incomplete, stale or has unresolved findings")
    return {"schema": 1, "bindings": contract["bindings"], "visual_review_sha256": sha(Path(run) / "visual-review.json"),
            "reviewer_recorded": True, "reviewed_utc": review["reviewed_utc"], "screens": len(screens), "passed": True}


def main():
    import argparse
    parser = argparse.ArgumentParser(description="Prepare a pending visual-review template after automatic evidence validation. This never approves or promotes a model.")
    parser.add_argument("data_root", type=Path)
    parser.add_argument("run", type=Path)
    parser.add_argument("protocol", type=Path)
    parser.add_argument("--reference-model", type=Path)
    parser.add_argument("--write-review-template", type=Path, required=True)
    args = parser.parse_args()
    contract = evidence_contract(args.data_root, args.run, args.protocol, sha(args.run / "canvas_fill_candidate.onnx"), args.reference_model)
    with args.write_review_template.open("x", encoding="utf-8") as file:
        json.dump(contract, file, indent=2)
        file.write("\n")
    print("Pending review template created; every screen still requires explicit review.")


if __name__ == "__main__":
    main()
