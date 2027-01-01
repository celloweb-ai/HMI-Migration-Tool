"""Tiny synthetic files exercise evidence predicates; they do not claim model quality."""
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path

from PIL import Image
import onnx
from onnx import TensorProto, helper

from compare import dependency_hashes
from freeze_evaluation import freeze
from promotion_gate import CONTROLLER, evidence_contract, sha
from render_identity import render_source_digest


def write(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")


def fixture(path, value=1):
    tensors = [helper.make_tensor(name, TensorProto.FLOAT, shape, data)
               for name, shape, data in [("semantic_w", [7,3,1,1], [0.] * 21), ("fill_w", [1,3,1,1], [0.] * 3)]]
    graph = helper.make_graph([
        helper.make_node("Conv", ["input", "semantic_w"], ["logits"]),
        helper.make_node("Softmax", ["logits"], ["probs"], axis=1),
        helper.make_node("Conv", ["input", "fill_w"], ["fill_logit"]),
        helper.make_node("Sigmoid", ["fill_logit"], ["fill_probs"])], "source_graph",
        [helper.make_tensor_value_info("input", TensorProto.FLOAT, [1,3,192,192])],
        [helper.make_tensor_value_info("probs", TensorProto.FLOAT, [1,7,192,192]),
         helper.make_tensor_value_info("fill_probs", TensorProto.FLOAT, [1,1,192,192])], tensors)
    model = helper.make_model(graph, opset_imports=[helper.make_opsetid("", 13)])
    model.doc_string = "synthetic source metadata"
    model.domain = "source.domain"
    model.model_version = value
    path.parent.mkdir(parents=True, exist_ok=True)
    onnx.save(model, path)
    return sha(path)


def evidence(directory):
    directory = Path(directory)
    root, run, protocol = directory / "data", directory / "run", directory / "PROTOCOL.md"
    source = run / "canvas_fill_candidate.onnx"
    digest = fixture(source)
    protocol.write_text("Synthetic fixed threshold .95; zero measured preservation damage; fixed relevance gate.\n")
    samples = []
    for index, (sid, split) in enumerate([("train", "train"), ("validation", "validation"), ("test1", "test"), ("test2", "test"), ("test3", "test")]):
        path = root / "images" / (sid + ".png")
        path.parent.mkdir(parents=True, exist_ok=True)
        image = Image.new("RGB", (2,2), (100+index,)*3)
        image.save(path)
        sample = {"id": sid, "split": split, "document": sid, "pdf_sha256": sid, "family": sid, "image": "images/" + path.name,
                  "rgb_sha256": hashlib.sha256(image.tobytes()).hexdigest()}
        samples.append(sample)
        labels = root / "labels" / path.name
        labels.parent.mkdir(exist_ok=True)
        mask = Image.new("L", (2,2), 1); mask.putpixel((0,0),0); mask.save(labels)
        if split != "train":
            baseline = root / "app-baseline" / sid
            baseline.mkdir(parents=True)
            for name in ["prepared.png", "current-native.png", "current-final.png"]: image.save(baseline / name)
            write(baseline / "complete.json", {"rgb_sha256":sample["rgb_sha256"],"render_source_sha256":render_source_digest()})
            comparison = run / ("comparison-" + split) / sid
            if split == "validation": comparison.mkdir(parents=True,exist_ok=True)
            candidate = Image.new("RGB",(2,2),(192,)*3); candidate.putpixel((0,0),(100+index,)*3)
            if split == "validation":
                candidate.save(comparison / "candidate-native.png"); candidate.save(comparison / "candidate-final.png")
    write(root / "manifest.json", {"schema":1, "samples":samples})
    write(root / "annotations.json", {"schema":1, "manifest_sha256":sha(root / "manifest.json"), "reviewer":"synthetic fixture",
          "label_sha256":{s["id"]:sha(root / "labels" / (s["id"]+".png")) for s in samples}, "records":[]})
    deps = dependency_hashes()
    write(run / "run.json", {"onnx_sha256":digest, "annotations_sha256":sha(root / "annotations.json"),
          "source_manifest_sha256":sha(root / "manifest.json"), "training_source_sha256":deps["train.py"], "semantic_weights_unchanged":True})
    write(root / "novelty-audit.json", {"passed":True, "manifest_sha256":sha(root / "manifest.json"), "threshold":.65, "rejected":[],
          "comparisons":[{"sample":s["id"], "same_rgb":False, "overlap":0.} for s in samples if s["split"] == "test"]})
    write(root / "split-audit.json", {"test_document_held_out":True,"near_duplicate_candidates":[],"manifest_sha256":sha(root/"manifest.json")})
    info=json.loads((run/"run.json").read_text());info["novelty_audit_sha256"]=sha(root/"novelty-audit.json");write(run/"run.json",info)
    write(run / "parity/report.json", {"passed":True, "original_weights_identical":True, "model_sha256":digest,
          "errors":{"synthetic":{"semantic_max_error":0.,"fill_max_error":0.,"semantic_drift_from_original":0.}}})
    for split in ["validation", "test"]:
        rows = []
        for sample in [s for s in samples if s["split"] == split]:
            sid = sample["id"]
            baseline = root / "app-baseline" / sid
            if split == "test":
                comparison=run/("comparison-"+split)/sid;comparison.mkdir(parents=True,exist_ok=True)
                candidate=Image.new("RGB",(2,2),(192,)*3);candidate.putpixel((0,0),Image.open(baseline/"prepared.png").getpixel((0,0)))
                candidate.save(comparison/"candidate-native.png");candidate.save(comparison/"candidate-final.png")
            row = {"sample":sid,"candidate_native_sha256":sha(run/("comparison-"+split)/sid/"candidate-native.png"),"model_sha256":digest,"reference_model_sha256":None,"controller_sha256":deps["compare.py"],"dependencies_sha256":deps,
                   "prepared_sha256":sha(baseline/"prepared.png"),"baseline_native_sha256":sha(baseline/"current-native.png"),
                   "target_pixels":3,"current_cleared_pixels":0,"candidate_cleared_pixels":3,
                   "extra_changes_on_preserve_pixels":0,"extra_changes_on_dark_ink":0,"extra_changes_on_protected_pixels":0}
            rows.append(row); write(run / ("comparison-"+split) / sid / "report.json", row)
        sums = {key:sum(row[key] for row in rows) for key in ["target_pixels","current_cleared_pixels","candidate_cleared_pixels","extra_changes_on_preserve_pixels","extra_changes_on_dark_ink","extra_changes_on_protected_pixels"]}
        write(run / ("comparison-"+split) / "summary.json", {"split":split,"threshold":.95,"screens":len(rows),"results":rows,"sums":sums,"relative_residual_reduction":1.,"improved_screens":len(rows)})
        if split == "validation": freeze(root, run, protocol, None)
        else:
            summary_path=run/"comparison-test/summary.json";summary=json.loads(summary_path.read_text());summary["freeze_sha256"]=sha(run/"evaluation-frozen.json");write(summary_path,summary)
    finals = []
    for sample in [s for s in samples if s["split"] != "train"]:
        sid, split = sample["id"], sample["split"]
        baseline, comparison = root / "app-baseline" / sid, run / ("comparison-"+split) / sid
        finals.append({"sample":sid,"split":split,"model_sha256":digest,"comparison_summary_sha256":sha(comparison.parent/"summary.json"),"controller_sha256":sha(CONTROLLER),"render_source_sha256":render_source_digest(),
                       "candidate_native_sha256":sha(comparison/"candidate-native.png"),"candidate_final_sha256":sha(comparison/"candidate-final.png"),
                       "baseline_final_sha256":sha(baseline/"current-final.png"),"baseline_complete_sha256":sha(baseline/"complete.json"),
                       "baseline_preview_pixel_exact":True,"final_dimensions":[2,2],"protected_final_pixels":1,"extra_protected_final_changes":0})
    write(run / "final-render-parity.json", finals)
    review = evidence_contract(root, run, protocol, digest)
    review.update(status="approved",reviewer="Synthetic fixture only",reviewed_utc=datetime.now(timezone.utc).isoformat(),conclusion="Synthetic approval exercises validation, not a real evaluation.")
    for row in review["screens"]: row.update(reviewed_all_changes=True,reviewed_final_screen=True)
    write(run / "visual-review.json", review)
    return source, digest, {"data_root":root,"run":run,"protocol":protocol}
